//! `confu.mixer`: eight mono channels to a stereo bus plus two mono sends.
//!
//! Per channel: gain (dB), pan (constant power), mute, solo, send A, send B.
//! Sends are post-fader. If any channel is soloed, unsoloed channels are
//! silent. Every gain change, including mute and solo, is smoothed, so
//! nothing clicks.

use confu_dsp::{math, smooth::OnePole};
use confu_sdk::{
    Curve, Module, ModuleDescriptor, ModuleKind, ParamDescriptor, PortDescriptor, PortKind,
    PrepareContext, ProcessContext, Smoothing, Unit,
};

/// Channels.
pub const CHANNELS: usize = 8;
/// Params per channel, in order: gain, pan, mute, solo, send_a, send_b.
pub const PER_CHANNEL: usize = 6;

const GAIN: usize = 0;
const PAN: usize = 1;
const MUTE: usize = 2;
const SOLO: usize = 3;
const SEND_A: usize = 4;
const SEND_B: usize = 5;

/// Gain smoothing time constant.
const SMOOTH_MS: f32 = 8.0;

macro_rules! channel {
    ($n:literal) => {
        [
            ParamDescriptor {
                id: concat!("ch", $n, "_gain"),
                name: concat!("Ch ", $n, " Gain"),
                unit: Unit::Db,
                min: -60.0,
                max: 12.0,
                default: 0.0,
                curve: Curve::Linear,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_pan"),
                name: concat!("Ch ", $n, " Pan"),
                unit: Unit::None,
                min: -1.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Linear,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_mute"),
                name: concat!("Ch ", $n, " Mute"),
                unit: Unit::None,
                min: 0.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Stepped(2),
                smoothing: Smoothing::None,
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_solo"),
                name: concat!("Ch ", $n, " Solo"),
                unit: Unit::None,
                min: 0.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Stepped(2),
                smoothing: Smoothing::None,
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_send_a"),
                name: concat!("Ch ", $n, " Send A"),
                unit: Unit::Percent,
                min: 0.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Linear,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
            },
            ParamDescriptor {
                id: concat!("ch", $n, "_send_b"),
                name: concat!("Ch ", $n, " Send B"),
                unit: Unit::Percent,
                min: 0.0,
                max: 1.0,
                default: 0.0,
                curve: Curve::Linear,
                smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
            },
        ]
    };
}

const fn flatten(ch: [[ParamDescriptor; PER_CHANNEL]; CHANNELS]) -> [ParamDescriptor; 48] {
    let mut out = [ch[0][0]; 48];
    let mut i = 0;
    while i < 48 {
        out[i] = ch[i / PER_CHANNEL][i % PER_CHANNEL];
        i += 1;
    }
    out
}

const PARAMS: [ParamDescriptor; CHANNELS * PER_CHANNEL] = flatten([
    channel!(1),
    channel!(2),
    channel!(3),
    channel!(4),
    channel!(5),
    channel!(6),
    channel!(7),
    channel!(8),
]);

const fn port(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

const INPUTS: [PortDescriptor; CHANNELS] = [
    port("ch1", "Ch 1"),
    port("ch2", "Ch 2"),
    port("ch3", "Ch 3"),
    port("ch4", "Ch 4"),
    port("ch5", "Ch 5"),
    port("ch6", "Ch 6"),
    port("ch7", "Ch 7"),
    port("ch8", "Ch 8"),
];

const OUTPUTS: [PortDescriptor; 4] = [
    port("l", "Left"),
    port("r", "Right"),
    port("send_a", "Send A"),
    port("send_b", "Send B"),
];

/// Descriptor for `confu.mixer`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.mixer",
    name: "Mixer",
    version: 1,
    kind: ModuleKind::Mixer,
    params: &PARAMS,
    inputs: &INPUTS,
    outputs: &OUTPUTS,
};

/// Smoothed linear gains of one channel: left, right, send A, send B.
#[derive(Clone, Copy, Debug)]
struct Strip {
    gains: [OnePole; 4],
}

/// The mixer.
#[derive(Debug)]
pub struct Mixer {
    strips: [Strip; CHANNELS],
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}

/// Target gains for one channel: (left, right, send A, send B).
fn targets(params: &[f32], ch: usize, any_solo: bool) -> [f32; 4] {
    let p = &params[ch * PER_CHANNEL..(ch + 1) * PER_CHANNEL];
    let audible = p[MUTE] < 0.5 && (!any_solo || p[SOLO] >= 0.5);
    let gain = if audible {
        math::db_to_gain(p[GAIN])
    } else {
        0.0
    };
    // Constant power: -3 dB per side at centre.
    let angle = (p[PAN] + 1.0) * core::f32::consts::FRAC_PI_4;
    [
        gain * math::cos(angle),
        gain * math::sin(angle),
        gain * p[SEND_A],
        gain * p[SEND_B],
    ]
}

fn any_solo(params: &[f32]) -> bool {
    (0..CHANNELS).any(|ch| params[ch * PER_CHANNEL + SOLO] >= 0.5)
}

impl Mixer {
    /// A mixer at default params.
    pub fn new() -> Self {
        let mut m = Self {
            strips: [Strip {
                gains: [OnePole::new(0.0); 4],
            }; CHANNELS],
        };
        m.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: 128,
        });
        m
    }
}

impl Module for Mixer {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        for s in &mut self.strips {
            for g in &mut s.gains {
                g.set_time(SMOOTH_MS, ctx.sample_rate);
            }
        }
    }

    fn reset(&mut self, params: &[f32]) {
        let solo = any_solo(params);
        for (ch, s) in self.strips.iter_mut().enumerate() {
            for (g, t) in s.gains.iter_mut().zip(targets(params, ch, solo)) {
                g.reset(t);
            }
        }
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let n = ctx.frames;
        let solo = any_solo(ctx.params);
        let [l, r, a, b] = ctx.outputs else {
            return;
        };
        for out in [&mut *l, &mut *r, &mut *a, &mut *b] {
            out[..n].fill(0.0);
        }
        for (ch, strip) in self.strips.iter_mut().enumerate() {
            for (g, t) in strip.gains.iter_mut().zip(targets(ctx.params, ch, solo)) {
                g.set_target(t);
            }
            let input = &ctx.inputs[ch][..n];
            for i in 0..n {
                let x = input[i];
                let [gl, gr, ga, gb] = strip.gains.each_mut().map(OnePole::tick);
                l[i] += x * gl;
                r[i] += x * gr;
                a[i] += x * ga;
                b[i] += x * gb;
            }
        }
    }
}
