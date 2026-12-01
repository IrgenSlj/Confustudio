//! Streaming ITU-R BS.1770 K-weighting, shared by live and offline meters.

/// Direct-form I biquad coefficients (`a0 = 1`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Biquad {
    /// Feed-forward coefficients.
    pub b: [f64; 3],
    /// Feedback coefficients `a1`, `a2`.
    pub a: [f64; 2],
}

/// K-weighting coefficients for a sample rate, derived from the BS.1770
/// analog prototype. At 48 kHz they reproduce the standard's reference table.
pub fn k_weighting(sample_rate: f64) -> [Biquad; 2] {
    use core::f64::consts::PI;

    // Stage 1: high shelf, about +4 dB above ~1.7 kHz.
    let (f0, gain_db, q) = (
        1_681.974_450_955_532,
        3.999_843_853_97,
        0.707_175_236_955_419_3,
    );
    let k = libm::tan(PI * f0 / sample_rate);
    let vh = libm::pow(10.0, gain_db / 20.0);
    let vb = libm::pow(vh, 0.499_666_774_155);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad {
        b: [
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
        ],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
    };

    // Stage 2: high-pass at ~38 Hz (the "RLB" curve), unity numerator.
    let (fh, qh) = (38.135_470_876_139_82, 0.500_327_037_325_395_3);
    let k = libm::tan(PI * fh / sample_rate);
    let a0 = 1.0 + k / qh + k * k;
    let highpass = Biquad {
        b: [1.0, -2.0, 1.0],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / qh + k * k) / a0],
    };
    [shelf, highpass]
}

/// State of one channel's two cascaded K-weighting filters.
#[derive(Clone, Copy)]
pub struct KWeight {
    coefficients: [Biquad; 2],
    history: [[f64; 4]; 2],
}

impl KWeight {
    /// Prepare a channel for a sample rate.
    pub fn new(rate: f64) -> Self {
        Self {
            coefficients: k_weighting(rate),
            history: [[0.0; 4]; 2],
        }
    }

    /// Clear the filter histories.
    pub fn reset(&mut self) {
        self.history.fill([0.0; 4]);
    }

    /// Filter one sample.
    pub fn tick(&mut self, sample: f32) -> f64 {
        let mut x = f64::from(sample);
        for (c, history) in self.coefficients.iter().zip(&mut self.history) {
            let [x1, x2, y1, y2] = *history;
            let y = c.b[0] * x + c.b[1] * x1 + c.b[2] * x2 - c.a[0] * y1 - c.a[1] * y2;
            *history = [x, x1, y, y1];
            x = y;
        }
        x
    }
}
