//! A bucket-brigade delay line with its input and output filters, after
//! Holters and Parker ("A combined model for a bucket brigade device and its
//! input and output filters", DAFx 2018).
//!
//! A BBD is a sampled line clocked independently of the audio: it samples
//! its input at each clock tick and moves the charge one bucket on, so a line
//! of `B` buckets delays by `B / clock`. Longer delays mean a slower clock,
//! and the line itself aliases and images at that clock. The analog filters
//! around it are what the ear knows: an anti-aliasing low-pass in front and
//! a reconstruction low-pass after the staircase output.
//!
//! The filters run as parallel complex one-pole modes, so they can be read
//! at the clock instants that fall between audio samples:
//!
//! - **Input:** the audio is held between samples (zero-order hold), so a
//!   mode with state `x` and input `u` is, `t` samples on,
//!   `x·e^{p·t} + u·r·(e^{p·t} − 1)/p`, and the filter output is twice the
//!   real part of the sum. Exact at DC at every instant.
//! - **Output:** step invariant. Each tick changes the held output by `Δ`;
//!   the filter's step response is `H(0) + Σ (r/p)·e^{p·t}`, so a step adds
//!   `Δ·r/p` to each mode and `Δ` to a running level. That is exact for a
//!   staircase.
//!
//! Both filters are 4th-order Butterworth low-passes (two conjugate pole
//! pairs, so two complex modes each). The buckets are a slice the owner
//! allocates, since this crate can't.

use crate::math;

/// A complex number, only as much as the modes need. `f64`: the residues of
/// a high-order filter are large and nearly cancel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Complex {
    re: f64,
    im: f64,
}

impl Complex {
    const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }
    fn mul(self, o: Self) -> Self {
        Self::new(
            self.re * o.re - self.im * o.im,
            self.im * o.re + self.re * o.im,
        )
    }
    fn div(self, o: Self) -> Self {
        let d = o.re * o.re + o.im * o.im;
        Self::new(
            (self.re * o.re + self.im * o.im) / d,
            (self.im * o.re - self.re * o.im) / d,
        )
    }
    fn sub(self, o: Self) -> Self {
        Self::new(self.re - o.re, self.im - o.im)
    }
    fn scale(self, k: f64) -> Self {
        Self::new(self.re * k, self.im * k)
    }
    fn exp(self) -> Self {
        let m = libm::exp(self.re);
        Self::new(m * libm::cos(self.im), m * libm::sin(self.im))
    }
}

/// The modes of a 4th-order Butterworth low-pass: the two upper-half-plane
/// poles in radians per sample and their residues (also per sample).
fn butterworth(cutoff_hz: f32, sample_rate: f32) -> [(Complex, Complex); 2] {
    let wc = core::f64::consts::TAU * f64::from(cutoff_hz) / f64::from(sample_rate);
    let pole = |k: usize| {
        let theta = core::f64::consts::FRAC_PI_2 + core::f64::consts::PI * (2 * k + 1) as f64 / 8.0;
        Complex::new(wc * libm::cos(theta), wc * libm::sin(theta))
    };
    let poles = [0, 1, 2, 3].map(pole);
    // The other two are the conjugates.
    let all = [
        poles[0],
        poles[1],
        Complex::new(poles[0].re, -poles[0].im),
        Complex::new(poles[1].re, -poles[1].im),
    ];
    let residue = |k: usize| {
        let mut den = Complex::new(1.0, 0.0);
        for (j, p) in all.iter().enumerate() {
            if j != k {
                den = den.mul(all[k].sub(*p));
            }
        }
        Complex::new(wc * wc * wc * wc, 0.0).div(den)
    };
    [(all[0], residue(0)), (all[1], residue(1))]
}

/// The filter every side of a line shares: two complex modes.
#[derive(Clone, Copy, Debug, Default)]
struct Filter {
    pole: [Complex; 2],
    residue: [Complex; 2],
    /// `e^{pole}`: one sample of decay.
    step: [Complex; 2],
    /// `residue / pole`: what a step of one adds to each mode.
    kick: [Complex; 2],
}

impl Filter {
    fn new(modes: [(Complex, Complex); 2]) -> Self {
        Self {
            pole: modes.map(|(p, _)| p),
            residue: modes.map(|(_, r)| r),
            step: modes.map(|(p, _)| p.exp()),
            kick: modes.map(|(p, r)| r.div(p)),
        }
    }

