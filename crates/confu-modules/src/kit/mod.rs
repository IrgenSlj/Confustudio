//! `confu.kit`: 16 drums made here, one to a pad.
//!
//! A note picks the drum by its semitones above C4, 0 to 15, as [`PADS`] has
//! them. Each drum is a small model of its own ([`voices`]) with its own few
//! knobs, a level and a place between left and right. The three hats are one
//! sound with three lengths; the closed one and the pedal's stop the open one.
//! Strength sets loudness by its square, and how far a pitch falls and how
//! much there is of a click or of the wires.

mod cymbals;
mod kits;
mod params;
mod parts;
mod voices;

use confu_dsp::{math, smooth::Smoother};
use confu_sdk::{
    Block, Event, EventKind, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Segment, segments,
};
use cymbals::{Crash, Hat, Hats, Ride};
pub use kits::{KITS, Setup};
use params::{GLIDE, PARAMS};
use parts::{Bite, Voice};
use voices::{Clap, Claves, Cowbell, Deep, Hard, Rim, Shaker, Snare, Tom};

/// The level of the whole kit.
const LEVEL: usize = PARAMS.len() - 1;

/// One of the 16 pads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pad {
    /// What it is called.
    pub name: &'static str,
    /// The param that moves its pitch, or its colour where it has none.
    pub pitch: usize,
    /// The param of its length.
    pub decay: usize,
    /// The param of its level; its pan is the next.
    pub level: usize,
}

const fn pad(name: &'static str, pitch: usize, decay: usize, level: usize) -> Pad {
    Pad {
        name,
        pitch,
        decay,
        level,
    }
}

/// The drums in the order of the pads.
pub const PADS: [Pad; 16] = [
    pad("Deep Kick", 0, 1, 4),
    pad("Hard Kick", 6, 8, 10),
    pad("Snare", 12, 14, 18),
    pad("Clap", 20, 22, 24),
    pad("Closed Hat", 26, 30, 33),
    pad("Pedal Hat", 26, 31, 35),
    pad("Open Hat", 26, 32, 37),
    pad("Rim", 39, 40, 42),
    pad("Low Tom", 44, 46, 48),
    pad("Mid Tom", 50, 52, 54),
    pad("High Tom", 56, 58, 60),
    pad("Cowbell", 62, 63, 65),
    pad("Crash", 67, 68, 71),
    pad("Ride", 73, 74, 77),
    pad("Claves", 79, 80, 82),
    pad("Shaker", 84, 86, 87),
];

/// Balances the drums at the same level, as a player hits them.
const TRIMS: [f32; 16] = [
    1.0, 1.0, 0.7, 7.0, 0.53, 0.35, 0.35, 0.84, 0.8, 0.8, 0.84, 0.75, 0.32, 1.1, 0.56, 0.6,
];

/// Where the knobs of each drum begin and end; the hats are one.
const KNOBS: [(usize, usize); 14] = [
    (0, 4),
    (6, 10),
    (12, 18),
    (20, 24),
    (26, 33),
    (39, 42),
    (44, 48),
    (50, 54),
    (56, 60),
    (62, 65),
    (67, 71),
    (73, 77),
    (79, 82),
    (84, 87),
];

/// The hats among the drums, and the first of their pads.
const HATS: usize = 4;

/// Which drum of [`KNOBS`] a pad plays.
const fn drum_of(pad: usize) -> usize {
    match pad {
        0..HATS => pad,
        4..=6 => HATS,
        _ => pad - 2,
    }
}

/// The params of `pad` in the order a panel shows them: pitch, length, its
/// other knobs, level and pan.
pub fn knobs(pad: usize) -> impl Iterator<Item = usize> {
    let Pad {
        pitch,
        decay,
        level,
        ..
    } = PADS[pad];
    let (from, to) = KNOBS[drum_of(pad)];
    // A hat leaves out how long the other two ring.
    let other = move |i: &usize| {
        let length = PADS.iter().any(|pad| pad.decay == *i);
        *i != pitch && !length
    };
    let rest = (from..to).filter(other);
    [pitch, decay]
        .into_iter()
        .chain(rest)
        .chain([level, level + 1])
}

