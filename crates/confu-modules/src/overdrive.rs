//! `confu.overdrive`: BadDog, a warm op-amp overdrive.
//!
//! The classic non-inverting soft-clipping stage: the op-amp adds a clipped
//! copy of the signal to the clean one (`y = x + clip(...)`), so the drive
//! never loses the note's attack and body. Inside the loop:
//!
//! - a 720 Hz high-pass (the ground leg's RC): only mids and highs are
//!   driven, which gives the mid hump and keeps the low end tight;
//! - gain from about 21 to 41 dB with the Drive knob (audio taper);
//! - a low-pass from the feedback capacitor that falls from about 60 kHz to
//!   5.7 kHz as the gain rises, taming fizz at high drive;
//! - two diodes in the feedback path, modelled as a `tanh` soft clip.
//!
//! The loop runs at 4× ([`Oversampler4x`]) with the clip antiderivative
//! anti-aliased ([`Adaa`]): at 40 dB of loop gain `tanh` is nearly a square
//! wave, and 4× alone folds its upper harmonics back at about −31 dB; after it, a low-pass Tone
//! (about 0.7 to 6 kHz), a DC blocker and Level.

use confu_dsp::{
    filter::OnePole,
    math,
    oversample::{self, Oversampler4x},
    saturate::{Adaa, DcBlocker, Tanh},
    smooth::Smoother,
    twins::Twins,
};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

const DRIVE: usize = 0;
const TONE: usize = 1;
const LEVEL: usize = 2;

/// The loop's ground-leg high-pass.
const LOOP_HP_HZ: f32 = 720.0;
/// Feedback resistance at Drive 0 and its pot, and the loop's resistor to
/// ground and feedback capacitor (ohms, farads).
const R_MIN: f32 = 51.0e3;
const R_POT: f32 = 500.0e3;
const R_GROUND: f32 = 4.7e3;
const C_FEEDBACK: f32 = 51.0e-12;
/// Diode knee, in full-scale units.
const KNEE: f32 = 0.6;

const PARAMS: [ParamDescriptor; 3] = [
    ParamDescriptor {
        id: "drive",
        name: "Drive",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.5,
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

/// Descriptor for `confu.overdrive`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.overdrive",
    name: "BadDog",
    version: 1,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &PORTS,
    outputs: &PORTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["drive", "tone", "level"],
        pages: &[Page {
            name: "Bite",
            params: &["drive", "tone", "level"],
        }],
    },
};

/// Gain of the loop and its feedback low-pass corner for a Drive setting.
pub fn loop_shape(drive: f32) -> (f32, f32) {
    let r = R_MIN + drive * drive * R_POT;
    (
        1.0 + r / R_GROUND,
        1.0 / (core::f32::consts::TAU * r * C_FEEDBACK),
    )
}

/// Tone low-pass corner.
fn tone_hz(tone: f32) -> f32 {
    700.0 * math::exp2(tone * 3.1)
}

#[derive(Clone, Copy, Debug, Default)]
struct Channel {
    oversampler: Oversampler4x,
    loop_hp: OnePole,
    loop_lp: OnePole,
    diodes: Adaa<Tanh>,
    tone: OnePole,
    dc: DcBlocker,
}

/// The overdrive.
#[derive(Debug)]
pub struct Overdrive {
    sample_rate: f32,
    channels: [Channel; 2],
    twins: Twins,
    drive: Smoother,
    tone: Smoother,
    level: Smoother,
    /// Level as a gain.
    gain: math::Gain,
    /// The Drive and Tone the corners were last tuned to.
    tuned: [f32; 2],
}

impl Default for Overdrive {
    fn default() -> Self {
        Self::new()
    }
}

impl Overdrive {
    /// An overdrive at default params.
    pub fn new() -> Self {
        let mut o = Self {
            sample_rate: 48_000.0,
            channels: [Channel::default(); 2],
            twins: Twins::default(),
            drive: Smoother::new(PARAMS[DRIVE].smoothing, PARAMS[DRIVE].default, 48_000.0),
            tone: Smoother::new(PARAMS[TONE].smoothing, PARAMS[TONE].default, 48_000.0),
            level: Smoother::new(PARAMS[LEVEL].smoothing, PARAMS[LEVEL].default, 48_000.0),
            gain: math::Gain::default(),
            tuned: [PARAMS[DRIVE].default, PARAMS[TONE].default],
        };
        o.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: 128,
        });
        o.reset(&PARAMS.map(|p| p.default));
        o
    }

    fn tune(&mut self, drive: f32, tone: f32) {
        self.tuned = [drive, tone];
        let fast = oversample::rate_4x(self.sample_rate);
        let (_, corner) = loop_shape(drive);
        for c in &mut self.channels {
            c.loop_lp.set(corner, fast);
            c.tone.set(tone_hz(tone), self.sample_rate);
        }
    }
}

