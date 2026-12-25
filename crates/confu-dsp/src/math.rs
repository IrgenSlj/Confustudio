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

/// Decibels to linear gain: a power of two, its fraction by a series, to
/// the last bit or the one beside it.
#[inline]
pub fn db_to_gain(db: f32) -> f32 {
    /// `log2(10) / 20`.
    const OCTAVES: f64 = core::f64::consts::LOG2_10 / 20.0;
    /// `ln(2)^n / n!`, the highest first.
    const SERIES: [f64; 9] = series();
    let x = f64::from(db) * OCTAVES;
    if !(-1_000.0..1_000.0).contains(&x) {
        return libm::powf(10.0, db * 0.05);
    }
    // Cut towards zero, from where every `x` is above it.
    let whole = (x + 1_000.5) as i64 - 1_000;
    let part = x - whole as f64;
    let fraction = SERIES.iter().fold(0.0, |sum, c| sum * part + c);
    (f64::from_bits(((whole + 1_023) as u64) << 52) * fraction) as f32
}

const fn series() -> [f64; 9] {
    let mut out = [1.0; 9];
    let mut n = 1;
    while n < 9 {
        out[8 - n] = out[9 - n] * core::f64::consts::LN_2 / n as f64;
        n += 1;
    }
    out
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

/// `tanh(x) / x` as a fraction, `(over, under)`: 1 at zero, `1 / |x|` far
/// out. From the continued fraction of `tanh`: `x` times it is within 7e-7
/// of the curve (−123 dB). No branch and no table, so that four at a time
/// cost what one does; undivided for who divides by more than this.
#[inline]
pub fn tanh_ratio(x: f32) -> (f32, f32) {
    /// From here on `tanh` is 1 to the last bit.
    const ONE: f32 = 9.0;
    let far = (abs(x) * (1.0 / ONE)).max(1.0);
    let x = x.clamp(-ONE, ONE);
    let z = x * x;
    let n = 0.004_678_362_5 + z * (4.914_246_5e-5 + z * (1.560_078_3e-7 + z * 7.273_092e-11));
    let n = 1.0 + z * (0.142_857_15 + z * n);
    let d = 0.030_075_189 + z * (0.000_550_395_6 + z * (3.276_164_3e-6 + z * 4.800_240_6e-9));
    let d = 1.0 + z * (0.476_190_48 + z * d);
    (n, d * far)
}

/// `tanh(x) / x`, 1 at zero: the large-signal gain of a differential pair.
#[inline]
pub fn tanh_gain(x: f32) -> f32 {
    let (n, d) = tanh_ratio(x);
    n / d
}

/// Hyperbolic tangent, by [`tanh_ratio`].
#[inline]
pub fn tanh(x: f32) -> f32 {
    let x = x.clamp(-9.0, 9.0);
    (x * tanh_gain(x)).clamp(-1.0, 1.0)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tanh_is_within_minus_123_db_everywhere_and_never_past_one() {
        let mut worst = 0.0_f64;
        for i in -120_000..=120_000 {
            let x = i as f32 * 1e-4;
            let y = tanh(x);
            assert!(y.abs() <= 1.0 && y == -tanh(-x), "{x}: {y}");
            worst = worst.max((f64::from(y) - libm::tanh(f64::from(x))).abs());
        }
        assert!(worst < 7e-7, "{worst}");
        // As true for the smallest signal as for a loud one.
        for x in [1e-30, 1e-9, 1e-4, 0.01] {
            assert!((tanh(x) / libm::tanhf(x) - 1.0).abs() < 3e-7, "{x}");
        }
        assert_eq!((tanh(f32::INFINITY), tanh(f32::NEG_INFINITY)), (1.0, -1.0));
        assert!(tanh(f32::NAN).is_nan());
    }

    #[test]
    fn a_gain_is_right_to_the_last_bit_or_the_one_beside_it() {
        for i in -150_000..=60_000 {
            let db = i as f32 * 1e-3;
            let (ours, exact) = (db_to_gain(db), libm::pow(10.0, f64::from(db) / 20.0) as f32);
            assert!(
                ours.to_bits().abs_diff(exact.to_bits()) <= 1,
                "{db}: {ours} {exact}"
            );
        }
        assert_eq!((db_to_gain(0.0), db_to_gain(f32::NEG_INFINITY)), (1.0, 0.0));
        assert!(db_to_gain(f32::NAN).is_nan());
    }
}
