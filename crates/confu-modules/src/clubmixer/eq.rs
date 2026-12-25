//! Channel isolator and shared stereo filter processing.

use confu_dsp::{
    eq::{self, Band, Coefs, Shape},
    isolator::Isolator,
    math,
    noise::WhiteNoise,
    smooth::{LinearRamp, OnePole},
};

use super::FADE_MS;

// Starting points for the listening pass.
pub(super) const LOW_HZ: f32 = 250.0;
pub(super) const HIGH_HZ: f32 = 2_500.0;

/// A knob that moves glides there as GB-1's does, and tunes the filter every
/// so many frames.
const GLIDE_MS: f32 = 8.0;
const STEP: u8 = 16;

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(super) fn set(ramp: &mut LinearRamp, value: f32, immediate: bool) {
    if immediate {
        ramp.reset(value);
    } else {
        ramp.set_target(value);
    }
}

pub(super) fn blend(dry: f32, wet: f32, mix: f32) -> f32 {
    if mix == 1.0 {
        wet
    } else {
        dry * (1.0 - mix) + wet * mix
    }
}

/// What a filter knob does: the filter, or one of the sound colour effects.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Colour {
    /// The place of the key that is lit, 0 for none.
    pub(super) effect: u8,
    /// PARAMETER.
    pub(super) amount: f32,
}

impl Colour {
    /// The filter with PARAMETER's resonance.
    const FILTER: u8 = 1;
    /// Left cuts a hole in the sound, right leaves only what was in it;
    /// PARAMETER says where.
    const SWEEP: u8 = 2;
    /// Noise through the filter comes in, as loud as PARAMETER says.
    const NOISE: u8 = 3;
    /// Left echoes what is low, right what is high, for as long as PARAMETER
    /// says.
    pub(super) const DUB: u8 = 4;

    /// The band for a knob turned by `f`, from -1 to 1.
    fn coefs(self, f: f32, rate: f32) -> Coefs {
        let far = f.abs();
        let soon = (4.0 * far).min(1.0);
        match self.effect {
            Self::FILTER => eq::resonant(f, math::pow(6.0, self.amount), rate),
            Self::SWEEP => {
                let hz = 200.0 * math::pow(40.0, self.amount);
                let (q, dry) = if f < 0.0 {
                    (4.0 * math::pow(0.1, far), 1.0)
                } else {
                    (0.3 * math::pow(13.0, far), 1.0 - soon)
                };
                let wet = soon * f.signum();
                Coefs::new(Shape::BandPass, hz, q, 0.0, rate).mixed(dry, wet)
            }
            Self::NOISE => {
                let level = 0.5 * self.amount * self.amount * soon;
                eq::resonant(f, 2.0, rate).mixed(0.0, level)
            }
            Self::DUB => eq::resonant(0.6 * f, eq::FILTER_Q, rate).mixed(0.0, soon),
            _ => eq::resonant(f, eq::FILTER_Q, rate),
        }
    }
}

pub(super) struct Filter {
    band: [Band; 2],
    coefs: Coefs,
    /// The knob, and PARAMETER, on their way to where they were turned.
    position: OnePole,
    amount: OnePole,
    /// Frames until the next tuning, while either moves.
    wait: u8,
    colour: Colour,
    /// The effect that comes in when this one has faded out, and its knob. The
    /// other side of the centre is another effect too.
    next: (Colour, f32),
    /// The knob is off its centre.
    active: bool,
    noise: WhiteNoise,
    rate: f32,
    mix: LinearRamp,
    /// What goes to the echo of this frame.
    pub(super) sent: [f32; 2],
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            band: [Band::ZERO; 2],
            coefs: Coefs::FLAT,
            position: OnePole::new(0.0),
            amount: OnePole::new(0.0),
            wait: 0,
            colour: Colour::default(),
            next: (Colour::default(), 0.0),
            active: false,
            noise: WhiteNoise::new(1),
            rate: 48_000.0,
            mix: LinearRamp::new(0.0),
            sent: [0.0; 2],
        }
    }
}

impl Filter {
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(super) fn prepare(&mut self, rate: f32) {
        self.mix.set_time(FADE_MS, rate);
        self.position.set_time(GLIDE_MS, rate);
        self.amount.set_time(GLIDE_MS, rate);
        self.rate = rate;
        self.tune();
    }

    fn tune(&mut self) {
        let colour = Colour {
            amount: self.amount.value(),
            ..self.colour
        };
        self.coefs = colour.coefs(eq::turned(self.position.value()), self.rate);
    }

    /// Whether what comes next is what plays, but for how far it is turned.
    fn stays(&self) -> bool {
        let (colour, position) = self.next;
        colour.effect == self.colour.effect && position * self.position.target() >= 0.0
    }

