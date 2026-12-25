//! A channel's utilities, first in the strip: input trim and polarity, the
//! low cut, and the stereo width with its mono bass. Every change glides,
//! and a channel that uses none of them never comes here.

use super::*;

/// Qualities of a Butterworth high-pass, flat above its corner: one stage
/// falls 12 dB an octave, two fall 24.
const SLOPE_12: [f32; 1] = [SHELF_Q];
const SLOPE_24: [f32; 2] = [0.541_196_1, 1.306_563];

/// Moves one sample on. A step too small for f32 would leave the smoother a
/// hair short for good: this one arrives, so off is off to the bit.
fn glide(smoother: &mut OnePole) -> f32 {
    let before = smoother.value();
    if smoother.tick() == before {
        smoother.reset(smoother.target());
    }
    smoother.value()
}

/// A high-pass for up to two sides that fades in and out.
#[derive(Clone, Copy, Debug)]
struct Cut<const STAGES: usize> {
    slope: [f32; STAGES],
    /// How much of it is heard, 0 to 1.
    on: OnePole,
    hz: OnePole,
    /// The corner the coefficients were computed from.
    computed: f32,
    coefs: [Coefs; STAGES],
    bands: [[Band; STAGES]; 2],
}

impl<const STAGES: usize> Cut<STAGES> {
    const fn new(slope: [f32; STAGES]) -> Self {
        Self {
            slope,
            on: OnePole::new(0.0),
            hz: OnePole::new(20.0),
            computed: 0.0,
            coefs: [Coefs::FLAT; STAGES],
            bands: [[Band::ZERO; STAGES]; 2],
        }
    }

    fn aim(&mut self, on: bool, hz: f32) {
        self.on.set_target(f32::from(on));
        if self.on.value() == 0.0 {
            self.hz.reset(hz);
        } else if on {
            self.hz.set_target(hz);
        }
    }

    fn is_off(&self) -> bool {
        self.on.value() == 0.0 && self.on.target() == 0.0
    }

    fn land(&mut self) {
        self.on.reset(self.on.target());
        self.hz.reset(self.hz.target());
        self.bands = [[Band::ZERO; STAGES]; 2];
    }

    fn is_settled(&self) -> bool {
        let mut bands = self.bands.iter().flatten();
        self.on.settled() && self.hz.settled() && bands.all(Band::is_silent)
    }

    /// Runs over a chunk of each side.
    fn process<'a>(&mut self, rate: f32, sides: impl IntoIterator<Item = &'a mut [f32]>, n: usize) {
        if self.is_off() {
            return;
        }
        let mut on = [0.0; EQ_CHUNK];
        for on in &mut on[..n] {
            *on = glide(&mut self.on);
            glide(&mut self.hz);
        }
        if self.computed != self.hz.value() {
            self.computed = self.hz.value();
            self.coefs =
                (self.slope).map(|q| Coefs::new(Shape::HighPass, self.computed, q, 0.0, rate));
        }
        for (bands, sound) in self.bands.iter_mut().zip(sides) {
            for (x, on) in sound.iter_mut().zip(&on) {
                let cut =
                    (bands.iter_mut().zip(&self.coefs)).fold(*x, |x, (band, c)| band.tick(x, c));
                *x += on * (cut - *x);
            }
        }
        if self.is_off() {
            self.bands = [[Band::ZERO; STAGES]; 2];
        }
    }
}

/// One channel's utilities.
#[derive(Clone, Copy, Debug)]
pub(super) struct Utility {
    /// Linear, and below zero with the polarity turned over.
    trim: OnePole,
    low_cut: (Cut<1>, Cut<2>),
    width: OnePole,
    /// Takes the sides away below its corner.
    mono_bass: Cut<2>,
}

impl Utility {
    pub(super) const NEW: Self = Self {
        trim: OnePole::new(1.0),
        low_cut: (Cut::new(SLOPE_12), Cut::new(SLOPE_24)),
        width: OnePole::new(1.0),
        mono_bass: Cut::new(SLOPE_24),
    };

