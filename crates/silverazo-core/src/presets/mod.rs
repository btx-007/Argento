//! Built-in looks: films, colour-filter presets (in `settings`) and the numbered presets 000–063
//! (BUILD_PLAN §8.1). Toning, vignette, burn-edge and border presets and the film-grain profiles are
//! shared (`azo_core::presets`) and re-exported here.
//!
//! These are data tables. Parameter ranges and defaults stay in `settings.rs`.

pub use azo_core::presets::*;

pub mod builtin;
pub mod file;
pub mod films;
