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

/// One side's filter: two complex modes.
#[derive(Clone, Copy, Debug, Default)]
struct Modes {
    pole: [Complex; 2],
    residue: [Complex; 2],
    /// `e^{pole}`: one sample of decay.
    step: [Complex; 2],
    state: [Complex; 2],
}

impl Modes {
    fn set(&mut self, modes: [(Complex, Complex); 2]) {
        for (i, (p, r)) in modes.into_iter().enumerate() {
            self.pole[i] = p;
            self.residue[i] = r;
            self.step[i] = p.exp();
        }
    }

    /// The filter output `t` samples on, with `u` held since now.
    fn read(&self, t: f64, u: f64) -> f64 {
        (0..2).map(|i| 2.0 * self.held(i, t, u).re).sum()
    }

    /// Mode `i`'s state `t` samples on, with `u` held since now.
    fn held(&self, i: usize, t: f64, u: f64) -> Complex {
        let decay = if t == 1.0 {
            self.step[i]
        } else {
            self.pole[i].scale(t).exp()
        };
        let charge = self.residue[i]
            .mul(decay.sub(Complex::new(1.0, 0.0)))
            .div(self.pole[i])
            .scale(u);
        let free = self.state[i].mul(decay);
        Complex::new(free.re + charge.re, free.im + charge.im)
    }

    /// Moves the states `t` samples on.
    fn advance(&mut self, t: f64) {
        for i in 0..2 {
            let decay = if t == 1.0 {
                self.step[i]
            } else {
                self.pole[i].scale(t).exp()
            };
            self.state[i] = self.state[i].mul(decay);
        }
    }
}

/// A bucket-brigade line and its filters. See the module docs.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bbd {
    input: Modes,
    output: Modes,
    /// The output filter's settled level: `H(0)` times the held output.
    level: f64,
    /// The held output (what the last tick read from the taps).
    held: f64,
    /// Samples from now to the next tick, `0..step`.
    next: f64,
    /// The next bucket to fill.
    write: usize,
}

impl Bbd {
    /// Sets both filters' cutoff. Call between samples; the states carry on.
    pub fn set_cutoff(&mut self, cutoff_hz: f32, sample_rate: f32) {
        // Both sides are exact at DC: `H(0) = −Σ r/p = 1`.
        let modes = butterworth(cutoff_hz, sample_rate);
        self.input.set(modes);
        self.output.set(modes);
    }

    /// Clears the filters and the tick phase (not the buckets).
    pub fn reset(&mut self) {
        self.input.state = [Complex::default(); 2];
        self.output.state = [Complex::default(); 2];
        (self.level, self.held, self.next, self.write) = (0.0, 0.0, 0.0, 0);
    }

    /// One audio sample. The line ticks every `period` samples (any
    /// positive value: several ticks a sample or one every few samples);
    /// the output is the sum of the taps, each `tap` buckets behind the
    /// input (`1..buckets.len()`), times `gain`.
    pub fn tick(
        &mut self,
        buckets: &mut [f32],
        x: f32,
        period: f64,
        taps: &[usize],
        gain: f32,
    ) -> f32 {
        let len = buckets.len();
        let u = f64::from(x);
        let mut at = 0.0;
        while self.next < 1.0 {
            // A tick: sample the input filter, shift the line, read the taps.
            let sampled = self.input.read(self.next, u) as f32;
            buckets[self.write] = if math::abs(sampled) < 1.0e-20 {
                0.0
            } else {
                sampled
            };
            let out: f32 = taps
                .iter()
                .map(|&tap| buckets[(self.write + len - tap) % len])
                .sum();
            self.write = (self.write + 1) % len;
            self.output.advance(self.next - at);
            at = self.next;
            let held = f64::from(out * gain);
            let delta = held - self.held;
            self.held = held;
            if delta != 0.0 {
                for i in 0..2 {
                    let kick = self.output.residue[i].div(self.output.pole[i]).scale(delta);
                    self.output.state[i] = Complex::new(
                        self.output.state[i].re + kick.re,
                        self.output.state[i].im + kick.im,
                    );
                }
                self.level += delta;
            }
            self.next += period;
        }
        self.next -= 1.0;
        self.output.advance(1.0 - at);
        for i in 0..2 {
            self.input.state[i] = self.input.held(i, 1.0, u);
        }
        let y = self.level + self.output.read(0.0, 0.0);
        if y.abs() < 1.0e-20 { 0.0 } else { y as f32 }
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
