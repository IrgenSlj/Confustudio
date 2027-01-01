//! Zero-delay-feedback (topology-preserving transform) filters.
//!
//! Both filters are trapezoidal discretizations of analog prototypes with the
//! cutoff pre-warped (`g = tan(π·fc/fs)`), so their small-signal response is
//! exactly the analog response at the warped frequency
//! `w = tan(π·f/fs) / tan(π·fc/fs)`. Coefficients may change every sample:
//! TPT structures stay stable under fast modulation, unlike direct-form
//! biquads.

use core::marker::PhantomData;

use crate::math;

/// Cutoff limits as fractions of the sample rate. `tan` diverges at 0.5.
const MIN_CUTOFF_RATIO: f32 = 1.0e-4;
const MAX_CUTOFF_RATIO: f32 = 0.49;

/// Pre-warped integrator gain for a cutoff.
#[inline]
fn prewarp(cutoff_hz: f32, sample_rate: f32) -> f32 {
    let ratio = (cutoff_hz / sample_rate).clamp(MIN_CUTOFF_RATIO, MAX_CUTOFF_RATIO);
    libm::tanf(core::f32::consts::PI * ratio)
}

/// Zero below 1e-20 (−400 dB), so a filter fed silence settles to exact
/// zero instead of decaying through denormals, which are very slow on x86.
#[inline]
fn flush(x: f32) -> f32 {
    if math::abs(x) < 1.0e-20 { 0.0 } else { x }
}

/// First-order TPT filter: one integrator, low-pass and high-pass outputs
/// that sum back to the input (`lp + hp = x`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OnePole {
    /// `g / (1 + g)`.
    k: f32,
    s: f32,
}

impl OnePole {
    /// At rest: silence in gives silence out and leaves it at rest.
    pub fn is_silent(&self) -> bool {
        self.s == 0.0
    }

    /// Sets the corner.
    pub fn set(&mut self, cutoff_hz: f32, sample_rate: f32) {
        let g = prewarp(cutoff_hz, sample_rate);
        self.k = g / (1.0 + g);
    }

    /// Clears the state.
    pub fn reset(&mut self) {
        self.s = 0.0;
    }

    /// One sample; returns the low-pass output.
    #[inline]
    pub fn lowpass(&mut self, x: f32) -> f32 {
        let v = self.k * (x - self.s);
        let y = v + self.s;
        self.s = flush(y + v);
        y
    }

    /// One sample; returns the high-pass output.
    #[inline]
    pub fn highpass(&mut self, x: f32) -> f32 {
        x - self.lowpass(x)
    }
}

/// State-variable filter response.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SvfMode {
    /// 12 dB/octave low-pass.
    #[default]
    Lowpass,
    /// Band-pass, peak gain `Q` at the cutoff.
    Bandpass,
    /// 12 dB/octave high-pass.
    Highpass,
    /// Band-reject.
    Notch,
}

impl SvfMode {
    /// Mode for a stepped param value (`0` LP, `1` BP, `2` HP, `3` notch).
    pub fn from_index(index: f32) -> Self {
        match libm::roundf(index) as i32 {
            i32::MIN..=0 => Self::Lowpass,
            1 => Self::Bandpass,
            2 => Self::Highpass,
            _ => Self::Notch,
        }
    }
}

/// All simultaneous SVF outputs for one input sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SvfOutputs {
    /// Low-pass.
    pub low: f32,
    /// Band-pass.
    pub band: f32,
    /// High-pass.
    pub high: f32,
    /// Notch.
    pub notch: f32,
}

/// Two-pole TPT state-variable filter (Zavalishin; Simper's formulation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Svf {
    ic1: f32,
    ic2: f32,
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
}

impl Svf {
    /// At rest: silence in gives silence out and leaves it at rest.
    pub fn is_silent(&self) -> bool {
        self.ic1 == 0.0 && self.ic2 == 0.0
    }
}

impl Default for Svf {
    fn default() -> Self {
        let mut f = Self {
            ic1: 0.0,
            ic2: 0.0,
            k: 0.0,
            a1: 0.0,
            a2: 0.0,
            a3: 0.0,
        };
        f.set(1_000.0, core::f32::consts::FRAC_1_SQRT_2, 48_000.0);
        f
    }
}

impl Svf {
    /// Lowest allowed Q. Below 0.5 the poles separate on the real axis.
    pub const MIN_Q: f32 = 0.1;

