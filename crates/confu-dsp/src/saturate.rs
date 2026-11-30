//! Saturation.
//!
//! [`Saturator`] runs its curve at 4× through [`Oversampler4x`] and removes the
//! DC that asymmetric curves produce.

use crate::math;
use crate::oversample::Oversampler4x;

/// Odd-symmetric `tanh` curve: odd harmonics only.
#[inline]
pub fn tanh_curve(x: f32) -> f32 {
    math::tanh(x)
}

/// Asymmetric soft clip: `tanh(x + bias) - tanh(bias)`. Passes through zero
/// with even and odd harmonics; `bias = 0` reduces to [`tanh_curve`].
#[inline]
pub fn asymmetric_curve(x: f32, bias: f32) -> f32 {
    math::tanh(x + bias) - math::tanh(bias)
}

/// First-order DC blocker (high-pass) with a configurable corner.
#[derive(Clone, Copy, Debug)]
pub struct DcBlocker {
    x1: f32,
    y1: f32,
    r: f32,
}

impl Default for DcBlocker {
    fn default() -> Self {
        let mut d = Self {
            x1: 0.0,
            y1: 0.0,
            r: 0.0,
        };
        d.set(10.0, 48_000.0);
        d
    }
}

impl DcBlocker {
    /// Sets the corner frequency.
    pub fn set(&mut self, corner_hz: f32, sample_rate: f32) {
        self.r = math::exp(-math::TAU * corner_hz / sample_rate);
    }

    /// Clears state.
    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }

    /// Processes one sample.
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = x - self.x1 + self.r * self.y1;
        self.x1 = x;
        // Flush the tail so silence never decays into denormals.
        self.y1 = if math::abs(y) < 1.0e-20 { 0.0 } else { y };
        self.y1
    }
}

/// Oversampled saturator.
///
/// `drive` (linear gain into the curve, ≥ 1) sets how hard it clips;
/// `asymmetry` (`0..=1`) adds even harmonics. Output is divided by the curve's
/// small-signal gain so quiet signals pass at unity regardless of drive.
#[derive(Clone, Copy, Debug)]
pub struct Saturator {
    oversampler: Oversampler4x,
    dc: DcBlocker,
    drive: f32,
    bias: f32,
    makeup: f32,
}

impl Default for Saturator {
    fn default() -> Self {
        let mut s = Self {
            oversampler: Oversampler4x::new(),
            dc: DcBlocker::default(),
            drive: 1.0,
            bias: 0.0,
            makeup: 1.0,
        };
        s.set(1.0, 0.0, 48_000.0);
        s
    }
}

impl Saturator {
    /// Largest bias, reached at `asymmetry = 1`.
    const MAX_BIAS: f32 = 0.5;

    /// Sets drive (clamped to `1..=100`), asymmetry (`0..=1`) and sample rate.
    pub fn set(&mut self, drive: f32, asymmetry: f32, sample_rate: f32) {
        self.drive = drive.clamp(1.0, 100.0);
        self.bias = asymmetry.clamp(0.0, 1.0) * Self::MAX_BIAS;
        // d/dx tanh(x + b) at 0 = 1 - tanh²(b); times the drive.
        let t = math::tanh(self.bias);
        self.makeup = 1.0 / (self.drive * (1.0 - t * t));
        self.dc.set(10.0, sample_rate);
    }

    /// Clears state.
    pub fn reset(&mut self) {
        self.oversampler.reset();
        self.dc.reset();
    }

    /// Processes one sample.
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let (drive, bias) = (self.drive, self.bias);
        let y = self
            .oversampler
            .process(x, |s| asymmetric_curve(s * drive, bias));
        self.dc.tick(y * self.makeup)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    const SR: f32 = 48_000.0;

    fn sine(hz: f32, amp: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| amp * math::sin(math::TAU * hz * i as f32 / SR))
            .collect()
    }

    #[test]
    fn quiet_signals_pass_at_unity_for_any_drive() {
        for drive in [1.0, 4.0, 20.0] {
            let mut s = Saturator::default();
            s.set(drive, 0.3, SR);
            let input = sine(500.0, 0.001, 48_000);
            let out: Vec<f32> = input.iter().map(|&x| s.tick(x)).collect();
            let rms =
                |v: &[f32]| libm::sqrtf(v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32);
            let gain = rms(&out[24_000..]) / rms(&input[24_000..]);
            assert!((gain - 1.0).abs() < 0.01, "drive {drive}: gain {gain}");
        }
    }

    #[test]
    fn asymmetric_saturation_leaves_no_dc() {
        let mut s = Saturator::default();
        s.set(10.0, 1.0, SR);
        let out: Vec<f32> = sine(200.0, 0.8, 96_000)
            .iter()
            .map(|&x| s.tick(x))
            .collect();
        let tail = &out[48_000..];
        let mean = tail.iter().sum::<f32>() / tail.len() as f32;
        assert!(mean.abs() < 1e-3, "{mean}");
    }

    #[test]
    fn output_is_bounded_and_finite_for_extreme_input() {
        let mut s = Saturator::default();
        s.set(100.0, 1.0, SR);
        let mut noise = crate::noise::WhiteNoise::new(2);
        for _ in 0..48_000 {
            let y = s.tick(10.0 * noise.tick());
            assert!(y.is_finite() && y.abs() < 1.0, "{y}");
        }
    }

    #[test]
    fn dc_blocker_removes_offset() {
        let mut d = DcBlocker::default();
        let mut y = 0.0;
        for _ in 0..48_000 {
            y = d.tick(0.5);
        }
        assert!(y.abs() < 1e-3, "{y}");
    }
}