    /// `e^{pole·t}`: `t` samples of decay. The costly part of a tick, so
    /// there is one a tick, and the rest follows from it ([`over`]).
    fn decay(&self, t: f64) -> [Complex; 2] {
        self.pole.map(|p| p.scale(t).exp())
    }

    /// `state` after `decay`, with `u` held since.
    fn held(&self, state: &[Complex; 2], decay: &[Complex; 2], u: f64) -> [Complex; 2] {
        core::array::from_fn(|i| {
            let charge = self.residue[i]
                .mul(decay[i].sub(Complex::new(1.0, 0.0)))
                .div(self.pole[i])
                .scale(u);
            let free = state[i].mul(decay[i]);
            Complex::new(free.re + charge.re, free.im + charge.im)
        })
    }
}

/// The decay that is left of `all` once `part` has gone by.
fn over(all: &[Complex; 2], part: &[Complex; 2]) -> [Complex; 2] {
    core::array::from_fn(|i| all[i].div(part[i]))
}

/// What a filter in `state` puts out.
fn sum(state: &[Complex; 2]) -> f64 {
    state.iter().map(|mode| 2.0 * mode.re).sum()
}

/// One output: its reconstruction filter's state and the staircase it
/// smooths.
#[derive(Clone, Copy, Debug, Default)]
struct Output {
    state: [Complex; 2],
    /// The filter's settled level: `H(0)` times the held value.
    level: f64,
    /// The held value (what the last tick read from the taps).
    held: f64,
}

impl Output {
    fn advance(&mut self, decay: &[Complex; 2]) {
        for (state, &decay) in self.state.iter_mut().zip(decay) {
            *state = state.mul(decay);
        }
    }

    /// A tick: the staircase steps to `value`.
    fn hold(&mut self, value: f64, filter: &Filter) {
        let delta = value - self.held;
        self.held = value;
        if delta != 0.0 {
            for (state, kick) in self.state.iter_mut().zip(filter.kick) {
                let kick = kick.scale(delta);
                *state = Complex::new(state.re + kick.re, state.im + kick.im);
            }
            self.level += delta;
        }
    }

    fn value(&self) -> f32 {
        let y = self.level + sum(&self.state);
        if y.abs() < 1.0e-20 { 0.0 } else { y as f32 }
    }
}

/// A bucket-brigade line and its filters, read through `N` outputs (each
/// with its own reconstruction filter and its own mix of the taps). See the
/// module docs.
#[derive(Clone, Copy, Debug)]
pub struct BbdLine<const N: usize> {
    filter: Filter,
    /// The input filter's state.
    input: [Complex; 2],
    outputs: [Output; N],
    /// Samples from now to the next tick, `0..step`.
    next: f64,
    /// The next bucket to fill.
    write: usize,
    /// Only the first output is filtered; the others mirror it.
    mirrored: bool,
}

/// One output: the usual line.
pub type Bbd = BbdLine<1>;

impl<const N: usize> Default for BbdLine<N> {
    fn default() -> Self {
        Self {
            filter: Filter::default(),
            input: [Complex::default(); 2],
            outputs: [Output::default(); N],
            next: 0.0,
            write: 0,
            mirrored: true,
        }
    }
}

/// Unit tap weights for the one-output [`Bbd::tick`].
const UNIT: [[f32; 1]; 8] = [[1.0]; 8];

impl<const N: usize> BbdLine<N> {
    /// Sets the filters' cutoff. Call between samples; the states carry on.
    pub fn set_cutoff(&mut self, cutoff_hz: f32, sample_rate: f32) {
        // Both sides are exact at DC: `H(0) = −Σ r/p = 1`.
        self.filter = Filter::new(butterworth(cutoff_hz, sample_rate));
    }

    /// Clears the filters and the tick phase (not the buckets).
    pub fn reset(&mut self) {
        self.input = [Complex::default(); 2];
        self.outputs = [Output::default(); N];
        (self.next, self.write, self.mirrored) = (0.0, 0, true);
    }

