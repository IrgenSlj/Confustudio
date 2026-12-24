//! The falls of a drum, and going on without a click when it is hit again.

use crate::math;

/// Exponential decay: multiplier per sample to fall 60 dB in `ms`.
pub fn decay_coef(ms: f32, sr: f32) -> f32 {
    math::pow(0.001, 1.0 / (ms * 0.001 * sr).max(1.0))
}

/// Below this an envelope snaps to zero (no denormal tails).
const SILENT: f32 = 1.0e-5;

/// Time constant of the retrigger declick (see [`Declick`]).
pub const DECLICK_MS: f32 = 2.0;

/// Removes the step a retrigger would cause in a tonal voice.
///
/// A retriggered voice restarts its phase at zero, so its output would jump
/// from wherever the ringing note was. The declick holds that last value as
/// an offset and lets it decay over a few milliseconds, so the waveform
/// stays continuous and the new attack keeps its full transient.
#[derive(Clone, Copy, Debug, Default)]
pub struct Declick {
    offset: f32,
    /// What a sample leaves of the offset.
    pub coef: f32,
}

impl Declick {
    /// Takes over `last`, the voice's most recent output.
    pub fn retrigger(&mut self, last: f32) {
        self.offset += last;
    }

    /// Whether it has not ended.
    pub fn active(&self) -> bool {
        self.offset != 0.0
    }

    /// One sample.
    #[inline]
    pub fn tick(&mut self) -> f32 {
        let v = self.offset;
        self.offset *= self.coef;
        if math::abs(self.offset) < SILENT {
            self.offset = 0.0;
        }
        v
    }
}

/// A fall that ends in silence.
#[derive(Clone, Copy, Debug, Default)]
pub struct Decay {
    /// The level now.
    pub value: f32,
    /// What a sample leaves of it, by [`decay_coef`].
    pub coef: f32,
}

impl Decay {
    /// Starts from `level`.
    pub fn trigger(&mut self, level: f32) {
        self.value = level;
    }
    /// Goes up to `level`, or stays where it is above it: a soft hit on what
    /// still rings louder.
    pub fn lift(&mut self, level: f32) {
        self.value = self.value.max(level);
    }
    /// One sample.
    #[inline]
    pub fn tick(&mut self) -> f32 {
        let v = self.value;
        self.value *= self.coef;
        if self.value < SILENT {
            self.value = 0.0;
        }
        v
    }
    /// Whether it has not ended.
    pub fn active(&self) -> bool {
        self.value > 0.0
    }
}
