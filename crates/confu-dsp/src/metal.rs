//! Metal: hats, cymbals and cowbells from a few square waves.
//!
//! Squares whose pitches share no simple ratio have hundreds of overtones
//! that never line up, and band-passes high above the pitches keep only
//! those: the way analog drum circuits make a cymbal. [`Squares`] is the
//! source, enough for a cowbell with one band-pass after it; [`Metal`] adds
//! the bands of a cymbal, and the drum gives each band a length of its own.
//!
//! The squares run free, so they never rest: a drum stops calling
//! [`Metal::tick`] once its envelopes are silent and calls
//! [`Metal::start`] before the next hit.

use crate::filter::Svf;
use crate::math;
use crate::noise::Rng;
use crate::osc::Lookahead;

/// The share of its cycle a square is high: a little under half, so the even
/// overtones are there too.
const DUTY: f64 = 0.48;
const HIGH: u32 = (DUTY * 4_294_967_296.0) as u32;
/// A square is ±1 around its mean.
const MEAN: f32 = (2.0 * DUTY - 1.0) as f32;

/// `N` band-limited square waves as one sum, each ±1. The edges of all go
/// through one [`Lookahead`], so another square costs its edges and little
/// else.
#[derive(Clone, Copy, Debug)]
pub struct Squares<const N: usize> {
    /// In parts of a turn; they wrap by themselves.
    phases: [u32; N],
    steps: [u32; N],
    lookahead: Lookahead,
}

impl<const N: usize> Default for Squares<N> {
    fn default() -> Self {
        Self {
            phases: [0; N],
            steps: [0; N],
            lookahead: Lookahead::new(),
        }
    }
}

impl<const N: usize> Squares<N> {
    /// Sets the pitches, each up to a quarter of the sample rate.
    pub fn set(&mut self, hz: &[f32; N], sample_rate: f32) {
        self.steps = hz.map(|hz| {
            let turns = f64::from(hz) / f64::from(sample_rate);
            (turns.clamp(0.0, 0.25) * 4_294_967_296.0) as u32
        });
    }

    /// Starts each somewhere in its cycle, as `seed` has it.
    pub fn start(&mut self, seed: u32) {
        let mut rng = Rng::new(seed);
        self.phases = core::array::from_fn(|_| rng.next_u32());
        self.lookahead.clear();
    }

    /// One sample, [`crate::osc::LATENCY`] samples late.
    #[inline]
    pub fn tick(&mut self) -> f32 {
        let mut sum = 0.0;
        for (phase, &step) in self.phases.iter_mut().zip(&self.steps) {
            let (now, wrapped) = phase.overflowing_add(step);
            if wrapped {
                self.lookahead.step(2.0, now as f32 / step as f32);
            }
            if (*phase < HIGH || wrapped) && now >= HIGH {
                self.lookahead.step(-2.0, (now - HIGH) as f32 / step as f32);
            }
            *phase = now;
            sum += if now < HIGH { 1.0 } else { -1.0 } - MEAN;
        }
        self.lookahead.push(sum)
    }
}

/// Six squares through three bands.
#[derive(Clone, Copy, Debug, Default)]
pub struct Metal {
    squares: Squares<6>,
    /// Around the first centre and the second.
    centres: [Svf; 2],
    /// What each band loses below it. The third is the upper part of the
    /// second.
    floors: [Svf; 3],
    gains: [f32; 3],
}

impl Metal {
    /// The pitches of the classic analog cymbal, in hertz. The last two alone
    /// are its cowbell.
    pub const PITCHES: [f32; 6] = [205.3, 304.4, 369.6, 522.7, 540.0, 800.0];
    /// The centres of its two band-passes, in hertz.
    pub const CENTRES: [f32; 2] = [3_440.0, 7_100.0];