    /// One audio sample. The line ticks every `period` samples (any
    /// positive value: several ticks a sample or one every few samples);
    /// output `c` is the sum of the taps, each `tap` buckets behind the
    /// input (`1..buckets.len()`) and weighted by `weights[tap][c]`, times
    /// `gain`. Outputs weighted alike cost one filter.
    pub fn tick_weighted(
        &mut self,
        buckets: &mut [f32],
        x: f32,
        period: f64,
        taps: &[usize],
        weights: &[[f32; N]],
        gain: f32,
    ) -> [f32; N] {
        let mirror = weights[..taps.len()]
            .iter()
            .all(|w| w.iter().all(|&v| v == w[0]));
        if self.mirrored && !mirror {
            let first = self.outputs[0];
            self.outputs.fill(first);
        }
        self.mirrored = mirror;
        if mirror {
            let [y] = self.run::<1>(buckets, x, period, taps, weights, gain);
            [y; N]
        } else {
            self.run::<N>(buckets, x, period, taps, weights, gain)
        }
    }

    /// The tick loop for the first `M` outputs (`M` is 1 or `N`).
    #[inline(always)]
    fn run<const M: usize>(
        &mut self,
        buckets: &mut [f32],
        x: f32,
        period: f64,
        taps: &[usize],
        weights: &[[f32; N]],
        gain: f32,
    ) -> [f32; M] {
        let len = buckets.len();
        let u = f64::from(x);
        // The decay from the sample's start to the last tick.
        let mut gone = [Complex::new(1.0, 0.0); 2];
        while self.next < 1.0 {
            // A tick: sample the input filter, shift the line, read the taps.
            let decay = self.filter.decay(self.next);
            let sampled = sum(&self.filter.held(&self.input, &decay, u)) as f32;
            buckets[self.write] = if math::abs(sampled) < 1.0e-20 {
                0.0
            } else {
                sampled
            };
            let mut out = [0.0_f32; M];
            for (&tap, weight) in taps.iter().zip(weights) {
                let bucket = buckets[(self.write + len - tap) % len];
                for (o, w) in out.iter_mut().zip(weight) {
                    *o += bucket * w;
                }
            }
            self.write = (self.write + 1) % len;
            let since = over(&decay, &gone);
            gone = decay;
            for (output, value) in self.outputs.iter_mut().zip(out) {
                output.advance(&since);
                output.hold(f64::from(value * gain), &self.filter);
            }
            self.next += period;
        }
        self.next -= 1.0;
        self.input = self.filter.held(&self.input, &self.filter.step, u);
        let left = over(&self.filter.step, &gone);
        let mut y = [0.0; M];
        for (y, output) in y.iter_mut().zip(&mut self.outputs) {
            output.advance(&left);
            *y = output.value();
        }
        y
    }
}