    /// Sets cutoff (clamped to a stable range) and Q (`1/√2` is Butterworth).
    #[inline]
    pub fn set(&mut self, cutoff_hz: f32, q: f32, sample_rate: f32) {
        let g = prewarp(cutoff_hz, sample_rate);
        self.k = 1.0 / q.max(Self::MIN_Q);
        self.a1 = 1.0 / (1.0 + g * (g + self.k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }

    /// Clears the internal state.
    pub fn reset(&mut self) {
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }

    /// Processes one sample and returns every response.
    #[inline]
    pub fn process(&mut self, x: f32) -> SvfOutputs {
        let v3 = x - self.ic2;
        let v1 = self.a1 * self.ic1 + self.a2 * v3;
        let v2 = self.ic2 + self.a2 * self.ic1 + self.a3 * v3;
        self.ic1 = flush(2.0 * v1 - self.ic1);
        self.ic2 = flush(2.0 * v2 - self.ic2);
        SvfOutputs {
            low: v2,
            band: v1,
            high: x - self.k * v1 - v2,
            notch: x - self.k * v1,
        }
    }

    /// Processes one sample and returns the chosen response.
    #[inline]
    pub fn tick(&mut self, x: f32, mode: SvfMode) -> f32 {
        let o = self.process(x);
        match mode {
            SvfMode::Lowpass => o.low,
            SvfMode::Bandpass => o.band,
            SvfMode::Highpass => o.high,
            SvfMode::Notch => o.notch,
        }
    }
}

/// Four-pole (24 dB/octave) ladder low-pass with resonance.
///
/// Four TPT one-pole stages in a feedback loop. The feedback is solved
/// instantaneously for the linear part, then a `tanh` on the loop input
/// bounds what enters the stages to ±1. With fixed coefficients the output
/// stays within ±1; under modulation, energy held in the stage states can
/// overshoot (see [`Ladder::PEAK_BOUND`] and
/// [`Ladder::PATHOLOGICAL_PEAK_BOUND`]). That
/// makes self-oscillation (resonance near 1) stable, with its amplitude set by
/// the saturation. Small signals are exactly linear.
///
/// Like the analog original, the passband drops by `1 / (1 + k)` as resonance
/// rises; compensate downstream if wanted.
#[derive(Clone, Copy, Debug)]
pub struct Ladder {
    s: [f32; 4],
    big_g: f32,
    k: f32,
}

impl Default for Ladder {
    fn default() -> Self {
        let mut f = Self {
            s: [0.0; 4],
            big_g: 0.0,
            k: 0.0,
        };
        f.set(1_000.0, 0.0, 48_000.0);
        f
    }
}

impl Ladder {
    /// Feedback gain at resonance 1. Linear self-oscillation starts at 4; the
    /// margin above it guarantees oscillation builds and is then held by the
    /// `tanh`.
    pub const MAX_FEEDBACK: f32 = 4.2;

    /// Largest output magnitude under realistic modulation, including
    /// audio-rate cutoff FM, measured with ±4 white noise at full resonance.
    pub const PEAK_BOUND: f32 = 1.0;

    /// Hard safety bound for pathological modulation: cutoff and resonance
    /// jumping randomly across their whole range on every sample. The output
    /// stays finite and within this bound, but no real patch does this.
    pub const PATHOLOGICAL_PEAK_BOUND: f32 = 2.0;

    /// Sets cutoff (clamped to a stable range) and resonance (`0..=1`).
    #[inline]
    pub fn set(&mut self, cutoff_hz: f32, resonance: f32, sample_rate: f32) {
        let g = prewarp(cutoff_hz, sample_rate);
        self.big_g = g / (1.0 + g);
        self.k = resonance.clamp(0.0, 1.0) * Self::MAX_FEEDBACK;
    }

    /// Clears the internal state.
    pub fn reset(&mut self) {
        self.s = [0.0; 4];
    }

    /// Small-signal gain in dB at `freq_hz` for a ladder set to `cutoff_hz`
    /// and `resonance`: the exact linear response of [`Ladder::tick`] (the
    /// analog `H₁⁴ / (1 + k·H₁⁴)` with `H₁ = 1 / (1 + jw)` at the warped
    /// frequency). This is the curve a filter display draws.
    pub fn response_db(cutoff_hz: f32, resonance: f32, freq_hz: f32, sample_rate: f32) -> f32 {
        let w = prewarp(freq_hz, sample_rate) / prewarp(cutoff_hz, sample_rate);
        let k = resonance.clamp(0.0, 1.0) * Self::MAX_FEEDBACK;
        // H₁⁴ = 1 / (1 + jw)⁴, as (re, im) of the denominator (1 + jw)⁴.
        let (w2, w4) = (w * w, w * w * w * w);
        let (re, im) = (1.0 - 6.0 * w2 + w4, 4.0 * w - 4.0 * w2 * w);
        // H = 1 / ((1 + jw)⁴ + k).
        let magnitude2 = (re + k) * (re + k) + im * im;
        -10.0 * math::log10(magnitude2.max(1.0e-30))
    }

    /// Processes one sample.
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let g = self.big_g;
        // Each stage is y = G·in + σ with σ = s·(1 − G). Chaining four gives
        // y4 = G⁴·u + S, which with u = x − k·y4 solves to the line below.
        let one_minus_g = 1.0 - g;
        let sigma = |s: f32| s * one_minus_g;
        let g2 = g * g;
        let g4 = g2 * g2;
        let big_s = g2 * g * sigma(self.s[0])
            + g2 * sigma(self.s[1])
            + g * sigma(self.s[2])
            + sigma(self.s[3]);
        let y4 = (g4 * x + big_s) / (1.0 + self.k * g4);

        let mut signal = math::tanh(x - self.k * y4);
        for s in &mut self.s {
            let v = (signal - *s) * g;
            let y = v + *s;
            *s = y + v;
            signal = y;
        }
        signal
    }
}

/// A four-pole ladder whose stages saturate as `C` says. Everything else, the
/// tuning, the knobs and the curve a display draws, is the same for each.
#[derive(Clone, Copy, Debug)]
pub struct Saturating<C> {
    s: [f32; 4],
    g: f32,
    k: f32,
    circuit: PhantomData<C>,
}

/// How one circuit's stages saturate.
pub trait Circuit {
    /// How flat the saturated loop rings at full feedback, in cents: the
    /// stages' large-signal gain drops as the oscillation grows, which
    /// lowers its pitch.
    const RING_FLAT_CENTS: f32;

