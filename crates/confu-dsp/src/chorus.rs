//! A stereo bucket-brigade chorus, the kind built into polysynths: one
//! mono input, two clocked delay lines whose delays an LFO sweeps in
//! antiphase, each output the dry signal plus one line.
//!
//! The modes follow published measurements of that circuit family:
//!
//! | Mode | LFO | Delay sweep | Outputs |
//! |---|---|---|---|
//! | I | 0.513 Hz triangle | 1.66–5.35 ms | antiphase |
//! | II | 0.863 Hz triangle | 1.66–5.35 ms | antiphase |
//! | I+II | 9.75 Hz sine | 3.3–3.7 ms | in phase (a vibrato) |
//!
//! Each line is a 256-stage device. Two half-stages move per clock cycle,
//! so it is a [`Bbd`] of 128 buckets clocked at `128 / delay`: 24–77 kHz
//! over the I/II sweep, which is where the circuit's slight grit comes
//! from. Both lines' filters sit at 9 kHz, under the slowest clock's
//! Nyquist. The lines add a seeded hiss about 87 dB below full scale
//! while the instrument sounds; the owner of the chorus switches it off
//! once the tail has passed, so silence stays exactly silent.

use crate::{bbd::Bbd, math, noise::WhiteNoise};

/// Buckets per line: a 256-stage device moves two half-stages per clock.
const BUCKETS: usize = 128;
/// The lines' anti-aliasing and reconstruction filters.
const FILTER_HZ: f32 = 9_000.0;
/// Wet level relative to dry (−1.62 dB), and the gain that keeps a low
/// note at the dry level when the chorus is on.
const WET: f32 = 0.83;
const NORMALISE: f32 = 1.0 / (1.0 + WET);
/// Hiss into each line, as a white-noise amplitude.
const HISS: f32 = 1.0e-4;

/// Chorus mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Dry, both outputs equal to the input.
    Off,
    /// Slow and wide.
    One,
    /// Faster and wide.
    Two,
    /// Both buttons: a fast, shallow vibrato in both channels.
    Both,
}

impl Mode {
    /// From a param index `0..=3`.
    pub fn from_index(i: f32) -> Self {
        match libm::roundf(i) as i32 {
            1 => Self::One,
            2 => Self::Two,
            3 => Self::Both,
            _ => Self::Off,
        }
    }

    /// `(LFO Hz, shortest delay ms, longest delay ms, sine LFO, antiphase)`.
    pub const fn spec(self) -> (f64, f32, f32, bool, bool) {
        match self {
            Self::Off => (0.0, 0.0, 0.0, false, false),
            Self::One => (0.513, 1.66, 5.35, false, true),
            Self::Two => (0.863, 1.66, 5.35, false, true),
            Self::Both => (9.75, 3.3, 3.7, true, false),
        }
    }

    /// Left and right delay times at a normalized LFO phase.
    pub fn delays_at(self, phase: f32) -> [f32; 2] {
        let (_, short, long, sine, antiphase) = self.spec();
        let lfo = if sine {
            math::sin(core::f32::consts::TAU * phase)
        } else {
            1.0 - 4.0 * (phase - 0.5).abs()
        };
        let (mid, half) = (0.5 * (short + long), 0.5 * (long - short));
        [
            mid + half * lfo,
            if antiphase {
                mid - half * lfo
            } else {
                mid + half * lfo
            },
        ]
    }
}

/// The chorus. Owns its buckets (fixed arrays: no allocation).
#[derive(Clone, Debug)]
pub struct Chorus {
    lines: [Bbd; 2],
    buckets: [[f32; BUCKETS + 1]; 2],
    noise: WhiteNoise,
    /// LFO phase in cycles.
    phase: f64,
    mode: Mode,
    sample_rate: f32,
    /// The delays of the last sample, in ms: what a display or a test reads.
    delays: [f32; 2],
}

impl Default for Chorus {
    fn default() -> Self {
        Self::new(48_000.0)
    }
}

impl Chorus {
    /// A cleared chorus, off.
    pub fn new(sample_rate: f32) -> Self {
        let mut c = Self {
            lines: [Bbd::default(); 2],
            buckets: [[0.0; BUCKETS + 1]; 2],
            noise: WhiteNoise::new(0x6368_6f72),
            phase: 0.0,
            mode: Mode::Off,
            sample_rate,
            delays: [0.0; 2],
        };
        c.set_sample_rate(sample_rate);
        c
    }

