//! AI masks for local adjustments (BUILD_PLAN §7.1, Phase 11).
//!
//! - **Object / Area Selection**: MobileSAM (a small "segment anything" model). The image is encoded once
//!   ([`Segmenter::embed`], the slow part); every click then asks the light mask decoder for a mask
//!   ([`Segmenter::mask`]). Object picks the decoder's most confident mask, Area its largest one.
//! - **Depth Mask**: Depth Anything V2 Small gives relative nearness per pixel ([`DepthEstimator::estimate`]),
//!   1 = nearest, 0 = farthest. The engine then applies a trapezoid on it like the luminosity mask.
//!
//! Both run with `candle` on the CPU (pure Rust, no native libraries). The models are not shipped:
//! the app downloads them on first use. This crate only turns pixels into masks; how a mask changes
//! the image stays in `silverazo-core`.

pub mod models;

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use candle_core::{DType, Device, Module, Tensor};
use candle_nn::VarBuilder;
use candle_transformers::models::depth_anything_v2::{DepthAnythingV2, DepthAnythingV2Config};
use candle_transformers::models::dinov2;
use candle_transformers::models::segment_anything::sam::{self, Sam};

/// An 8-bit RGB image, interleaved, row-major.
#[derive(Clone, Copy)]
pub struct Rgb8<'a> {
    pub width: usize,
    pub height: usize,
    pub data: &'a [u8],
}

/// A single-channel float map (mask weights or nearness), row-major, values 0..1.
#[derive(Clone, Debug, PartialEq)]
pub struct Map {
    pub width: usize,
    pub height: usize,
    pub data: Vec<f32>,
}

/// Which of the decoder's candidate masks to keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The mask the model is most sure about (a whole object under the click).
    Object,
    /// The largest candidate (the whole area around the click: sky, wall, lawn).
    Area,
}

/// A prompt point in image coordinates 0..1; `include = false` excludes the area under it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prompt {
    pub x: f32,
    pub y: f32,
    pub include: bool,
}

// ---------------------------------------------------------------------------------------------
// Resampling (separable triangle filter; widens with the scale when shrinking, so no aliasing).

/// Resizes `planes` planar channels of size `sw × sh` to `dw × dh`.
pub fn resize_planes(
    src: &[f32],
    planes: usize,
    sw: usize,
    sh: usize,
    dw: usize,
    dh: usize,
) -> Vec<f32> {
    let wx = weights(sw, dw);
    let wy = weights(sh, dh);
    let mut tmp = vec![0f32; planes * sh * dw];
    for p in 0..planes {
        for y in 0..sh {
            let row = &src[(p * sh + y) * sw..][..sw];
            let out = &mut tmp[(p * sh + y) * dw..][..dw];
            for (o, taps) in out.iter_mut().zip(&wx) {
                *o = taps.iter().map(|&(i, w)| row[i] * w).sum();
            }
        }
    }
    let mut dst = vec![0f32; planes * dh * dw];
    for p in 0..planes {
        for (y, taps) in wy.iter().enumerate() {
            let out = &mut dst[(p * dh + y) * dw..][..dw];
            for &(i, w) in taps {
                let row = &tmp[(p * sh + i) * dw..][..dw];
                for (o, v) in out.iter_mut().zip(row) {
                    *o += v * w;
                }
            }
        }
    }
    dst
}

/// Normalised filter taps for every output sample.
fn weights(src: usize, dst: usize) -> Vec<Vec<(usize, f32)>> {
    let scale = src as f32 / dst as f32;
    let support = scale.max(1.0);
    (0..dst)
        .map(|o| {
            let c = (o as f32 + 0.5) * scale - 0.5;
            let lo = (c - support).floor().max(0.0) as usize;
            let hi = ((c + support).ceil() as usize).min(src - 1);
            let mut taps: Vec<(usize, f32)> = (lo..=hi)
                .map(|i| (i, (1.0 - (i as f32 - c).abs() / support).max(0.0)))
                .filter(|&(_, w)| w > 0.0)
                .collect();
            if taps.is_empty() {
                taps.push((c.round().clamp(0.0, (src - 1) as f32) as usize, 1.0));
            }
            let s: f32 = taps.iter().map(|t| t.1).sum();
            taps.iter_mut().for_each(|t| t.1 /= s);
            taps
        })
        .collect()
}

