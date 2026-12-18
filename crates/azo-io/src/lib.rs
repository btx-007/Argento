//! Image file input/output shared by the azo apps (Silverazo, Colorazo).
//!
//! * Open: JPEG, PNG, TIFF (8/16-bit; grey promoted to RGB; alpha dropped).
//! * Save: TIFF 8/16-bit (LZW), JPEG (quality 1..100, default 90), PNG 8/16-bit. Format from the extension.
//!
//! Colour: pixels are treated as sRGB. The ICC profile and EXIF block of the opened file are kept in
//! [`Metadata`] and written back by [`save_with_meta`]: ICC into TIFF, JPEG and PNG; EXIF into JPEG and
//! PNG. (EXIF in TIFF needs a separate EXIF directory, which the `tiff` encoder cannot write yet.)

use anyhow::{bail, Context, Result};
use azo_core::color::srgb16_to_linear_lut;
use azo_core::ImageF32;
use image::{DynamicImage, ImageEncoder};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::sync::OnceLock;

/// A decoded image plus what we know about the file.
pub struct Loaded {
    pub image: ImageF32,
    /// 8 or 16.
    pub bit_depth: u8,
    /// ICC profile and EXIF of the file, for passing through to the saved file.
    pub meta: Metadata,
}

/// File metadata that is copied through unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Metadata {
    /// Raw ICC profile.
    pub icc: Option<Vec<u8>>,
    /// Raw EXIF block (TIFF-structured, without the JPEG "Exif\0\0" prefix).
    pub exif: Option<Vec<u8>>,
}

/// Output file format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Tiff,
    Jpeg,
    Png,
}

impl Format {
    pub fn from_path(path: &Path) -> Result<Self> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        Ok(match ext.as_str() {
            "tif" | "tiff" => Format::Tiff,
            "jpg" | "jpeg" => Format::Jpeg,
            "png" => Format::Png,
            _ => bail!("unsupported file type '.{ext}' (use .tif, .jpg or .png)"),
        })
    }
}

/// How pixel values relate to the file's code values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transfer {
    /// Linear light (Silverazo): decoded with the sRGB curve on load, encoded on save.
    #[default]
    Linear,
    /// sRGB-encoded values (Colorazo's working space): code / max on load, value · max on save, so a
    /// file that is opened and saved unchanged stays bit-identical.
    Encoded,
}

/// Save options.
#[derive(Clone, Copy, Debug)]
pub struct SaveOptions {
    /// 8 or 16 (JPEG is always 8).
    pub bit_depth: u8,
    /// JPEG quality 1..100.
    pub jpeg_quality: u8,
    /// Resolution written into TIFF files (dots per inch); `None` = no tag.
    pub dpi: Option<f32>,
    /// What the image's values are (linear by default).
    pub transfer: Transfer,
}

impl Default for SaveOptions {
    fn default() -> Self {
        Self {
            bit_depth: 16,
            jpeg_quality: 90,
            dpi: None,
            transfer: Transfer::Linear,
        }
    }
}

/// Added to "cannot open" messages so the user knows what does work.
const UNSUPPORTED_HINT: &str =
    "The program opens RGB or greyscale JPEG, PNG and TIFF files with 8 or 16 bits \
per channel; CMYK, Lab and 32-bit files are not supported. Convert the file to 16-bit RGB first.";

/// Private TIFF tag that holds Silverazo's settings in a "Save and edit later" file (BUILD_PLAN §10).
pub const SILVERAZO_TAG: u16 = 65000;
/// Private TIFF tag that holds Colorazo's settings in a "Save and edit later" file.
pub const COLORAZO_TAG: u16 = 65001;
/// Every known edit-later tag with the name of the app that writes it.
pub const EDIT_LATER_TAGS: &[(u16, &str)] =
    &[(SILVERAZO_TAG, "Silverazo"), (COLORAZO_TAG, "Colorazo")];

