//! `confu.delay`: tempo-synced stereo ping-pong delay.
//!
//! Mono in (typically a mixer send), stereo out. The left line feeds the
//! right, the right feeds back into the left through a damping low-pass.
//! Time changes glide (like tape) instead of clicking.

use confu_dsp::{math, rest::Stillness, smooth::OnePole};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Transport, Unit,
};

const TIME: usize = 0;
const FEEDBACK: usize = 1;
const TONE: usize = 2;
const MIX: usize = 3;
const DRY: usize = 4;

/// Delay times in beats for the `time` param: 1/16, 1/8, dotted 1/8, 1/4,
/// dotted 1/4, 1/2.
pub const DIVISIONS: [f64; 6] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0];

/// Longest delay, in seconds; longer synced times are clamped.
pub const MAX_SECONDS: f32 = 3.0;

const PARAMS: [ParamDescriptor; 5] = [
    ParamDescriptor {
        id: "time",
        name: "Time",
        unit: Unit::None,
        min: 0.0,
        max: 5.0,
        default: 2.0,
        curve: Curve::Stepped(6),
        smoothing: Smoothing::None,
        labels: &["1/16", "1/8", "3/16", "1/4", "3/8", "1/2"],
    },
    ParamDescriptor {
        id: "feedback",
        name: "Feedback",
        unit: Unit::Percent,
        min: 0.0,
        max: 0.95,
        default: 0.45,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "tone",
        name: "Tone",
        unit: Unit::Hz,
        min: 500.0,
        max: 16_000.0,
        default: 4_000.0,
        curve: Curve::Exponential,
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
        curve: Curve::Fader,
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

/// Its code name, empty for now: it shows its plain name.
const CODE_NAME: &str = "";

/// Descriptor for `confu.delay`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.delay",
    name: crate::named(CODE_NAME, "Delay"),
    version: 4,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &INPUTS,
    outputs: &OUTPUTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["time", "feedback", "tone", "mix", "dry"],
        pages: &[Page {
            name: "Delay",
            params: &["time", "feedback", "tone", "mix", "dry"],
        }],
    },
};

/// The delay.
#[derive(Debug, Default)]
pub struct Delay {
    lines: [Vec<f32>; 2],
    write: usize,
    still: [Stillness; 2],
    time: OnePole,
    feedback: OnePole,
    mix: OnePole,
    dry: OnePole,
    damp: f32,
    damp_state: f32,
    sample_rate: f32,
}

impl Delay {
    /// A delay; call `prepare` before use.
    pub fn new() -> Self {
        Self::default()
    }

    fn target_samples(&self, params: &[f32], tempo: f64) -> f32 {
        let index = (libm::roundf(params[TIME]) as usize).min(DIVISIONS.len() - 1);
        let seconds = DIVISIONS[index] * 60.0 / tempo;
        (seconds as f32 * self.sample_rate).clamp(1.0, self.capacity() as f32 - 2.0)
    }

    fn capacity(&self) -> usize {
        self.lines[0].len()
    }

    /// Reads `delay` samples behind the write head, interpolating linearly.
    /// The whole and fractional parts are split before indexing, so the
    /// fraction keeps full precision however long the line is.
    #[inline]
    fn read(line: &[f32], write: usize, delay: f32) -> f32 {
        let len = line.len();
        let whole = delay as usize;
        let frac = delay - whole as f32;
        let newer = line[(write + len - whole) % len];
        let older = line[(write + 2 * len - whole - 1) % len];
        newer + (older - newer) * frac
    }
}

impl Module for Delay {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        let len = (MAX_SECONDS * ctx.sample_rate) as usize + 4;
        self.lines = [vec![0.0; len], vec![0.0; len]];
        self.time.set_time(120.0, ctx.sample_rate);
        self.feedback.set_time(20.0, ctx.sample_rate);
        self.dry.set_time(20.0, ctx.sample_rate);
        self.mix.set_time(20.0, ctx.sample_rate);
    }

    fn reset(&mut self, params: &[f32]) {
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.write = 0;
        self.still.iter_mut().for_each(Stillness::clear);
        self.damp_state = 0.0;
        // No transport yet: start at 120 BPM; the first block glides to tempo.
        let t = self.target_samples(params, 120.0);
        self.time.reset(t);
        self.feedback.reset(params[FEEDBACK]);
        self.mix.reset(params[MIX]);
        self.dry.reset(params[DRY]);
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        if self.capacity() == 0 {
            return;
        }
        let target = self.target_samples(ctx.params, ctx.transport.tempo);
        self.time.set_target(target);
        self.feedback.set_target(ctx.params[FEEDBACK]);
        self.mix.set_target(ctx.params[MIX]);
        self.damp = 1.0 - math::exp(-math::TAU * ctx.params[TONE] / self.sample_rate);
        self.dry.set_target(ctx.params[DRY]);
        let stereo = ctx.input_connected(1) || ctx.input_connected(2);
        let [send, left, right, ..] = ctx.inputs else {
            return;
        };
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        let len = self.capacity();
        for i in 0..ctx.frames {
            let delay = self.time.tick();
            let fb = self.feedback.tick();
            let wet = self.mix.tick();
            let l = Self::read(&self.lines[0], self.write, delay);
            let r = Self::read(&self.lines[1], self.write, delay);
            self.damp_state += (r - self.damp_state) * self.damp;
            if math::abs(self.damp_state) < 1.0e-20 {
                self.damp_state = 0.0;
            }
            let input = if stereo {
                (left[i] + right[i]) * 0.5
            } else {
                send[i]
            };
            self.lines[0][self.write] = input + fb * self.damp_state;
            self.lines[1][self.write] = l;
            self.write = (self.write + 1) % len;
            let dry = self.dry.tick();
            if stereo {
                out_l[i] = wet * l + dry * left[i];
                out_r[i] = wet * r + dry * right[i];
            } else {
                out_l[i] = wet * l;
                out_r[i] = wet * r;
            }
        }
        for (still, line) in self.still.iter_mut().zip(&self.lines) {
            still.hear(line, self.write, ctx.frames);
        }
    }

    fn at_rest(&self) -> bool {
        self.damp_state == 0.0
            && [&self.time, &self.feedback, &self.mix, &self.dry]
                .iter()
                .all(|s| s.settled())
            && self.still.iter().all(|s| s.fills(self.capacity()))
    }

    fn skip(&mut self, _: &Transport, frames: usize) {
        self.write = (self.write + frames) % self.capacity().max(1);
    }
}