    /// One sample through the stages' states `s`, at the stage gain `g` and
    /// the feedback `k`.
    fn tick(s: &mut [f32; 4], g: f32, k: f32, x: f32) -> f32;
}

impl<C: Circuit> Default for Saturating<C> {
    fn default() -> Self {
        let mut f = Self {
            s: [0.0; 4],
            g: 0.0,
            k: 0.0,
            circuit: PhantomData,
        };
        f.set(1_000.0, 0.0, 48_000.0);
        f
    }
}

impl<C: Circuit> Saturating<C> {
    /// Feedback at resonance 1, as [`Ladder`]: 5% above the linear
    /// threshold of 4, so a whistle blooms in a fraction of a second.
    pub const MAX_FEEDBACK: f32 = Ladder::MAX_FEEDBACK;

    /// The cutoff the stages run at: above the oscillation threshold it is
    /// raised so the ring lands on `cutoff_hz` (within 3.1 cents over
    /// three octaves). Below the threshold it is `cutoff_hz` exactly.
    #[inline]
    fn tuned_cutoff(cutoff_hz: f32, resonance: f32) -> f32 {
        let k = resonance.clamp(0.0, 1.0) * Self::MAX_FEEDBACK;
        let over = ((k - 4.0) / (Self::MAX_FEEDBACK - 4.0)).clamp(0.0, 1.0);
        cutoff_hz * math::exp2(over * C::RING_FLAT_CENTS / 1_200.0)
    }

    /// Small-signal gain in dB (the ladder's linear response at its tuned
    /// cutoff): what a display draws.
    pub fn response_db(cutoff_hz: f32, resonance: f32, freq_hz: f32, sample_rate: f32) -> f32 {
        Ladder::response_db(
            Self::tuned_cutoff(cutoff_hz, resonance),
            resonance,
            freq_hz,
            sample_rate,
        )
    }

    /// Sets cutoff (clamped to a stable range) and resonance (`0..=1`;
    /// self-oscillation from about 0.95).
    #[inline]
    pub fn set(&mut self, cutoff_hz: f32, resonance: f32, sample_rate: f32) {
        self.g = prewarp(Self::tuned_cutoff(cutoff_hz, resonance), sample_rate);
        self.k = resonance.clamp(0.0, 1.0) * Self::MAX_FEEDBACK;
    }

    /// Clears the internal state.
    pub fn reset(&mut self) {
        self.s = [0.0; 4];
    }

    /// Processes one sample.
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        C::tick(&mut self.s, self.g, self.k, x)
    }
}