/// What a "Save and edit later" TIFF carries besides the processed image.
pub struct EditLater {
    /// The original pixels (second TIFF directory).
    pub original: Loaded,
    /// The settings JSON stored in the tag.
    pub settings_json: String,
    /// The tag the settings were found in ([`SILVERAZO_TAG`] or [`COLORAZO_TAG`]).
    pub tag: u16,
    /// Name of the app that wrote the file ("Silverazo", "Colorazo").
    pub app: &'static str,
}

fn lut16() -> &'static [f32] {
    static LUT: OnceLock<Vec<f32>> = OnceLock::new();
    LUT.get_or_init(srgb16_to_linear_lut)
}

/// Opens JPEG / PNG / TIFF into linear RGB, keeping the ICC profile and EXIF.
pub fn load(path: &Path) -> Result<Loaded> {
    load_with(path, Transfer::Linear)
}

/// Opens JPEG / PNG / TIFF into linear or sRGB-encoded values, keeping the ICC profile and EXIF.
pub fn load_with(path: &Path, transfer: Transfer) -> Result<Loaded> {
    use image::ImageDecoder;
    let mut decoder = image::ImageReader::open(path)
        .with_context(|| format!("cannot open {}", path.display()))?
        .with_guessed_format()?
        .into_decoder()
        .with_context(|| format!("cannot decode {}", path.display()))?;
    // Metadata is optional: a broken block must not stop the image from opening.
    let meta = Metadata {
        icc: decoder.icc_profile().ok().flatten(),
        exif: decoder.exif_metadata().ok().flatten(),
    };
    let img = DynamicImage::from_decoder(decoder)
        .with_context(|| format!("cannot decode {}. {UNSUPPORTED_HINT}", path.display()))?;
    if matches!(
        img,
        DynamicImage::ImageRgb32F(_) | DynamicImage::ImageRgba32F(_)
    ) {
        bail!(
            "{} is a 32-bit floating-point image. {UNSUPPORTED_HINT}",
            path.display()
        );
    }
    let mut l = from_dynamic_with(img, transfer);
    l.meta = meta;
    // The `image` crate (0.25.10) does not report the ICC profile of TIFF files; read it directly.
    if l.meta.icc.is_none() && Format::from_path(path).ok() == Some(Format::Tiff) {
        l.meta.icc = tiff_icc(path);
    }
    Ok(l)
}

/// ICC profile tag of the first TIFF directory, if any.
fn tiff_icc(path: &Path) -> Option<Vec<u8>> {
    let f = File::open(path).ok()?;
    let mut d = tiff::decoder::Decoder::new(std::io::BufReader::new(f)).ok()?;
    d.get_tag_u8_vec(tiff::tags::Tag::IccProfile).ok()
}

/// Opens an image from memory (e.g. bytes from the clipboard) into linear RGB.
pub fn from_dynamic(img: DynamicImage) -> Loaded {
    from_dynamic_with(img, Transfer::Linear)
}

/// Opens an image from memory into linear or sRGB-encoded values.
pub fn from_dynamic_with(img: DynamicImage, transfer: Transfer) -> Loaded {
    let bit_depth = match &img {
        DynamicImage::ImageLuma16(_)
        | DynamicImage::ImageLumaA16(_)
        | DynamicImage::ImageRgb16(_)
        | DynamicImage::ImageRgba16(_)
        | DynamicImage::ImageRgb32F(_)
        | DynamicImage::ImageRgba32F(_) => 16,
        _ => 8,
    };
    let (w, h) = (img.width(), img.height());
    let image = if bit_depth == 16 {
        let rgb = img.into_rgb16();
        match transfer {
            Transfer::Linear => ImageF32::from_srgb16(w, h, rgb.as_raw(), lut16()),
            Transfer::Encoded => from_codes(w, h, rgb.as_raw(), 65535.0),
        }
    } else {
        let rgb = img.into_rgb8();
        match transfer {
            Transfer::Linear => ImageF32::from_srgb8(w, h, rgb.as_raw()),
            Transfer::Encoded => from_codes(w, h, rgb.as_raw(), 255.0),
        }
    };
    Loaded {
        image,
        bit_depth,
        meta: Metadata::default(),
    }
}

