//! Signal measurements.

use confu_dsp::math::gain_to_db;

/// Basic statistics over a buffer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    /// Number of samples measured.
    pub frames: usize,
    /// Largest absolute sample.
    pub peak: f32,
    /// Root mean square.
    pub rms: f32,
    /// Mean (DC offset).
    pub dc: f32,
    /// `false` if any sample is NaN or infinite.
    pub finite: bool,
}

impl Stats {
    /// Peak in dBFS.
    pub fn peak_db(&self) -> f32 {
        gain_to_db(self.peak)
    }

    /// RMS in dBFS.
    pub fn rms_db(&self) -> f32 {
        gain_to_db(self.rms)
    }
}

/// Measures a buffer. Accumulates in `f64` so long renders stay accurate.
pub fn analyze(samples: &[f32]) -> Stats {
    let mut peak = 0.0_f32;
    let mut sum = 0.0_f64;
    let mut sum_sq = 0.0_f64;
    let mut finite = true;
    for &s in samples {
        if !s.is_finite() {
            finite = false;
            continue;
        }
        peak = peak.max(s.abs());
        sum += f64::from(s);
        sum_sq += f64::from(s) * f64::from(s);
    }
    let n = samples.len().max(1) as f64;
    Stats {
        frames: samples.len(),
        peak,
        rms: (sum_sq / n).sqrt() as f32,
        dc: (sum / n) as f32,
        finite,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_a_known_square() {
        let samples: Vec<f32> = (0..1_000)
            .map(|i| if i % 2 == 0 { 0.5 } else { -0.5 })
            .collect();
        let s = analyze(&samples);
        assert_eq!(s.peak, 0.5);
        assert!((s.rms - 0.5).abs() < 1.0e-6);
        assert!(s.dc.abs() < 1.0e-6);
        assert!(s.finite);
        assert!((s.peak_db() + 6.0206).abs() < 1.0e-3);
    }

    #[test]
    fn flags_non_finite_samples() {
        assert!(!analyze(&[0.0, f32::NAN, 0.1]).finite);
        assert!(!analyze(&[f32::INFINITY]).finite);
    }
}