    /// Sets the sample rate (and the lines' filters).
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        for line in &mut self.lines {
            line.set_cutoff(FILTER_HZ, sample_rate);
        }
    }

    /// Selects a mode. The LFO and the lines carry on, so a change never
    /// clicks beyond the dry/wet step itself.
    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
    }

    /// The current mode.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The left and right delays of the last sample, in ms.
    pub fn delays_ms(&self) -> [f32; 2] {
        self.delays
    }

    /// Clears the lines, the LFO and the noise seed.
    pub fn reset(&mut self) {
        for line in &mut self.lines {
            line.reset();
        }
        self.buckets = [[0.0; BUCKETS + 1]; 2];
        self.noise = WhiteNoise::new(0x6368_6f72);
        self.phase = 0.0;
        self.delays = [0.0; 2];
    }

    /// One sample in, `(left, right)` out. `hiss` adds the lines' noise
    /// (on while the instrument sounds).
    #[inline]
    pub fn tick(&mut self, x: f32, hiss: bool) -> (f32, f32) {
        let (rate, ..) = self.mode.spec();
        if self.mode == Mode::Off {
            return (x, x);
        }
        self.phase += rate / f64::from(self.sample_rate);
        self.phase -= libm::floor(self.phase);
        self.delays = self.mode.delays_at(self.phase as f32);
        let mut out = [0.0f32; 2];
        for (i, y) in out.iter_mut().enumerate() {
            let noise = if hiss { HISS * self.noise.tick() } else { 0.0 };
            let period =
                f64::from(self.delays[i]) * 0.001 * f64::from(self.sample_rate) / BUCKETS as f64;
            let wet = self.lines[i].tick(&mut self.buckets[i], x + noise, period, &[BUCKETS], 1.0);
            *y = NORMALISE * (x + WET * wet);
        }
        (out[0], out[1])
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    const SR: f32 = 48_000.0;

    fn sine(f: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| libm::sinf(core::f32::consts::TAU * f * i as f32 / SR))
            .collect()
    }

    fn rms(x: &[f32]) -> f32 {
        libm::sqrtf(x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32)
    }

    #[test]
    fn modes_sweep_their_delays_at_their_rates_in_antiphase() {
        for mode in [Mode::One, Mode::Two, Mode::Both] {
            let (rate, short, long, _, antiphase) = mode.spec();
            let mut c = Chorus::new(SR);
            c.set_mode(mode);
            let n = (SR as f64 * 4.0 / rate) as usize; // four cycles
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            let mid = 0.5 * (short + long);
            let mut crossings = Vec::new();
            let mut prev = mid;
            for i in 0..n {
                c.tick(0.0, false);
                let [l, r] = c.delays_ms();
                lo = lo.min(l);
                hi = hi.max(l);
                if antiphase {
                    assert!((l + r - (short + long)).abs() < 1.0e-4, "antiphase");
                } else {
                    assert_eq!(l, r, "in phase");
                }
                if prev < mid && l >= mid {
                    crossings.push(i);
                }
                prev = l;
            }
            assert!(
                (lo - short).abs() < 0.01 && (hi - long).abs() < 0.01,
                "{mode:?}: {lo}..{hi}"
            );
            let span = (crossings[crossings.len() - 1] - crossings[0]) as f64;
            let hz = (crossings.len() - 1) as f64 * f64::from(SR) / span;
            assert!((hz / rate - 1.0).abs() < 1.0e-3, "{mode:?}: {hz} Hz");
        }
    }

    #[test]
    fn the_wet_path_delays_a_click_by_the_reported_time() {
        let mut c = Chorus::new(SR);
        c.set_mode(Mode::Both);
        // Settle, then click and find where the left wet arrives.
        for _ in 0..4_800 {
            c.tick(0.0, false);
        }
        let expected = c.delays_ms()[0];
        let mut out = Vec::new();
        for i in 0..960 {
            let (l, _) = c.tick(if i == 0 { 1.0 } else { 0.0 }, false);
            // Remove the dry click.
            out.push(if i == 0 { l - NORMALISE } else { l });
        }
        let peak = out
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .unwrap()
            .0;
        let ms = peak as f32 * 1_000.0 / SR;
        // The reconstruction filter adds a fraction of a millisecond.
        assert!(
            ms > expected && ms < expected + 0.25,
            "{ms} ms vs {expected} ms"
        );
    }

    #[test]
    fn off_is_an_exact_passthrough() {
        let mut c = Chorus::new(SR);
        for x in sine(440.0, 1_000) {
            assert_eq!(c.tick(x, true), (x, x));
        }
    }

    #[test]
    fn the_hiss_floor_sits_below_minus_80_dbfs_and_is_off_on_request() {
        let mut c = Chorus::new(SR);
        c.set_mode(Mode::One);
        let n = SR as usize;
        let hiss: Vec<f32> = (0..n).map(|_| c.tick(0.0, true).0).collect();
        let db = math::gain_to_db(rms(&hiss[4_800..]));
        assert!(db < -80.0 && db > -100.0, "{db} dBFS");
        let mut quiet = Chorus::new(SR);
        quiet.set_mode(Mode::One);
        assert!((0..n).all(|_| quiet.tick(0.0, false) == (0.0, 0.0)));
    }

    #[test]
    fn summing_to_mono_costs_little_against_the_stereo_channels() {
        // A sine through any chorus combs as the delay sweeps; that is in
        // each channel already. Mono compatibility is what summing L and R
        // loses on top of it.
        for mode in [Mode::One, Mode::Two, Mode::Both] {
            for f in [220.0, 1_000.0, 3_000.0] {
                let mut c = Chorus::new(SR);
                c.set_mode(mode);
                let x = sine(f, 4 * SR as usize);
                let (mut l, mut r, mut sum) = (Vec::new(), Vec::new(), Vec::new());
                for &s in &x {
                    let (a, b) = c.tick(s, false);
                    l.push(a);
                    r.push(b);
                    sum.push(0.5 * (a + b));
                }
                let k = 4_800;
                let channels = libm::sqrtf(0.5 * (rms(&l[k..]).powi(2) + rms(&r[k..]).powi(2)));
                let loss = math::gain_to_db(rms(&sum[k..]) / channels);
                assert!(loss > -3.0, "{mode:?} {f} Hz: mono sum {loss} dB");
            }
        }
    }
}
