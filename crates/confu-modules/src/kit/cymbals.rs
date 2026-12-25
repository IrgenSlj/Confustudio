//! The drums of metal: the three hats, the crash and the ride.

use confu_dsp::{
    filter::{Svf, SvfMode},
    hit::{Decay, decay_coef},
    metal::Metal,
    noise::Rng,
    ring::Ring,
};

use super::parts::*;

/// Metal with a stroke that is a little different each time.
#[derive(Debug)]
struct Cymbal {
    metal: Metal,
    strokes: Rng,
}

impl Cymbal {
    const fn seeded(metal: Metal, seed: u32) -> Self {
        let strokes = Rng::new(seed);
        Self { metal, strokes }
    }

    /// Moves all of it by `tune` semitones.
    fn set(&mut self, tune: f32, sr: f32) {
        let tune = ratio(tune);
        let pitches = Metal::PITCHES.map(|hz| hz * tune);
        let centres = Metal::CENTRES.map(|hz| hz * tune);
        self.metal.set(&pitches, centres, sr);
    }

    fn start(&mut self) {
        self.metal.start(self.strokes.next_u32());
    }
}

/// The three hats: one sound with three lengths. The closed one and the
/// pedal's stop the open one.
#[derive(Debug)]
pub(super) struct Hats {
    sr: f32,
    colour: f32,
    noise: f32,
    grit: Grit,
    cymbal: Cymbal,
    hiss: Hiss,
    air: Svf,
    closed: Decay,
    pedal: Decay,
    /// How far the pedal's hat is from its full level.
    rise: Decay,
    open: Decay,
    open_ms: f32,
    stopped: bool,
}

/// Which hat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Hat {
    Closed,
    Pedal,
    Open,
}

impl Default for Hats {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            colour: 0.0,
            noise: 0.0,
            grit: Grit::default(),
            cymbal: Cymbal::seeded(Metal::default(), 0x4A_0004),
            hiss: Hiss::new(0x4A_0005),
            air: Svf::default(),
            closed: Decay::default(),
            pedal: Decay::default(),
            rise: Decay::default(),
            open: Decay::default(),
            open_ms: 1.0,
            stopped: false,
        }
    }
}

impl Hats {
    const RISE_MS: f32 = 3.0;
    /// The noise full up beside the metal.
    const NOISE: f32 = 2.0;
    /// Time to fall 60 dB once stopped: a choke, and no click.
    const STOP_MS: f32 = 8.0;

    pub fn set(&mut self, (p, sr): Knobs<'_>) {
        let &[tune, colour, noise, grit, closed, pedal, open] = p else {
            return;
        };
        (self.sr, self.colour, self.noise, self.open_ms) = (sr, colour, Self::NOISE * noise, open);
        self.cymbal.set(tune, sr);
        self.grit.set(grit, sr);
        self.hiss.set(sr);
        self.air.set(8_000.0, core::f32::consts::FRAC_1_SQRT_2, sr);
        length(&mut self.closed, closed, sr);
        length(&mut self.pedal, pedal, sr);
        length(&mut self.rise, Self::RISE_MS, sr);
        if !self.stopped {
            length(&mut self.open, open, sr);
        }
    }

    pub fn strike(&mut self, hat: Hat, strength: f32) {
        if !self.rings() {
            self.cymbal.start();
        }
        let loud = loudness(strength);
        self.stopped = hat != Hat::Open;
        match hat {
            Hat::Closed => self.closed.lift(loud),
            Hat::Pedal => {
                self.pedal.trigger(loud);
                self.rise.trigger(1.0);
            }
            Hat::Open => {
                length(&mut self.open, self.open_ms, self.sr);
                self.open.lift(loud);
            }
        }
        if self.stopped {
            self.open.coef = decay_coef(Self::STOP_MS, self.sr);
        }
    }

    pub fn rings(&self) -> bool {
        self.closed.active() || self.pedal.active() || self.open.active()
    }

    /// One sample of the closed, the pedal's and the open hat.
    #[inline]
    pub fn tick(&mut self) -> [f32; 3] {
        let [_, middle, top] = self.cymbal.metal.tick();
        let air = self.air.tick(self.hiss.tick(), SvfMode::Highpass);
        let y = self.colour * middle + top + self.noise * air;
        let y = self.grit.tick(y, 1.0);
        let pedal = self.pedal.tick() * (1.0 - self.rise.tick());
        [y * self.closed.tick(), y * pedal, y * self.open.tick()]
    }
}

/// The crash: metal in three bands, the higher the shorter.
#[derive(Debug)]
pub(super) struct Crash {
    cymbal: Cymbal,
    bands: [Decay; 3],
    tilt: [f32; 3],
    grit: Grit,
}

