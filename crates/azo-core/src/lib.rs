//! # azo-core
//!
//! The image engine shared by the azo apps (Silverazo, Colorazo). App crates re-export these modules and
//! add their own filters, settings and pipeline on top.
//!
//! * [`image`]: linear RGB and gray image types, proxy downscaling.
//! * [`color`]: sRGB transfer functions, HSV, Lab, Oklab, luma.
//! * [`blur`]: gaussian / box / min / guided filters.
//! * [`noise`]: deterministic noise from pixel coordinates + seed.
//! * [`settings`]: ranges and parameter structs of the shared filters, local-adjustment types.
//! * [`presets`]: toning / vignette / burn / border presets, film-grain profiles.
//! * [`local`]: parameter fields (`global + local delta`) and local-adjustment masks.
//! * [`filters`]: the shared filters and tone helpers.
//!
//! Builds as `no_std + alloc` with `--no-default-features`.

#![cfg_attr(not(any(feature = "std", feature = "std-math")), no_std)]

extern crate alloc;

pub mod blur;
pub mod color;
pub mod filters;
pub mod image;
pub mod local;
pub mod math;
pub mod noise;
pub mod par;
pub mod presets;
pub mod settings;
pub mod tables;

pub use image::{GrayF32, ImageF32};
pub use local::field::Field;
