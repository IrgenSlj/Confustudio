//! Four-pole diode ladder low-pass, solved without a unit delay.
//!
//! In a transistor ladder each stage is buffered, so the four poles coincide.
//! In a diode ladder they are not: each capacitor node is joined to its
//! neighbours through a diode pair's small-signal conductance, so every stage
//! loads the one before it. The linear model is the coupled RC ladder
//!
//! ```text
//! v1' = ωc·(u − 2·v1 + v2)
//! v2' = ωc·(v1 − 2·v2 + v3)
//! v3' = ωc·(v2 − 2·v3 + v4)
//! v4' = ωc·(v3 − v4)            y = v4,  u = tanh(x − k·HP(v4))
//! ```
//!
//! Its poles spread out, so the slope near cutoff is gentle and steepens far
//! above it, and the feedback needed to self-oscillate is ≈18.4 rather than
//! the transistor ladder's 4. The feedback passes a fixed one-pole high-pass
//! ([`DiodeLadder::FEEDBACK_HP_HZ`]), as in the classic acid bass circuit:
//! at full resonance a 40 Hz fundamental loses about 15 dB instead of the 26 dB
//! an unfiltered loop takes, and resonance fades as the cutoff falls toward
//! that corner.
//!
//! The system is discretized with the trapezoidal rule on the capacitor
//! voltages (`ωc` pre-warped), so the small-signal response equals the analog
//! one at the warped frequency, and the state stays meaningful under fast
//! cutoff modulation. The loop is solved for the linear part and the `tanh`
//! bounds what enters the ladder, as in [`crate::filter::Ladder`]. `cutoff`
//! names the frequency where full resonance rings, not the −3 dB point.

use crate::math;

/// The normalized ladder matrix `A₀` (`v' = ωc·(A₀·v + b·u)`, `b = e₁`).
const A0: [[f64; 4]; 4] = [
    [-2.0, 1.0, 0.0, 0.0],
    [1.0, -2.0, 1.0, 0.0],
    [0.0, 1.0, -2.0, 1.0],
    [0.0, 0.0, 1.0, -1.0],
];

/// Frequency of the open loop's −180° point, in units of `ωc`: where the
/// closed loop resonates. `cutoff` maps here.
const RESONANT_W: f64 = 1.195_228_609_334;

/// Zero below 1e-20, so silence settles to exact zero (no denormals).
#[inline]
fn flush(x: f32) -> f32 {
    if math::abs(x) < 1.0e-20 { 0.0 } else { x }
}

/// Four-pole diode ladder low-pass with a high-passed resonance loop.
#[derive(Clone, Copy, Debug)]
pub struct DiodeLadder {
    /// `M⁻¹·P`: carries the state across a sample.
    q: [[f32; 4]; 4],
    /// `M⁻¹·g·b`: how one input sample enters the state.
    r: [f32; 4],
    v: [f32; 4],
    u: f32,
    k: f32,
    /// Feedback high-pass: TPT one-pole gain `G` and state.
    hp_g: f32,
    hp_s: f32,
}

impl Default for DiodeLadder {
    fn default() -> Self {
        let mut f = Self {
            q: [[0.0; 4]; 4],
            r: [0.0; 4],
            v: [0.0; 4],
            u: 0.0,
            k: 0.0,
            hp_g: 0.0,
            hp_s: 0.0,
        };
        f.set(1_000.0, 0.0, 48_000.0);
        f
    }
}

impl DiodeLadder {
    /// Loop gain at which the linear ladder (without the high-pass)
    /// self-oscillates: `1 / |H(j·RESONANT_W)|`.
    pub const CRITICAL_FEEDBACK: f32 = 18.387_755;

    /// Feedback at resonance 1: just at the edge, so the top of the range
    /// whistles and the `tanh` holds it.
    pub const MAX_FEEDBACK: f32 = Self::CRITICAL_FEEDBACK;

    /// Corner of the high-pass in the resonance loop, in Hz.
    pub const FEEDBACK_HP_HZ: f32 = 150.0;