    /// The band-passes, and the high-passes after them as parts of their
    /// centre with a resonance: read off the same circuit.
    const CENTRE_Q: f32 = 6.0;
    const FLOORS: [(f32, f32); 3] = [(0.727, 0.97), (1.245, 1.0), (1.479, 4.4)];
    /// Bring the bands to about −12, −11 and −9 dB.
    const GAINS: [f32; 3] = [0.152, 0.332, 0.273];
    /// What a filter near half the sample rate takes off each band, in dB
    /// over the square of its centre as a part of the rate, and the part from
    /// which on it is left at that.
    const SAG: [f32; 3] = [33.0, 57.0, 146.0];
    const SAG_TO: f32 = 0.2;

    /// Samples run before a hit, for the filters to forget how they started.
    const WARM: usize = 160;

    /// Sets the squares and the centres of the bands, in hertz.
    pub fn set(&mut self, pitches: &[f32; 6], centres: [f32; 2], sample_rate: f32) {
        self.squares.set(pitches, sample_rate);
        for (filter, hz) in self.centres.iter_mut().zip(centres) {
            filter.set(hz, Self::CENTRE_Q, sample_rate);
        }
        let of = [centres[0], centres[1], centres[1]];
        for ((filter, hz), (part, q)) in self.floors.iter_mut().zip(of).zip(Self::FLOORS) {
            filter.set(hz * part, q, sample_rate);
        }
        self.gains = core::array::from_fn(|i| {
            let part = (of[i] / sample_rate).clamp(0.0, Self::SAG_TO);
            Self::GAINS[i] * math::pow(10.0, 0.05 * Self::SAG[i] * part * part)
        });
    }

    /// Makes ready for a hit after rest, the squares where `seed` puts them:
    /// each seed is a slightly different stroke. Costs [`Self::WARM`] samples.
    pub fn start(&mut self, seed: u32) {
        self.squares.start(seed);
        self.centres.iter_mut().for_each(Svf::reset);
        self.floors.iter_mut().for_each(Svf::reset);
        for _ in 0..Self::WARM {
            self.tick();
        }
    }