/// Code values divided by `max` (no transfer curve).
fn from_codes<T: Copy + Into<f32>>(w: u32, h: u32, rgb: &[T], max: f32) -> ImageF32 {
    let mut img = ImageF32::new(w, h);
    for (p, c) in img.data.iter_mut().zip(rgb.as_chunks::<3>().0) {
        *p = [c[0].into() / max, c[1].into() / max, c[2].into() / max];
    }
    img
}

/// 8-bit sRGB code values of an image (encoded with the sRGB curve when the values are linear).
fn codes8(img: &ImageF32, t: Transfer) -> Vec<u8> {
    match t {
        Transfer::Linear => img.to_srgb8(),
        Transfer::Encoded => img
            .data
            .iter()
            .flat_map(|p| p.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8))
            .collect(),
    }
}

/// 16-bit sRGB code values of an image (encoded with the sRGB curve when the values are linear).
fn codes16(img: &ImageF32, t: Transfer) -> Vec<u16> {
    match t {
        Transfer::Linear => img.to_srgb16(),
        Transfer::Encoded => img
            .data
            .iter()
            .flat_map(|p| p.map(|v| (v.clamp(0.0, 1.0) * 65535.0).round() as u16))
            .collect(),
    }
}

/// Builds an image from 8-bit RGBA bytes (clipboard).
pub fn from_rgba8(w: u32, h: u32, rgba: Vec<u8>) -> Result<Loaded> {
    let buf =
        image::RgbaImage::from_raw(w, h, rgba).context("clipboard image has the wrong size")?;
    Ok(from_dynamic(DynamicImage::ImageRgba8(buf)))
}

/// Saves linear RGB without metadata; the format comes from the file extension.
pub fn save(path: &Path, img: &ImageF32, opt: SaveOptions) -> Result<()> {
    save_with_meta(path, img, opt, &Metadata::default())
}

/// Saves linear RGB and writes `meta` (ICC: all formats; EXIF: JPEG and PNG).
pub fn save_with_meta(
    path: &Path,
    img: &ImageF32,
    opt: SaveOptions,
    meta: &Metadata,
) -> Result<()> {
    let format = Format::from_path(path)?;
    let file = File::create(path).with_context(|| format!("cannot create {}", path.display()))?;
    let mut out = BufWriter::new(file);
    match format {
        Format::Tiff => {
            let mut enc = tiff::encoder::TiffEncoder::new(&mut out)?
                .with_compression(tiff::encoder::Compression::Lzw);
            write_tiff_ifd(&mut enc, img, opt.bit_depth, opt, Some(meta), None)?;
        }
        _ => save_other(&mut out, format, img, opt, meta)?,
    }
    use std::io::Write;
    out.flush()?;
    Ok(())
}

/// "Save and edit later" (BUILD_PLAN §10): a TIFF whose first directory is the processed image (what every
/// other program shows) and whose second directory holds the original pixels plus the private tag `tag`
/// ([`SILVERAZO_TAG`], [`COLORAZO_TAG`]) with the settings JSON. Non-ASCII characters in the JSON are written as `\uXXXX` escapes (TIFF text is ASCII).
#[allow(clippy::too_many_arguments)]
pub fn save_edit_later(
    path: &Path,
    processed: &ImageF32,
    opt: SaveOptions,
    meta: &Metadata,
    original: &ImageF32,
    original_depth: u8,
    tag: u16,
    settings_json: &str,
) -> Result<()> {
    if Format::from_path(path)? != Format::Tiff {
        bail!("\"Save and edit later\" needs a TIFF file (.tif)");
    }
    let file = File::create(path).with_context(|| format!("cannot create {}", path.display()))?;
    let mut out = BufWriter::new(file);
    let mut enc = tiff::encoder::TiffEncoder::new(&mut out)?
        .with_compression(tiff::encoder::Compression::Lzw);
    write_tiff_ifd(&mut enc, processed, opt.bit_depth, opt, Some(meta), None)?;
    let json = ascii_json(settings_json);
    write_tiff_ifd(
        &mut enc,
        original,
        if original_depth >= 16 { 16 } else { 8 },
        opt,
        None,
        Some((tag, &json)),
    )?;
    use std::io::Write;
    out.flush()?;
    Ok(())
}