    /// Sets cutoff (the resonant frequency, clamped below Nyquist) and
    /// resonance (`0..=1`). Inverts a 4×4 matrix: call it at control rate.
    #[allow(clippy::needless_range_loop)] // matrix algebra reads best indexed
    pub fn set(&mut self, cutoff_hz: f32, resonance: f32, sample_rate: f32) {
        let fs = f64::from(sample_rate);
        let fc = f64::from(cutoff_hz) / RESONANT_W;
        let ratio = (fc / fs).clamp(1.0e-5, 0.45);
        let g = libm::tan(core::f64::consts::PI * ratio);
        // Trapezoid: (I − g·A₀)·v⁺ = (I + g·A₀)·v + g·b·(u + u⁺).
        let mut m = [[0.0f64; 4]; 4];
        let mut p = [[0.0f64; 4]; 4];
        for i in 0..4 {
            for j in 0..4 {
                let eye = if i == j { 1.0 } else { 0.0 };
                m[i][j] = eye - g * A0[i][j];
                p[i][j] = eye + g * A0[i][j];
            }
        }
        let inv = invert(m);
        for i in 0..4 {
            for j in 0..4 {
                self.q[i][j] = (0..4).map(|n| inv[i][n] * p[n][j]).sum::<f64>() as f32;
            }
            self.r[i] = (inv[i][0] * g) as f32;
        }
        self.k = resonance.clamp(0.0, 1.0) * Self::MAX_FEEDBACK;
        let gh = libm::tan(
            core::f64::consts::PI * (f64::from(Self::FEEDBACK_HP_HZ) / fs).clamp(1.0e-5, 0.45),
        );
        self.hp_g = (gh / (1.0 + gh)) as f32;
    }

    /// Clears the state.
    pub fn reset(&mut self) {
        self.v = [0.0; 4];
        self.u = 0.0;
        self.hp_s = 0.0;
    }

    /// Processes one sample.
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        // Everything known before this sample's input: w = Q·v + r·u.
        let mut w = [0.0f32; 4];
        for (i, wi) in w.iter_mut().enumerate() {
            *wi = self.q[i][0] * self.v[0]
                + self.q[i][1] * self.v[1]
                + self.q[i][2] * self.v[2]
                + self.q[i][3] * self.v[3]
                + self.r[i] * self.u;
        }
        // v4⁺ = w4 + r4·u⁺; the high-pass is a·v4⁺ − a·s with a = 1 − G.
        let a = 1.0 - self.hp_g;
        let fed_known = a * (w[3] - self.hp_s);
        let fed_gain = a * self.r[3];
        let u_linear = (x - self.k * fed_known) / (1.0 + self.k * fed_gain);
        let y4_linear = w[3] + self.r[3] * u_linear;
        let u = math::tanh(x - self.k * a * (y4_linear - self.hp_s));
        for (v, (wi, ri)) in self.v.iter_mut().zip(w.iter().zip(self.r)) {
            *v = flush(wi + ri * u);
        }
        self.u = u;
        // Advance the high-pass on the ladder's actual output.
        let hv = (self.v[3] - self.hp_s) * self.hp_g;
        self.hp_s = flush(self.hp_s + 2.0 * hv);
        self.v[3]
    }

    /// Small-signal gain in dB at `freq_hz`: the exact linear response of
    /// [`DiodeLadder::tick`] (the analog closed loop at warped frequencies).
    /// This is the curve a filter display draws and the tests check.
    pub fn response_db(cutoff_hz: f32, resonance: f32, freq_hz: f32, sample_rate: f32) -> f32 {
        let fs = f64::from(sample_rate);
        let warp = |f: f64| libm::tan(core::f64::consts::PI * (f / fs).clamp(1.0e-5, 0.45));
        let wf = warp(f64::from(freq_hz));
        let w = wf / warp(f64::from(cutoff_hz) / RESONANT_W);
        let wh = wf / warp(f64::from(Self::FEEDBACK_HP_HZ));
        let open = ladder_response(w);
        // High-pass: jw / (1 + jw).
        let hp = C::new(0.0, wh).div(C::new(1.0, wh));
        let k = f64::from(resonance.clamp(0.0, 1.0) * Self::MAX_FEEDBACK);
        let closed = open.div(C::new(1.0, 0.0).add(hp.mul(open).scale(k)));
        (10.0 * libm::log10(closed.norm2().max(1.0e-30))) as f32
    }
}

