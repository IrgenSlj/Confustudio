//! `confu.mixer`: eight mono or stereo channels to a stereo bus plus two mono sends.
//!
//! Per channel: gain (dB), pan (constant power), mute, solo, send A, send B.
//! Sends are post-fader. If any channel is soloed, unsoloed channels are
//! silent. Every gain change, including mute and solo, is smoothed, so
//! nothing clicks.

use confu_dsp::{math, smooth::OnePole};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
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
                labels: &[],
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
                labels: &[],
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
                labels: &[],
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
                labels: &[],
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
                labels: &[],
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
                labels: &[],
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

const INPUTS: [PortDescriptor; 3 * CHANNELS] = [
    port("ch1", "Ch 1"),
    port("ch2", "Ch 2"),
    port("ch3", "Ch 3"),
    port("ch4", "Ch 4"),
    port("ch5", "Ch 5"),
    port("ch6", "Ch 6"),
    port("ch7", "Ch 7"),
    port("ch8", "Ch 8"),
    port("ch1_l", "Ch 1 Left"),
    port("ch1_r", "Ch 1 Right"),
    port("ch2_l", "Ch 2 Left"),
    port("ch2_r", "Ch 2 Right"),
    port("ch3_l", "Ch 3 Left"),
    port("ch3_r", "Ch 3 Right"),
    port("ch4_l", "Ch 4 Left"),
    port("ch4_r", "Ch 4 Right"),
    port("ch5_l", "Ch 5 Left"),
    port("ch5_r", "Ch 5 Right"),
    port("ch6_l", "Ch 6 Left"),
    port("ch6_r", "Ch 6 Right"),
    port("ch7_l", "Ch 7 Left"),
    port("ch7_r", "Ch 7 Right"),
    port("ch8_l", "Ch 8 Left"),
    port("ch8_r", "Ch 8 Right"),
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
    version: 3,
    kind: ModuleKind::Mixer,
    params: &PARAMS,
    inputs: &INPUTS,
    outputs: &OUTPUTS,
    block: Block {
        family: Family::Utility,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &[
            "ch1_gain", "ch2_gain", "ch3_gain", "ch4_gain", "ch5_gain", "ch6_gain", "ch7_gain",
            "ch8_gain",
        ],
        pages: &[
            Page {
                name: "Ch 1",
                params: &[
                    "ch1_gain",
                    "ch1_pan",
                    "ch1_mute",
                    "ch1_solo",
                    "ch1_send_a",
                    "ch1_send_b",
                ],
            },
            Page {
                name: "Ch 2",
                params: &[
                    "ch2_gain",
                    "ch2_pan",
                    "ch2_mute",
                    "ch2_solo",
                    "ch2_send_a",
                    "ch2_send_b",
                ],
            },
            Page {
                name: "Ch 3",
                params: &[
                    "ch3_gain",
                    "ch3_pan",
                    "ch3_mute",
                    "ch3_solo",
                    "ch3_send_a",
                    "ch3_send_b",
                ],
            },
            Page {
                name: "Ch 4",
                params: &[
                    "ch4_gain",
                    "ch4_pan",
                    "ch4_mute",
                    "ch4_solo",
                    "ch4_send_a",
                    "ch4_send_b",
                ],
            },
            Page {
                name: "Ch 5",
                params: &[
                    "ch5_gain",
                    "ch5_pan",
                    "ch5_mute",
                    "ch5_solo",
                    "ch5_send_a",
                    "ch5_send_b",
                ],
            },
            Page {
                name: "Ch 6",
                params: &[
                    "ch6_gain",
                    "ch6_pan",
                    "ch6_mute",
                    "ch6_solo",
                    "ch6_send_a",
                    "ch6_send_b",
                ],
            },
            Page {
                name: "Ch 7",
                params: &[
                    "ch7_gain",
                    "ch7_pan",
                    "ch7_mute",
                    "ch7_solo",
                    "ch7_send_a",
                    "ch7_send_b",
                ],
            },
            Page {
                name: "Ch 8",
                params: &[
                    "ch8_gain",
                    "ch8_pan",
                    "ch8_mute",
                    "ch8_solo",
                    "ch8_send_a",
                    "ch8_send_b",
                ],
            },
        ],
    },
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
        let connected = ctx.connected_inputs;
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
            let stereo = CHANNELS + 2 * ch;
            if connected & (3 << stereo) == 0 {
                let input = &ctx.inputs[ch][..n];
                for i in 0..n {
                    let x = input[i];
                    let [gl, gr, ga, gb] = strip.gains.each_mut().map(OnePole::tick);
                    l[i] += x * gl;
                    r[i] += x * gr;
                    a[i] += x * ga;
                    b[i] += x * gb;
                }
            } else {
                let left = &ctx.inputs[stereo][..n];
                let right = &ctx.inputs[stereo + 1][..n];
                for i in 0..n {
                    let [gl, gr, ga, gb] = strip.gains.each_mut().map(OnePole::tick);
                    l[i] += left[i] * (gl * core::f32::consts::SQRT_2);
                    r[i] += right[i] * (gr * core::f32::consts::SQRT_2);
                    let send = (left[i] + right[i]) * 0.5;
                    a[i] += send * ga;
                    b[i] += send * gb;
                }
            }
        }
    }
}

/// The mono and stereo input port IDs for a zero-based channel.
pub fn channel_ports(channel: usize) -> Option<(&'static str, &'static str, &'static str)> {
    if channel >= CHANNELS {
        return None;
    }
    let stereo = CHANNELS + channel * 2;
    Some((INPUTS[channel].id, INPUTS[stereo].id, INPUTS[stereo + 1].id))
}