/// How long `pad` rings in seconds, for a picture: until it has fallen 40 dB.
pub fn seconds(params: &[f32], pad: usize) -> f32 {
    (0.002 * params[PADS[pad].decay]).max(0.05)
}

/// Seconds until all of `pad`, struck in full, has fallen `db`: its length,
/// and what its other knobs add to it.
pub fn falls(params: &[f32], pad: usize, db: f32) -> f32 {
    let (from, _) = KNOBS[drum_of(pad)];
    let knob = |i: usize| params[from + i];
    let fall = |ms: f32, db: f32| 0.001 * ms * db / 20.0;
    let own = params[PADS[pad].decay];
    match pad {
        0 => fall(own, db + Bite::lift(knob(3))),
        // The room begins after the bursts.
        3 => fall(own, db) + 0.001 * Clap::BURSTS as f32 * knob(1),
        // The bell has a length of its own.
        13 if knob(2) > 0.0 => fall(own.max(1_000.0 * Ride::BELL_S), db),
        14 => fall(own, db + Bite::lift(knob(2))),
        15 => fall(own, db) + 0.001 * knob(1),
        _ => fall(own, db),
    }
}

/// The peak level of one full hit on `pad` per column of `out`, over
/// `seconds`: the real drum with `params`.
pub fn curve(params: &[f32], pad: usize, seconds: f32, out: &mut [f32]) {
    const RATE: f32 = 24_000.0;
    let mut now = PARAMS.map(|p| p.default);
    now.copy_from_slice(params);
    let mut kit = Kit::new(&now, RATE);
    kit.strike(pad, 1.0);
    let (total, columns) = ((seconds * RATE) as usize, out.len().max(1));
    let mut done = 0;
    for (column, level) in out.iter_mut().enumerate() {
        let end = (column + 1) * total / columns;
        *level = 0.0;
        while done < end {
            let [mut left, mut right] = [[0.0_f32; 256]; 2];
            let n = (end - done).min(left.len());
            kit.render(&mut left[..n], &mut right[..n]);
            let both = left[..n].iter().chain(&right[..n]);
            *level = both.fold(*level, |peak, x| peak.max(math::abs(*x)));
            done += n;
        }
    }
}

