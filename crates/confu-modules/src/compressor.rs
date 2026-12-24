//! `confu.compressor`: Partizan, a stereo compressor with two regimes.
//!
//! - **Comrade** (feed-forward): the level of the input sets the gain, in
//!   the log domain, with a soft knee: clean, predictable bus glue
//!   (Giannoulis, Massberg and Reiss, JAES 2012).
//! - **Iron** (feedback): the level of the output sets the gain, as in the
//!   classic OTA pedal compressors. Transients slip through a little and the
//!   tail is held: the squashed, sustaining pedal sound. One "Suppress" knob
//!   does most of the work.
//!
//! The detector is stereo-linked (the louder side), with a high-pass so low
//! end does not pump the mix. Gain reduction is smoothed in the log domain
//! with separate attack and release; Auto release follows the material with
//! two followers, a fast one for peaks and a slow one for sustained
//! compression, so a hit recovers fast and a held chord does not pump.
//! Below the knee the gain is exactly 1: quiet material passes bit-exact.
//!
//! With a key ([`crate::key`]) either regime follows the key instead: its
//! sound, through the same high-pass, or a track's notes, each a level as
//! high as its velocity for as long as it is held.

use crate::key;
use confu_dsp::{
    filter::{Svf, SvfMode},
    math,
    smooth::Smoother,
};
use confu_sdk::{
    Block, Curve, EventKind, Family, Module, ModuleDescriptor, ModuleKind, Notch, NoteId, Page,
    ParamDescriptor, PrepareContext, ProcessContext, Smoothing, Unit,
};

const SUPPRESS: usize = 0;
const RATIO: usize = 1;
const ATTACK: usize = 2;
const RELEASE: usize = 3;
const AUTO: usize = 4;
const REGIME: usize = 5;
const HPF: usize = 6;
const OUTPUT: usize = 7;
const MIX: usize = 8;

/// Ratios of the Ratio switch; the last is a near-limiter ("Purge").
pub const RATIOS: [f32; 4] = [2.0, 4.0, 10.0, 30.0];
/// Threshold at Suppress 0 and 1, in dBFS.
const THRESHOLD_DB: (f32, f32) = (0.0, -40.0);
/// Soft-knee width in dB.
const KNEE_DB: f32 = 6.0;
/// Auto release: the fast follower's release and the slow one's times.
const AUTO_FAST_S: f32 = 0.05;
const AUTO_SLOW_S: (f32, f32) = (0.4, 1.5);
/// Below this the detector reads silence (about -180 dBFS).
const FLOOR: f32 = 1e-9;

const fn param(
    id: &'static str,
    name: &'static str,
    unit: Unit,
    (min, max, default): (f32, f32, f32),
    curve: Curve,
    smoothing: Smoothing,
    labels: &'static [&'static str],
) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit,
        min,
        max,
        default,
        curve,
        smoothing,
        labels,
    }
}

const PARAMS: [ParamDescriptor; 9] = [
    param(
        "suppress",
        "Suppress",
        Unit::Percent,
        (0.0, 1.0, 0.35),
        Curve::Linear,
        Smoothing::None,
        &[],
    ),
    param(
        "ratio",
        "Ratio",
        Unit::None,
        (0.0, 3.0, 1.0),
        Curve::Stepped(4),
        Smoothing::None,
        &["2:1", "4:1", "10:1", "Purge"],
    ),
    param(
        "attack",
        "Attack",
        Unit::Ms,
        (0.1, 30.0, 10.0),
        Curve::Exponential,
        Smoothing::None,
        &[],
    ),
    param(
        "release",
        "Release",
        Unit::Ms,
        (50.0, 1_200.0, 300.0),
        Curve::Exponential,
        Smoothing::None,
        &[],
    ),
    param(
        "auto",
        "Auto Release",
        Unit::None,
        (0.0, 1.0, 0.0),
        Curve::Stepped(2),
        Smoothing::None,
        &["Off", "Auto"],
    ),
    param(
        "regime",
        "Regime",
        Unit::None,
        (0.0, 1.0, 0.0),
        Curve::Stepped(2),
        Smoothing::None,
        &["Comrade", "Iron"],
    ),
    param(
        "sc_hpf",
        "Detector HPF",
        Unit::Hz,
        (20.0, 300.0, 20.0),
        Curve::Exponential,
        Smoothing::None,
        &[],
    ),
    param(
        "output",
        "Output",
        Unit::Db,
        (-12.0, 24.0, 0.0),
        Curve::Linear,
        Smoothing::Exponential { ms: 20.0 },
        &[],
    ),
    param(
        "mix",
        "Mix",
        Unit::Percent,
        (0.0, 1.0, 1.0),
        Curve::Linear,
        Smoothing::Exponential { ms: 20.0 },
        &[],
    ),
];