/// Four-pole transistor ladder with a `tanh` in every stage (after
/// Huovilainen, DAFx 2004): each stage is a differential pair, so a stage
/// integrates `tanh(in) − tanh(out)`, and the loop input is `tanh`'d too.
/// Driving it hard thickens the low end and compresses resonance instead of
/// clipping, which is the sound of an overdriven mixer into this filter.
///
/// Solved without a unit delay: each `tanh` is replaced by its secant gain
/// `tanh(z)/z` at the stage's state, which leaves a linear ladder with four
/// different stage gains that solves in closed form. Small signals see
/// gains of 1, so the small-signal response is exactly [`Ladder`]'s at
/// the same feedback ([`TransistorLadder::response_db`]).
pub type TransistorLadder = Saturating<Transistor>;

/// The stages of a [`TransistorLadder`].
#[derive(Clone, Copy, Debug)]
pub struct Transistor;

impl Circuit for Transistor {
    /// 13–19 cents from 220 Hz to 1.76 kHz.
    const RING_FLAT_CENTS: f32 = 15.75;

    #[inline]
    fn tick(s: &mut [f32; 4], g: f32, k: f32, x: f32) -> f32 {
        // Secant gains at the current states; t[0] is the loop input's,
        // estimated from the previous output.
        let t = [
            math::tanh_gain(x - k * s[3]),
            math::tanh_gain(s[0]),
            math::tanh_gain(s[1]),
            math::tanh_gain(s[2]),
            math::tanh_gain(s[3]),
        ];
        // Stage i: y = a·y_prev + b, with a = g·t[i] / (1 + g·t[i+1]).
        let mut a = [0.0f32; 4];
        let mut b = [0.0f32; 4];
        for i in 0..4 {
            let den = 1.0 + g * t[i + 1];
            a[i] = g * t[i] / den;
            b[i] = s[i] / den;
        }
        // y4 = A·u + B, with u = x − k·y4 entering the first stage.
        let big_a = a[0] * a[1] * a[2] * a[3];
        let big_b = ((b[0] * a[1] + b[1]) * a[2] + b[2]) * a[3] + b[3];
        let y4 = (big_a * x + big_b) / (1.0 + k * big_a);
        let mut input = x - k * y4;
        for i in 0..4 {
            let y = a[i] * input + b[i];
            s[i] = flush(2.0 * y - s[i]);
            input = y;
        }
        input
    }
}

/// Four-pole OTA cascade: each stage is a transconductance amplifier
/// driving a capacitor, so it integrates `tanh(in − out)`, the difference
/// saturates rather than each side. The resonance loop feeds the last
/// stage back to the first input through a `tanh`. Compared with
/// [`TransistorLadder`]: with no resonance it stays clean (a 100 Hz sine
/// at full level through an 800 Hz cutoff has its third harmonic 60–70 dB
/// lower), so stacked chords don't intermodulate; with resonance the loop
/// colours it about as much as the ladder.
///
/// Solved like [`TransistorLadder`]: every `tanh` is replaced by its
/// secant gain at the stage's current difference (input estimate minus
/// state), leaving a linear cascade that solves in closed form. Small
/// signals match [`Ladder`] exactly.
pub type OtaLadder = Saturating<Ota>;

/// The stages of an [`OtaLadder`].
#[derive(Clone, Copy, Debug)]
pub struct Ota;

impl Ota {
    /// Input level at which a stage's difference starts to saturate
    /// (`tanh(d / HEADROOM)·HEADROOM`): a full-scale saw stays nearly linear.
    const HEADROOM: f32 = 4.0;
    /// The resonance feedback passes a `tanh` at this level, which is what
    /// bounds the self-oscillation. Limiting the loop there, not in one
    /// stage, keeps the four stages equally loaded, so the ring stays in
    /// tune.
    const FEEDBACK_LEVEL: f32 = 1.0;
}

impl Circuit for Ota {
    /// 14–20 cents from 220 Hz to 1.76 kHz.
    const RING_FLAT_CENTS: f32 = 16.75;

    #[inline]
    fn tick(s: &mut [f32; 4], g: f32, k: f32, x: f32) -> f32 {
        let mut one = s.map(|s| [s]);
        let [y] = Self::lanes(&mut one, &[g], &[k], &[x]);
        *s = one.map(|[s]| s);
        y
    }
}

