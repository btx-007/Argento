//! # silverazo-core
//!
//! The whole pixel engine of Silverazo. The GUI, CLI and WASM plug-in call into this crate and never do
//! their own pixel math (BUILD_PLAN §0 rule 4).
//!
//! * [`image`]: linear RGB and gray image types, proxy downscaling.
//! * [`color`]: sRGB transfer functions, HSV, Lab, luma.
//! * [`blur`]: gaussian / box / min / guided filters.
//! * [`noise`]: deterministic noise from pixel coordinates + seed.
//! * [`settings`]: every parameter with its range and default (single source of truth).
//! * [`presets`]: films, toning / vignette / burn presets and the numbered built-in presets.
//! * [`local`]: parameter fields (`global + local delta`) used by every tone filter.
//! * [`filters`]: one module per filter.
//! * [`pipeline`]: the fixed processing order (BUILD_PLAN §5).
//! * [`lite`]: the reduced, tile-by-tile pipeline of the PhotoCraft filter plug-in.
//!
//! Builds as `no_std + alloc` with `--no-default-features`.

#![cfg_attr(not(any(feature = "std", feature = "std-math")), no_std)]

extern crate alloc;

pub mod blur;
pub mod color;
pub mod filters;
pub mod image;
pub mod lite;
pub mod local;
pub mod math;
pub mod noise;
pub mod par;
pub mod pipeline;
pub mod presets;
pub mod settings;
pub mod tables;

pub use image::{GrayF32, ImageF32};
pub use local::field::Field;
pub use pipeline::{render, RenderCtx};
pub use settings::Settings;
