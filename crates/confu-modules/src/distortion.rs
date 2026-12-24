//! `confu.distortion`: BatCat, a hard-clipping distortion.
//!
//! The classic three-stage hard clipper:
//!
//! - a transistor boost (about +20 dB) that saturates softly and
//!   asymmetrically when pushed, adding even harmonics;
//! - an op-amp gain stage (1× to 22× with Dist) whose feedback capacitor
//!   rolls off the top as the gain rises;
//! - two diodes to ground after it: hard clipping, modelled as a cubic knee
//!   that is flat beyond ±0.5 (`saturate::CubicClip`: continuous slope, no
//!   `pow`);
//! - a passive tone stack that blends a 723 Hz low-pass with a 1.06 kHz
//!   high-pass: in between, the mids dip (the "scoop"); Tone tilts from
//!   dark to bright.
//!
//! The boost, gain and clip run at 4× ([`Oversampler4x`]). The boost is
//! anti-aliased to first order ([`Adaa`]) and the clip, whose harmonics
//! decay slowly, to second order ([`Adaa2`]): −75 dB of audible aliasing flat
//! out on a 5 kHz tone, against −53 dB first-order and −66 dB at 8×. The tone
//! stack, a DC blocker and Level run at the base rate.

use confu_dsp::{
    filter::OnePole,
    math,
    oversample::{self, Oversampler4x},
    saturate::{Adaa, Adaa2, Antiderivative, CubicClip, DcBlocker, Tanh},
    smooth::Smoother,
    twins::Twins,
};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

const DIST: usize = 0;
const TONE: usize = 1;
const LEVEL: usize = 2;

/// Boost gain and its asymmetry.
const BOOST: f32 = 10.0;
const BIAS: f32 = 0.25;
/// Gain stage: ground leg, pot, feedback capacitor.
const R_GROUND: f32 = 4.7e3;
const R_POT: f32 = 100.0e3;
const C_FEEDBACK: f32 = 100.0e-12;
/// Diode clip level.
const CLIP: f32 = 0.5;
/// Tone stack corners.
const STACK_LP_HZ: f32 = 723.0;
const STACK_HP_HZ: f32 = 1_060.0;

const PARAMS: [ParamDescriptor; 3] = [
    ParamDescriptor {
        id: "dist",
        name: "Dist",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.6,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 30.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "tone",
        name: "Tone",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.5,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 30.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "level",
        name: "Level",
        unit: Unit::Db,
        min: -24.0,
        max: 12.0,
        default: -6.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    },
];

const fn port(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

const PORTS: [PortDescriptor; 2] = [port("l", "Left"), port("r", "Right")];

/// Descriptor for `confu.distortion`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.distortion",
    name: "BatCat",
    version: 1,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &PORTS,
    outputs: &PORTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["dist", "tone", "level"],
        pages: &[Page {
            name: "Claws",
            params: &["dist", "tone", "level"],
        }],
    },
};

/// Gain stage gain and feedback corner for a Dist setting.
pub fn stage(dist: f32) -> (f32, f32) {
    let r = dist * dist * R_POT;
    (
        1.0 + r / R_GROUND,
        1.0 / (core::f32::consts::TAU * r.max(1.0e3) * C_FEEDBACK),
    )
}

#[derive(Clone, Copy, Debug, Default)]
struct Channel {
    oversampler: Oversampler4x,
    feedback: OnePole,
    transistor: Adaa<Tanh>,
    diodes: Adaa2<CubicClip>,
    stack_lp: OnePole,
    stack_hp: OnePole,
    dc: DcBlocker,
}

/// The distortion.
#[derive(Debug)]
pub struct Distortion {
    sample_rate: f32,
    channels: [Channel; 2],
    twins: Twins,
    dist: Smoother,
    tone: Smoother,
    level: Smoother,
    /// The Dist the corners were last tuned to.
    tuned: f32,
}

impl Default for Distortion {
    fn default() -> Self {
        Self::new()
    }
}

impl Distortion {
    /// A distortion at default params.
    pub fn new() -> Self {
        let mut d = Self {
            sample_rate: 48_000.0,
            channels: [Channel::default(); 2],
            twins: Twins::default(),
            dist: Smoother::new(PARAMS[DIST].smoothing, PARAMS[DIST].default, 48_000.0),
            tone: Smoother::new(PARAMS[TONE].smoothing, PARAMS[TONE].default, 48_000.0),
            level: Smoother::new(PARAMS[LEVEL].smoothing, PARAMS[LEVEL].default, 48_000.0),
            tuned: PARAMS[DIST].default,
        };
        d.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: 128,
        });
        d.reset(&PARAMS.map(|p| p.default));
        d
    }

    fn tune(&mut self, dist: f32) {
        self.tuned = dist;
        let corner = stage(dist).1;
        for c in &mut self.channels {
            c.feedback.set(corner, self.sample_rate * 4.0);
        }
    }
}

impl Module for Distortion {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn latency_frames(&self) -> usize {
        oversample::LATENCY_4X
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        let sr = ctx.sample_rate;
        self.sample_rate = sr;
        self.dist = Smoother::new(PARAMS[DIST].smoothing, PARAMS[DIST].default, sr);
        self.tone = Smoother::new(PARAMS[TONE].smoothing, PARAMS[TONE].default, sr);
        self.level = Smoother::new(PARAMS[LEVEL].smoothing, PARAMS[LEVEL].default, sr);
        for c in &mut self.channels {
            c.stack_lp.set(STACK_LP_HZ, sr);
            c.stack_hp.set(STACK_HP_HZ, sr);
            c.dc.set(10.0, sr);
        }
        // The corners are to be tuned again, for this rate.
        self.tuned = f32::NAN;
    }

