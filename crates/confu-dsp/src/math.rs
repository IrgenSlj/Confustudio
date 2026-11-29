//! Math routed through `libm`.
//!
//! Platform math libraries differ in their last bits. Using `libm` everywhere
//! makes native and WASM builds produce identical samples, which is what lets
//! golden renders be shared between them.

/// Full turn in radians.
pub const TAU: f32 = core::f32::consts::TAU;

/// `e^x`.
#[inline]
pub fn exp(x: f32) -> f32 {
    libm::expf(x)
}

/// Sine of `x` radians.
#[inline]
pub fn sin(x: f32) -> f32 {
    libm::sinf(x)
}

/// Hyperbolic tangent.
#[inline]
pub fn tanh(x: f32) -> f32 {
    libm::tanhf(x)
}

/// `x^y`.
#[inline]
pub fn pow(x: f32, y: f32) -> f32 {
    libm::powf(x, y)
}

/// Base-10 logarithm.
#[inline]
pub fn log10(x: f32) -> f32 {
    libm::log10f(x)
}

/// Absolute value.
#[inline]
pub fn abs(x: f32) -> f32 {
    libm::fabsf(x)
}

/// Linear gain to decibels. Returns negative infinity for zero.
#[inline]
pub fn gain_to_db(gain: f32) -> f32 {
    20.0 * log10(gain)
}