/// RGB8 → planar f32 (0..255) at `dw × dh`.
fn planar(img: Rgb8, dw: usize, dh: usize) -> Vec<f32> {
    let n = img.width * img.height;
    let mut p = vec![0f32; 3 * n];
    for (i, px) in img.data.as_chunks::<3>().0.iter().enumerate() {
        for c in 0..3 {
            p[c * n + i] = px[c] as f32;
        }
    }
    resize_planes(&p, 3, img.width, img.height, dw, dh)
}

fn load_vars(path: &Path, device: &Device) -> Result<VarBuilder<'static>> {
    // SAFETY: the file is memory-mapped read-only; it must not change while the model is loaded
    // (it lives in Silverazo's own model folder and is only replaced while no model is open).
    unsafe { VarBuilder::from_mmaped_safetensors(&[path], DType::F32, device) }
        .with_context(|| format!("loading model {}", path.display()))
}

// ---------------------------------------------------------------------------------------------
// Object / Area Selection.

/// MobileSAM.
pub struct Segmenter {
    model: Sam,
    device: Device,
}

/// The encoded image: reuse it for every click on the same picture.
pub struct Embedding {
    tensor: Tensor,
    /// Size of the original image.
    width: usize,
    height: usize,
    /// Size of the scaled copy the model saw (longest side = 1024).
    sw: usize,
    sh: usize,
}

impl Segmenter {
    pub fn load(model: &Path) -> Result<Self> {
        let device = Device::Cpu;
        let model = Sam::new_tiny(load_vars(model, &device)?)?;
        Ok(Self { model, device })
    }

    /// Encodes the image (about a second on a laptop CPU).
    pub fn embed(&self, img: Rgb8) -> Result<Embedding> {
        let scale = sam::IMAGE_SIZE as f32 / img.width.max(img.height) as f32;
        let sw = ((img.width as f32 * scale).round() as usize).clamp(1, sam::IMAGE_SIZE);
        let sh = ((img.height as f32 * scale).round() as usize).clamp(1, sam::IMAGE_SIZE);
        let t = Tensor::from_vec(planar(img, sw, sh), (3, sh, sw), &self.device)?;
        Ok(Embedding {
            tensor: self.model.embeddings(&t)?,
            width: img.width,
            height: img.height,
            sw,
            sh,
        })
    }