impl Bbd {
    /// [`BbdLine::tick_weighted`] with every tap at unit weight.
    #[inline]
    pub fn tick(
        &mut self,
        buckets: &mut [f32],
        x: f32,
        period: f64,
        taps: &[usize],
        gain: f32,
    ) -> f32 {
        debug_assert!(taps.len() <= UNIT.len());
        self.tick_weighted(buckets, x, period, taps, &UNIT, gain)[0]
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec;
    use std::vec::Vec;

    const SR: f32 = 48_000.0;

    fn run(input: &[f32], period: f64, taps: &[usize], cutoff: f32) -> Vec<f32> {
        let mut bbd = Bbd::default();
        bbd.set_cutoff(cutoff, SR);
        let mut buckets = vec![0.0; 4_096];
        input
            .iter()
            .map(|&x| bbd.tick(&mut buckets, x, period, taps, 1.0))
            .collect()
    }

    #[test]
    fn weighted_outputs_match_single_tap_lines_after_leaving_the_mirror() {
        let x: Vec<f32> = (0..6_000).map(|i| math::sin(i as f32 * 0.013)).collect();
        let taps = [700, 1_400];
        let mut pair = BbdLine::<2>::default();
        let mut one = Bbd::default();
        one.set_cutoff(5_000.0, SR);
        pair.set_cutoff(5_000.0, SR);
        let mut buckets = [vec![0.0; 2_048], vec![0.0; 2_048]];
        for (i, &v) in x.iter().enumerate() {
            // Mirrored for the first half, then tap 1 left and tap 2 right.
            let weights = if i < 3_000 {
                [[1.0, 1.0], [1.0, 1.0]]
            } else {
                [[1.0, 0.0], [0.0, 1.0]]
            };
            let [l, r] = pair.tick_weighted(&mut buckets[0], v, 1.3, &taps, &weights, 0.5);
            let both = one.tick(&mut buckets[1], v, 1.3, &taps, 0.5);
            if i < 3_000 {
                assert_eq!((l, r), (both, both));
            }
        }
        // After the split each side settles to its own tap: compare against
        // fresh single-tap lines over the same input.
        let single = |tap: usize| {
            let mut line = Bbd::default();
            line.set_cutoff(5_000.0, SR);
            let mut b = vec![0.0; 2_048];
            x.iter()
                .map(|&v| line.tick(&mut b, v, 1.3, &[tap], 0.5))
                .collect::<Vec<_>>()
        };
        let (left, right) = (single(700), single(1_400));
        let mut pair = BbdLine::<2>::default();
        pair.set_cutoff(5_000.0, SR);
        let mut b = vec![0.0; 2_048];
        for (i, &v) in x.iter().enumerate() {
            let weights = if i < 3_000 {
                [[1.0, 1.0], [1.0, 1.0]]
            } else {
                [[1.0, 0.0], [0.0, 1.0]]
            };
            let [l, r] = pair.tick_weighted(&mut b, v, 1.3, &taps, &weights, 0.5);
            if i > 4_000 {
                assert!((l - left[i]).abs() < 1.0e-4, "{i}: {l} vs {}", left[i]);
                assert!((r - right[i]).abs() < 1.0e-4, "{i}: {r} vs {}", right[i]);
            }
        }
    }

    #[test]
    fn a_steady_input_comes_out_at_unity() {
        let out = run(&vec![0.5; 20_000], 0.7, &[1_000], 6_000.0);
        assert!((out[19_999] - 0.5).abs() < 1e-4, "{}", out[19_999]);
    }

    #[test]
    fn the_delay_is_the_taps_over_the_clock() {
        // 1 000 buckets ticking every 2.5 samples: 2 500 samples late.
        let mut x = vec![0.0; 6_000];
        x[100] = 1.0;
        let out = run(&x, 2.5, &[1_000], 4_000.0);
        let peak = out
            .iter()
            .enumerate()
            .fold((0, 0.0f32), |b, (i, &y)| if y > b.1 { (i, y) } else { b })
            .0;
        // Plus the two filters' group delay (a few samples at 4 kHz).
        assert!((2_600..2_630).contains(&peak), "{peak}");
    }

    #[test]
    fn a_slow_clock_loses_the_top() {
        // A 3 kHz tone through a line clocked at 48 kHz passes; at 4.8 kHz
        // (Nyquist 2.4 kHz) what comes out is mostly its alias.
        let tone: Vec<f32> = (0..48_000)
            .map(|i| math::sin(core::f32::consts::TAU * 3_000.0 * i as f32 / SR))
            .collect();
        let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
        let fast = run(&tone, 1.0, &[500], 8_000.0);
        assert!((rms(&fast[24_000..]) - core::f32::consts::FRAC_1_SQRT_2).abs() < 0.05);
        let slow = run(&tone, 10.0, &[500], 8_000.0);
        // Power at `hz` over the last half second (a Goertzel sum).
        let at = |v: &[f32], hz: f32| {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (i, &y) in v[24_000..].iter().enumerate() {
                let w = f64::from(core::f32::consts::TAU * hz / SR) * i as f64;
                re += f64::from(y) * libm::cos(w);
                im += f64::from(y) * libm::sin(w);
            }
            re * re + im * im
        };
        // The 1.8 kHz alias (4.8 − 3) outweighs the 3 kHz image of it.
        assert!(at(&slow, 1_800.0) > 2.0 * at(&slow, 3_000.0));
        assert!(at(&fast, 1_800.0) < 1e-6 * at(&fast, 3_000.0));
    }

    #[test]
    fn silence_stays_silent() {
        assert!(
            run(&vec![0.0; 5_000], 0.4, &[300, 600], 6_000.0)
                .iter()
                .all(|&y| y == 0.0)
        );
    }
}