impl Ota {
    /// One sample through each of `L` filters, all in step: `s[stage][lane]`.
    /// Every operation runs over the lanes, which LLVM maps onto SIMD, and
    /// no lane hears another.
    #[inline]
    fn lanes<const L: usize>(
        s: &mut [[f32; L]; 4],
        g: &[f32; L],
        k: &[f32; L],
        x: &[f32; L],
    ) -> [f32; L] {
        // Secant gains: the feedback's at the last state, each stage's at
        // its estimated difference.
        let mut feedback = [0.0f32; L];
        let mut from = [0.0f32; L];
        for l in 0..L {
            feedback[l] = k[l] * math::tanh_gain(s[3][l] / Self::FEEDBACK_LEVEL);
            from[l] = x[l] - feedback[l] * s[3][l];
        }
        let mut a = [[0.0f32; L]; 4];
        let mut b = [[0.0f32; L]; 4];
        for i in 0..4 {
            for l in 0..L {
                let (n, d) = math::tanh_ratio((from[l] - s[i][l]) * (1.0 / Self::HEADROOM));
                let part = 1.0 / (d + g[l] * n);
                a[i][l] = g[l] * n * part;
                b[i][l] = s[i][l] * d * part;
            }
            from = s[i];
        }
        let mut input = [0.0f32; L];
        for l in 0..L {
            let big_a = a[0][l] * a[1][l] * a[2][l] * a[3][l];
            let big_b = ((b[0][l] * a[1][l] + b[1][l]) * a[2][l] + b[2][l]) * a[3][l] + b[3][l];
            let y4 = (big_a * x[l] + big_b) / (1.0 + feedback[l] * big_a);
            input[l] = x[l] - feedback[l] * y4;
        }
        for i in 0..4 {
            for l in 0..L {
                let y = a[i][l] * input[l] + b[i][l];
                s[i][l] = flush(2.0 * y - s[i][l]);
                input[l] = y;
            }
        }
        input
    }
}

/// Four [`OtaLadder`]s side by side, for the voices of a chord: each sounds
/// as it would alone, to the last bit, and the four cost about what one does.
#[derive(Clone, Copy, Debug)]
pub struct OtaFour {
    s: [[f32; 4]; 4],
    g: [f32; 4],
    k: [f32; 4],
}

impl Default for OtaFour {
    fn default() -> Self {
        let one = OtaLadder::default();
        Self {
            s: [[0.0; 4]; 4],
            g: [one.g; 4],
            k: [one.k; 4],
        }
    }
}

impl OtaFour {
    /// Sets one filter as [`OtaLadder::set`] does.
    #[inline]
    pub fn set(&mut self, lane: usize, cutoff_hz: f32, resonance: f32, sample_rate: f32) {
        let mut one = OtaLadder::default();
        one.set(cutoff_hz, resonance, sample_rate);
        (self.g[lane], self.k[lane]) = (one.g, one.k);
    }

    /// Clears one filter's state.
    pub fn reset(&mut self, lane: usize) {
        for stage in &mut self.s {
            stage[lane] = 0.0;
        }
    }

