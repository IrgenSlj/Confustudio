//! `confu.multiband`: Coalition, a compressor in three bands for a whole mix.
//!
//! Three detectors, low, mid and high, each ask for less of their band, as
//! Partizan's Comrade does. The sound itself is never split: it goes through
//! one plain gain, the mid's, then a low shelf that adds what the low band
//! wants differently and a high shelf that does so for the high. A splitter
//! turns the phase even while nothing is held back; here every section is
//! then flat, and what comes in goes out bit for bit, with no delay.
//!
//! The detectors do listen to split bands, where the phase does no harm.
//! Both sides share one gain, so the picture stays where it is. The shelves
//! are redesigned every [`CHUNK`] frames and glide there sample by sample:
//! both ends are stable, and so is every mix of them.

use crate::{compressor::attenuation_db, key::port};
use confu_dsp::{
    isolator::Isolator,
    matched::{Coefs, Section},
    math,
    smooth::Smoother,
};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PrepareContext, ProcessContext, Smoothing, Unit,
};

const LEVEL: usize = 3;
/// The bands: low, mid and high, the first three params.
const BANDS: usize = 3;

/// Where the low band ends and the high one begins, in Hz.
const CORNERS: [f32; 2] = [120.0, 2_500.0];
/// A shelf's resonance: as steep as it goes without a bump.
const SHELF_Q: f64 = core::f64::consts::FRAC_1_SQRT_2;
/// Threshold at an amount of 0 and of 1, in dBFS, and the ratio over it.
const THRESHOLD_DB: [f32; 2] = [0.0, -36.0];
const RATIO: f32 = 3.0;
/// How fast each band holds back and lets go, in seconds: a low note's own
/// swing must not move the gain, a cymbal's may.
const ATTACK_S: [f32; BANDS] = [0.03, 0.015, 0.005];
const RELEASE_S: [f32; BANDS] = [0.3, 0.2, 0.12];
/// Frames from one design of the shelves to the next, on the engine's own
/// count, so the host's blocks do not matter.
const CHUNK: u64 = 32;
/// Below this the detector reads silence (about -180 dBFS).
const FLOOR: f32 = 1e-9;
/// Decibels too few to hear: a band this near rest is at rest.
const NONE_DB: f32 = 1e-4;

const fn amount(id: &'static str, name: &'static str) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Linear,
        smoothing: Smoothing::None,
        labels: &[],
    }
}

const PARAMS: [ParamDescriptor; 4] = [
    amount("low", "Low"),
    amount("mid", "Mid"),
    amount("high", "High"),
    ParamDescriptor {
        id: "level",
        name: "Level",
        unit: Unit::Db,
        min: -12.0,
        max: 12.0,
        default: 0.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    },
];

const PORTS: [PortDescriptor; 2] = [port("l", "Left"), port("r", "Right")];

/// Descriptor for `confu.multiband`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.multiband",
    name: "Coalition",
    version: 1,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &PORTS,
    outputs: &PORTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["low", "mid", "high", "level"],
        pages: &[Page {
            name: "Bands",
            params: &["low", "mid", "high", "level"],
        }],
    },
};

/// One band's detector, both sides as one.
#[derive(Clone, Copy, Debug, Default)]
struct Follower {
    /// What its loudest moments ask for, letting go slowly, in dB.
    held: f32,
    /// That, taken up slowly: how much less of the band is let through.
    less: f32,
}

impl Follower {
    fn follow(&mut self, wanted: f32, [attack, release]: [f32; 2]) {
        self.held = wanted.max(wanted + release * (self.held - wanted));
        self.less = self.held + attack * (self.less - self.held);
        if self.held < NONE_DB && self.less < NONE_DB {
            *self = Self::default();
        }
    }
}

/// A shelf on its way from one design to the next.
#[derive(Clone, Copy, Debug)]
struct Shelf {
    now: Coefs,
    step: Coefs,
    to: Coefs,
    state: [Section; 2],
}

impl Default for Shelf {
    fn default() -> Self {
        const STILL: Coefs = Coefs {
            b: [0.0; 3],
            a: [0.0; 2],
        };
        Self {
            now: Coefs::FLAT,
            step: STILL,
            to: Coefs::FLAT,
            state: [Section::default(); 2],
        }
    }
}

impl Shelf {
    /// Heads for `to`, to be there in a chunk.
    fn head(&mut self, to: Coefs) {
        self.now = self.to;
        self.to = to;
        let part = |a: f64, b: f64| (b - a) / CHUNK as f64;
        for i in 0..3 {
            self.step.b[i] = part(self.now.b[i], to.b[i]);
        }
        for i in 0..2 {
            self.step.a[i] = part(self.now.a[i], to.a[i]);
        }
    }

    fn tick(&mut self, x: [f32; 2]) -> [f32; 2] {
        for i in 0..3 {
            self.now.b[i] += self.step.b[i];
        }
        for i in 0..2 {
            self.now.a[i] += self.step.a[i];
        }
        let [l, r] = &mut self.state;
        [l.tick(x[0], &self.now), r.tick(x[1], &self.now)]
    }

