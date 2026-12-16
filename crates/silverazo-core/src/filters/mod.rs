//! Filters, one module each (BUILD_PLAN §6). The shared filters and tone helpers (§6.8) live in
//! `azo_core::filters` and are re-exported here.

pub use azo_core::filters::*;

pub mod bw;
pub mod film;
pub mod selective_color;