    /// A soft mask (0..1) at the original image size for the given points.
    pub fn mask(&self, e: &Embedding, prompts: &[Prompt], pick: Pick) -> Result<Map> {
        let points: Vec<(f64, f64, bool)> = prompts
            .iter()
            .map(|p| (p.x as f64, p.y as f64, p.include))
            .collect();
        // One point is ambiguous (part / object / surroundings): ask for all three candidates.
        let multi = prompts.len() == 1;
        let (low, iou) = self
            .model
            .forward_for_embeddings(&e.tensor, e.sh, e.sw, &points, multi)?;
        let low = low.squeeze(0)?.to_dtype(DType::F32)?; // (k, 256, 256) logits over the padded 1024 frame
        let iou = iou.flatten_all()?.to_vec1::<f32>()?;
        let (k, lh, lw) = low.dims3()?;
        let logits = low.flatten_all()?.to_vec1::<f32>()?;
        let plane = |i: usize| &logits[i * lh * lw..][..lh * lw];
        let best = match pick {
            Pick::Object => (0..k)
                .max_by(|&a, &b| iou[a].total_cmp(&iou[b]))
                .unwrap_or(0),
            Pick::Area => (0..k)
                .max_by_key(|&i| plane(i).iter().filter(|&&v| v > 0.0).count())
                .unwrap_or(0),
        };
        // The low-res grid covers the padded 1024² frame; crop the part that holds the image.
        let cw = ((e.sw * lw) as f32 / sam::IMAGE_SIZE as f32).ceil() as usize;
        let ch = ((e.sh * lh) as f32 / sam::IMAGE_SIZE as f32).ceil() as usize;
        let mut crop = Vec::with_capacity(cw * ch);
        for y in 0..ch {
            crop.extend_from_slice(&plane(best)[y * lw..][..cw]);
        }
        let full = resize_planes(&crop, 1, cw, ch, e.width, e.height);
        Ok(Map {
            width: e.width,
            height: e.height,
            data: full.into_iter().map(|v| 1.0 / (1.0 + (-v).exp())).collect(),
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Depth Mask.

/// Depth Anything V2 Small.
pub struct DepthEstimator {
    model: DepthAnythingV2,
    device: Device,
}

/// Side of the square the depth model works on (a multiple of its 14-pixel patches).
const DEPTH_SIZE: usize = 518;

impl DepthEstimator {
    pub fn load(model: &Path) -> Result<Self> {
        let device = Device::Cpu;
        // candle's DINOv2 also builds an ImageNet classifier head, which the depth model never uses and
        // the file doesn't contain: add a zero head so the loader is satisfied.
        let mut tensors = candle_core::safetensors::load(model, &device)
            .with_context(|| format!("loading model {}", model.display()))?;
        tensors.insert(
            "pretrained.head.weight".into(),
            Tensor::zeros((1000, 768), DType::F32, &device)?,
        );
        tensors.insert(
            "pretrained.head.bias".into(),
            Tensor::zeros(1000, DType::F32, &device)?,
        );
        let vb = VarBuilder::from_tensors(tensors, DType::F32, &device);
        let dino = dinov2::vit_small(vb.pp("pretrained"))?;
        let model = DepthAnythingV2::new(Arc::new(dino), DepthAnythingV2Config::vit_small(), vb)?;
        Ok(Self { model, device })
    }

    /// Relative nearness 0 (far) .. 1 (near) at the original image size.
    pub fn estimate(&self, img: Rgb8) -> Result<Map> {
        const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
        const STD: [f32; 3] = [0.229, 0.224, 0.225];
        let n = DEPTH_SIZE * DEPTH_SIZE;
        let mut p = planar(img, DEPTH_SIZE, DEPTH_SIZE);
        for (c, chunk) in p.chunks_mut(n).enumerate() {
            chunk
                .iter_mut()
                .for_each(|v| *v = (*v / 255.0 - MEAN[c]) / STD[c]);
        }
        let t = Tensor::from_vec(p, (1, 3, DEPTH_SIZE, DEPTH_SIZE), &self.device)?;
        let out = self.model.forward(&t)?;
        let (oh, ow) = {
            let d = out.dims();
            (d[d.len() - 2], d[d.len() - 1])
        };
        let d = out.flatten_all()?.to_vec1::<f32>()?;
        let (lo, hi) = d
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
        let span = (hi - lo).max(1e-6);
        let norm: Vec<f32> = d.iter().map(|v| (v - lo) / span).collect();
        let full = resize_planes(&norm, 1, ow, oh, img.width, img.height);
        Ok(Map {
            width: img.width,
            height: img.height,
            data: full.into_iter().map(|v| v.clamp(0.0, 1.0)).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_keeps_constant_and_mean() {
        let src = vec![0.25f32; 7 * 5];
        let out = resize_planes(&src, 1, 7, 5, 3, 11);
        assert!(out.iter().all(|v| (v - 0.25).abs() < 1e-6));
        // A ramp shrinks to a ramp with about the same mean.
        let ramp: Vec<f32> = (0..100).map(|i| i as f32).collect();
        let small = resize_planes(&ramp, 1, 100, 1, 10, 1);
        let mean = small.iter().sum::<f32>() / 10.0;
        assert!((mean - 49.5).abs() < 1.0, "{mean}");
        assert!(small.windows(2).all(|w| w[1] > w[0]));
    }
}