    pub(super) fn prepare(&mut self, sample_rate: f32) {
        let (gentle, steep) = &mut self.low_cut;
        for glide in [
            &mut self.trim,
            &mut self.width,
            &mut gentle.on,
            &mut gentle.hz,
            &mut steep.on,
            &mut steep.hz,
            &mut self.mono_bass.on,
            &mut self.mono_bass.hz,
        ] {
            glide.set_time(SMOOTH_MS, sample_rate);
        }
        // The corners are computed again at the new rate.
        (gentle.computed, steep.computed, self.mono_bass.computed) = (0.0, 0.0, 0.0);
    }

    /// Takes over the channel's settings, to glide there; `gain` is what its
    /// trim comes to.
    pub(super) fn aim(&mut self, params: &[f32], ch: usize, gain: f32) {
        let p = &params[ch * PER_CHANNEL..(ch + 1) * PER_CHANNEL];
        let turned = p[POLARITY] >= 0.5;
        self.trim.set_target(if turned { -gain } else { gain });
        let slope = p[LOW_CUT];
        self.low_cut
            .0
            .aim((0.5..1.5).contains(&slope), p[LOW_CUT_FREQ]);
        self.low_cut.1.aim(slope >= 1.5, p[LOW_CUT_FREQ]);
        self.width.set_target(p[WIDTH]);
        self.mono_bass.aim(p[MONO_BELOW] > 0.0, p[MONO_BELOW]);
    }

    /// Jumps to the settings, with no sound held.
    pub(super) fn land(&mut self) {
        self.trim.reset(self.trim.target());
        self.low_cut.0.land();
        self.low_cut.1.land();
        self.width.reset(self.width.target());
        self.mono_bass.land();
    }

    /// Passes everything as it is.
    pub(super) fn is_off(&self) -> bool {
        [self.trim, self.width]
            .iter()
            .all(|s| s.value() == 1.0 && s.target() == 1.0)
            && self.low_cut.0.is_off()
            && self.low_cut.1.is_off()
            && self.mono_bass.is_off()
    }

    /// Silence in gives silence out and changes nothing.
    pub(super) fn is_settled(&self) -> bool {
        self.trim.settled()
            && self.width.settled()
            && self.low_cut.0.is_settled()
            && self.low_cut.1.is_settled()
            && self.mono_bass.is_settled()
    }

    /// Runs over the first `n` frames of a chunk; a mono channel's sound is
    /// the left side alone.
    pub(super) fn process(
        &mut self,
        rate: f32,
        sound: &mut [[f32; EQ_CHUNK]; 2],
        n: usize,
        mono: bool,
    ) {
        let sides = if mono { 1 } else { 2 };
        for i in 0..n {
            let gain = glide(&mut self.trim);
            for side in &mut sound[..sides] {
                side[i] *= gain;
            }
        }
        let sound = &mut sound[..sides];
        self.low_cut
            .0
            .process(rate, sound.iter_mut().map(|s| &mut s[..n]), n);
        self.low_cut
            .1
            .process(rate, sound.iter_mut().map(|s| &mut s[..n]), n);
        let [left, right] = sound else {
            // No sides: a stereo connection finds these where they belong.
            self.width.reset(self.width.target());
            self.mono_bass.land();
            return;
        };
        if self.width.value() == 1.0 && self.width.target() == 1.0 && self.mono_bass.is_off() {
            return;
        }
        let raw: [f32; EQ_CHUNK] = core::array::from_fn(|i| (left[i] - right[i]) * 0.5);
        let mut side = raw;
        for side in &mut side[..n] {
            *side *= glide(&mut self.width);
        }
        self.mono_bass.process(rate, [&mut side[..n]], n);
        for i in (0..n).filter(|&i| side[i] != raw[i]) {
            let middle = (left[i] + right[i]) * 0.5;
            (left[i], right[i]) = (middle + side[i], middle - side[i]);
        }
    }
}

#[cfg(test)]
mod tests;