impl Module for Overdrive {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn latency_frames(&self) -> usize {
        oversample::latency_4x(self.sample_rate)
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        let sr = ctx.sample_rate;
        self.drive = Smoother::new(PARAMS[DRIVE].smoothing, PARAMS[DRIVE].default, sr);
        self.tone = Smoother::new(PARAMS[TONE].smoothing, PARAMS[TONE].default, sr);
        self.level = Smoother::new(PARAMS[LEVEL].smoothing, PARAMS[LEVEL].default, sr);
        for c in &mut self.channels {
            c.oversampler.set_rate(sr);
            c.loop_hp.set(LOOP_HP_HZ, oversample::rate_4x(sr));
            c.dc.set(10.0, sr);
        }
        // The corners are to be tuned again, for this rate.
        self.tuned = [f32::NAN; 2];
    }

    fn reset(&mut self, params: &[f32]) {
        for c in &mut self.channels {
            c.oversampler.reset();
            c.loop_hp.reset();
            c.loop_lp.reset();
            c.diodes.reset();
            c.tone.reset();
            c.dc.reset();
        }
        self.twins.reset();
        self.drive.reset(params[DRIVE]);
        self.tone.reset(params[TONE]);
        self.level.reset(params[LEVEL]);
        self.tune(params[DRIVE], params[TONE]);
    }

    fn at_rest(&self) -> bool {
        [&self.drive, &self.tone, &self.level]
            .iter()
            .all(|s| s.settled())
            && self.tuned.map(f32::to_bits)
                == [self.drive.value(), self.tone.value()].map(f32::to_bits)
            && self.channels.iter().all(|c| {
                c.oversampler.is_silent()
                    && c.loop_hp.is_silent()
                    && c.loop_lp.is_silent()
                    && c.diodes.rests_at(0.0)
                    && c.tone.is_silent()
                    && c.dc.is_silent()
            })
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let p = ctx.params;
        self.drive.set_target(p[DRIVE]);
        self.tone.set_target(p[TONE]);
        self.level.set_target(p[LEVEL]);
        let inp = ctx.inputs;
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        let twins = self
            .twins
            .hold(&inp[0][..ctx.frames], &inp[1][..ctx.frames]);
        let sides = if twins { 1 } else { 2 };
        for i in 0..ctx.frames {
            let (drive, tone) = (self.drive.tick(), self.tone.tick());
            // Corners follow the knobs every 16 frames of the engine grid
            // (cheap, smooth under the 30 ms glide, block-size invariant).
            if (ctx.transport.frame + i as u64).is_multiple_of(16)
                && [drive, tone].map(f32::to_bits) != self.tuned.map(f32::to_bits)
            {
                self.tune(drive, tone);
            }
            let gain = loop_shape(drive).0;
            let level = self.gain.of(self.level.tick());
            let x = [inp[0][i], inp[1][i]];
            let mut y = [0.0; 2];
            for (side, c) in self.channels[..sides].iter_mut().enumerate() {
                let Channel {
                    oversampler,
                    loop_hp,
                    loop_lp,
                    diodes,
                    ..
                } = c;
                let driven = oversampler.process(x[side], |v| {
                    let pushed = loop_lp.lowpass(gain * loop_hp.highpass(v));
                    v + KNEE * diodes.tick(pushed / KNEE)
                });
                y[side] = c.dc.tick(c.tone.lowpass(driven)) * level;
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
        let mut o = Overdrive::new();
        o.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: input.len(),
        });
        o.reset(params);
        let (mut l, mut r) = (vec![0.0; input.len()], vec![0.0; input.len()]);
        let mut queue = confu_sdk::EventQueue::new();
        let transport = confu_sdk::Transport::default();
        o.process(&mut ProcessContext {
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

    fn rms(v: &[f32]) -> f32 {
        (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt()
    }

    #[test]
    fn drive_follows_the_circuit() {
        let (lo, lo_corner) = loop_shape(0.0);
        let (hi, hi_corner) = loop_shape(1.0);
        assert!((20.0 * math::log10(lo) - 21.5).abs() < 0.5, "{lo}");
        assert!((20.0 * math::log10(hi) - 41.4).abs() < 0.5, "{hi}");
        assert!(lo_corner > 50_000.0 && (hi_corner - 5_660.0).abs() < 100.0);
    }

    #[test]
    fn the_lows_stay_clean_and_the_mids_bite() {
        // Small signal (below the diodes): the loop's high-pass gives 1 kHz
        // about 15 dB more gain than 100 Hz (the mid hump, the tight lows).
        let p = [1.0, 1.0, 0.0];
        let low = run(&p, &sine(100.0, 0.001, 48_000));
        let mid = run(&p, &sine(1_000.0, 0.001, 48_000));
        let gain = |out: &[f32]| {
            20.0 * math::log10(rms(&out[24_000..]) / (0.001 * core::f32::consts::FRAC_1_SQRT_2))
        };
        assert!(
            gain(&mid) - gain(&low) > 12.0,
            "mid hump: low {:.1} dB, mid {:.1} dB",
            gain(&low),
            gain(&mid)
        );
    }

    #[test]
    fn silence_stays_silent_and_output_is_bounded() {
        assert!(
            run(&[0.5, 0.5, 0.0], &vec![0.0; 4_800])
                .iter()
                .all(|&y| y == 0.0)
        );
        let loud = run(&[1.0, 1.0, 0.0], &sine(440.0, 1.0, 48_000));
        assert!(loud.iter().all(|y| y.is_finite() && y.abs() < 2.0));
    }
}