    /// One sample through each filter that is `on`; the others stand still
    /// and their output means nothing.
    #[inline]
    pub fn tick(&mut self, x: &[f32; 4], on: &[bool; 4]) -> [f32; 4] {
        let was = self.s;
        let y = Ota::lanes(&mut self.s, &self.g, &self.k, x);
        for (stage, was) in self.s.iter_mut().zip(&was) {
            for l in 0..4 {
                stage[l] = if on[l] { stage[l] } else { was[l] };
            }
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::noise::{Rng, WhiteNoise};
    use std::vec::Vec;

    const SR: f32 = 48_000.0;

    #[test]
    fn svf_dc_behaviour_matches_each_mode() {
        let mut f = Svf::default();
        f.set(1_000.0, 0.707, SR);
        let mut last = f.process(1.0);
        for _ in 0..48_000 {
            last = f.process(1.0);
        }
        assert!((last.low - 1.0).abs() < 1e-4, "LP passes DC: {last:?}");
        assert!(last.band.abs() < 1e-4, "BP blocks DC");
        assert!(last.high.abs() < 1e-4, "HP blocks DC");
        assert!((last.notch - 1.0).abs() < 1e-4, "notch passes DC");
    }

    #[test]
    fn svf_survives_wild_modulation() {
        let mut f = Svf::default();
        let mut rng = Rng::new(3);
        let mut noise = WhiteNoise::new(4);
        for _ in 0..200_000 {
            let cutoff = 20.0 * libm::powf(1_000.0, rng.next_unit());
            let q = 0.1 + 30.0 * rng.next_unit();
            f.set(cutoff, q, SR);
            let o = f.process(noise.tick());
            for v in [o.low, o.band, o.high, o.notch] {
                assert!(v.is_finite() && v.abs() < 1_000.0, "{o:?}");
            }
        }
    }

    #[test]
    fn ladder_response_matches_the_filter() {
        for resonance in [0.0, 0.5, 0.9] {
            for freq in [100.0, 700.0, 1_000.0, 1_400.0, 5_000.0] {
                let mut f = Ladder::default();
                f.set(1_000.0, resonance, SR);
                let amplitude = 1.0e-3;
                let mut peak = 0.0_f32;
                for i in 0..96_000 {
                    // Phase wrapped in f64: an f32 phase this large is noisy.
                    let phase = (f64::from(freq) * f64::from(i) / f64::from(SR)).fract();
                    let x = amplitude * math::sin(math::TAU * phase as f32);
                    let y = f.tick(x);
                    if i > 48_000 {
                        peak = peak.max(y.abs());
                    }
                }
                let measured = math::gain_to_db(peak / amplitude);
                let drawn = Ladder::response_db(1_000.0, resonance, freq, SR);
                assert!(
                    (measured - drawn).abs() < 0.1,
                    "res {resonance} at {freq} Hz: {measured} vs {drawn}"
                );
            }
        }
    }

    #[test]
    fn ladder_passes_dc_at_zero_resonance() {
        let mut f = Ladder::default();
        f.set(1_000.0, 0.0, SR);
        let mut y = 0.0;
        for _ in 0..48_000 {
            y = f.tick(0.1);
        }
        // tanh(0.1) = 0.0997 enters the stages; DC gain of the stages is 1.
        assert!((y - libm::tanhf(0.1)).abs() < 1e-5, "{y}");
    }

    #[test]
    fn ladder_self_oscillates_near_the_cutoff_and_stays_bounded() {
        let mut f = Ladder::default();
        f.set(1_000.0, 1.0, SR);
        let mut out = Vec::with_capacity(96_000);
        out.push(f.tick(0.5)); // a kick to start it
        for _ in 1..96_000 {
            out.push(f.tick(0.0));
        }
        let tail = &out[48_000..];
        let peak = tail.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!(peak <= 1.0, "bounded by the tanh: {peak}");
        let rms = libm::sqrtf(tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32);
        assert!(rms > 0.05, "keeps oscillating: rms {rms}");
        let crossings = tail
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count();
        assert!(
            (950..=1_050).contains(&crossings),
            "oscillates near 1 kHz: {crossings} Hz"
        );
    }

    #[test]
    fn ladder_survives_wild_modulation() {
        let mut f = Ladder::default();
        let mut peak = 0.0_f32;
        for seed in 1..=20 {
            let mut rng = Rng::new(seed);
            let mut noise = WhiteNoise::new(seed + 100);
            for _ in 0..100_000 {
                let cutoff = 20.0 * libm::powf(1_000.0, rng.next_unit());
                f.set(cutoff, rng.next_unit(), SR);
                let y = f.tick(4.0 * noise.tick());
                assert!(y.is_finite(), "{y}");
                peak = peak.max(y.abs());
            }
        }
        std::println!("ladder peak under pathological modulation: {peak}");
        assert!(peak <= Ladder::PATHOLOGICAL_PEAK_BOUND, "{peak}");
    }

    #[test]
    fn ladder_stays_tight_under_audio_rate_fm() {
        let mut f = Ladder::default();
        let mut noise = WhiteNoise::new(9);
        let mut peak = 0.0_f32;
        for rate in [5.0, 100.0, 1_000.0, 3_000.0] {
            f.reset();
            for n in 0..96_000 {
                let lfo = math::sin(math::TAU * rate * n as f32 / SR);
                // Sweeps 100 Hz .. 10 kHz.
                let cutoff = 1_000.0 * libm::powf(10.0, lfo);
                f.set(cutoff, 1.0, SR);
                peak = peak.max(f.tick(4.0 * noise.tick()).abs());
            }
        }
        std::println!("ladder peak under audio-rate FM: {peak}");
        assert!(peak <= Ladder::PEAK_BOUND, "{peak}");
    }

    #[test]
    fn modes_map_from_indices() {
        assert_eq!(SvfMode::from_index(0.0), SvfMode::Lowpass);
        assert_eq!(SvfMode::from_index(1.0), SvfMode::Bandpass);
        assert_eq!(SvfMode::from_index(2.0), SvfMode::Highpass);
        assert_eq!(SvfMode::from_index(7.0), SvfMode::Notch);
    }

    #[test]
    fn a_one_pole_is_3_db_down_at_its_corner() {
        let mut f = OnePole::default();
        f.set(1_000.0, 48_000.0);
        let mut peak = 0.0f32;
        for i in 0..48_000 {
            let x = math::sin(core::f32::consts::TAU * 1_000.0 * i as f32 / 48_000.0);
            let y = f.lowpass(x);
            if i > 24_000 {
                peak = peak.max(y.abs());
            }
        }
        assert!(
            (math::gain_to_db(peak) + 3.01).abs() < 0.05,
            "{}",
            math::gain_to_db(peak)
        );
    }

    /// Gain in dB of a filter's response to a small sine at `f`.
    fn small_signal_db(mut tick: impl FnMut(f32) -> f32, f: f32) -> f32 {
        let amp = 1.0e-4f64;
        let w = 2.0 * core::f64::consts::PI * f64::from(f) / f64::from(SR);
        let settle = SR as usize;
        let n = ((f64::from(f) * 0.25).ceil() * f64::from(SR) / f64::from(f)).round() as usize;
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for i in 0..settle + n {
            let y = f64::from(tick((amp * libm::sin(w * i as f64)) as f32));
            if i >= settle {
                re += y * libm::sin(w * i as f64);
                im += y * libm::cos(w * i as f64);
            }
        }
        (20.0 * libm::log10(2.0 * libm::sqrt(re * re + im * im) / (n as f64 * amp))) as f32
    }

    #[test]
    fn transistor_ladder_small_signals_match_the_linear_ladder() {
        for (cutoff, res) in [(500.0, 0.0), (2_000.0, 0.5), (1_000.0, 0.85)] {
            for f in [100.0, 500.0, 1_000.0, 2_000.0, 6_000.0] {
                let mut t = TransistorLadder::default();
                t.set(cutoff, res, SR);
                let got = small_signal_db(|x| t.tick(x), f);
                let want = TransistorLadder::response_db(cutoff, res, f, SR);
                if want > -70.0 {
                    assert!(
                        (got - want).abs() < 0.05,
                        "{cutoff} {res} {f}: {got} vs {want}"
                    );
                }
            }
        }
    }

    /// Third harmonic relative to the fundamental, in dB, for a 100 Hz sine
    /// of amplitude `amp` through an open filter.
    fn third_harmonic_db(amp: f32) -> f32 {
        let mut t = TransistorLadder::default();
        t.set(8_000.0, 0.0, SR);
        third_harmonic_of(amp, |x| t.tick(x))
    }

    fn third_harmonic_of(amp: f32, mut tick: impl FnMut(f32) -> f32) -> f32 {
        let f = 100.0f64;
        let w = 2.0 * core::f64::consts::PI * f / f64::from(SR);
        let n = SR as usize; // 100 whole periods
        let mut h = [(0.0f64, 0.0f64); 2];
        for i in 0..n * 2 {
            let y = f64::from(tick(amp * libm::sin(w * i as f64) as f32));
            if i >= n {
                for (k, acc) in [1.0, 3.0].iter().zip(h.iter_mut()) {
                    acc.0 += y * libm::sin(k * w * i as f64);
                    acc.1 += y * libm::cos(k * w * i as f64);
                }
            }
        }
        let mag = |(a, b): (f64, f64)| libm::sqrt(a * a + b * b);
        (20.0 * libm::log10(mag(h[1]) / mag(h[0]))) as f32
    }

    #[test]
    fn transistor_ladder_drive_raises_the_third_harmonic_steadily() {
        let levels = [0.1, 0.5, 1.0, 2.0, 4.0].map(third_harmonic_db);
        for w in levels.windows(2) {
            assert!(w[1] > w[0] + 1.0, "{levels:?}");
        }
        assert!(levels[0] < -50.0, "clean at low level: {levels:?}");
    }

    #[test]
    fn transistor_ladder_self_oscillates_at_its_cutoff_and_stays_bounded() {
        for cutoff in [220.0f32, 440.0, 880.0, 1_760.0] {
            let mut t = TransistorLadder::default();
            t.set(cutoff, 1.0, SR);
            t.tick(0.5);
            let mut prev = 0.0f32;
            let mut peak = 0.0f32;
            let mut crossings = Vec::new();
            for i in 0..SR as usize * 2 {
                let y = t.tick(0.0);
                assert!(y.is_finite() && y.abs() < 1.5);
                if i > SR as usize {
                    peak = peak.max(y.abs());
                }
                if i > SR as usize && prev < 0.0 && y >= 0.0 {
                    crossings.push(i as f32 - y / (y - prev));
                }
                prev = y;
            }
            let period =
                (crossings[crossings.len() - 1] - crossings[0]) / (crossings.len() - 1) as f32;
            let cents = 1_200.0 * libm::log2f(SR / period / cutoff);
            assert!(cents.abs() < 3.5, "{cutoff} Hz rings {cents} cents off");
            assert!(peak > 0.05, "{cutoff} Hz rings too quietly: {peak}");
        }
    }

    #[test]
    fn ota_ladder_small_signals_match_the_linear_ladder() {
        for (cutoff, res) in [(500.0, 0.0), (2_000.0, 0.5), (1_000.0, 0.85)] {
            for f in [100.0, 500.0, 1_000.0, 2_000.0, 6_000.0] {
                let mut t = OtaLadder::default();
                t.set(cutoff, res, SR);
                let got = small_signal_db(|x| t.tick(x), f);
                let want = OtaLadder::response_db(cutoff, res, f, SR);
                if want > -70.0 {
                    assert!(
                        (got - want).abs() < 0.05,
                        "{cutoff} {res} {f}: {got} vs {want}"
                    );
                }
            }
        }
    }

    #[test]
    fn ota_ladder_self_oscillates_at_its_cutoff_and_stays_bounded() {
        for cutoff in [220.0f32, 440.0, 880.0, 1_760.0] {
            let mut t = OtaLadder::default();
            t.set(cutoff, 1.0, SR);
            t.tick(0.5);
            let mut prev = 0.0f32;
            let mut peak = 0.0f32;
            let mut crossings = Vec::new();
            for i in 0..SR as usize * 2 {
                let y = t.tick(0.0);
                assert!(y.is_finite() && y.abs() < 4.0);
                if i > SR as usize {
                    peak = peak.max(y.abs());
                }
                if i > SR as usize && prev < 0.0 && y >= 0.0 {
                    crossings.push(i as f32 - y / (y - prev));
                }
                prev = y;
            }
            let period =
                (crossings[crossings.len() - 1] - crossings[0]) / (crossings.len() - 1) as f32;
            let cents = 1_200.0 * libm::log2f(SR / period / cutoff);
            assert!(cents.abs() < 3.5, "{cutoff} Hz rings {cents} cents off");
            assert!(peak > 0.05, "{cutoff} Hz rings too quietly: {peak}");
        }
    }

    #[test]
    fn ota_ladder_stays_clean_without_resonance_and_saturates_through_its_loop() {
        // A 100 Hz sine through an 800 Hz cutoff.
        let thirds = |res: f32, amp: f32| {
            let mut o = OtaLadder::default();
            o.set(800.0, res, SR);
            let mut t = TransistorLadder::default();
            t.set(800.0, res, SR);
            (
                third_harmonic_of(amp, |x| o.tick(x)),
                third_harmonic_of(amp, |x| t.tick(x)),
            )
        };
        for amp in [0.5f32, 1.0, 2.0] {
            // No resonance: the stages' wide headroom keeps chords clean,
            // where the transistor ladder already grinds.
            let (ota, ladder) = thirds(0.0, amp);
            assert!(
                ota < ladder - 40.0,
                "{amp}: ota {ota} dB, ladder {ladder} dB"
            );
            // With resonance the loop's tanh colours it about as much.
            let (ota, ladder) = thirds(0.5, amp);
            assert!(
                (ota - ladder).abs() < 3.0,
                "{amp}: ota {ota} dB, ladder {ladder} dB"
            );
        }
    }

    #[test]
    fn four_side_by_side_sound_as_each_alone() {
        let mut four = OtaFour::default();
        let mut alone = [OtaLadder::default(); 4];
        let mut noise = WhiteNoise::new(7);
        let mut on = [true; 4];
        for n in 0..40_000usize {
            if n % 32 == 0 {
                for l in 0..4 {
                    let cutoff = 60.0 * (1 + (n / 32 * (l + 3)) % 200) as f32;
                    let resonance = ((n / 320 + l) % 11) as f32 / 10.0;
                    four.set(l, cutoff, resonance, SR);
                    alone[l].set(cutoff, resonance, SR);
                }
            }
            if n % 777 == 0 {
                let l = n / 777 % 4;
                on[l] = !on[l];
                if on[l] && n % 2 == 0 {
                    four.reset(l);
                    alone[l].reset();
                }
            }
            // Loud, then silence, so that the states settle to zero too.
            let level = if n % 9_000 < 6_000 { 3.0 } else { 0.0 };
            let x: [f32; 4] = core::array::from_fn(|_| level * noise.tick());
            let y = four.tick(&x, &on);
            for l in (0..4).filter(|&l| on[l]) {
                assert_eq!(y[l].to_bits(), alone[l].tick(x[l]).to_bits(), "{l} at {n}");
            }
        }
    }
}