    /// One sample of each band, from the lowest up.
    #[inline]
    pub fn tick(&mut self) -> [f32; 3] {
        let x = self.squares.tick();
        let [low, high] = [0, 1].map(|i| self.centres[i].process(x).band);
        let bands = [low, high, high];
        core::array::from_fn(|i| self.gains[i] * self.floors[i].process(bands[i]).high)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osc::LATENCY;
    use std::vec::Vec;

    const SR: f32 = 48_000.0;

    /// The level of `hz` in a second of `x`, as the peak of its sine.
    fn level(x: &[f32], hz: f64) -> f64 {
        let turn = core::f64::consts::TAU * hz / x.len() as f64;
        let twice = 2.0 * turn.cos();
        let (mut a, mut b) = (0.0, 0.0);
        for &x in x {
            (a, b) = (f64::from(x) + twice * a - b, a);
        }
        2.0 * (a * a + b * b - twice * a * b).max(0.0).sqrt() / x.len() as f64
    }

    fn metal(seed: u32) -> Metal {
        let mut metal = Metal::default();
        metal.set(&Metal::PITCHES, Metal::CENTRES, SR);
        metal.start(seed);
        metal
    }

    fn rms(x: &[f32]) -> f32 {
        let power = x.iter().map(|x| f64::from(x * x)).sum::<f64>() / x.len() as f64;
        10.0 * power.log10() as f32
    }

    #[test]
    fn a_square_has_its_overtones_and_next_to_no_aliases() {
        let hz = 997.0;
        let mut square = Squares::<1>::default();
        square.set(&[hz], SR);
        square.start(3);
        let x: Vec<f32> = (0..48_000 + LATENCY).map(|_| square.tick()).collect();
        let x = &x[LATENCY..];
        let hz = f64::from(hz);
        // Up to 17 kHz; above, the table of the step rounds them off.
        for k in 1..=17 {
            let k = f64::from(k);
            let wanted = 4.0 / core::f64::consts::PI / k
                * (core::f64::consts::PI * k * f64::from(HIGH) / 4_294_967_296.0)
                    .sin()
                    .abs();
            let found = level(x, k * hz);
            assert!((found - wanted).abs() < 0.001, "{k}: {found}, not {wanted}");
        }
        // Every overtone past half the rate would come back between them.
        let mut worst = 0.0_f64;
        for k in 25..200 {
            let folded = (f64::from(k) * hz + 24_000.0).rem_euclid(48_000.0) - 24_000.0;
            if folded.abs() < 20_000.0 {
                worst = worst.max(level(x, folded.abs()));
            }
        }
        let worst = 20.0 * worst.log10();
        assert!(worst < -80.0, "{worst} dB");
    }

    #[test]
    fn six_squares_are_each_at_their_pitch() {
        let pitches = [205.0, 304.0, 370.0, 523.0, 541.0, 800.0];
        let mut squares = Squares::default();
        squares.set(&pitches, SR);
        squares.start(9);
        let x: Vec<f32> = (0..48_000 + LATENCY).map(|_| squares.tick()).collect();
        for hz in pitches {
            let found = level(&x[LATENCY..], f64::from(hz));
            assert!((found - 1.27).abs() < 0.02, "{hz} Hz: {found}");
        }
        let mean = x.iter().sum::<f32>() / x.len() as f32;
        assert!(mean.abs() < 1.0e-3, "{mean}");
    }

    #[test]
    fn the_bands_are_as_loud_at_every_rate_and_each_lies_above_the_one_before() {
        let centres = [3_500.0_f32, 7_300.0, 9_300.0];
        for sr in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            let mut metal = Metal::default();
            metal.set(&Metal::PITCHES, Metal::CENTRES, sr);
            metal.start(1);
            let out: Vec<[f32; 3]> = (0..2 * sr as usize).map(|_| metal.tick()).collect();
            for (i, wanted) in [-11.8, -10.8, -8.9].into_iter().enumerate() {
                let band: Vec<f32> = out.iter().map(|b| b[i]).collect();
                let loud = rms(&band);
                assert!((loud - wanted).abs() < 0.5, "{sr}, {i}: {loud} dB");
                let peak = band.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
                assert!(peak < 2.3, "{sr}, {i}: {peak}");
                if sr == SR {
                    let turns = band.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0);
                    let found = turns.count() as f32 / 2.0;
                    let near = (found / centres[i] - 1.0).abs() < 0.1;
                    assert!(near, "{i}: about {found} Hz");
                }
            }
        }
    }

    #[test]
    fn a_hit_is_its_seed_and_full_from_its_first_sample() {
        let hit = |seed| {
            let mut metal = metal(seed);
            (0..480).map(|_| metal.tick()).collect::<Vec<_>>()
        };
        assert_eq!(hit(1), hit(1));
        assert_ne!(hit(1), hit(2));
        // What played before leaves no trace.
        let mut used = metal(5);
        (0..1_000).for_each(|_| _ = used.tick());
        used.start(1);
        assert!(hit(1).iter().all(|x| *x == used.tick()));
        for seed in 0..50 {
            let first: Vec<f32> = hit(seed).iter().map(|b| b.iter().sum()).collect();
            let loud = rms(&first);
            assert!((-14.0..-2.0).contains(&loud), "{seed}: {loud} dB");
        }
    }

    #[test]
    fn any_pitch_stays_bounded() {
        for hz in [-5.0, 0.0, 20.0, 11_999.0, 1.0e9] {
            let mut metal = Metal::default();
            metal.set(&[hz; 6], [hz, 2.0 * hz], SR);
            metal.start(1);
            let loud = (0..48_000).flat_map(|_| metal.tick()).fold(0.0, f32::max);
            assert!(loud < 100.0, "{hz} Hz: {loud}");
        }
    }
}
