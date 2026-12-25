//! The drums of [`super::Kit`] but for those of metal, each a few parts with
//! a fall of its own. "Length" is the time a part takes to fall 20 dB.

use confu_dsp::{
    filter::{Svf, SvfMode},
    hit::{DECLICK_MS, Decay, Declick, decay_coef},
    metal::{Metal, Squares},
    noise::Rng,
    ring::Ring,
};

use super::parts::*;

/// The deep kick: a pitch that starts high for some milliseconds and then
/// sinks with the level, and a pulse through a low-pass.
#[derive(Debug, Default)]
pub(super) struct Deep {
    sr: f32,
    hz: f32,
    sine: Sine,
    body: Decay,
    sigh: Decay,
    /// Samples of the high start left, and of the pulse.
    high: u32,
    pulse: u32,
    strength: f32,
    tone: Svf,
    bite: Bite,
    last: f32,
    declick: Declick,
}

impl Deep {
    const HIGH_MS: f32 = 6.0;
    const HIGH_BY: f32 = 1.5;
    const SIGH_MS: f32 = 270.0;
    const SIGH_BY: f32 = 0.085;
    const PULSE_MS: f32 = 1.0;
    const PULSE: f32 = 0.9;
}

impl Voice for Deep {
    fn set(&mut self, (p, sr): Knobs<'_>) {
        let &[tune, decay, tone, drive] = p else {
            return;
        };
        (self.sr, self.hz) = (sr, tune);
        length(&mut self.body, decay, sr);
        length(&mut self.sigh, Self::SIGH_MS, sr);
        self.tone.set(tone, core::f32::consts::FRAC_1_SQRT_2, sr);
        let silent = !self.rings();
        self.bite.set(drive, silent, sr);
        self.declick.coef = decay_coef(DECLICK_MS * 7.0, sr);
    }

    fn strike(&mut self, strength: f32) {
        let ms = 0.001 * self.sr;
        self.declick.retrigger(self.last);
        self.sine = Sine::default();
        self.body.trigger(loudness(strength));
        self.sigh.trigger(1.0);
        self.high = libm::roundf(Self::HIGH_MS * ms) as u32;
        self.pulse = libm::roundf(Self::PULSE_MS * ms) as u32;
        self.strength = strength;
    }

    fn rings(&self) -> bool {
        self.body.active()
    }

    #[inline]
    fn tick(&mut self) -> f32 {
        let sigh = Self::SIGH_BY * self.sigh.tick();
        let bend = if self.high > 0 {
            self.high -= 1;
            Self::HIGH_BY * depth(self.strength)
        } else {
            sigh
        };
        let turn = self.hz * (1.0 + bend) / self.sr;
        let body = self.sine.tick(turn) * self.body.tick();
        self.last = body;
        let pulse = if self.pulse > 0 {
            self.pulse -= 1;
            Self::PULSE * loudness(self.strength) * self.strength
        } else {
            0.0
        };
        let pulse = self.tone.tick(pulse, SvfMode::Lowpass);
        self.bite.tick(body + self.declick.tick() + pulse)
    }
}

/// The hard kick: a long fall in pitch, and a click of noise.
#[derive(Debug)]
pub(super) struct Hard {
    sr: f32,
    hz: f32,
    level: f32,
    sine: Sine,
    body: Decay,
    sweep: Decay,
    click: Decay,
    hiss: Hiss,
    dull: Svf,
    last: f32,
    declick: Declick,
}

impl Default for Hard {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            hz: 0.0,
            level: 0.0,
            sine: Sine::default(),
            body: Decay::default(),
            sweep: Decay::default(),
            click: Decay::default(),
            hiss: Hiss::new(0x4A_0001),
            dull: Svf::default(),
            last: 0.0,
            declick: Declick::default(),
        }
    }
}

/// A time constant in parts of the time to fall 20 dB.
const TAU_TO_20: f32 = core::f32::consts::LN_10;

impl Hard {
    const SWEEP_BY: f32 = 3.0;
    const CLICK_MS: f32 = 8.0;
}