/// Descriptor for `confu.kit`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.kit",
    name: "Kit",
    version: 3,
    kind: ModuleKind::Instrument,
    params: &PARAMS,
    inputs: &[],
    outputs: &[
        PortDescriptor {
            id: "l",
            name: "Left",
            kind: PortKind::Audio,
            channels: 1,
        },
        PortDescriptor {
            id: "r",
            name: "Right",
            kind: PortKind::Audio,
            channels: 1,
        },
    ],
    block: Block {
        family: Family::Sound,
        input: Some(Notch::Events),
        output: Some(Notch::Sound),
        controls: &[
            "deep_tune",
            "deep_decay",
            "snare_tune",
            "snare_wires",
            "hat_tune",
            "closed_decay",
            "open_decay",
            "level",
        ],
        pages: &[
            Page {
                name: "Deep Kick",
                params: &[
                    "deep_tune",
                    "deep_decay",
                    "deep_tone",
                    "deep_drive",
                    "deep_level",
                    "deep_pan",
                ],
            },
            Page {
                name: "Hard Kick",
                params: &[
                    "hard_tune",
                    "hard_sweep",
                    "hard_decay",
                    "hard_click",
                    "hard_level",
                    "hard_pan",
                ],
            },
            Page {
                name: "Snare",
                params: &[
                    "snare_tune",
                    "snare_wires",
                    "snare_decay",
                    "snare_body",
                    "snare_spread",
                    "snare_snap",
                    "snare_level",
                    "snare_pan",
                ],
            },
            Page {
                name: "Clap",
                params: &[
                    "clap_colour",
                    "clap_spread",
                    "clap_decay",
                    "clap_tail",
                    "clap_level",
                    "clap_pan",
                ],
            },
            Page {
                name: "Hats",
                params: &[
                    "hat_tune",
                    "hat_colour",
                    "hat_noise",
                    "hat_grit",
                    "closed_decay",
                    "pedal_decay",
                    "open_decay",
                    "closed_level",
                    "closed_pan",
                    "pedal_level",
                    "pedal_pan",
                    "open_level",
                    "open_pan",
                ],
            },
            Page {
                name: "Rim",
                params: &["rim_tune", "rim_decay", "rim_bite", "rim_level", "rim_pan"],
            },
            Page {
                name: "Low Tom",
                params: &[
                    "low_tune",
                    "low_sweep",
                    "low_decay",
                    "low_skin",
                    "low_level",
                    "low_pan",
                ],
            },
            Page {
                name: "Mid Tom",
                params: &[
                    "mid_tune",
                    "mid_sweep",
                    "mid_decay",
                    "mid_skin",
                    "mid_level",
                    "mid_pan",
                ],
            },
            Page {
                name: "High Tom",
                params: &[
                    "high_tune",
                    "high_sweep",
                    "high_decay",
                    "high_skin",
                    "high_level",
                    "high_pan",
                ],
            },
            Page {
                name: "Cowbell",
                params: &[
                    "bell_tune",
                    "bell_decay",
                    "bell_colour",
                    "bell_level",
                    "bell_pan",
                ],
            },
            Page {
                name: "Crash",
                params: &[
                    "crash_tune",
                    "crash_decay",
                    "crash_colour",
                    "crash_grit",
                    "crash_level",
                    "crash_pan",
                ],
            },
            Page {
                name: "Ride",
                params: &[
                    "ride_tune",
                    "ride_decay",
                    "ride_bell",
                    "ride_grit",
                    "ride_level",
                    "ride_pan",
                ],
            },
            Page {
                name: "Claves",
                params: &[
                    "claves_tune",
                    "claves_decay",
                    "claves_bite",
                    "claves_level",
                    "claves_pan",
                ],
            },
            Page {
                name: "Shaker",
                params: &[
                    "shaker_colour",
                    "shaker_attack",
                    "shaker_decay",
                    "shaker_level",
                    "shaker_pan",
                ],
            },
            Page {
                name: "Output",
                params: &["level"],
            },
        ],
    },
};

/// Left and right of one pad.
#[derive(Debug)]
struct Place([Smoother; 2]);

impl Place {
    /// The gains of `level` at `pan`, as loud wherever it stands.
    fn gains(level: f32, pan: f32) -> [f32; 2] {
        let turn = 0.125 * math::TAU * (pan + 1.0);
        [level * math::cos(turn), level * math::sin(turn)]
    }

    fn new(gains: [f32; 2], sr: f32) -> Self {
        Self(gains.map(|gain| Smoother::new(GLIDE, gain, sr)))
    }

    /// Goes there: at once while its drum is `silent`.
    fn go(&mut self, gains: [f32; 2], silent: bool) {
        for (side, gain) in self.0.iter_mut().zip(gains) {
            if silent {
                side.reset(gain);
            } else {
                side.set_target(gain);
            }
        }
    }

    #[inline]
    fn add(&mut self, x: f32, left: &mut f32, right: &mut f32) {
        let [l, r] = &mut self.0;
        *left += x * l.tick();
        *right += x * r.tick();
    }
}

/// Samples between two steps of a knob that moves while its drum rings.
const STEP: usize = 32;

/// The 16 drums.
#[derive(Debug)]
pub struct Kit {
    sr: f32,
    /// The params as the drums have them, and where the host wants them.
    now: [f32; PARAMS.len()],
    to: [f32; PARAMS.len()],
    /// Drums whose knobs are on their way, as bits, and samples to the next
    /// step.
    moving: u32,
    /// No drum rang at the end of the last block.
    quiet: bool,
    wait: usize,
    places: [Place; PADS.len()],
    level: Smoother,
    deep: Deep,
    hard: Hard,
    snare: Snare,
    clap: Clap,
    hats: Hats,
    rim: Rim,
    toms: [Tom; 3],
    bell: Cowbell,
    crash: Crash,
    ride: Ride,
    claves: Claves,
    shaker: Shaker,
}