/// Inverse of a well-conditioned 4×4 matrix (Gauss–Jordan, partial pivot).
#[allow(clippy::needless_range_loop)] // matrix algebra reads best indexed
fn invert(mut m: [[f64; 4]; 4]) -> [[f64; 4]; 4] {
    let mut inv = [[0.0; 4]; 4];
    for (i, row) in inv.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for c in 0..4 {
        let p = (c..4)
            .max_by(|&a, &b| libm::fabs(m[a][c]).total_cmp(&libm::fabs(m[b][c])))
            .unwrap_or(c);
        m.swap(c, p);
        inv.swap(c, p);
        let d = m[c][c];
        for j in 0..4 {
            m[c][j] /= d;
            inv[c][j] /= d;
        }
        for r in 0..4 {
            if r != c {
                let f = m[r][c];
                for j in 0..4 {
                    m[r][j] -= f * m[c][j];
                    inv[r][j] -= f * inv[c][j];
                }
            }
        }
    }
    inv
}

/// A minimal complex number for the response calculation.
#[derive(Clone, Copy)]
struct C {
    re: f64,
    im: f64,
}

impl C {
    const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }
    fn add(self, o: Self) -> Self {
        Self::new(self.re + o.re, self.im + o.im)
    }
    fn sub(self, o: Self) -> Self {
        Self::new(self.re - o.re, self.im - o.im)
    }
    fn mul(self, o: Self) -> Self {
        Self::new(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }
    fn scale(self, k: f64) -> Self {
        Self::new(self.re * k, self.im * k)
    }
    fn norm2(self) -> f64 {
        self.re * self.re + self.im * self.im
    }
    fn div(self, o: Self) -> Self {
        let d = o.norm2();
        Self::new(
            (self.re * o.re + self.im * o.im) / d,
            (self.im * o.re - self.re * o.im) / d,
        )
    }
}