impl Voice for Hard {
    fn set(&mut self, (p, sr): Knobs<'_>) {
        let &[tune, sweep, decay, click] = p else {
            return;
        };
        (self.sr, self.hz, self.level) = (sr, tune, click);
        length(&mut self.body, decay, sr);
        length(&mut self.sweep, TAU_TO_20 * sweep, sr);
        length(&mut self.click, Self::CLICK_MS, sr);
        self.hiss.set(sr);
        self.dull.set(3_000.0, core::f32::consts::FRAC_1_SQRT_2, sr);
        self.declick.coef = decay_coef(DECLICK_MS * 7.0, sr);
    }

    fn strike(&mut self, strength: f32) {
        self.declick.retrigger(self.last);
        self.sine = Sine::default();
        self.body.trigger(loudness(strength));
        self.sweep.trigger(depth(strength));
        self.click.trigger(loudness(strength) * strength);
    }

    fn rings(&self) -> bool {
        self.body.active()
    }

    #[inline]
    fn tick(&mut self) -> f32 {
        let turn = self.hz * (1.0 + Self::SWEEP_BY * self.sweep.tick()) / self.sr;
        self.last = self.sine.tick(turn) * self.body.tick();
        let click = self.dull.tick(self.hiss.tick(), SvfMode::Lowpass) * self.click.tick();
        self.last + self.declick.tick() + self.level * click
    }
}

/// The snare: two tones that fall a little, and noise on two paths, a long
/// one and a short bright one.
#[derive(Debug)]
pub(super) struct Snare {
    sr: f32,
    hz: f32,
    /// Of the lower tone and the upper.
    tones: [f32; 2],
    wires: f32,
    /// The upper tone over the lower, and how far both start above their end.
    spread: f32,
    snap: f32,
    sines: [Sine; 2],
    bodies: [Decay; 2],
    fall: Decay,
    long: Decay,
    short: Decay,
    hiss: Hiss,
    dull: Svf,
    bright: Svf,
    last: f32,
    declick: Declick,
}

impl Default for Snare {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            hz: 0.0,
            tones: [0.0; 2],
            wires: 0.0,
            spread: 1.0,
            snap: 0.0,
            sines: [Sine::default(); 2],
            bodies: [Decay::default(); 2],
            fall: Decay::default(),
            long: Decay::default(),
            short: Decay::default(),
            hiss: Hiss::new(0x4A_0002),
            dull: Svf::default(),
            bright: Svf::default(),
            last: 0.0,
            declick: Declick::default(),
        }
    }
}

impl Snare {
    const FALL_TAU_MS: f32 = 7.0;
    const BODY_MS: [f32; 2] = [60.0, 45.0];
    const SHORT_MS: f32 = 60.0;
    /// The two paths with the wires full up.
    const PATHS: [f32; 2] = [0.7, 1.0];
}

impl Voice for Snare {
    fn set(&mut self, (p, sr): Knobs<'_>) {
        let &[tune, wires, wires_ms, body, spread, snap] = p else {
            return;
        };
        (self.sr, self.hz, self.wires) = (sr, tune, wires);
        (self.spread, self.snap) = (spread, snap);
        self.tones = [(2.0 - 2.0 * body).min(1.0), 1.4 * body];
        for (env, ms) in self.bodies.iter_mut().zip(Self::BODY_MS) {
            length(env, ms, sr);
        }
        length(&mut self.fall, TAU_TO_20 * Self::FALL_TAU_MS, sr);
        length(&mut self.long, wires_ms, sr);
        length(&mut self.short, Self::SHORT_MS, sr);
        self.hiss.set(sr);
        self.dull.set(9_000.0, 1.9, sr);
        self.bright.set(4_000.0, 1.3, sr);
        self.declick.coef = decay_coef(DECLICK_MS * 3.0, sr);
    }

    fn strike(&mut self, strength: f32) {
        let loud = loudness(strength);
        self.declick.retrigger(self.last);
        self.sines = Default::default();
        self.bodies.iter_mut().for_each(|env| env.trigger(loud));
        self.fall.trigger(depth(strength));
        self.long.trigger(loud * strength);
        self.short.trigger(loud * strength);
    }