impl Default for Kit {
    fn default() -> Self {
        Self::new(&PARAMS.map(|p| p.default), 48_000.0)
    }
}

impl Kit {
    fn new(params: &[f32; PARAMS.len()], sr: f32) -> Self {
        let place = |i: usize| Place::new(Self::gains(params, i), sr);
        let mut kit = Self {
            sr,
            now: *params,
            to: *params,
            moving: 0,
            quiet: false,
            wait: 0,
            places: core::array::from_fn(place),
            level: Smoother::new(GLIDE, params[LEVEL], sr),
            deep: Deep::default(),
            hard: Hard::default(),
            snare: Snare::default(),
            clap: Clap::default(),
            hats: Hats::default(),
            rim: Rim::default(),
            toms: [
                Tom::new(0x4A_0010),
                Tom::new(0x4A_0011),
                Tom::new(0x4A_0012),
            ],
            bell: Cowbell::default(),
            crash: Crash::default(),
            ride: Ride::default(),
            claves: Claves::default(),
            shaker: Shaker::default(),
        };
        (0..KNOBS.len()).for_each(|drum| kit.set(drum));
        kit
    }

    fn gains(params: &[f32; PARAMS.len()], pad: usize) -> [f32; 2] {
        let at = PADS[pad].level;
        Place::gains(TRIMS[pad] * params[at], params[at + 1])
    }

    /// The drum of [`KNOBS`], but for the hats.
    fn voice(&mut self, drum: usize) -> &mut dyn Voice {
        match drum {
            0 => &mut self.deep,
            1 => &mut self.hard,
            2 => &mut self.snare,
            3 => &mut self.clap,
            5 => &mut self.rim,
            6..=8 => &mut self.toms[drum - 6],
            9 => &mut self.bell,
            10 => &mut self.crash,
            11 => &mut self.ride,
            12 => &mut self.claves,
            _ => &mut self.shaker,
        }
    }

    /// Gives a drum its knobs as they are now.
    fn set(&mut self, drum: usize) {
        let (from, to) = KNOBS[drum];
        let (now, sr) = (self.now, self.sr);
        let knobs = (&now[from..to], sr);
        if drum == HATS {
            self.hats.set(knobs);
        } else {
            self.voice(drum).set(knobs);
        }
    }

    fn rings(&mut self, drum: usize) -> bool {
        if drum == HATS {
            self.hats.rings()
        } else {
            self.voice(drum).rings()
        }
    }

    /// Puts a drum's knobs where they belong at once.
    fn arrive(&mut self, drum: usize) {
        if self.moving & 1 << drum != 0 {
            self.moving &= !(1 << drum);
            let (from, to) = KNOBS[drum];
            self.now[from..to].copy_from_slice(&self.to[from..to]);
            self.set(drum);
        }
    }

    /// Takes the params: a drum at rest has them at once, one that rings
    /// follows in small steps.
    fn follow(&mut self, params: &[f32]) {
        self.to.copy_from_slice(params);
        for (drum, (from, to)) in KNOBS.into_iter().enumerate() {
            if self.now[from..to] != self.to[from..to] {
                self.moving |= 1 << drum;
                if !self.rings(drum) {
                    self.arrive(drum);
                }
            }
        }
        for (i, pad) in PADS.iter().enumerate() {
            let at = pad.level;
            if self.now[at..at + 2] != self.to[at..at + 2] {
                self.now[at..at + 2].copy_from_slice(&self.to[at..at + 2]);
                let silent = !self.rings(drum_of(i));
                self.places[i].go(Self::gains(&self.to, i), silent);
            }
        }
        self.level.set_target(self.to[LEVEL]);
        self.now[LEVEL] = self.to[LEVEL];
    }