    /// Turns to what comes next, and stands there with no way to it.
    fn land(&mut self) {
        self.turn();
        self.position.reset(self.position.target());
        self.amount.reset(self.amount.target());
        self.wait = 0;
        self.tune();
    }

    fn turn(&mut self) {
        let (colour, position) = self.next;
        self.colour = colour;
        self.position.set_target(position);
        self.amount.set_target(colour.amount);
    }

    /// Moves the knob and PARAMETER on by a frame, and the filter in steps.
    fn glide(&mut self) {
        if self.position.settled() && self.amount.settled() {
            return;
        }
        self.position.tick();
        self.amount.tick();
        let there = self.position.settled() && self.amount.settled();
        if self.wait == 0 || there {
            self.tune();
            self.wait = STEP;
        }
        self.wait -= 1;
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(super) fn set(&mut self, position: f32, colour: Colour, immediate: bool) {
        if immediate {
            self.band = [Band::ZERO; 2];
        }
        self.next = (colour, position);
        self.active = position.abs() > eq::FILTER_DEAD;
        if self.active {
            // What nobody hears yet starts where it is to be, and one effect
            // fades out before another comes in.
            if immediate || self.mix.value() == 0.0 {
                self.land();
            } else if self.stays() {
                self.turn();
            }
        }
        let on = self.active && self.stays();
        set(&mut self.mix, f32::from(on), immediate);
    }

    /// Whether some of the sound goes to the echo.
    pub(super) fn sends(&self) -> bool {
        (self.colour.effect == Colour::DUB || self.next.0.effect == Colour::DUB)
            && (self.mix.value() > 0.0 || self.mix.target() > 0.0)
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(super) fn tick(&mut self, stereo: [f32; 2]) -> [f32; 2] {
        let before = self.mix.value();
        let mix = self.mix.tick();
        self.sent = [0.0; 2];
        if mix == 0.0 {
            if before > 0.0 {
                self.band = [Band::ZERO; 2];
                if self.active && !self.stays() {
                    self.land();
                    self.mix.set_target(1.0);
                }
            }
            return stereo;
        }
        self.glide();
        let effect = self.colour.effect;
        core::array::from_fn(|i| {
            let dry = stereo[i];
            let from = if effect == Colour::NOISE {
                self.noise.tick()
            } else {
                dry
            };
            let wet = self.band[i].tick(from, &self.coefs);
            match effect {
                Colour::NOISE => dry + wet * mix,
                Colour::DUB => {
                    self.sent[i] = wet * mix;
                    dry
                }
                _ => blend(dry, wet, mix),
            }
        })
    }
}

pub(super) struct ChannelEq {
    split: [Isolator; 2],
    gain: [LinearRamp; 3],
    db: [f32; 3],
    mix: LinearRamp,
    pub(super) filter: Filter,
}

impl Default for ChannelEq {
    fn default() -> Self {
        Self {
            split: Default::default(),
            gain: [LinearRamp::new(1.0); 3],
            db: [0.0; 3],
            mix: LinearRamp::new(0.0),
            filter: Filter::default(),
        }
    }
}

impl ChannelEq {
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(super) fn prepare(&mut self, rate: f32) {
        for split in &mut self.split {
            split.set(LOW_HZ, HIGH_HZ, rate);
        }
        for ramp in self.gain.iter_mut().chain([&mut self.mix]) {
            ramp.set_time(FADE_MS, rate);
        }
        self.filter.prepare(rate);
    }

    pub(super) fn set(&mut self, controls: &[f32], colour: Colour, immediate: bool) {
        let db = [controls[0], controls[1], controls[2]];
        let dry = db == [0.0; 3];
        if immediate {
            for split in &mut self.split {
                split.reset();
            }
        }
        if immediate || db != self.db {
            for (ramp, db) in self.gain.iter_mut().zip(db) {
                let gain = if db <= -27.0 {
                    0.0
                } else {
                    math::db_to_gain(db.max(-26.0))
                };
                set(ramp, gain, immediate);
            }
            self.db = db;
        }
        set(&mut self.mix, f32::from(!dry), immediate);
        self.filter.set(controls[3], colour, immediate);
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(super) fn tick(&mut self, mut stereo: [f32; 2]) -> [f32; 2] {
        let before = self.mix.value();
        let mix = self.mix.tick();
        if mix > 0.0 {
            let [lo, mid, hi] = self.gain.each_mut().map(LinearRamp::tick);
            for (sample, split) in stereo.iter_mut().zip(&mut self.split) {
                let [l, m, h] = split.split(*sample);
                *sample = blend(*sample, l * lo + m * mid + h * hi, mix);
            }
        } else if before > 0.0 {
            for split in &mut self.split {
                split.reset();
            }
            for gain in &mut self.gain {
                gain.reset(1.0);
            }
        }
        self.filter.tick(stereo)
    }
}
