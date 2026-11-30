//! `confu.reverb`: an eight-line feedback delay network reverb.
//!
//! Mono in, stereo out. Pre-delay → four series all-pass diffusers → eight
//! delay lines mixed by a Householder matrix (lossless, so decay is set
//! exactly by the per-line gains) with a damping low-pass in each line.
//! Decay time is the RT60 at low frequencies.

use confu_dsp::{math, smooth::OnePole};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

const SIZE: usize = 0;
const DECAY: usize = 1;
const DAMPING: usize = 2;
const PREDELAY: usize = 3;
const MIX: usize = 4;
const DRY: usize = 5;

const PARAMS: [ParamDescriptor; 6] = [
    ParamDescriptor {
        id: "size",
        name: "Size",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.6,
        curve: Curve::Linear,
        smoothing: Smoothing::None,
        labels: &[],
    },
    ParamDescriptor {
        id: "decay",
        name: "Decay",
        unit: Unit::None,
        min: 0.2,
        max: 12.0,
        default: 2.2,
        curve: Curve::Exponential,
        smoothing: Smoothing::None,
        labels: &[],
    },
    ParamDescriptor {
        id: "damping",
        name: "Damping",
        unit: Unit::Hz,
        min: 1_000.0,
        max: 18_000.0,
        default: 6_000.0,
        curve: Curve::Exponential,
        smoothing: Smoothing::None,
        labels: &[],
    },
    ParamDescriptor {
        id: "predelay",
        name: "Pre-delay",
        unit: Unit::Ms,
        min: 0.0,
        max: 200.0,
        default: 15.0,
        curve: Curve::Linear,
        smoothing: Smoothing::None,
        labels: &[],
    },
    ParamDescriptor {
        id: "mix",
        name: "Wet",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 1.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "dry",
        name: "Dry",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    },
];

const fn input(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

const INPUTS: [PortDescriptor; 3] = [
    input("in", "Mono Send"),
    input("l", "Left"),
    input("r", "Right"),
];

const OUTPUTS: [PortDescriptor; 2] = [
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
];

/// Descriptor for `confu.reverb`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.reverb",
    name: "Reverb",
    version: 3,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &INPUTS,
    outputs: &OUTPUTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["size", "decay", "damping", "mix", "dry"],
        pages: &[Page {
            name: "Reverb",
            params: &["size", "decay", "damping", "predelay", "mix", "dry"],
        }],
    },
};

const LINES: usize = 8;
/// Line lengths in ms at size 1 (mutually prime in samples at common rates).
const LINE_MS: [f32; LINES] = [43.1, 51.7, 59.3, 67.9, 74.3, 83.9, 91.1, 101.3];
/// Diffuser lengths in ms.
const DIFFUSER_MS: [f32; 4] = [4.77, 3.59, 2.73, 1.73];
const DIFFUSION: f32 = 0.6;
const MAX_PREDELAY_MS: f32 = 200.0;

#[derive(Debug, Default)]
struct Line {
    buf: Vec<f32>,
    len: usize,
    pos: usize,
}

impl Line {
    fn with_capacity(samples: usize) -> Self {
        Self {
            buf: vec![0.0; samples.max(1)],
            len: samples.max(1),
            pos: 0,
        }
    }
    #[inline]
    fn read(&self) -> f32 {
        self.buf[self.pos]
    }
    #[inline]
    fn write_advance(&mut self, x: f32) {
        self.buf[self.pos] = x;
        self.pos += 1;
        if self.pos >= self.len {
            self.pos = 0;
        }
    }
    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
    }
}

/// The reverb.
#[derive(Debug, Default)]
pub struct Reverb {
    predelay: Line,
    diffusers: [Line; 4],
    lines: [Line; LINES],
    gains: [f32; LINES],
    damp_state: [f32; LINES],
    damp: f32,
    mix: OnePole,
    dry: OnePole,
    sample_rate: f32,
    applied: [f32; 4],
}

impl Reverb {
    /// A reverb; call `prepare` before use.
    pub fn new() -> Self {
        Self::default()
    }

