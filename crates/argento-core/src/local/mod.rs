//! Local adjustments (BUILD_PLAN §7). The settings types live in [`crate::settings`] (`LocalAdj`,
//! `LocalShape`, …); this module turns them into masks ([`mask`]) and those into the `delta` part of the
//! parameter fields ([`field::Field`]) the tone filters take.

pub mod b64;
pub mod field;
pub mod mask;