    fn reset(&mut self, params: &[f32]) {
        for c in &mut self.channels {
            c.oversampler.reset();
            c.feedback.reset();
            c.transistor.reset_at(BIAS);
            c.diodes.reset();
            c.stack_lp.reset();
            c.stack_hp.reset();
            c.dc.reset();
        }
        self.twins.reset();
        self.dist.reset(params[DIST]);
        self.tone.reset(params[TONE]);
        self.level.reset(params[LEVEL]);
        self.tune(params[DIST]);
    }

    fn at_rest(&self) -> bool {
        [&self.dist, &self.tone, &self.level]
            .iter()
            .all(|s| s.settled())
            && self.tuned.to_bits() == self.dist.value().to_bits()
            && self.channels.iter().all(|c| {
                c.oversampler.is_silent()
                    && c.feedback.is_silent()
                    && c.transistor.rests_at(BIAS)
                    && c.diodes.rests_at(0.0)
                    && c.stack_lp.is_silent()
                    && c.stack_hp.is_silent()
                    && c.dc.is_silent()
            })
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let p = ctx.params;
        self.dist.set_target(p[DIST]);
        self.tone.set_target(p[TONE]);
        self.level.set_target(p[LEVEL]);
        let inp = ctx.inputs;
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        // The stage's resting output, on the same path the ADAA takes for a
        // steady input, so silence stays exactly silent.
        let rest = Tanh::f(f64::from(BIAS)) as f32;
        let twins = self
            .twins
            .hold(&inp[0][..ctx.frames], &inp[1][..ctx.frames]);
        let sides = if twins { 1 } else { 2 };
        // Level in dB and as a gain, which is worked out when it moves.
        let mut level = (f32::NAN, 0.0);
        for i in 0..ctx.frames {
            let dist = self.dist.tick();
            if (ctx.transport.frame + i as u64).is_multiple_of(16)
                && dist.to_bits() != self.tuned.to_bits()
            {
                self.tune(dist);
            }
            let gain = stage(dist).0;
            let tone = self.tone.tick();
            let db = self.level.tick();
            if db.to_bits() != level.0.to_bits() {
                level = (db, math::db_to_gain(db));
            }
            let x = [inp[0][i], inp[1][i]];
            let mut y = [0.0; 2];
            for (side, c) in self.channels[..sides].iter_mut().enumerate() {
                let Channel {
                    oversampler,
                    feedback,
                    transistor,
                    diodes,
                    ..
                } = c;
                let clipped = oversampler.process(x[side], |v| {
                    // tanh(x + bias) − tanh(bias): even and odd harmonics.
                    let boosted = (transistor.tick(v * BOOST * 0.25 + BIAS) - rest) * 4.0;
                    CLIP * diodes.tick(feedback.lowpass(gain * boosted) / CLIP)
                });
                // The stack loses about 6 dB; make it up so Tone only tilts.
                let stacked = 2.0
                    * ((1.0 - tone) * c.stack_lp.lowpass(clipped)
                        + tone * c.stack_hp.highpass(clipped));
                y[side] = c.dc.tick(stacked) * level.1;
            }
            out_l[i] = y[0];
            out_r[i] = y[sides - 1];
        }
        if twins {
            self.channels[1] = self.channels[0];
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    use super::*;

    const SR: f32 = 48_000.0;

    fn run(params: &[f32], input: &[f32]) -> Vec<f32> {
        let mut d = Distortion::new();
        d.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: input.len(),
        });
        d.reset(params);
        let (mut l, mut r) = (vec![0.0; input.len()], vec![0.0; input.len()]);
        let mut queue = confu_sdk::EventQueue::new();
        let transport = confu_sdk::Transport::default();
        d.process(&mut ProcessContext {
            frames: input.len(),
            params,
            events: &[],
            events_out: &mut queue,
            transport: &transport,
            connected_inputs: 0b11,
            inputs: &[input, input],
            outputs: &mut [&mut l, &mut r],
        });
        l
    }

    fn sine(f: f32, amplitude: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| amplitude * math::sin(core::f32::consts::TAU * f * i as f32 / SR))
            .collect()
    }

    #[test]
    fn tone_scoops_the_mids_between_its_ends() {
        // Small signal, so the stack alone shapes it: at middle Tone 900 Hz
        // sits lower than at either end of 200 Hz / 4 kHz relative to it.
        let level = |tone: f32, f: f32| {
            let out = run(&[0.0, tone, 0.0], &sine(f, 0.001, 48_000));
            out[24_000..].iter().fold(0.0f32, |m, x| m.max(x.abs()))
        };
        let scoop = level(0.5, 900.0);
        assert!(scoop < level(0.0, 200.0) && scoop < level(1.0, 4_000.0));
    }

    #[test]
    fn silence_stays_silent_and_output_is_bounded() {
        assert!(
            run(&[0.6, 0.5, 0.0], &vec![0.0; 4_800])
                .iter()
                .all(|&y| y == 0.0)
        );
        let loud = run(&[1.0, 1.0, 12.0], &sine(440.0, 1.0, 48_000));
        assert!(loud.iter().all(|y| y.is_finite() && y.abs() < 8.0));
    }
}
