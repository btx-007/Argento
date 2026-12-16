//! Float math that works with and without `std`. Inexact functions (powf, cos, exp, …) always go
//! through `libm`, so results are identical in the desktop app and in the wasm plug-in.

#[inline]
pub fn powf(x: f32, y: f32) -> f32 {
    libm::powf(x, y)
}
#[inline]
pub fn cosf(x: f32) -> f32 {
    libm::cosf(x)
}
#[inline]
pub fn tanhf(x: f32) -> f32 {
    libm::tanhf(x)
}
// Square root, floor, ceil and round are exact operations, so the standard library (which uses the
// processor's or WebAssembly's own instructions) gives the same results as libm. Without `std`, libm
// runs software versions, which cost hundreds of instructions each in the interpreted plug-in; so the
// plug-in enables `std-math` (see `docs/tuning.md`, Phase 9).
#[inline]
pub fn sqrtf(x: f32) -> f32 {
    #[cfg(any(feature = "std", feature = "std-math"))]
    return x.sqrt();
    #[cfg(not(any(feature = "std", feature = "std-math")))]
    libm::sqrtf(x)
}
#[inline]
pub fn floorf(x: f32) -> f32 {
    #[cfg(any(feature = "std", feature = "std-math"))]
    return x.floor();
    #[cfg(not(any(feature = "std", feature = "std-math")))]
    libm::floorf(x)
}
/// Rounds half-way cases away from zero.
#[inline]
pub fn roundf(x: f32) -> f32 {
    #[cfg(any(feature = "std", feature = "std-math"))]
    return x.round();
    #[cfg(not(any(feature = "std", feature = "std-math")))]
    libm::roundf(x)
}
#[inline]
pub fn ceilf(x: f32) -> f32 {
    #[cfg(any(feature = "std", feature = "std-math"))]
    return x.ceil();
    #[cfg(not(any(feature = "std", feature = "std-math")))]
    libm::ceilf(x)
}
#[inline]
pub fn expf(x: f32) -> f32 {
    libm::expf(x)
}
#[inline]
pub fn hypotf(x: f32, y: f32) -> f32 {
    libm::hypotf(x, y)
}

#[inline]
pub fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

/// Smoothstep: 0 below `a`, 1 above `b`, cubic Hermite in between.
#[inline]
pub fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp01((x - a) / (b - a));
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