/// `v4 / u` of the open ladder at normalized frequency `w`: solves
/// `(j·w·I − A₀)·v = e₁` for the tridiagonal system (Thomas algorithm).
fn ladder_response(w: f64) -> C {
    let jw = C::new(0.0, w);
    // Diagonal, sub- and super-diagonal of (jw·I − A₀).
    let diag = [
        jw.add(C::new(2.0, 0.0)),
        jw.add(C::new(2.0, 0.0)),
        jw.add(C::new(2.0, 0.0)),
        jw.add(C::new(1.0, 0.0)),
    ];
    let off = C::new(-1.0, 0.0);
    let mut c = [C::new(0.0, 0.0); 4];
    let mut d = [C::new(0.0, 0.0); 4];
    c[0] = off.div(diag[0]);
    d[0] = C::new(1.0, 0.0).div(diag[0]);
    for i in 1..4 {
        let den = diag[i].sub(off.mul(c[i - 1]));
        c[i] = off.div(den);
        d[i] = C::new(0.0, 0.0).sub(off.mul(d[i - 1])).div(den);
    }
    // Back substitution only needs the last unknown.
    d[3]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    const SR: f32 = 96_000.0;

    /// Measured small-signal gain at `f`: a tiny sine (the `tanh` is linear
    /// there), settled, then correlated over whole periods.
    fn measured_db(cutoff: f32, resonance: f32, f: f32) -> f32 {
        let mut d = DiodeLadder::default();
        d.set(cutoff, resonance, SR);
        let amp = 1.0e-4f64;
        let w = 2.0 * core::f64::consts::PI * f64::from(f) / f64::from(SR);
        let settle = (SR as usize) * 2;
        let periods = (f64::from(f) * 0.5).ceil();
        let n = (periods * f64::from(SR) / f64::from(f)).round() as usize;
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for i in 0..settle + n {
            let y = f64::from(d.tick((amp * libm::sin(w * i as f64)) as f32));
            if i >= settle {
                re += y * libm::sin(w * i as f64);
                im += y * libm::cos(w * i as f64);
            }
        }
        let gain = 2.0 * libm::sqrt(re * re + im * im) / (n as f64 * amp);
        (20.0 * libm::log10(gain)) as f32
    }

    #[test]
    fn critical_feedback_matches_the_ladder() {
        // At the resonant frequency the open ladder is real and negative.
        let h = ladder_response(RESONANT_W);
        assert!(libm::fabs(h.im) < 1.0e-5 * libm::fabs(h.re), "{}", h.im);
        assert!(h.re < 0.0);
        let k = 1.0 / libm::sqrt(h.norm2());
        assert!(
            (k as f32 - DiodeLadder::CRITICAL_FEEDBACK).abs() < 1.0e-3,
            "{k}"
        );
        // DC passes at unity; the slope steepens: −22.5 dB one ωc above.
        assert!((libm::sqrt(ladder_response(1.0e-9).norm2()) - 1.0).abs() < 1.0e-9);
        let db = 10.0 * libm::log10(ladder_response(1.0).norm2());
        assert!((db + 22.504).abs() < 0.01, "{db}");
    }

    #[test]
    fn small_signal_response_matches_the_analog_model() {
        for (cutoff, res) in [(500.0, 0.0), (1_200.0, 0.5), (800.0, 0.8)] {
            for f in [60.0, 250.0, 700.0, 1_000.0, 1_500.0, 4_000.0] {
                let want = DiodeLadder::response_db(cutoff, res, f, SR);
                let got = measured_db(cutoff, res, f);
                if want > -70.0 {
                    assert!(
                        (got - want).abs() < 0.1,
                        "fc {cutoff} res {res} f {f}: {got} vs {want}"
                    );
                }
            }
        }
    }

    #[test]
    fn full_resonance_peaks_at_the_cutoff_and_keeps_the_bass() {
        let fc = 1_000.0;
        let peak = (500..2_000)
            .step_by(5)
            .map(|f| (f, DiodeLadder::response_db(fc, 0.95, f as f32, SR)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        assert!((peak.0 as f32 - fc).abs() < 60.0, "peak at {}", peak.0);
        // The high-passed loop costs low notes far less than 1 / (1 + k).
        let bass = DiodeLadder::response_db(fc, 1.0, 40.0, SR);
        let unfiltered = -20.0 * (1.0 + DiodeLadder::MAX_FEEDBACK).log10();
        assert!(bass > unfiltered + 10.0, "bass {bass} vs {unfiltered}");
    }

    #[test]
    fn self_oscillation_is_bounded_and_silence_settles_to_zero() {
        let mut d = DiodeLadder::default();
        d.set(1_000.0, 1.0, SR);
        let mut out = Vec::new();
        out.push(d.tick(0.5));
        for _ in 0..SR as usize {
            out.push(d.tick(0.0));
        }
        assert!(out.iter().all(|y| y.is_finite() && y.abs() <= 1.0));
        // Hard modulation: cutoff and resonance jump every 16 samples.
        let mut rng = 0x1234_5678u32;
        for i in 0..SR as usize {
            if i % 16 == 0 {
                rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let a = (rng >> 8) as f32 / (1u32 << 24) as f32;
                d.set(30.0 + a * 20_000.0, a, SR);
            }
            let y = d.tick(if i % 200 < 100 { 1.0 } else { -1.0 });
            assert!(y.is_finite() && y.abs() <= 1.5, "{y}");
        }
        d.set(500.0, 0.0, SR);
        for _ in 0..SR as usize * 4 {
            d.tick(0.0);
        }
        assert_eq!(d.tick(0.0), 0.0);
    }
}
