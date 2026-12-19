//! Background renderer (BUILD_PLAN Â§9 "Background rendering").
//!
//! The UI sends jobs; the worker keeps only the newest job of each kind and handles them in priority
//! order: preview â†’ reference â†’ 1:1 detail tile â†’ loupe. Previews of an older generation are dropped,
//! and so are tiles and loupes for a generation that is no longer current.
//!
//! Two caches keep dragging fast (Â§6.13): the B&W conversion (steps 1â€“2) is reused while only later
//! settings change, and the toned `L` (steps 1â€“5) is reused while only finishing settings (grain, toning,
//! vignette, burn edges, borders, channel curves) change. All pixel math is in `silverazo-core`.

use crossbeam_channel::{Receiver, Sender};
use silverazo_core::color::{linear_to_srgb, luma709};
use silverazo_core::pipeline::{self, Output, Region};
use silverazo_core::settings::{ConversionKey, Settings};
use silverazo_core::{GrayF32, ImageF32, RenderCtx};
use std::sync::Arc;
use std::time::Instant;

/// An 8-bit display image plus its sRGB luminance (for histogram and overlays).
#[derive(Clone)]
pub struct Display {
    pub w: usize,
    pub h: usize,
    /// One byte per pixel (gray) or three (RGB).
    pub pixels: Vec<u8>,
    pub rgb: bool,
    /// sRGB-encoded luminance, one byte per pixel.
    pub luma: Vec<u8>,
}

impl Display {
    pub fn from_output(o: &Output) -> Self {
        let (w, h, pixels, rgb) = o.to_display_bytes();
        let luma = match o {
            Output::Gray(_) => pixels.clone(),
            Output::Rgb(img) => img
                .data
                .iter()
                .map(|p| (linear_to_srgb(luma709(*p).clamp(0.0, 1.0)) * 255.0).round() as u8)
                .collect(),
        };
        Self {
            w: w as usize,
            h: h as usize,
            pixels,
            rgb,
            luma,
        }
    }

    pub fn from_rgb(img: &ImageF32) -> Self {
        Self::from_output(&Output::Rgb(img.clone()))
    }

    pub fn color_image(&self) -> egui::ColorImage {
        if self.rgb {
            egui::ColorImage::from_rgb([self.w, self.h], &self.pixels)
        } else {
            egui::ColorImage::from_gray([self.w, self.h], &self.pixels)
        }
    }
}

/// 256-bin histograms of the displayed image.
#[derive(Clone, Default)]
pub struct Histogram {
    pub l: Vec<u32>,
    pub r: Vec<u32>,
    pub g: Vec<u32>,
    pub b: Vec<u32>,
}

impl Histogram {
    pub fn of(d: &Display) -> Self {
        let mut h = Histogram {
            l: vec![0; 256],
            r: vec![0; 256],
            g: vec![0; 256],
            b: vec![0; 256],
        };
        for &v in &d.luma {
            h.l[v as usize] += 1;
        }
        if d.rgb {
            for p in d.pixels.as_chunks::<3>().0 {
                h.r[p[0] as usize] += 1;
                h.g[p[1] as usize] += 1;
                h.b[p[2] as usize] += 1;
            }
        } else {
            h.r = h.l.clone();
            h.g = h.l.clone();
            h.b = h.l.clone();
        }
        h
    }
}

/// Reference ("before") image kinds.
#[derive(Clone, Debug, PartialEq)]
pub enum Before {
    Original,
    NeutralBw,
    /// A History step chosen with the History selector in compare mode.
    Step(Box<Settings>),
}

/// What a region render is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Sharp 1:1 detail of the visible part when zoomed in.
    Tile,
    /// The loupe in the right panel.
    Loupe,
}

pub struct Source {
    /// Changes whenever a new image is loaded (invalidates caches).
    pub image_id: u64,
    pub full: Arc<ImageF32>,
    pub proxy: Arc<ImageF32>,
    /// Smaller proxy used while a slider is dragged.
    pub small: Arc<ImageF32>,
    /// Tiny proxy for preset thumbnails.
    pub thumb: Arc<ImageF32>,
}

/// Long edge of the preset-thumbnail proxy (BUILD_PLAN Â§8.2).
pub const THUMB_LONG_EDGE: u32 = 160;

