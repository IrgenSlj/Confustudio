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

/// Cosine of `x` radians.
#[inline]
pub fn cos(x: f32) -> f32 {
    libm::cosf(x)
}

/// `2^x`.
#[inline]
pub fn exp2(x: f32) -> f32 {
    libm::exp2f(x)
}

/// Square root.
#[inline]
pub fn sqrt(x: f32) -> f32 {
    libm::sqrtf(x)
}

/// Decibels to linear gain.
#[inline]
pub fn db_to_gain(db: f32) -> f32 {
    libm::powf(10.0, db * 0.05)
}

/// A gain asked for in decibels, sample after sample: worked out when they
/// change, and the same to the bit as [`db_to_gain`].
#[derive(Clone, Copy, Debug)]
pub struct Gain {
    db: f32,
    gain: f32,
}

impl Default for Gain {
    fn default() -> Self {
        Self { db: 0.0, gain: 1.0 }
    }
}

impl Gain {
    /// `db` as a linear gain.
    #[inline]
    pub fn of(&mut self, db: f32) -> f32 {
        if db.to_bits() != self.db.to_bits() {
            (self.db, self.gain) = (db, db_to_gain(db));
        }
        self.gain
    }
}

/// Frequency of C4 in Hz (equal temperament, A4 = 440 Hz).
pub const C4_HZ: f32 = 261.625_58;

/// Pitch in octaves relative to C4 to Hz.
#[inline]
pub fn pitch_to_hz(pitch: f32) -> f32 {
    C4_HZ * exp2(pitch)
}

/// Hyperbolic tangent.
#[inline]
pub fn tanh(x: f32) -> f32 {
    libm::tanhf(x)
}

/// `tanh(x) / x` by a ratio of polynomials (the continued fraction of `tanh`),
/// within 2e-5 and a fraction of the cost of [`tanh`].
#[inline]
pub fn tanh_gain_fast(x: f32) -> f32 {
    let z = x * x;
    let n = 135_135.0 + z * (17_325.0 + z * (378.0 + z));
    let d = 135_135.0 + z * (62_370.0 + z * (3_150.0 + 28.0 * z));
    // Past |x| = 5 the ratio would exceed what one half of a pair can give.
    (n / d).min(1.0 / abs(x))
}

/// `x^y`.
#[inline]
pub fn pow(x: f32, y: f32) -> f32 {
    libm::powf(x, y)
}

/// Natural logarithm.
#[inline]
pub fn ln(x: f32) -> f32 {
    libm::logf(x)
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

/// `e^x - 1` in double precision, exact near zero (tempo ramps).
#[inline]
pub fn exp_m1(x: f64) -> f64 {
    libm::expm1(x)
}

/// `ln(1 + x)` in double precision, exact near zero (tempo ramps).
#[inline]
pub fn ln_1p(x: f64) -> f64 {
    libm::log1p(x)
}

/// Square root in double precision.
#[inline]
pub fn sqrt_f64(x: f64) -> f64 {
    libm::sqrt(x)
}

/// Power ratio to decibels in double precision. Negative infinity for zero.
#[inline]
pub fn power_to_db(power: f64) -> f64 {
    10.0 * libm::log10(power)
}

/// Largest integer not above `x`, in double precision.
#[inline]
pub fn floor(x: f64) -> f64 {
    libm::floor(x)
}

/// Smallest integer not below `x`, in double precision.
#[inline]
pub fn ceil(x: f64) -> f64 {
    libm::ceil(x)
}