    /// It is flat, and nothing rings in it.
    fn rests(&self) -> bool {
        self.now.is_flat() && self.to.is_flat() && self.state.iter().all(Section::is_silent)
    }
}

/// The compressor.
pub struct Multiband {
    sample_rate: f32,
    /// Each side's bands, only to be listened to.
    ears: [Isolator; 2],
    bands: [Follower; BANDS],
    /// Each band's attack and release, a sample.
    speeds: [[f32; 2]; BANDS],
    /// Low and high.
    shelves: [Shelf; 2],
    level: Smoother,
    /// The last gain, by its decibels.
    gain: math::Gain,
}

impl Default for Multiband {
    fn default() -> Self {
        let mut m = Self {
            sample_rate: 48_000.0,
            ears: Default::default(),
            bands: Default::default(),
            speeds: Default::default(),
            shelves: Default::default(),
            level: Smoother::new(PARAMS[LEVEL].smoothing, 0.0, 48_000.0),
            gain: math::Gain::default(),
        };
        m.tune();
        m
    }
}

impl Multiband {
    fn tune(&mut self) {
        let rate = self.sample_rate;
        for ear in &mut self.ears {
            ear.set(CORNERS[0], CORNERS[1], rate);
        }
        let speed = |seconds: f32| math::exp(-1.0 / (seconds * rate));
        for (i, speeds) in self.speeds.iter_mut().enumerate() {
            *speeds = [speed(ATTACK_S[i]), speed(RELEASE_S[i])];
        }
    }

    /// Designs the shelves for what the bands ask now.
    fn design(&mut self) {
        let [low, mid, high] = self.bands.map(|b| b.less);
        let rate = f64::from(self.sample_rate);
        let differs = |band: f32| {
            let db = mid - band;
            if math::abs(db) < NONE_DB {
                0.0
            } else {
                f64::from(db)
            }
        };
        let [at_low, at_high] = CORNERS.map(f64::from);
        self.shelves[0].head(Coefs::low_shelf(at_low, SHELF_Q, differs(low), rate));
        self.shelves[1].head(Coefs::high_shelf(at_high, SHELF_Q, differs(high), rate));
    }

    /// Nothing is held back, and no shelf rings.
    fn flat(&self) -> bool {
        self.bands.iter().all(|b| b.held == 0.0 && b.less == 0.0)
            && self.shelves.iter().all(Shelf::rests)
    }
}

impl Module for Multiband {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        self.level = Smoother::new(PARAMS[LEVEL].smoothing, 0.0, ctx.sample_rate);
        self.tune();
    }

    fn reset(&mut self, params: &[f32]) {
        for ear in &mut self.ears {
            ear.reset();
        }
        self.bands = Default::default();
        self.shelves = Default::default();
        self.level.reset(params[LEVEL]);
    }

    /// What the band held back most lets through.
    fn display_gain(&self) -> f32 {
        let most = self.bands.iter().fold(0.0f32, |m, b| m.max(b.less));
        math::db_to_gain(-most)
    }

    fn display_cuts(&self) -> [f32; BANDS] {
        self.bands.map(|b| b.less)
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let p = ctx.params;
        self.level.set_target(p[LEVEL]);
        let works = p[..BANDS].iter().any(|&amount| amount > 0.0);
        let thresholds: [f32; BANDS] =
            core::array::from_fn(|i| THRESHOLD_DB[0] + (THRESHOLD_DB[1] - THRESHOLD_DB[0]) * p[i]);
        if !works {
            for ear in &mut self.ears {
                ear.reset();
            }
        }
        let frame = ctx.transport.frame;
        let inp = ctx.inputs;
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        for i in 0..ctx.frames {
            let x = [inp[0][i], inp[1][i]];
            let mut wanted = [0.0; BANDS];
            if works {
                let [l, r] = [0, 1].map(|side| self.ears[side].split(x[side]));
                for (band, wanted) in wanted.iter_mut().enumerate() {
                    let heard = math::abs(l[band]).max(math::abs(r[band]));
                    if p[band] > 0.0 && heard > FLOOR {
                        let db = 20.0 * math::log10(heard);
                        *wanted = attenuation_db(db, thresholds[band], RATIO);
                    }
                }
            }
            for ((band, wanted), speeds) in self.bands.iter_mut().zip(wanted).zip(self.speeds) {
                band.follow(wanted, speeds);
            }
            if (frame + i as u64).is_multiple_of(CHUNK) {
                self.design();
            }
            let db = self.level.tick() - self.bands[1].less;
            let gain = if db == 0.0 { 1.0 } else { self.gain.of(db) };
            let mut y = [x[0] * gain, x[1] * gain];
            if !self.flat() {
                for shelf in &mut self.shelves {
                    y = shelf.tick(y);
                }
            }
            out_l[i] = y[0];
            out_r[i] = y[1];
        }
    }

    fn at_rest(&self) -> bool {
        self.flat() && self.ears.iter().all(Isolator::is_silent) && self.level.settled()
    }
}

#[cfg(test)]
mod tests;