/// Descriptor for `confu.compressor`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.compressor",
    name: "Partizan",
    version: 2,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &key::INPUTS,
    outputs: &key::OUTPUTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        // The pedal face: Suppress and Output (the classic two knobs), the
        // Regime switch and Mix; the rest on the second page.
        controls: &[
            "suppress", "output", "regime", "mix", "ratio", "attack", "release", "sc_hpf",
        ],
        pages: &[
            Page {
                name: "Suppress",
                params: &["suppress", "ratio", "attack", "release", "output", "mix"],
            },
            Page {
                name: "Regime",
                params: &["regime", "auto", "sc_hpf"],
            },
        ],
    },
};

/// Static gain computer: the attenuation in dB (≥ 0) for a level in dB.
pub fn attenuation_db(level_db: f32, threshold_db: f32, ratio: f32) -> f32 {
    let over = level_db - threshold_db;
    let slope = 1.0 - 1.0 / ratio;
    if 2.0 * over <= -KNEE_DB {
        0.0
    } else if 2.0 * over < KNEE_DB {
        let x = over + KNEE_DB / 2.0;
        slope * x * x / (2.0 * KNEE_DB)
    } else {
        slope * over
    }
}

/// The notes of a key track held now, newest last. One more than fit takes
/// the oldest one's place.
#[derive(Clone, Copy, Debug, Default)]
struct Held {
    notes: [(NoteId, f32); 8],
    len: usize,
}

impl Held {
    fn hear(&mut self, event: &EventKind) {
        match *event {
            EventKind::NoteOn { id, velocity, .. } if velocity > 0.0 => {
                self.drop(id);
                if self.len == self.notes.len() {
                    self.notes.rotate_left(1);
                    self.len -= 1;
                }
                self.notes[self.len] = (id, velocity);
                self.len += 1;
            }
            EventKind::NoteOn { id, .. }
            | EventKind::NoteOff { id, .. }
            | EventKind::NoteChoke { id } => self.drop(id),
            EventKind::AllNotesOff => self.len = 0,
            _ => {}
        }
    }

    fn drop(&mut self, id: NoteId) {
        if let Some(at) = self.held().iter().position(|n| n.0 == id) {
            self.notes[at..self.len].rotate_left(1);
            self.len -= 1;
        }
    }

    fn held(&self) -> &[(NoteId, f32)] {
        &self.notes[..self.len]
    }

    /// The level of the loudest.
    fn level(&self) -> f32 {
        self.held().iter().fold(0.0, |m, n| m.max(n.1))
    }
}

/// One-pole coefficient for a time constant in seconds.
fn coefficient(seconds: f32, sample_rate: f32) -> f32 {
    math::exp(-1.0 / (seconds.max(1e-5) * sample_rate))
}

/// The detector's filter is off at its knob's lowest corner.
const OPEN_HZ: f32 = 20.5;

/// The compressor.
#[derive(Debug)]
pub struct Compressor {
    sample_rate: f32,
    detectors: [Svf; 2],
    hpf_hz: f32,
    /// Smoothed attenuation in dB: the fast follower and Auto's slow one.
    fast: f32,
    slow: f32,
    /// Last output, read by the Iron (feedback) detector.
    last: [f32; 2],
    /// The notes held on the key track, if notes are the key, and which
    /// track it is.
    notes: Option<Held>,
    track: f32,
    output: Smoother,
    mix: Smoother,
    /// The last gain, by its decibels.
    gain: math::Gain,
    /// Attenuation at the end of the last block, for the display.
    reduction: f32,
}

impl Default for Compressor {
    fn default() -> Self {
        Self::new()
    }
}

impl Compressor {
    /// A compressor at default params.
    pub fn new() -> Self {
        let mut c = Self {
            sample_rate: 48_000.0,
            detectors: [Svf::default(), Svf::default()],
            hpf_hz: 0.0,
            fast: 0.0,
            slow: 0.0,
            last: [0.0; 2],
            notes: None,
            track: 0.0,
            output: Smoother::new(PARAMS[OUTPUT].smoothing, 0.0, 48_000.0),
            mix: Smoother::new(PARAMS[MIX].smoothing, 1.0, 48_000.0),
            gain: math::Gain::default(),
            reduction: 0.0,
        };
        c.reset(&PARAMS.map(|p| p.default));
        c
    }

    fn tune_detector(&mut self, hz: f32) {
        if hz != self.hpf_hz {
            self.hpf_hz = hz;
            for d in &mut self.detectors {
                d.set(hz, core::f32::consts::FRAC_1_SQRT_2, self.sample_rate);
            }
        }
    }
}