    fn rings(&self) -> bool {
        self.bodies[0].active() || self.long.active()
    }

    #[inline]
    fn tick(&mut self) -> f32 {
        let turn = self.hz * (1.0 + self.snap * self.fall.tick()) / self.sr;
        let low = self.sines[0].tick(turn) * self.bodies[0].tick();
        let high = self.sines[1].tick(self.spread * turn) * self.bodies[1].tick();
        self.last = self.tones[0] * low + self.tones[1] * high;
        let hiss = self.dull.tick(self.hiss.tick(), SvfMode::Lowpass);
        let bright = self.bright.tick(hiss, SvfMode::Highpass);
        let wires =
            Self::PATHS[0] * hiss * self.long.tick() + Self::PATHS[1] * bright * self.short.tick();
        self.last + self.declick.tick() + self.wires * wires
    }
}

/// The clap: three bursts of noise, then a tail as of a room.
#[derive(Debug)]
pub(super) struct Clap {
    sr: f32,
    spread: f32,
    tail: f32,
    burst: Decay,
    room: Decay,
    loud: f32,
    /// Bursts still to come, the room the last, and samples to the next.
    left: u32,
    wait: u32,
    hiss: Hiss,
    colour: Svf,
}

impl Default for Clap {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            spread: 0.0,
            tail: 0.0,
            burst: Decay::default(),
            room: Decay::default(),
            loud: 0.0,
            left: 0,
            wait: 0,
            hiss: Hiss::new(0x4A_0003),
            colour: Svf::default(),
        }
    }
}

impl Clap {
    pub(super) const BURSTS: u32 = 3;
    const BURST_MS: f32 = 9.0;
    const Q: f32 = 2.1;
}

impl Voice for Clap {
    fn set(&mut self, (p, sr): Knobs<'_>) {
        let &[colour, spread, room, tail] = p else {
            return;
        };
        (self.sr, self.spread, self.tail) = (sr, spread, tail);
        length(&mut self.burst, Self::BURST_MS, sr);
        length(&mut self.room, room, sr);
        self.hiss.set(sr);
        self.colour.set(colour, Self::Q, sr);
    }

    fn strike(&mut self, strength: f32) {
        self.loud = loudness(strength);
        (self.left, self.wait) = (Self::BURSTS + 1, 0);
    }

    fn rings(&self) -> bool {
        self.left > 0 || self.room.active() || self.burst.active()
    }

    #[inline]
    fn tick(&mut self) -> f32 {
        if self.left > 0 {
            if self.wait == 0 {
                self.left -= 1;
                self.wait = libm::roundf(0.001 * self.spread * self.sr) as u32;
                if self.left > 0 {
                    self.burst.trigger(self.loud);
                } else {
                    self.room.trigger(self.tail * self.loud);
                }
            }
            self.wait = self.wait.saturating_sub(1);
        }
        let env = self.burst.tick().max(self.room.tick());
        self.colour.tick(self.hiss.tick(), SvfMode::Bandpass) / Self::Q * env
    }
}

/// The rim: three ringing filters into a clipper, the lows taken off.
#[derive(Debug, Default)]
pub(super) struct Rim {
    rings: [Ring; 3],
    bite: Bite,
    floor: Svf,
}

impl Rim {
    const HZ: [f32; 3] = [219.0, 495.0, 1_053.0];
    const LEVELS: [f32; 3] = [0.7, 1.0, 1.0];
    const MS: [f32; 3] = [25.0, 20.0, 5.0];
}

impl Voice for Rim {
    fn set(&mut self, (p, sr): Knobs<'_>) {
        let &[tune, decay, bite] = p else { return };
        let (tune, longer) = (ratio(tune), decay / Self::MS[0]);
        for ((ring, hz), ms) in self.rings.iter_mut().zip(Self::HZ).zip(Self::MS) {
            ring.set(hz * tune, 0.001 * TO_60 * ms * longer, sr);
        }
        let silent = !self.rings();
        self.bite.set(bite, silent, sr);
        self.floor.set(400.0, core::f32::consts::FRAC_1_SQRT_2, sr);
    }