    fn configure(&mut self, p: &[f32]) {
        let sr = self.sample_rate;
        let scale = 0.35 + 0.65 * p[SIZE];
        for (line, ms) in self.lines.iter_mut().zip(LINE_MS) {
            line.len = ((ms * scale * 0.001 * sr) as usize).clamp(1, line.buf.len());
            line.pos %= line.len;
        }
        for (g, line) in self.gains.iter_mut().zip(&self.lines) {
            // -60 dB after `decay` seconds.
            *g = math::pow(10.0, -3.0 * line.len as f32 / (p[DECAY] * sr));
        }
        self.damp = 1.0 - math::exp(-math::TAU * p[DAMPING] / sr);
        self.predelay.len = ((p[PREDELAY] * 0.001 * sr) as usize).clamp(1, self.predelay.buf.len());
        self.predelay.pos %= self.predelay.len;
        self.applied = [p[SIZE], p[DECAY], p[DAMPING], p[PREDELAY]];
    }
}

impl Module for Reverb {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        let sr = ctx.sample_rate;
        self.sample_rate = sr;
        let samples = |ms: f32| (ms * 0.001 * sr) as usize + 2;
        self.predelay = Line::with_capacity(samples(MAX_PREDELAY_MS));
        self.diffusers = DIFFUSER_MS.map(|ms| Line::with_capacity(samples(ms)));
        self.lines = LINE_MS.map(|ms| Line::with_capacity(samples(ms)));
        self.dry.set_time(20.0, ctx.sample_rate);
        self.mix.set_time(20.0, sr);
        self.configure(&PARAMS.map(|p| p.default));
    }

    fn reset(&mut self, params: &[f32]) {
        self.predelay.clear();
        for l in self.diffusers.iter_mut().chain(self.lines.iter_mut()) {
            l.clear();
        }
        self.damp_state = [0.0; LINES];
        self.mix.reset(params[MIX]);
        self.dry.reset(params[DRY]);
        if self.sample_rate > 0.0 {
            self.configure(params);
        }
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        if self.lines[0].buf.is_empty() {
            return;
        }
        let p = ctx.params;
        if self.applied != [p[SIZE], p[DECAY], p[DAMPING], p[PREDELAY]] {
            self.configure(p);
        }
        self.mix.set_target(p[MIX]);
        self.dry.set_target(ctx.params[DRY]);
        let stereo = ctx.input_connected(1) || ctx.input_connected(2);
        let [send, left, right, ..] = ctx.inputs else {
            return;
        };
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        for i in 0..ctx.frames {
            let mut x = self.predelay.read();
            let input = if stereo {
                (left[i] + right[i]) * 0.5
            } else {
                send[i]
            };
            self.predelay.write_advance(input);
            for d in &mut self.diffusers {
                // Schroeder all-pass.
                let delayed = d.read();
                let v = x + DIFFUSION * delayed;
                d.write_advance(v);
                x = delayed - DIFFUSION * v;
            }

            let mut taps = [0.0_f32; LINES];
            for (t, line) in taps.iter_mut().zip(&self.lines) {
                *t = line.read();
            }
            let (mut l, mut r) = (0.0, 0.0);
            for (k, t) in taps.iter().enumerate() {
                if k % 2 == 0 {
                    l += t;
                } else {
                    r += t;
                }
            }
            // Householder reflection: y = t − (2/N)·Σt. Lossless.
            let sum: f32 = taps.iter().sum::<f32>() * (2.0 / LINES as f32);
            let damp = self.damp;
            let lines = self
                .lines
                .iter_mut()
                .zip(&self.gains)
                .zip(&mut self.damp_state);
            for (k, ((line, gain), s)) in lines.enumerate() {
                let fed = (taps[k] - sum) * gain;
                *s += (fed - *s) * damp;
                if math::abs(*s) < 1.0e-20 {
                    *s = 0.0;
                }
                let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
                line.write_advance(*s + sign * 0.35 * x);
            }
            let wet = self.mix.tick() * 0.5;
            let dry = self.dry.tick();
            if stereo {
                out_l[i] = wet * l + dry * left[i];
                out_r[i] = wet * r + dry * right[i];
            } else {
                out_l[i] = wet * l;
                out_r[i] = wet * r;
            }
        }
    }
}