pub enum Job {
    Preview {
        generation: u64,
        src: Arc<Source>,
        settings: Settings,
        /// Render on the small proxy (dragging / "Lower resolution").
        small: bool,
    },
    /// Neutral B&W version of the proxy, for the "Neutral B&W" reference.
    Reference { src: Arc<Source> },
    /// The proxy rendered with a History step's settings (the "before" side in compare mode).
    BeforeStep {
        tag: u64,
        src: Arc<Source>,
        settings: Settings,
    },
    /// A preset thumbnail. Thumbnails are queued in order and run when nothing else waits.
    Thumb {
        src: Arc<Source>,
        key: String,
        settings: Settings,
    },
    Region {
        generation: u64,
        src: Arc<Source>,
        settings: Settings,
        region: Region,
        purpose: Purpose,
        before: Before,
        /// Shrink the finished render to this long edge (the full-screen preview shows more pixels than
        /// the screen has). `None` = keep 1:1.
        max_side: Option<u32>,
    },
}

pub enum Done {
    Preview {
        generation: u64,
        image: Display,
        histogram: Histogram,
        small: bool,
        millis: f64,
    },
    Reference {
        image_id: u64,
        image: Display,
    },
    BeforeStep {
        tag: u64,
        image: Display,
    },
    Thumb {
        image_id: u64,
        key: String,
        image: Display,
    },
    Region {
        generation: u64,
        purpose: Purpose,
        region: Region,
        after: Display,
        before: Display,
    },
}

/// Settings with everything after step 5 reset: equal values mean the toned `L` can be reused.
fn tone_part(s: &Settings) -> Settings {
    let mut t = s.clone();
    t.film_grain = Default::default();
    t.toning = Default::default();
    t.vignette = Default::default();
    t.burn_edges = Default::default();
    t.borders = Default::default();
    t.reference_image = Default::default();
    t.film.grain_per_pixel = 500.0;
    t.film.hardness = 0.0;
    t.film.curves.red.clear();
    t.film.curves.green.clear();
    t.film.curves.blue.clear();
    t.film.curves.channel = Default::default();
    t
}

struct ConvCache {
    image_id: u64,
    size: (u32, u32),
    key: ConversionKey,
    l: GrayF32,
    haze_light: Option<f32>,
}

struct ToneCache {
    image_id: u64,
    size: (u32, u32),
    settings: Settings,
    l: GrayF32,
    ctx: RenderCtx,
}

#[derive(Default)]
struct Worker {
    conv: Vec<ConvCache>,
    tone: Vec<ToneCache>,
    /// Latest full-proxy measurements and their generation (for region renders).
    measured: Option<(u64, RenderCtx)>,
    latest_generation: u64,
}

impl Worker {
    /// Steps 1â€“5 with caches. Returns `L` and the context.
    fn toned(&mut self, src: &Source, proxy: &ImageF32, s: &Settings) -> (GrayF32, RenderCtx) {
        let size = (proxy.w, proxy.h);
        let tp = tone_part(s);
        if let Some(c) = self
            .tone
            .iter()
            .find(|c| c.image_id == src.image_id && c.size == size && c.settings == tp)
        {
            return (c.l.clone(), c.ctx.clone());
        }
        let key = s.conversion_key();
        let mut ctx = RenderCtx::proxy(proxy.w, src.full.w);
        let mut l = match self
            .conv
            .iter()
            .find(|c| c.image_id == src.image_id && c.size == size && c.key == key)
        {
            Some(c) => {
                ctx.haze_light = c.haze_light;
                c.l.clone()
            }
            None => {
                let l = pipeline::convert(proxy, s, &mut ctx);
                self.conv.retain(|c| c.size != size);
                self.conv.push(ConvCache {
                    image_id: src.image_id,
                    size,
                    key,
                    l: l.clone(),
                    haze_light: ctx.haze_light,
                });
                l
            }
        };
        pipeline::tone(&mut l, proxy, s, &mut ctx);
        self.tone.retain(|c| c.size != size);
        self.tone.push(ToneCache {
            image_id: src.image_id,
            size,
            settings: tp,
            l: l.clone(),
            ctx: ctx.clone(),
        });
        (l, ctx)
    }