impl Default for Crash {
    fn default() -> Self {
        Self {
            cymbal: Cymbal::seeded(Metal::default(), 0x4A_0007),
            bands: [Decay::default(); 3],
            tilt: [1.0; 3],
            grit: Grit::default(),
        }
    }
}

impl Crash {
    const LENGTHS: [f32; 3] = [1.0, 0.67, 0.42];
}

impl Voice for Crash {
    fn set(&mut self, (p, sr): Knobs<'_>) {
        let &[tune, decay, colour, grit] = p else {
            return;
        };
        self.grit.set(grit, sr);
        self.cymbal.set(tune, sr);
        self.tilt = [(2.0 - 2.0 * colour).min(1.0), 1.0, (2.0 * colour).min(1.0)];
        for (env, part) in self.bands.iter_mut().zip(Self::LENGTHS) {
            length(env, part * decay, sr);
        }
    }

    fn strike(&mut self, strength: f32) {
        if !self.rings() {
            self.cymbal.start();
        }
        let loud = loudness(strength);
        self.bands.iter_mut().for_each(|env| env.lift(loud));
    }

    fn rings(&self) -> bool {
        self.bands[0].active()
    }

    #[inline]
    fn tick(&mut self) -> f32 {
        let bands = self.cymbal.metal.tick();
        let levels: [f32; 3] = core::array::from_fn(|i| self.bands[i].tick());
        let y = (0..3).map(|i| self.tilt[i] * bands[i] * levels[i]).sum();
        self.grit.tick(y, levels[0])
    }
}

/// The ride: metal with a quick fall and a slow one, and a bell that rings.
#[derive(Debug)]
pub(super) struct Ride {
    cymbal: Cymbal,
    quick: Decay,
    /// Of the two lower bands, and of the top one.
    slow: Decay,
    top: Decay,
    bell: f32,
    grit: Grit,
    rings: [Ring; 3],
}

impl Default for Ride {
    fn default() -> Self {
        Self {
            cymbal: Cymbal::seeded(Metal::default(), 0x4A_0008),
            quick: Decay::default(),
            slow: Decay::default(),
            top: Decay::default(),
            bell: 0.0,
            grit: Grit::default(),
            rings: [Ring::default(); 3],
        }
    }
}

impl Ride {
    const QUICK_MS: f32 = 40.0;
    const TOP: f32 = 0.55;
    /// The metal beside the bell.
    const METAL: f32 = 0.17;
    const BELL_HZ: f32 = 520.0;
    pub(super) const BELL_S: f32 = 0.6;
    /// Each tone of the bell over the first, and its level full up.
    const BELL: [(f32, f32); 3] = [(1.0, 0.24), (1.51, 0.16), (2.35, 0.1)];
}

impl Voice for Ride {
    fn set(&mut self, (p, sr): Knobs<'_>) {
        let &[tune, decay, bell, grit] = p else {
            return;
        };
        self.grit.set(grit, sr);
        self.cymbal.set(tune, sr);
        self.bell = bell;
        length(&mut self.quick, Self::QUICK_MS, sr);
        length(&mut self.slow, decay, sr);
        length(&mut self.top, Self::TOP * decay, sr);
        let bell_hz = Self::BELL_HZ * ratio(tune);
        for (ring, (part, _)) in self.rings.iter_mut().zip(Self::BELL) {
            ring.set(bell_hz * part, TO_60 * Self::BELL_S, sr);
        }
    }

    fn strike(&mut self, strength: f32) {
        if !self.slow.active() {
            self.cymbal.start();
        }
        let loud = loudness(strength);
        self.quick.lift(0.6 * loud);
        self.slow.lift(0.4 * loud);
        self.top.lift(0.4 * loud);
        for (ring, (_, level)) in self.rings.iter_mut().zip(Self::BELL) {
            ring.strike(level * loud);
        }
    }

    fn rings(&self) -> bool {
        self.slow.active() || !self.rings.iter().all(Ring::is_silent)
    }

    #[inline]
    fn tick(&mut self) -> f32 {
        let bell: f32 = self.rings.iter_mut().map(Ring::tick).sum();
        if !self.slow.active() {
            return self.bell * bell;
        }
        let [low, middle, high] = self.cymbal.metal.tick();
        let quick = self.quick.tick();
        let slow = quick + self.slow.tick();
        let lower = (0.5 * low + middle) * slow;
        let metal = lower + high * (quick + self.top.tick());
        Self::METAL * self.grit.tick(metal, slow) + self.bell * bell
    }
}