    fn strike(&mut self, strength: f32) {
        for (ring, level) in self.rings.iter_mut().zip(Self::LEVELS) {
            ring.strike(level * loudness(strength));
        }
    }

    fn rings(&self) -> bool {
        !self.rings.iter().all(Ring::is_silent)
    }

    #[inline]
    fn tick(&mut self) -> f32 {
        let sum: f32 = self.rings.iter_mut().map(Ring::tick).sum();
        self.floor.tick(self.bite.tick(sum), SvfMode::Highpass)
    }
}

/// A tom: three tones that sink, and a skin of noise. With the skin down the
/// upper tones go too and it sinks as long as it rings: a conga.
#[derive(Debug)]
pub(super) struct Tom {
    sr: f32,
    hz: f32,
    sweep: f32,
    skin: f32,
    /// How much there is of the upper tones.
    upper: f32,
    sines: [Sine; 3],
    bodies: [Decay; 3],
    bend: Decay,
    slap: Decay,
    hiss: Hiss,
    dull: Svf,
    last: f32,
    declick: Declick,
}

impl Tom {
    const RATIOS: [f32; 3] = [1.0, 1.5, 2.7];
    const LEVELS: [f32; 3] = [1.0, 0.5, 0.25];
    const LENGTHS: [f32; 3] = [1.0, 0.6, 0.4];
    const BEND_MS: f32 = 60.0;
    const SLAP_MS: f32 = 10.0;
    /// The slap and the breath under the tone, the skin full up.
    const SKIN: [f32; 2] = [0.3, 0.04];

    pub fn new(seed: u32) -> Self {
        Self {
            sr: 48_000.0,
            hz: 0.0,
            sweep: 0.0,
            skin: 0.0,
            upper: 0.0,
            sines: [Sine::default(); 3],
            bodies: [Decay::default(); 3],
            bend: Decay::default(),
            slap: Decay::default(),
            hiss: Hiss::new(seed),
            dull: Svf::default(),
            last: 0.0,
            declick: Declick::default(),
        }
    }
}

impl Voice for Tom {
    fn set(&mut self, (p, sr): Knobs<'_>) {
        let &[tune, sweep, decay, skin] = p else {
            return;
        };
        (self.sr, self.hz, self.sweep, self.skin) = (sr, tune, sweep, skin);
        for (env, part) in self.bodies.iter_mut().zip(Self::LENGTHS) {
            length(env, part * decay, sr);
        }
        self.upper = (2.0 * skin).min(1.0);
        let bend = decay + self.upper * (Self::BEND_MS - decay);
        length(&mut self.bend, bend, sr);
        length(&mut self.slap, Self::SLAP_MS, sr);
        self.hiss.set(sr);
        self.dull.set(1_500.0, core::f32::consts::FRAC_1_SQRT_2, sr);
        self.declick.coef = decay_coef(DECLICK_MS * 7.0, sr);
    }

    fn strike(&mut self, strength: f32) {
        let loud = loudness(strength);
        self.declick.retrigger(self.last);
        self.sines = Default::default();
        self.bodies.iter_mut().for_each(|env| env.trigger(loud));
        self.bend.trigger(depth(strength));
        self.slap.trigger(loud * strength);
    }

    fn rings(&self) -> bool {
        self.bodies[0].active()
    }

    #[inline]
    fn tick(&mut self) -> f32 {
        let turn = self.hz * (1.0 + self.sweep * self.bend.tick()) / self.sr;
        let breath = Self::SKIN[1] * self.bodies[0].value;
        let [low, middle, high] = core::array::from_fn(|i| {
            let tone = self.sines[i].tick(Self::RATIOS[i] * turn);
            Self::LEVELS[i] * tone * self.bodies[i].tick()
        });
        let y = low + self.upper * (middle + high);
        self.last = y;
        let skin = Self::SKIN[0] * self.slap.tick() + breath;
        let hiss = self.dull.tick(self.hiss.tick(), SvfMode::Lowpass);
        y + self.declick.tick() + self.skin * skin * hiss
    }
}