/// Reads the edit-later part of a TIFF, if it has one, with the original in linear light. `Ok(None)`
/// for every other file, including TIFFs without an edit-later tag ([`EDIT_LATER_TAGS`]) and non-TIFF
/// files.
pub fn read_edit_later(path: &Path) -> Result<Option<EditLater>> {
    read_edit_later_with(path, Transfer::Linear)
}

/// [`read_edit_later`] with the original in linear light or as sRGB-encoded values (Colorazo).
pub fn read_edit_later_with(path: &Path, transfer: Transfer) -> Result<Option<EditLater>> {
    use tiff::decoder::{Decoder, DecodingResult, Limits};
    if Format::from_path(path).ok() != Some(Format::Tiff) {
        return Ok(None);
    }
    let f = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let Ok(d) = Decoder::new(std::io::BufReader::new(f)) else {
        return Ok(None);
    };
    // The settings may hold imported masks, which can be larger than the default 1 MiB tag limit.
    let mut d = d.with_limits(Limits::unlimited());
    if !d.more_images() || d.next_image().is_err() {
        return Ok(None);
    }
    let Some((json, tag, app)) = EDIT_LATER_TAGS.iter().find_map(|&(tag, app)| {
        d.get_tag_ascii_string(tiff::tags::Tag::Unknown(tag))
            .ok()
            .map(|j| (j, tag, app))
    }) else {
        return Ok(None);
    };
    let (w, h) = d.dimensions()?;
    let n = (w * h * 3) as usize;
    let image = match (
        d.read_image().context("cannot read the original image")?,
        transfer,
    ) {
        (DecodingResult::U8(v), Transfer::Linear) if v.len() == n => ImageF32::from_srgb8(w, h, &v),
        (DecodingResult::U8(v), Transfer::Encoded) if v.len() == n => from_codes(w, h, &v, 255.0),
        (DecodingResult::U16(v), Transfer::Linear) if v.len() == n => {
            ImageF32::from_srgb16(w, h, &v, lut16())
        }
        (DecodingResult::U16(v), Transfer::Encoded) if v.len() == n => {
            from_codes(w, h, &v, 65535.0)
        }
        _ => bail!("the original image in this file has an unexpected format"),
    };
    let bit_depth = match d.colortype()? {
        tiff::ColorType::RGB(16) => 16,
        _ => 8,
    };
    Ok(Some(EditLater {
        original: Loaded {
            image,
            bit_depth,
            meta: Metadata {
                icc: tiff_icc(path),
                exif: None,
            },
        },
        settings_json: json,
        tag,
        app,
    }))
}

