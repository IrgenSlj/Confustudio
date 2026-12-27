//! Loudness after ITU-R BS.1770 and EBU R 128, shared by live and offline
//! meters.

use crate::oversample::Interpolator4x;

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
            // Silence lets the filters ring down to nothing, not to subnormals.
            let y = if y.abs() < 1.0e-30 { 0.0 } else { y };
            *history = [x, x1, y, y1];
            x = y;
        }
        x
    }
}

/// Reported for silence, in place of negative infinity; also the level
/// below which integrated loudness and range hear nothing.
pub const SILENCE_LUFS: f64 = -70.0;

/// Whether a loudness metric has enough signal and time to be reported.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reading {
    /// There is a value in the metric's unit.
    Measured(f64),
    /// No complete window of the required length has arrived.
    InsufficientWindow,
    /// The complete windows were below the loudness floor or gate.
    BelowGate,
}

/// Loudness of a K-weighted mean square, summed over the channels.
fn lufs(power: f64) -> f64 {
    if power > 0.0 {
        (-0.691 + 10.0 * libm::log10(power)).max(SILENCE_LUFS)
    } else {
        SILENCE_LUFS
    }
}

/// Steps the windows move in: 10 ms, so a sound of just one window's length
/// reads within 0.1 LU wherever it starts.
const STEPS_PER_SECOND: f64 = 100.0;
/// Steps in the momentary window, 400 ms, and the short-term one, 3 s.
const MOMENTARY: usize = 40;
const SHORT_TERM: usize = 300;
/// Integrated loudness and range take a window every 100 ms.
const EVERY: usize = 10;

/// Windows counted by loudness, a tenth of a LU each from [`SILENCE_LUFS`]
/// up, so a take of any length fits: `(how many, their power)`.
#[derive(Clone, Debug)]
struct Histogram([(u32, f64); Self::BINS]);

impl Histogram {
    const BINS: usize = 800;

    fn new() -> Self {
        Self([(0, 0.0); Self::BINS])
    }

    fn add(&mut self, power: f64) {
        let loudness = lufs(power);
        if loudness > SILENCE_LUFS {
            let bin = ((loudness - SILENCE_LUFS) * 10.0) as usize;
            let (count, sum) = &mut self.0[bin.min(Self::BINS - 1)];
            *count = count.saturating_add(1);
            *sum += power;
        }
    }

    /// The bins no more than `gate` LU below the mean of all, and their
    /// count and power.
    fn gated(&self, gate: f64) -> (&[(u32, f64)], u32, f64) {
        let total = |bins: &[(u32, f64)]| {
            bins.iter().fold((0u32, 0.0), |(n, p), &(count, power)| {
                (n.saturating_add(count), p + power)
            })
        };
        let (count, power) = total(&self.0);
        let threshold = lufs(power / f64::from(count.max(1))) - gate;
        let first = ((threshold - SILENCE_LUFS) * 10.0).max(0.0);
        let bins = &self.0[(libm::round(first) as usize).min(Self::BINS)..];
        let (count, power) = total(bins);
        (bins, count, power)
    }
}

/// A live stereo loudness meter after EBU R 128: BS.1770 loudness over the
/// windows of Tech 3341, the range of Tech 3342 and the true peak. About
/// 28 KB: keep it in a box.
pub struct Meter {
    weights: [KWeight; 2],
    /// Reconstruct the signal between the samples, for the true peak.
    between: [Interpolator4x; 2],
    /// Frames in a step, frames into the present one, and its power so far.
    step: usize,
    frames: usize,
    power: f64,
    /// The mean square of each of the last 3 s of steps.
    steps: [f64; SHORT_TERM],
    at: usize,
    /// Steps heard since the last reset.
    heard: usize,
    momentary: f64,
    short_term: f64,
    max_momentary: f64,
    max_short_term: f64,
    momentaries: Histogram,
    short_terms: Histogram,
    peak: f32,
}

impl Meter {
    /// A meter at rest.
    pub fn new(sample_rate: f64) -> Self {
        Self {
            weights: [KWeight::new(sample_rate); 2],
            between: [Interpolator4x::new(); 2],
            step: (libm::round(sample_rate / STEPS_PER_SECOND) as usize).max(1),
            frames: 0,
            power: 0.0,
            steps: [0.0; SHORT_TERM],
            at: 0,
            heard: 0,
            momentary: 0.0,
            short_term: 0.0,
            max_momentary: 0.0,
            max_short_term: 0.0,
            momentaries: Histogram::new(),
            short_terms: Histogram::new(),
            peak: 0.0,
        }
    }

    /// Forgets everything heard, and starts anew.
    pub fn reset(&mut self) {
        self.weights.iter_mut().for_each(KWeight::reset);
        self.between = [Interpolator4x::new(); 2];
        self.steps.fill(0.0);
        self.momentaries.0.fill((0, 0.0));
        self.short_terms.0.fill((0, 0.0));
        (self.frames, self.at, self.heard) = (0, 0, 0);
        (self.power, self.momentary, self.short_term) = (0.0, 0.0, 0.0);
        (self.max_momentary, self.max_short_term) = (0.0, 0.0);
        self.peak = 0.0;
    }

