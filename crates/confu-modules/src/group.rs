//! `confu.group`: a group bus strip.
//!
//! The mixer routes any channel to bus A–D instead of the main sum; each
//! group's inserts process that bus, and this strip ends it: gain (dB),
//! balance, mute, and two post-fader sends to the shared returns. It feeds
//! the master bus. Sends taken on the member channels go straight to the
//! returns, as on a console: the group's inserts never colour them.
//!
//! At rest (0 dB, centre, not muted, no sends) the strip passes its input
//! through bit-exactly, so a group without inserts equals the main sum.

use confu_dsp::{math, smooth::OnePole};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

const GAIN: usize = 0;
const PAN: usize = 1;
const MUTE: usize = 2;
const SEND_A: usize = 3;
const SEND_B: usize = 4;

/// Gain smoothing time constant, as on the mixer channels.
const SMOOTH_MS: f32 = 8.0;

const PARAMS: [ParamDescriptor; 5] = [
    ParamDescriptor {
        id: "gain",
        name: "Gain",
        unit: Unit::Db,
        min: -60.0,
        max: 12.0,
        default: 0.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
        labels: &[],
    },
    ParamDescriptor {
        id: "pan",
        name: "Balance",
        unit: Unit::None,
        min: -1.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
        labels: &[],
    },
    ParamDescriptor {
        id: "mute",
        name: "Mute",
        unit: Unit::None,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Stepped(2),
        smoothing: Smoothing::None,
        labels: &[],
    },
    ParamDescriptor {
        id: "send_a",
        name: "Send A",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
        labels: &[],
    },
    ParamDescriptor {
        id: "send_b",
        name: "Send B",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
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

const INPUTS: [PortDescriptor; 4] = [
    port("l", "Left"),
    port("r", "Right"),
    port("send_a", "Members' Send A"),
    port("send_b", "Members' Send B"),
];
const OUTPUTS: [PortDescriptor; 4] = [
    port("l", "Left"),
    port("r", "Right"),
    port("send_a", "Send A"),
    port("send_b", "Send B"),
];

/// Descriptor for `confu.group`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.group",
    name: "Group",
    version: 2,
    kind: ModuleKind::Mixer,
    params: &PARAMS,
    inputs: &INPUTS,
    outputs: &OUTPUTS,
    block: Block {
        family: Family::Utility,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["gain", "pan", "mute", "send_a", "send_b"],
        pages: &[Page {
            name: "Group",
            params: &["gain", "pan", "mute", "send_a", "send_b"],
        }],
    },
};

/// Target linear gains: left, right, send A, send B, and the plain fader
/// gain that carries the members' own sends.
fn targets(p: &[f32]) -> [f32; 5] {
    let gain = if p[MUTE] < 0.5 {
        confu_sdk::fader_gain(p[GAIN])
    } else {
        0.0
    };
    // Balance, as on a stereo mixer channel: centre is unity on both sides
    // and turning only lowers the opposite side.
    let angle = (p[PAN] + 1.0) * core::f32::consts::FRAC_PI_4;
    let sqrt2 = core::f32::consts::SQRT_2;
    let left = if p[PAN] <= 0.0 {
        1.0
    } else {
        sqrt2 * math::cos(angle)
    };
    let right = if p[PAN] >= 0.0 {
        1.0
    } else {
        sqrt2 * math::sin(angle)
    };
    [
        gain * left,
        gain * right,
        gain * p[SEND_A],
        gain * p[SEND_B],
        gain,
    ]
}

/// The group strip.
#[derive(Debug)]
pub struct Group {
    gains: [OnePole; 5],
}

impl Default for Group {
    fn default() -> Self {
        Self::new()
    }
}

impl Group {
    /// A strip at default params.
    pub fn new() -> Self {
        let mut g = Self {
            gains: [OnePole::new(0.0); 5],
        };
        g.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: 128,
        });
        g.reset(&PARAMS.map(|p| p.default));
        g
    }
}

impl Module for Group {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        for g in &mut self.gains {
            g.set_time(SMOOTH_MS, ctx.sample_rate);
        }
    }

    fn reset(&mut self, params: &[f32]) {
        for (g, t) in self.gains.iter_mut().zip(targets(params)) {
            g.reset(t);
        }
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        for (g, t) in self.gains.iter_mut().zip(targets(ctx.params)) {
            g.set_target(t);
        }
        let inp = ctx.inputs;
        let [l, r, a, b] = ctx.outputs else {
            return;
        };
        for i in 0..ctx.frames {
            let [gl, gr, ga, gb, g] = self.gains.each_mut().map(OnePole::tick);
            let (x, y) = (inp[0][i], inp[1][i]);
            l[i] = x * gl;
            r[i] = y * gr;
            // The members' sends follow the fader and mute, so the group
            // acts as one instrument: muted, its echoes stop too.
            let send = (x + y) * 0.5;
            a[i] = inp[2][i] * g + send * ga;
            b[i] = inp[3][i] * g + send * gb;
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    use super::*;

    fn run(params: &[f32], change: Option<&[f32]>) -> [Vec<f32>; 4] {
        const N: usize = 4_096;
        let mut g = Group::new();
        g.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: N,
        });
        g.reset(params);
        let left: Vec<f32> = (0..N).map(|i| math::sin(i as f32 * 0.03)).collect();
        let right: Vec<f32> = (0..N).map(|i| math::sin(i as f32 * 0.05) * 0.5).collect();
        let mut outs = [vec![0.0; N], vec![0.0; N], vec![0.0; N], vec![0.0; N]];
        let inputs: [&[f32]; 4] = [&left, &right, &right, &left];
        let [o0, o1, o2, o3] = &mut outs;
        let mut outputs: [&mut [f32]; 4] = [o0, o1, o2, o3];
        let params = change.unwrap_or(params);
        let mut queue = confu_sdk::EventQueue::new();
        let transport = confu_sdk::Transport::default();
        g.process(&mut ProcessContext {
            frames: N,
            inputs: &inputs,
            outputs: &mut outputs,
            params,
            connected_inputs: 0b1111,
            events: &[],
            events_out: &mut queue,
            transport: &transport,
        });
        outs
    }

    fn inputs() -> [Vec<f32>; 4] {
        const N: usize = 4_096;
        let left: Vec<f32> = (0..N).map(|i| math::sin(i as f32 * 0.03)).collect();
        let right: Vec<f32> = (0..N).map(|i| math::sin(i as f32 * 0.05) * 0.5).collect();
        [left.clone(), right.clone(), right, left]
    }

    #[test]
    fn at_rest_the_strip_is_a_bit_exact_wire_for_sound_and_member_sends() {
        let out = run(&PARAMS.map(|p| p.default), None);
        assert_eq!(out, inputs());
    }

    #[test]
    fn mute_fades_everything_the_group_makes_to_silence() {
        let rest = PARAMS.map(|p| p.default);
        let mut muted = rest;
        muted[MUTE] = 1.0;
        let out = run(&rest, Some(&muted));
        for (o, x) in out.iter().zip(inputs()) {
            // No step at the start, silence by the end.
            assert!((o[0] - x[0]).abs() < 0.01);
            assert!(o[4_000..].iter().all(|v| v.abs() < 1e-4));
        }
    }
}
