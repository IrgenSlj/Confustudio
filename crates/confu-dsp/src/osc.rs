//! Band-limited oscillators.

/// PolyBLEP correction for a discontinuity at phase 0.
///
/// `t` is the phase in `[0, 1)` and `dt` the phase increment per sample. The
/// residual is non-zero only within one sample either side of the wrap.
#[inline]
fn poly_blep(t: f32, dt: f32) -> f32 {
    if dt <= 0.0 {
        0.0
    } else if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

/// Sawtooth oscillator with PolyBLEP anti-aliasing. Output range is about ±1.
#[derive(Clone, Copy, Debug, Default)]
pub struct PolyBlepSaw {
    phase: f32,
    increment: f32,
}

impl PolyBlepSaw {
    /// A silent oscillator at phase zero.
    pub const fn new() -> Self {
        Self {
            phase: 0.0,
            increment: 0.0,
        }
    }

    /// Sets the frequency. Clamped to `[0, sample_rate / 2]`.
    #[inline]
    pub fn set_frequency(&mut self, hz: f32, sample_rate: f32) {
        self.increment = (hz / sample_rate).clamp(0.0, 0.5);
    }

    /// Moves to `phase` (in turns, `[0, 1)`).
    pub fn reset(&mut self, phase: f32) {
        self.phase = phase - libm::floorf(phase);
    }

    /// Produces one sample.
    #[inline]
    pub fn tick(&mut self) -> f32 {
        let t = self.phase;
        let out = 2.0 * t - 1.0 - poly_blep(t, self.increment);
        self.phase += self.increment;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn render(hz: f32, frames: usize) -> std::vec::Vec<f32> {
        let mut osc = PolyBlepSaw::new();
        osc.set_frequency(hz, SR);
        (0..frames).map(|_| osc.tick()).collect()
    }

    #[test]
    fn runs_at_the_requested_frequency() {
        let samples = render(440.0, SR as usize);
        // One falling zero crossing per cycle, at the reset.
        let falling = samples
            .windows(2)
            .filter(|w| w[0] > 0.0 && w[1] <= 0.0)
            .count();
        assert!((439..=441).contains(&falling), "{falling} cycles");
    }

    #[test]
    fn stays_bounded_across_the_range() {
        for hz in [20.0, 110.0, 1_000.0, 5_000.0, 12_000.0, 23_000.0] {
            let peak = render(hz, 48_000)
                .iter()
                .fold(0.0_f32, |m, s| m.max(s.abs()));
            assert!(peak <= 1.05, "{hz} Hz peaks at {peak}");
        }
    }

    #[test]
    fn has_no_dc_offset() {
        // 480 Hz is exactly 100 samples per cycle, so 1 s is whole cycles.
        let samples = render(480.0, 48_000);
        let mean = samples.iter().sum::<f32>() / samples.len() as f32;
        assert!(mean.abs() < 1.0e-3, "mean {mean}");
    }

    #[test]
    fn softens_the_reset_discontinuity() {
        // A naive saw jumps by ~2.0 in one sample at the reset, which aliases.
        // PolyBLEP spreads that step over two samples, so no single-sample
        // step may reach 2.0. (The real aliasing measurement arrives in M1.)
        let samples = render(4_000.0, 4_800);
        let max_step = samples
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0_f32, f32::max);
        assert!(max_step < 2.0, "largest step {max_step}");
    }
}