    /// Hears the next frames of both sides.
    pub fn process(&mut self, left: &[f32], right: &[f32]) {
        for (&l, &r) in left.iter().zip(right) {
            let sides = [l, r].into_iter().zip(&mut self.weights);
            for ((x, weight), between) in sides.zip(&mut self.between) {
                let weighted = weight.tick(x);
                self.power += weighted * weighted;
                let peaks = between.tick(x);
                self.peak = peaks
                    .iter()
                    .fold(self.peak.max(x.abs()), |p, x| p.max(x.abs()));
            }
            self.frames += 1;
            if self.frames == self.step {
                self.finish_step();
            }
        }
    }

    fn finish_step(&mut self) {
        self.steps[self.at] = self.power / self.step as f64;
        self.at = (self.at + 1) % SHORT_TERM;
        self.heard = self.heard.saturating_add(1);
        (self.frames, self.power) = (0, 0.0);
        // Summed afresh, so no rounding builds up over a long take.
        let older = self.steps[self.at..].iter().chain(&self.steps[..self.at]);
        let (mut short, mut momentary) = (0.0, 0.0);
        for (i, power) in older.enumerate() {
            short += power;
            if i >= SHORT_TERM - MOMENTARY {
                momentary += power;
            }
        }
        self.short_term = short / SHORT_TERM as f64;
        self.momentary = momentary / MOMENTARY as f64;
        self.max_short_term = self.max_short_term.max(self.short_term);
        self.max_momentary = self.max_momentary.max(self.momentary);
        // Only whole windows count from here.
        if self.heard.is_multiple_of(EVERY) {
            if self.heard >= MOMENTARY {
                self.momentaries.add(self.momentary);
            }
            if self.heard >= SHORT_TERM {
                self.short_terms.add(self.short_term);
            }
        }
    }

    /// Loudness of the last 400 ms, in LUFS.
    pub fn momentary(&self) -> f64 {
        lufs(self.momentary)
    }

    /// Loudness of the last 3 s, in LUFS.
    pub fn short_term(&self) -> f64 {
        lufs(self.short_term)
    }

    /// The loudest 400 ms, in LUFS.
    pub fn max_momentary(&self) -> f64 {
        lufs(self.max_momentary)
    }

    /// The loudest 3 s, in LUFS.
    pub fn max_short_term(&self) -> f64 {
        lufs(self.max_short_term)
    }

    /// The maximum of complete short-term windows.
    pub fn max_short_term_reading(&self) -> Reading {
        if self.heard < SHORT_TERM {
            return Reading::InsufficientWindow;
        }
        let value = self.max_short_term();
        if value > SILENCE_LUFS {
            Reading::Measured(value)
        } else {
            Reading::BelowGate
        }
    }

    /// Loudness of everything heard, in LUFS, without the parts more than
    /// 10 LU below the rest.
    pub fn integrated(&self) -> f64 {
        let (_, count, power) = self.momentaries.gated(10.0);
        lufs(power / f64::from(count.max(1)))
    }

    /// Integrated loudness with the state of its windows.
    pub fn integrated_reading(&self) -> Reading {
        if self.heard < MOMENTARY {
            return Reading::InsufficientWindow;
        }
        let value = self.integrated();
        if value > SILENCE_LUFS {
            Reading::Measured(value)
        } else {
            Reading::BelowGate
        }
    }

    /// From the quiet parts to the loud, in LU: the 10th to the 95th
    /// percentile of the short-term loudness, without the parts more than
    /// 20 LU below the rest.
    pub fn range(&self) -> f64 {
        let (bins, count, _) = self.short_terms.gated(20.0);
        let at = |percent: f64| {
            let mut left = libm::round(f64::from(count.saturating_sub(1)) * percent / 100.0);
            for &(n, power) in bins.iter().filter(|(n, _)| *n > 0) {
                if left < f64::from(n) {
                    return lufs(power / f64::from(n));
                }
                left -= f64::from(n);
            }
            SILENCE_LUFS
        };
        at(95.0) - at(10.0)
    }

    /// Loudness range with the state of its short-term windows.
    pub fn range_reading(&self) -> Reading {
        if self.heard < SHORT_TERM {
            Reading::InsufficientWindow
        } else if self.short_terms.gated(20.0).1 == 0 {
            Reading::BelowGate
        } else {
            Reading::Measured(self.range())
        }
    }

    /// The highest peak of the signal the samples stand for, in dBTP.
    pub fn true_peak(&self) -> f64 {
        if self.peak > 0.0 {
            (20.0 * libm::log10(f64::from(self.peak))).max(SILENCE_LUFS)
        } else {
            SILENCE_LUFS
        }
    }
}

#[cfg(test)]
mod tests;