    fn preview(&mut self, generation: u64, src: &Source, s: &Settings, small: bool) -> Done {
        let t = Instant::now();
        let proxy = if small { &src.small } else { &src.proxy };
        let (l, ctx) = self.toned(src, proxy, s);
        let out = pipeline::finish(l, proxy, s, &ctx);
        let image = Display::from_output(&out);
        let histogram = Histogram::of(&image);
        if !small {
            self.measured = Some((generation, ctx));
        }
        Done::Preview {
            generation,
            image,
            histogram,
            small,
            millis: t.elapsed().as_secs_f64() * 1e3,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn region(
        &mut self,
        generation: u64,
        src: &Source,
        s: &Settings,
        region: Region,
        purpose: Purpose,
        before: Before,
        max_side: Option<u32>,
    ) -> Done {
        let show = |o: Output| match max_side {
            Some(m) if region.w.max(region.h) > m => {
                Display::from_rgb(&o.into_rgb().downscale_to(m))
            }
            _ => Display::from_output(&o),
        };
        // Measurements must come from the full proxy with the same settings.
        let ctx = match &self.measured {
            Some((g, c)) if *g == generation => c.clone(),
            _ => self.toned(src, &src.proxy, s).1,
        };
        let after = pipeline::render_region(&src.full, s, &ctx, region);
        let region = region.clip(src.full.w, src.full.h);
        let crop = pipeline::crop_rgb(&src.full, region);
        let before = match before {
            Before::Original => show(Output::Rgb(crop)),
            Before::NeutralBw => {
                show(pipeline::render_output(&crop, &Settings::neutral(), &RenderCtx::default()).0)
            }
            Before::Step(step) => {
                let (_, step_ctx) = self.toned(src, &src.proxy, &step);
                show(pipeline::render_region(&src.full, &step, &step_ctx, region))
            }
        };
        Done::Region {
            generation,
            purpose,
            region,
            after: show(after),
            before,
        }
    }
}

/// The newest queued job of each kind, plus the thumbnail list.
#[derive(Default)]
struct Queue {
    preview: Option<Job>,
    reference: Option<Job>,
    before_step: Option<Job>,
    tile: Option<Job>,
    loupe: Option<Job>,
    thumbs: std::collections::VecDeque<Job>,
    /// Thumbnails of older images are dropped.
    thumb_image: u64,
}

impl Queue {
    fn put(&mut self, job: Job) {
        match &job {
            Job::Preview { .. } => self.preview = Some(job),
            Job::Reference { .. } => self.reference = Some(job),
            Job::BeforeStep { .. } => self.before_step = Some(job),
            Job::Thumb { src, key, .. } => {
                if src.image_id != self.thumb_image {
                    self.thumbs.clear();
                    self.thumb_image = src.image_id;
                }
                let key = key.clone();
                // A repeated request replaces the queued one.
                self.thumbs
                    .retain(|j| !matches!(j, Job::Thumb { key: k, .. } if *k == key));
                self.thumbs.push_back(job);
            }
            Job::Region {
                purpose: Purpose::Tile,
                ..
            } => self.tile = Some(job),
            Job::Region {
                purpose: Purpose::Loupe,
                ..
            } => self.loupe = Some(job),
        }
    }

    fn is_empty(&self) -> bool {
        self.preview.is_none()
            && self.reference.is_none()
            && self.before_step.is_none()
            && self.tile.is_none()
            && self.loupe.is_none()
            && self.thumbs.is_empty()
    }

    /// Next job in priority order.
    fn next(&mut self) -> Option<Job> {
        self.preview
            .take()
            .or_else(|| self.reference.take())
            .or_else(|| self.before_step.take())
            .or_else(|| self.tile.take())
            .or_else(|| self.loupe.take())
            .or_else(|| self.thumbs.pop_front())
    }
}

/// Starts the worker thread. `on_done` is called after each result is sent (to wake the UI).
pub fn spawn(on_done: impl Fn() + Send + 'static) -> (Sender<Job>, Receiver<Done>) {
    let (job_tx, job_rx) = crossbeam_channel::unbounded::<Job>();
    let (done_tx, done_rx) = crossbeam_channel::unbounded::<Done>();
    std::thread::Builder::new()
        .name("silverazo-render".into())
        .spawn(move || {
            let mut w = Worker::default();
            let mut q = Queue::default();
            loop {
                if q.is_empty() {
                    match job_rx.recv() {
                        Ok(j) => q.put(j),
                        Err(_) => return,
                    }
                }
                while let Ok(j) = job_rx.try_recv() {
                    q.put(j);
                }
                let done = match q.next() {
                    Some(Job::Preview {
                        generation,
                        src,
                        settings,
                        small,
                    }) => {
                        if generation < w.latest_generation {
                            continue;
                        }
                        w.latest_generation = generation;
                        w.preview(generation, &src, &settings, small)
                    }
                    Some(Job::Reference { src }) => {
                        let out = pipeline::render_output(
                            &src.proxy,
                            &Settings::neutral(),
                            &RenderCtx::default(),
                        )
                        .0;
                        Done::Reference {
                            image_id: src.image_id,
                            image: Display::from_output(&out),
                        }
                    }
                    Some(Job::BeforeStep { tag, src, settings }) => {
                        let (l, ctx) = w.toned(&src, &src.proxy, &settings);
                        let out = pipeline::finish(l, &src.proxy, &settings, &ctx);
                        Done::BeforeStep {
                            tag,
                            image: Display::from_output(&out),
                        }
                    }
                    Some(Job::Thumb { src, key, settings }) => {
                        let ctx = RenderCtx::proxy(src.thumb.w, src.full.w);
                        let out = pipeline::render_output(&src.thumb, &settings, &ctx).0;
                        Done::Thumb {
                            image_id: src.image_id,
                            key,
                            image: Display::from_output(&out),
                        }
                    }
                    Some(Job::Region {
                        generation,
                        src,
                        settings,
                        region,
                        purpose,
                        before,
                        max_side,
                    }) => {
                        if generation < w.latest_generation {
                            continue;
                        }
                        w.region(
                            generation, &src, &settings, region, purpose, before, max_side,
                        )
                    }
                    None => continue,
                };
                if done_tx.send(done).is_err() {
                    return;
                }
                on_done();
            }
        })
        .expect("cannot start render thread");
    (job_tx, done_rx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_part_ignores_finishing_only() {
        let a = Settings::neutral();
        let mut b = a.clone();
        b.vignette.present = true;
        b.vignette.amount = -40.0;
        b.film.grain_per_pixel = 200.0;
        assert_eq!(tone_part(&a), tone_part(&b));
        b.basic.present = true;
        b.basic.contrast = 10.0;
        assert_ne!(tone_part(&a), tone_part(&b));
    }

    #[test]
    fn cached_and_uncached_previews_are_identical() {
        let mut img = ImageF32::new(64, 48);
        for (i, p) in img.data.iter_mut().enumerate() {
            let v = (i % 64) as f32 / 63.0;
            *p = [v, 1.0 - v, 0.5];
        }
        let img = Arc::new(img);
        let src = Source {
            image_id: 1,
            full: img.clone(),
            proxy: img.clone(),
            small: img.clone(),
            thumb: img.clone(),
        };
        let mut s = Settings::pilot();
        s.vignette.present = true;
        s.vignette.amount = -50.0;
        let pixels = |d: Done| match d {
            Done::Preview { image, .. } => image.pixels,
            _ => unreachable!(),
        };
        let mut w = Worker::default();
        let first = pixels(w.preview(1, &src, &s, false));
        s.vignette.amount = -20.0;
        let cached = pixels(w.preview(2, &src, &s, false));
        let fresh = pixels(Worker::default().preview(3, &src, &s, false));
        assert_eq!(cached, fresh);
        assert_ne!(first, cached);
    }

    #[test]
    fn thumbnails_queue_in_order_after_everything_else() {
        let img = Arc::new(ImageF32::new(8, 8));
        let src = |id| {
            Arc::new(Source {
                image_id: id,
                full: img.clone(),
                proxy: img.clone(),
                small: img.clone(),
                thumb: img.clone(),
            })
        };
        let thumb = |id, key: &str, contrast: f32| {
            let mut s = Settings::neutral();
            s.basic.contrast = contrast;
            Job::Thumb {
                src: src(id),
                key: key.into(),
                settings: s,
            }
        };
        let mut q = Queue::default();
        q.put(thumb(1, "a", 1.0));
        q.put(thumb(1, "b", 1.0));
        q.put(Job::Preview {
            generation: 1,
            src: src(1),
            settings: Settings::neutral(),
            small: false,
        });
        // Asking again for "a" replaces the queued request instead of adding one.
        q.put(thumb(1, "a", 2.0));
        let order: Vec<String> = std::iter::from_fn(|| q.next())
            .map(|j| match j {
                Job::Preview { .. } => "preview".to_string(),
                Job::Thumb { key, settings, .. } => format!("{key}{}", settings.basic.contrast),
                _ => "other".to_string(),
            })
            .collect();
        assert_eq!(order, ["preview", "b1", "a2"]);
        // Thumbnails of a previous image are dropped when a new image's arrive.
        q.put(thumb(1, "x", 0.0));
        q.put(thumb(2, "y", 0.0));
        assert!(matches!(q.next(), Some(Job::Thumb { key, .. }) if key == "y"));
        assert!(q.is_empty());
    }
}