/// Escapes every non-ASCII character as JSON `\uXXXX` (UTF-16, with surrogate pairs).
fn ascii_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() && c != '\0' {
            out.push(c);
        } else {
            let mut buf = [0u16; 2];
            for u in c.encode_utf16(&mut buf) {
                out.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    out
}

fn save_other<W: std::io::Write>(
    out: &mut W,
    format: Format,
    img: &ImageF32,
    opt: SaveOptions,
    meta: &Metadata,
) -> Result<()> {
    match (format, opt.bit_depth) {
        (Format::Tiff, _) => unreachable!("TIFF is written by write_tiff_ifd"),
        (Format::Jpeg, _) => {
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(
                &mut *out,
                opt.jpeg_quality.clamp(1, 100),
            );
            attach_meta(&mut enc, meta);
            enc.write_image(
                &codes8(img, opt.transfer),
                img.w,
                img.h,
                image::ExtendedColorType::Rgb8,
            )?;
        }
        (Format::Png, 16) => {
            // `write_image` takes 16-bit samples in native byte order and writes them big-endian itself.
            let bytes: Vec<u8> = codes16(img, opt.transfer)
                .iter()
                .flat_map(|v| v.to_ne_bytes())
                .collect();
            let mut enc = image::codecs::png::PngEncoder::new(&mut *out);
            attach_meta(&mut enc, meta);
            enc.write_image(&bytes, img.w, img.h, image::ExtendedColorType::Rgb16)?;
        }
        (Format::Png, _) => {
            let mut enc = image::codecs::png::PngEncoder::new(&mut *out);
            attach_meta(&mut enc, meta);
            enc.write_image(
                &codes8(img, opt.transfer),
                img.w,
                img.h,
                image::ExtendedColorType::Rgb8,
            )?;
        }
    }
    Ok(())
}

/// Gives the encoder the ICC profile and EXIF. An encoder that cannot store one silently skips it.
fn attach_meta(enc: &mut impl ImageEncoder, meta: &Metadata) {
    if let Some(icc) = &meta.icc {
        let _ = enc.set_icc_profile(icc.clone());
    }
    if let Some(exif) = &meta.exif {
        let _ = enc.set_exif_metadata(exif.clone());
    }
}

/// One TIFF directory (8 or 16-bit RGB) in `enc`, with an optional resolution tag, ICC profile and
/// edit-later settings tag.
fn write_tiff_ifd<W: std::io::Write + std::io::Seek>(
    enc: &mut tiff::encoder::TiffEncoder<W>,
    img: &ImageF32,
    bit_depth: u8,
    opt: SaveOptions,
    meta: Option<&Metadata>,
    settings: Option<(u16, &str)>,
) -> Result<()> {
    use tiff::encoder::colortype::{RGB16, RGB8};
    if bit_depth == 16 {
        write_tiff::<RGB16, W>(enc, img, &codes16(img, opt.transfer), opt, meta, settings)
    } else {
        write_tiff::<RGB8, W>(enc, img, &codes8(img, opt.transfer), opt, meta, settings)
    }
}

/// LZW TIFF directory with an optional resolution tag and ICC profile. PhotoCraft sizes placed files by
/// their resolution, so the PhotoCraft link writes the document's own dpi here.
fn write_tiff<C, W>(
    enc: &mut tiff::encoder::TiffEncoder<W>,
    img: &ImageF32,
    data: &[C::Inner],
    opt: SaveOptions,
    meta: Option<&Metadata>,
    settings: Option<(u16, &str)>,
) -> Result<()>
where
    C: tiff::encoder::colortype::ColorType,
    [C::Inner]: tiff::encoder::TiffValue,
    W: std::io::Write + std::io::Seek,
{
    use tiff::encoder::Rational;
    let mut image = enc.new_image::<C>(img.w, img.h)?;
    if let Some(dpi) = opt.dpi.filter(|d| d.is_finite() && *d > 0.0) {
        image.resolution(
            tiff::tags::ResolutionUnit::Inch,
            Rational {
                n: (dpi as f64 * 10_000.0).round() as u32,
                d: 10_000,
            },
        );
    }
    if let Some(icc) = meta.and_then(|m| m.icc.as_ref()) {
        image
            .encoder()
            .write_tag(tiff::tags::Tag::IccProfile, icc.as_slice())?;
    }
    if let Some((tag, json)) = settings {
        image
            .encoder()
            .write_tag(tiff::tags::Tag::Unknown(tag), json)?;
    }
    image.write_data(data)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join("azo-io-tests");
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    #[test]
    fn png16_round_trip_keeps_the_colours() {
        let mut img = ImageF32::new(4, 1);
        img.data = vec![
            [0.1, 0.2, 0.3],
            [0.5, 0.6, 0.7],
            [0.9, 0.01, 0.4],
            [1.0, 0.0, 0.25],
        ];
        let p = temp("probe16.png");
        save(&p, &img, SaveOptions::default()).unwrap();
        let back = load(&p).unwrap().image;
        for (a, b) in back.data.iter().zip(&img.data) {
            for c in 0..3 {
                assert!((a[c] - b[c]).abs() < 1e-3, "{a:?} vs {b:?}");
            }
        }
    }

    /// Encoded values: open → save unchanged is bit-identical for 8- and 16-bit files.
    #[test]
    fn encoded_round_trip_is_bit_identical() {
        for (depth, name) in [(16u8, "enc16.tif"), (8, "enc8.png"), (16, "enc16.png")] {
            let (w, h) = (37u32, 23u32);
            let mut img = ImageF32::new(w, h);
            for (i, p) in img.data.iter_mut().enumerate() {
                let c = (i as u32).wrapping_mul(2_654_435_761);
                let max = if depth == 16 { 65535.0 } else { 255.0 };
                *p = [c & 0xffff, (c >> 7) & 0xffff, (c >> 13) & 0xffff]
                    .map(|v| ((v % (max as u32 + 1)) as f32) / max);
            }
            let opt = SaveOptions {
                bit_depth: depth,
                transfer: Transfer::Encoded,
                ..Default::default()
            };
            let p = temp(name);
            save(&p, &img, opt).unwrap();
            let back = load_with(&p, Transfer::Encoded).unwrap();
            let p2 = temp(&format!("again_{name}"));
            save(&p2, &back.image, opt).unwrap();
            assert_eq!(back.image, img, "{name}");
            let a = load_with(&p, Transfer::Encoded).unwrap().image;
            let b = load_with(&p2, Transfer::Encoded).unwrap().image;
            assert_eq!(a, b, "{name}");
        }
    }

    #[test]
    fn tiff16_round_trip_within_one_lsb() {
        // Every 16-bit code value appears somewhere in R, G or B.
        let (w, h) = (256u32, 86u32);
        let raw: Vec<u16> = (0..w * h * 3).map(|i| (i % 65536) as u16).collect();
        let img = ImageF32::from_srgb16(w, h, &raw, lut16());
        let p = temp("rt16.tif");
        save(&p, &img, SaveOptions::default()).unwrap();
        let back = load(&p).unwrap();
        assert_eq!(back.bit_depth, 16);
        let back16 = back.image.to_srgb16();
        let worst = raw
            .iter()
            .zip(&back16)
            .map(|(a, b)| (*a as i32 - *b as i32).abs())
            .max()
            .unwrap();
        assert!(worst <= 1, "max error {worst} LSB");
    }

    #[test]
    fn icc_and_exif_pass_through() {
        let img = ImageF32::new(16, 8);
        // Opaque blobs: the writer copies them, it does not interpret them.
        let meta = Metadata {
            icc: Some((0..300u32).map(|i| (i * 7 % 251) as u8).collect()),
            exif: Some(b"MM\0*\0\0\0\x08\0\0\0\0\0\0".to_vec()),
        };
        for (name, depth, has_exif) in [
            ("m.jpg", 8, true),
            ("m.png", 8, true),
            ("m16.png", 16, true),
            ("m.tif", 16, false),
        ] {
            let p = temp(name);
            save_with_meta(
                &p,
                &img,
                SaveOptions {
                    bit_depth: depth,
                    ..Default::default()
                },
                &meta,
            )
            .unwrap();
            let back = load(&p).unwrap();
            assert_eq!(back.meta.icc, meta.icc, "{name}: ICC");
            if has_exif {
                assert_eq!(back.meta.exif, meta.exif, "{name}: EXIF");
            }
        }
        // Without metadata nothing is invented.
        let p = temp("none.jpg");
        save(&p, &img, SaveOptions::default()).unwrap();
        assert_eq!(load(&p).unwrap().meta, Metadata::default());
    }

    #[test]
    fn edit_later_tiff_keeps_original_and_settings() {
        let mut processed = ImageF32::new(40, 20);
        let mut original = ImageF32::new(40, 20);
        for (i, (p, o)) in processed
            .data
            .iter_mut()
            .zip(original.data.iter_mut())
            .enumerate()
        {
            let g = (i % 40) as f32 / 40.0;
            *p = [g, g, g];
            *o = [g, 0.3, 1.0 - g];
        }
        // Non-ASCII text (a preset name) and a large value (an imported mask) must survive.
        let json = format!(
            "{{\"name\":\"Exposición — 写真 🙂\",\"mask\":\"{}\"}}",
            "A".repeat(2_000_000)
        );
        for depth in [8u8, 16] {
            let p = temp(&format!("later{depth}.tif"));
            let opt = SaveOptions {
                bit_depth: depth,
                ..Default::default()
            };
            save_edit_later(
                &p,
                &processed,
                opt,
                &Metadata::default(),
                &original,
                depth,
                COLORAZO_TAG,
                &json,
            )
            .unwrap();
            // Other programs (and a plain open) see the processed image.
            let main = load(&p).unwrap();
            assert_eq!(main.image.data[5][1], main.image.data[5][0], "grey result");
            let later = read_edit_later(&p).unwrap().expect("edit-later data");
            assert_eq!(later.original.bit_depth, depth);
            assert_eq!((later.tag, later.app), (COLORAZO_TAG, "Colorazo"));
            let back: &str = &later.settings_json;
            assert!(back.is_ascii());
            assert_eq!(unescape(back), json);
            let tol = if depth == 16 { 1e-4 } else { 0.01 };
            for (a, b) in later.original.image.data.iter().zip(&original.data) {
                for c in 0..3 {
                    assert!((a[c] - b[c]).abs() < tol, "{a:?} vs {b:?}");
                }
            }
        }
        // Colorazo: sRGB-encoded values come back as the same codes (bit-exact at 8 and 16 bits).
        for depth in [8u8, 16] {
            let max = if depth == 16 { 65535.0 } else { 255.0 };
            let mut enc = ImageF32::new(40, 30);
            for (i, p) in enc.data.iter_mut().enumerate() {
                *p = [
                    (i % 256) as f32 / 255.0,
                    0.5,
                    ((i * 7) % 65536) as f32 / 65535.0,
                ]
                .map(|v| (v * max).round() / max);
            }
            let opt = SaveOptions {
                bit_depth: depth,
                transfer: Transfer::Encoded,
                ..Default::default()
            };
            let p = temp(&format!("later_enc{depth}.tif"));
            save_edit_later(
                &p,
                &enc,
                opt,
                &Metadata::default(),
                &enc,
                depth,
                COLORAZO_TAG,
                "{}",
            )
            .unwrap();
            let later = read_edit_later_with(&p, Transfer::Encoded)
                .unwrap()
                .expect("edit-later data");
            assert_eq!(
                later.original.image.data, enc.data,
                "{depth}-bit codes unchanged"
            );
        }
        // A plain TIFF and a JPEG have no edit-later part.
        let p = temp("plain.tif");
        save(&p, &processed, SaveOptions::default()).unwrap();
        assert!(read_edit_later(&p).unwrap().is_none());
        let p = temp("plain.jpg");
        save(&p, &processed, SaveOptions::default()).unwrap();
        assert!(read_edit_later(&p).unwrap().is_none());
    }

    /// Minimal `\uXXXX` decoder for the test (serde_json does this in the app).
    fn unescape(s: &str) -> String {
        let mut units: Vec<u16> = Vec::new();
        let mut out = String::new();
        let mut rest = s;
        while let Some(i) = rest.find("\\u") {
            if units.is_empty() {
                out.push_str(&rest[..i]);
            } else if i > 0 {
                out.push_str(&String::from_utf16(&units).unwrap());
                units.clear();
                out.push_str(&rest[..i]);
            }
            units.push(u16::from_str_radix(&rest[i + 2..i + 6], 16).unwrap());
            rest = &rest[i + 6..];
        }
        out.push_str(&String::from_utf16(&units).unwrap());
        out.push_str(rest);
        out
    }

    #[test]
    fn jpeg_and_png_save_and_load() {
        let mut img = ImageF32::new(64, 32);
        for (i, p) in img.data.iter_mut().enumerate() {
            *p = [(i % 64) as f32 / 64.0, 0.5, 0.2];
        }
        for (name, depth) in [("a.jpg", 8), ("a.png", 8), ("b.png", 16), ("a.tif", 8)] {
            let p = temp(name);
            save(
                &p,
                &img,
                SaveOptions {
                    bit_depth: depth,
                    ..Default::default()
                },
            )
            .unwrap();
            let back = load(&p).unwrap();
            assert_eq!((back.image.w, back.image.h), (64, 32));
        }
    }
}