/// The cowbell: two squares through a band-pass, a quick fall and a slow one.
#[derive(Debug)]
pub(super) struct Cowbell {
    squares: Squares<2>,
    strokes: Rng,
    colour: Svf,
    quick: Decay,
    slow: Decay,
    /// The last sample before its fall.
    last: f32,
    declick: Declick,
}

impl Default for Cowbell {
    fn default() -> Self {
        Self {
            squares: Squares::default(),
            strokes: Rng::new(0x4A_0006),
            colour: Svf::default(),
            quick: Decay::default(),
            slow: Decay::default(),
            last: 0.0,
            declick: Declick::default(),
        }
    }
}

impl Cowbell {
    const QUICK_MS: f32 = 30.0;
    const Q: f32 = 1.5;
}

impl Voice for Cowbell {
    fn set(&mut self, (p, sr): Knobs<'_>) {
        let &[tune, decay, colour] = p else { return };
        let [.., low, high] = Metal::PITCHES;
        let tune = ratio(tune);
        self.squares.set(&[low * tune, high * tune], sr);
        self.colour.set(colour, Self::Q, sr);
        length(&mut self.quick, Self::QUICK_MS, sr);
        length(&mut self.slow, decay, sr);
        self.declick.coef = decay_coef(DECLICK_MS * 7.0, sr);
    }

    fn strike(&mut self, strength: f32) {
        if !self.rings() {
            self.squares.start(self.strokes.next_u32());
            self.colour.reset();
            self.last = 0.0;
        }
        let before = self.quick.value + self.slow.value;
        self.quick.lift(0.7 * loudness(strength));
        self.slow.lift(0.3 * loudness(strength));
        let more = self.quick.value + self.slow.value - before;
        self.declick.retrigger(-more * self.last);
    }

    fn rings(&self) -> bool {
        self.quick.active() || self.slow.active()
    }

    #[inline]
    fn tick(&mut self) -> f32 {
        let band = self
            .colour
            .tick(0.5 * self.squares.tick(), SvfMode::Bandpass);
        self.last = band / Self::Q;
        self.last * (self.quick.tick() + self.slow.tick()) + self.declick.tick()
    }
}

/// The claves, or a wood block: one ringing filter.
#[derive(Debug, Default)]
pub(super) struct Claves {
    ring: Ring,
    bite: Bite,
}

impl Voice for Claves {
    fn set(&mut self, (p, sr): Knobs<'_>) {
        let &[tune, decay, bite] = p else { return };
        self.ring.set(tune, 0.001 * TO_60 * decay, sr);
        let silent = !self.rings();
        self.bite.set(bite, silent, sr);
    }

    fn strike(&mut self, strength: f32) {
        self.ring.strike(loudness(strength));
    }

    fn rings(&self) -> bool {
        !self.ring.is_silent()
    }

    #[inline]
    fn tick(&mut self) -> f32 {
        self.bite.tick(self.ring.tick())
    }
}

/// The shaker: bright noise that swells a little before it falls.
#[derive(Debug)]
pub(super) struct Shaker {
    hiss: Hiss,
    colour: Svf,
    rise: Decay,
    body: Decay,
}

impl Default for Shaker {
    fn default() -> Self {
        Self {
            hiss: Hiss::new(0x4A_0009),
            colour: Svf::default(),
            rise: Decay::default(),
            body: Decay::default(),
        }
    }
}

impl Voice for Shaker {
    fn set(&mut self, (p, sr): Knobs<'_>) {
        let &[colour, attack, decay] = p else { return };
        self.hiss.set(sr);
        self.colour.set(colour, 0.8, sr);
        length(&mut self.rise, attack, sr);
        length(&mut self.body, decay, sr);
    }

    fn strike(&mut self, strength: f32) {
        self.rise.trigger(1.0);
        self.body.trigger(loudness(strength));
    }

    fn rings(&self) -> bool {
        self.body.active()
    }

    #[inline]
    fn tick(&mut self) -> f32 {
        let env = (1.0 - self.rise.tick()) * self.body.tick();
        self.colour.tick(self.hiss.tick(), SvfMode::Highpass) * env
    }
}