impl Module for Compressor {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        // Smoothers restart at the defaults; `reset` follows with the params.
        self.output = Smoother::new(
            PARAMS[OUTPUT].smoothing,
            PARAMS[OUTPUT].default,
            ctx.sample_rate,
        );
        self.mix = Smoother::new(PARAMS[MIX].smoothing, PARAMS[MIX].default, ctx.sample_rate);
        self.hpf_hz = 0.0;
    }

    fn reset(&mut self, params: &[f32]) {
        for d in &mut self.detectors {
            d.reset();
        }
        self.hpf_hz = 0.0;
        self.tune_detector(params[HPF]);
        self.fast = 0.0;
        self.slow = 0.0;
        self.last = [0.0; 2];
        if let Some(held) = &mut self.notes {
            *held = Held::default();
        }
        self.output.reset(params[OUTPUT]);
        self.mix.reset(params[MIX]);
        self.reduction = 0.0;
    }

    /// `[n]` at 0: the notes of the track `n` are its key, or none's for 0.
    /// Another track's lets go of the notes held.
    fn write_data(&mut self, offset: usize, data: &[f32]) -> bool {
        let (0, &[track]) = (offset, data) else {
            return false;
        };
        if track != self.track {
            self.track = track;
            self.notes = (track != 0.0).then(Held::default);
        }
        true
    }

    fn display_gain(&self) -> f32 {
        math::db_to_gain(-self.reduction)
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let p = ctx.params;
        let threshold = THRESHOLD_DB.0 + (THRESHOLD_DB.1 - THRESHOLD_DB.0) * p[SUPPRESS];
        let ratio = RATIOS[(p[RATIO].max(0.0) + 0.5) as usize % RATIOS.len()];
        let rate = self.sample_rate;
        let attack = coefficient(p[ATTACK] * 1e-3, rate);
        let auto = p[AUTO] >= 0.5;
        let release = coefficient(if auto { AUTO_FAST_S } else { p[RELEASE] * 1e-3 }, rate);
        let (slow_attack, slow_release) = (
            coefficient(AUTO_SLOW_S.0, rate),
            coefficient(AUTO_SLOW_S.1, rate),
        );
        // Below the knee nothing is held back; a hair lower, so that a level
        // near its foot is worked out.
        let quiet = math::db_to_gain(threshold - 0.5 * KNEE_DB) * 0.999;
        let feedback = p[REGIME] >= 0.5;
        let filtered = p[HPF] > OPEN_HZ;
        self.tune_detector(p[HPF]);
        self.output.set_target(p[OUTPUT]);
        self.mix.set_target(p[MIX]);

        let key = key::sound(ctx);
        let mut events = ctx.events.iter().peekable();
        let inp = ctx.inputs;
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        for i in 0..ctx.frames {
            let x = [inp[0][i], inp[1][i]];
            while let Some(event) = events.next_if(|e| e.offset as usize <= i) {
                if let Some(held) = &mut self.notes {
                    held.hear(&event.kind);
                }
            }
            let mut level = 0.0f32;
            if let Some(held) = &self.notes {
                level = held.level();
            } else {
                // Iron listens to what it lets through; Comrade to what
                // comes in; both to a key, if there is one.
                let heard = match key {
                    Some([l, r]) => [l[i], r[i]],
                    None if feedback => self.last,
                    None => x,
                };
                for (side, d) in heard.iter().zip(&mut self.detectors) {
                    let s = if filtered {
                        d.tick(*side, SvfMode::Highpass)
                    } else {
                        *side
                    };
                    level = level.max(math::abs(s));
                }
            }
            let target = if level > FLOOR.max(quiet) {
                attenuation_db(20.0 * math::log10(level), threshold, ratio)
            } else {
                0.0
            };
            let k = if target > self.fast { attack } else { release };
            self.fast = target + k * (self.fast - target);
            let reduction = if auto {
                let k = if target > self.slow {
                    slow_attack
                } else {
                    slow_release
                };
                self.slow = target + k * (self.slow - target);
                self.fast.max(self.slow)
            } else {
                self.fast
            };
            // Snap tiny tails to exactly no reduction (no denormals, and
            // quiet material leaves bit-exact).
            if self.fast < 1e-6 && self.slow < 1e-6 {
                self.fast = 0.0;
                self.slow = 0.0;
            }
            let makeup = self.output.tick();
            let mix = self.mix.tick();
            let db = makeup - reduction;
            let gain = if db == 0.0 { 1.0 } else { self.gain.of(db) };
            let wet = [x[0] * gain, x[1] * gain];
            let y = if mix >= 1.0 {
                wet
            } else {
                [x[0] + mix * (wet[0] - x[0]), x[1] + mix * (wet[1] - x[1])]
            };
            self.last = y;
            out_l[i] = y[0];
            out_r[i] = y[1];
            self.reduction = reduction;
        }
    }

    fn at_rest(&self) -> bool {
        // The detectors run while they hear a sound through their filter.
        let silent = match &self.notes {
            Some(held) => held.len == 0,
            None => self.hpf_hz <= OPEN_HZ || self.detectors.iter().all(Svf::is_silent),
        };
        silent
            && [self.fast, self.slow, self.reduction] == [0.0; 3]
            && self.last == [0.0; 2]
            && self.output.settled()
            && self.mix.settled()
    }
}

#[cfg(test)]
mod tests;
