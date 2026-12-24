//! A struck ringing filter: the tone of rims, claves and wood blocks.
//!
//! One pair of poles, kept as a point that turns around zero and closes in on
//! it. A strike pushes the point sideways, and the output is its height, so:
//!
//! - a hit starts from zero and one on a ringing filter adds to it, without a
//!   step in the wave;
//! - a new pitch or decay changes how the point moves and not where it is, so
//!   both may move while it rings.

use crate::math;

/// Highest pitch as a fraction of the sample rate.
const MAX_RATIO: f32 = 0.49;

/// The square of the level below which it is silent: −120 dB.
const SILENT: f32 = 1.0e-12;

/// A ringing filter. Silent and at pitch zero until it is set and struck.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ring {
    /// Along the strike, and the output across it.
    along: f32,
    across: f32,
    /// How far a sample turns the point, times what it leaves of its level.
    cos: f32,
    sin: f32,
}

impl Ring {
    /// Rings at `hz` and falls 60 dB in `seconds`. Three transcendentals: for
    /// a pitch that moves, once in a few samples is enough.
    pub fn set(&mut self, hz: f32, seconds: f32, sample_rate: f32) {
        let turn = math::TAU * (hz / sample_rate).clamp(0.0, MAX_RATIO);
        let left = math::pow(0.001, 1.0 / (seconds * sample_rate).max(1.0));
        self.cos = left * math::cos(turn);
        self.sin = left * math::sin(turn);
    }

    /// Strikes it: from silence it rings with a peak of about `level`, and one
    /// that rings takes the hit on top.
    pub fn strike(&mut self, level: f32) {
        self.along += level;
    }

    /// Stops at once.
    pub fn reset(&mut self) {
        (self.along, self.across) = (0.0, 0.0);
    }

    /// Whether it is at rest: until the next strike it gives zero.
    pub fn is_silent(&self) -> bool {
        self.along == 0.0 && self.across == 0.0
    }

    /// One sample.
    #[inline]
    pub fn tick(&mut self) -> f32 {
        let out = self.across;
        let along = self.along * self.cos - self.across * self.sin;
        let across = self.along * self.sin + self.across * self.cos;
        (self.along, self.across) = if along * along + across * across < SILENT {
            (0.0, 0.0)
        } else {
            (along, across)
        };
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    const SR: f32 = 48_000.0;

    fn struck(hz: f32, seconds: f32, sample_rate: f32) -> Ring {
        let mut ring = Ring::default();
        ring.set(hz, seconds, sample_rate);
        ring.strike(1.0);
        ring
    }

    fn level(ring: &Ring) -> f32 {
        20.0 * ring.along.hypot(ring.across).log10()
    }

    #[test]
    fn it_rings_at_its_pitch() {
        for sample_rate in [44_100.0, 48_000.0, 96_000.0] {
            for hz in [40.0, 455.0, 1_667.0, 2_500.0, 9_000.0] {
                let mut ring = struck(hz, 2.0, sample_rate);
                // Over a second: from the first rising zero to the last one.
                let mut rising = Vec::new();
                let mut last = ring.tick();
                for n in 1..sample_rate as usize {
                    let now = ring.tick();
                    if last < 0.0 && now >= 0.0 {
                        rising.push(n as f64 - f64::from(now) / f64::from(now - last));
                    }
                    last = now;
                }
                let span = rising[rising.len() - 1] - rising[0];
                let found = (rising.len() - 1) as f64 * f64::from(sample_rate) / span;
                let cents = 1_200.0 * (found / f64::from(hz)).log2();
                assert!(cents.abs() < 0.5, "{hz} Hz rings at {found}: {cents} cents");
            }
        }
    }

    #[test]
    fn it_falls_60_db_in_its_time_at_any_pitch_and_rate() {
        for sample_rate in [44_100.0, 48_000.0, 96_000.0] {
            for (hz, seconds) in [(56.0, 4.0), (455.0, 0.01), (2_500.0, 0.025), (9_000.0, 1.0)] {
                let mut ring = struck(hz, seconds, sample_rate);
                for _ in 0..(seconds * sample_rate).round() as usize {
                    ring.tick();
                }
                let level = level(&ring);
                assert!(
                    (level + 60.0).abs() < 0.2,
                    "{hz} Hz, {seconds} s: {level} dB"
                );
            }
        }
    }

    #[test]
    fn a_strike_never_steps_the_wave_and_adds_to_what_rings() {
        let mut ring = struck(200.0, 0.5, SR);
        assert_eq!(ring.tick(), 0.0, "from zero");
        let mut last = 0.0;
        let mut step = 0.0_f32;
        for n in 1..24_000 {
            if n % 1_777 == 0 {
                ring.strike(1.0);
            }
            let now = ring.tick();
            step = step.max((now - last).abs());
            last = now;
        }
        // The steepest a sine of 200 Hz gets, for the few hits that add up.
        let steepest = math::TAU * 200.0 / SR;
        assert!(step < 2.5 * steepest, "{step}, one alone {steepest}");
    }

    #[test]
    fn a_pitch_that_moves_keeps_its_level() {
        let mut ring = struck(4_000.0, 1.0, SR);
        for n in 0..4_800 {
            ring.set(4_000.0 - 0.8 * n as f32, 1.0, SR);
            ring.tick();
        }
        let level = level(&ring);
        assert!(
            (level + 6.0).abs() < 0.05,
            "a tenth of its time: {level} dB"
        );
    }

    #[test]
    fn it_comes_to_rest_and_stays_there() {
        let mut ring = struck(1_000.0, 0.1, SR);
        // Twice its time is −120 dB.
        for _ in 0..(0.201 * SR) as usize {
            ring.tick();
            assert!(ring.is_silent() || level(&ring) > -121.0);
        }
        assert!(ring.is_silent());
        assert_eq!(ring.tick().to_bits(), 0);
    }

    #[test]
    fn no_setting_makes_it_grow() {
        for hz in [-10.0, 0.0, 23_999.0, 1.0e9] {
            for seconds in [-1.0, 0.0, 1.0e-6, 60.0] {
                let mut ring = struck(hz, seconds, SR);
                let peak = (0..48_000).map(|_| ring.tick().abs()).fold(0.0, f32::max);
                assert!(peak <= 1.001, "{hz} Hz, {seconds} s: {peak}");
            }
        }
    }
}