    /// One small step of every knob on its way.
    fn step(&mut self) {
        for (drum, (from, to)) in KNOBS.into_iter().enumerate() {
            if self.moving & 1 << drum == 0 {
                continue;
            }
            let mut far = false;
            let ends = self.to[from..to].iter().zip(&PARAMS[from..to]);
            for (now, (to, p)) in self.now[from..to].iter_mut().zip(ends) {
                let way = to - *now;
                *now += 0.2 * way;
                far |= math::abs(way) > 1.0e-3 * (p.max - p.min);
            }
            if far && self.rings(drum) {
                self.set(drum);
            } else {
                self.arrive(drum);
            }
        }
    }

    /// Hits `pad`, 0 to 15, with its knobs where they belong.
    fn strike(&mut self, pad: usize, strength: f32) {
        let drum = drum_of(pad);
        self.arrive(drum);
        match pad {
            4 => self.hats.strike(Hat::Closed, strength),
            5 => self.hats.strike(Hat::Pedal, strength),
            6 => self.hats.strike(Hat::Open, strength),
            _ => self.voice(drum).strike(strength),
        }
    }

    fn event(&mut self, event: &Event) {
        // One-shots: a release says nothing.
        if let EventKind::NoteOn {
            pitch, velocity, ..
        } = event.kind
            && let Ok(pad @ 0..16) = usize::try_from(libm::roundf(12.0 * pitch) as i32)
            && velocity > 0.0
        {
            self.strike(pad, velocity.min(1.0));
        }
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
        let (mut left, mut right) = (left, right);
        while self.moving != 0 && !left.is_empty() {
            if self.wait == 0 {
                self.step();
                self.wait = STEP;
            }
            let n = self.wait.min(left.len());
            self.wait -= n;
            let (l, r);
            (l, left) = left.split_at_mut(n);
            (r, right) = right.split_at_mut(n);
            self.sound(l, r);
        }
        self.sound(left, right);
    }

    /// Adds every drum that rings.
    fn sound(&mut self, left: &mut [f32], right: &mut [f32]) {
        fn add(voice: &mut impl Voice, place: &mut Place, left: &mut [f32], right: &mut [f32]) {
            if voice.rings() {
                for (l, r) in left.iter_mut().zip(right) {
                    place.add(voice.tick(), l, r);
                }
            }
        }
        let [
            deep,
            hard,
            snare,
            clap,
            hats @ ..,
            rim,
            low,
            mid,
            high,
            bell,
            crash,
            ride,
            claves,
            shaker,
        ] = &mut self.places;
        add(&mut self.deep, deep, left, right);
        add(&mut self.hard, hard, left, right);
        add(&mut self.snare, snare, left, right);
        add(&mut self.clap, clap, left, right);
        if self.hats.rings() {
            for (l, r) in left.iter_mut().zip(&mut *right) {
                for (x, place) in self.hats.tick().into_iter().zip(&mut *hats) {
                    place.add(x, l, r);
                }
            }
        }
        add(&mut self.rim, rim, left, right);
        for (tom, place) in self.toms.iter_mut().zip([low, mid, high]) {
            add(tom, place, left, right);
        }
        add(&mut self.bell, bell, left, right);
        add(&mut self.crash, crash, left, right);
        add(&mut self.ride, ride, left, right);
        add(&mut self.claves, claves, left, right);
        add(&mut self.shaker, shaker, left, right);
        for (l, r) in left.iter_mut().zip(right) {
            let level = self.level.tick();
            *l *= level;
            *r *= level;
        }
    }
}

impl Module for Kit {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        *self = Self::new(&self.to, ctx.sample_rate);
    }

    fn reset(&mut self, params: &[f32]) {
        let mut to = self.to;
        to.copy_from_slice(params);
        *self = Self::new(&to, self.sr);
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        if self.to[..] != ctx.params[..] {
            self.follow(ctx.params);
        }
        let [left, right] = &mut ctx.outputs[..] else {
            return;
        };
        segments(ctx.frames, ctx.events, |segment| match segment {
            Segment::Render { start, end } => {
                self.render(&mut left[start..end], &mut right[start..end]);
            }
            Segment::Event(event) => self.event(event),
        });
        self.quiet = !(0..KNOBS.len()).any(|drum| self.rings(drum));
    }

    fn at_rest(&self) -> bool {
        self.quiet && self.moving == 0 && self.level.settled()
    }
}
