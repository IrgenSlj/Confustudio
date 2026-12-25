//! Effects made by movement: a phaser and a flanger. Each gives only its own
//! sound; added to the dry one it cuts the notches. Where the sweep stands is
//! the caller's, from 0 at the bottom to 1.

use crate::{interp, math};

/// Lets a decaying state reach zero.
#[inline]
fn settle(x: f32) -> f32 {
    if math::abs(x) < 1.0e-20 { 0.0 } else { x }
}

/// Four all-pass stages in a row, fed back.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Phaser {
    stages: [f32; 4],
    last: f32,
}

impl Phaser {
    const LOW_HZ: f32 = 180.0;
    const HIGH_HZ: f32 = 3_600.0;
    const FEEDBACK: f32 = 0.3;

    /// One sample, with the stages' corner at `sweep`.
    #[inline]
    pub fn tick(&mut self, x: f32, sweep: f32, sample_rate: f32) -> f32 {
        // The square spends its time low, where an ear hears the steps.
        let hz = Self::LOW_HZ + (Self::HIGH_HZ - Self::LOW_HZ) * sweep * sweep;
        let t = core::f32::consts::PI * hz / sample_rate;
        let a = (1.0 - t) / (1.0 + t);
        let mut y = x + Self::FEEDBACK * self.last;
        for z in &mut self.stages {
            let out = *z - a * y;
            *z = settle(y + a * out);
            y = out;
        }
        self.last = settle(y);
        // As loud as the dry sound where it cancels it.
        y * (1.0 + Self::FEEDBACK)
    }

    /// Whether silence in gives silence out.
    pub fn is_silent(&self) -> bool {
        *self == Self::default()
    }
}

/// A short delay that moves, fed back.
#[derive(Clone, Debug)]
pub struct Flanger {
    line: [f32; Self::ROOM],
    write: usize,
    /// Frames of silence written in a row.
    still: usize,
}

impl Default for Flanger {
    fn default() -> Self {
        Self {
            line: [0.0; Self::ROOM],
            write: 0,
            still: Self::ROOM,
        }
    }
}

impl Flanger {
    /// The longest delay at 192 kHz.
    const ROOM: usize = 1_156;
    const SHORT_MS: f32 = 0.4;
    const LONG_MS: f32 = 6.0;
    const FEEDBACK: f32 = 0.35;

    /// One sample, with the delay at `sweep`.
    #[inline]
    pub fn tick(&mut self, x: f32, sweep: f32, sample_rate: f32) -> f32 {
        let ms = Self::SHORT_MS + (Self::LONG_MS - Self::SHORT_MS) * sweep * sweep;
        let wet = interp::read_delay(
            &self.line,
            self.write,
            (ms * 0.001 * sample_rate).clamp(2.0, 1_153.0),
        );
        let new = settle(x + Self::FEEDBACK * wet);
        self.line[self.write] = new;
        self.write = (self.write + 1) % Self::ROOM;
        self.still = if new == 0.0 { self.still + 1 } else { 0 };
        wet * (1.0 + Self::FEEDBACK)
    }

    /// Whether silence in gives silence out.
    pub fn is_silent(&self) -> bool {
        self.still >= Self::ROOM
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    /// The loudness of `hz` with the effect's sound added to it, over the dry.
    fn gain(hz: f32, mut effect: impl FnMut(f32) -> f32) -> f32 {
        let (mut dry, mut all) = (0.0, 0.0);
        for i in 0..24_000 {
            let x = math::sin(core::f32::consts::TAU * hz * i as f32 / RATE);
            let y = x + effect(x);
            if i > 4_800 {
                dry += x * x;
                all += y * y;
            }
        }
        10.0 * math::log10(all / dry)
    }

    /// The deepest notch from 100 Hz up, in steps of a twelfth.
    fn notch(effect: impl Fn(f32) -> f32) -> f32 {
        let gains = (0..60).map(|i| effect(100.0 * math::pow(2.0, i as f32 / 12.0)));
        gains.fold(0.0, f32::min)
    }

    #[test]
    fn both_cut_notches_and_reach_silence() {
        let phased = |hz| {
            let mut phaser = Phaser::default();
            gain(hz, |x| phaser.tick(x, 0.5, RATE))
        };
        assert!(notch(phased) < -12.0, "{}", notch(phased));
        let flanged = |hz| {
            let mut flanger = Flanger::default();
            gain(hz, |x| flanger.tick(x, 0.5, RATE))
        };
        assert!(notch(flanged) < -10.0, "{}", notch(flanged));

        let (mut phaser, mut flanger) = (Phaser::default(), Flanger::default());
        assert!(phaser.is_silent() && flanger.is_silent());
        for i in 0..96_000 {
            let x = if i < 100 { 0.5 } else { 0.0 };
            let y = phaser.tick(x, 0.3, RATE) + flanger.tick(x, 0.3, RATE);
            assert!(y.abs() < 4.0);
            assert!(i > 100 || !phaser.is_silent());
        }
        assert!(phaser.is_silent() && flanger.is_silent());
        assert_eq!(phaser.tick(0.0, 0.9, RATE).to_bits(), 0);
        assert_eq!(flanger.tick(0.0, 0.9, RATE).to_bits(), 0);
    }
}
