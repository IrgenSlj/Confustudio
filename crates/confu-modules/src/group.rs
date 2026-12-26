//! `confu.group`: a group bus strip.
//!
//! The mixer routes any channel to bus A–D instead of the main sum; each
//! group's inserts process that bus, and this strip ends it: gain (dB),
//! balance, mute, and eight post-fader stereo sends (A–H) to the return channels. It feeds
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
/// Where the sends start among the gains.
const SEND: usize = 5;
use crate::mixer::{Measure, SENDS};

/// Frames per inner chunk: the fader gain and send source are staged here.
const CHUNK: usize = 64;

/// Gain smoothing time constant, as on the mixer channels.
const SMOOTH_MS: f32 = 8.0;

const PARAMS: [ParamDescriptor; 3 + SENDS] = [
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
        curve: Curve::Fader,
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
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
        labels: &[],
    },
    ParamDescriptor {
        id: "send_c",
        name: "Send C",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
        labels: &[],
    },
    ParamDescriptor {
        id: "send_d",
        name: "Send D",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
        labels: &[],
    },
    ParamDescriptor {
        id: "send_e",
        name: "Send E",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
        labels: &[],
    },
    ParamDescriptor {
        id: "send_f",
        name: "Send F",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
        labels: &[],
    },
    ParamDescriptor {
        id: "send_g",
        name: "Send G",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: SMOOTH_MS },
        labels: &[],
    },
    ParamDescriptor {
        id: "send_h",
        name: "Send H",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Fader,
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

const INPUTS: [PortDescriptor; 2 + 2 * SENDS] = [
    port("l", "Left"),
    port("r", "Right"),
    port("send_a", "Members' Send A"),
    port("send_b", "Members' Send B"),
    port("send_c", "Members' Send C"),
    port("send_d", "Members' Send D"),
    port("send_e", "Members' Send E"),
    port("send_f", "Members' Send F"),
    port("send_g", "Members' Send G"),
    port("send_h", "Members' Send H"),
    port("send_a_r", "Members' Send A Right"),
    port("send_b_r", "Members' Send B Right"),
    port("send_c_r", "Members' Send C Right"),
    port("send_d_r", "Members' Send D Right"),
    port("send_e_r", "Members' Send E Right"),
    port("send_f_r", "Members' Send F Right"),
    port("send_g_r", "Members' Send G Right"),
    port("send_h_r", "Members' Send H Right"),
];
const OUTPUTS: [PortDescriptor; 2 + 2 * SENDS] = [
    port("l", "Left"),
    port("r", "Right"),
    port("send_a", "Send A"),
    port("send_b", "Send B"),
    port("send_c", "Send C"),
    port("send_d", "Send D"),
    port("send_e", "Send E"),
    port("send_f", "Send F"),
    port("send_g", "Send G"),
    port("send_h", "Send H"),
    port("send_a_r", "Send A Right"),
    port("send_b_r", "Send B Right"),
    port("send_c_r", "Send C Right"),
    port("send_d_r", "Send D Right"),
    port("send_e_r", "Send E Right"),
    port("send_f_r", "Send F Right"),
    port("send_g_r", "Send G Right"),
    port("send_h_r", "Send H Right"),
];

/// Descriptor for `confu.group`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.group",
    name: "Group",
    version: 4,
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
            params: &[
                "gain", "pan", "mute", "send_a", "send_b", "send_c", "send_d", "send_e", "send_f",
                "send_g", "send_h",
            ],
        }],
    },
};

/// Target linear gains: left, right, the plain fader gain that carries the
/// members' own sends, then what the balance leaves of each side in the
/// strip's own sends, then those, A–H.
fn targets(p: &[f32]) -> [f32; SEND + SENDS] {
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
    core::array::from_fn(|i| match i {
        0 => gain * left,
        1 => gain * right,
        2 => gain,
        3 => left,
        4 => right,
        k => gain * p[SEND_A + k - SEND],
    })
}

/// The group strip.
#[derive(Debug)]
pub struct Group {
    gains: [OnePole; SEND + SENDS],
    /// Over the last `process` (see `channel_meter`).
    meter: [f32; 3],
    /// The meter measures before the fader.
    prefader: bool,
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
            gains: [OnePole::new(0.0); SEND + SENDS],
            meter: [0.0; 3],
            prefader: false,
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

    fn at_rest(&self) -> bool {
        self.meter == [0.0; 3] && self.gains.iter().all(OnePole::settled)
    }

    fn meter_before_fader(&mut self, on: bool) {
        self.prefader = on;
    }

    fn channel_meter(&self, channel: usize) -> Option<[f32; 3]> {
        (channel == 0).then_some(self.meter)
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        for (g, t) in self.gains.iter_mut().zip(targets(ctx.params)) {
            g.set_target(t);
        }
        let inp = ctx.inputs;
        let connected = ctx.connected_inputs;
        let [l, r, sends @ ..] = &mut *ctx.outputs else {
            return;
        };
        let (fader, rest) = self.gains.split_at_mut(SEND);
        let [gl, gr, g, pl, pr] = fader else {
            unreachable!("five fader gains")
        };
        let (lefts, rights) = sends.split_at_mut(SENDS.min(sends.len()));
        let mut meter = [0.0; 3];
        let mut start = 0;
        while start < ctx.frames {
            let end = (start + CHUNK).min(ctx.frames);
            // The fader gain and the strip's own send source, per frame.
            let mut gain = [0.0f32; CHUNK];
            let mut source = [[0.0f32; CHUNK]; 2];
            for (j, i) in (start..end).enumerate() {
                let (x, y) = (inp[0][i], inp[1][i]);
                l[i] = x * gl.tick();
                r[i] = y * gr.tick();
                if self.prefader {
                    meter.measure(x, y);
                } else {
                    meter.measure(l[i], r[i]);
                }
                gain[j] = g.tick();
                source[0][j] = x * pl.tick();
                source[1][j] = y * pr.tick();
            }
            let mut rights = rights.iter_mut();
            for (k, (left, gk)) in lefts.iter_mut().zip(rest.iter_mut()).enumerate() {
                let live = gk.value() != 0.0 || gk.target() != 0.0;
                let mut own = [0.0f32; CHUNK];
                if live {
                    gk.fill(&mut own[..end - start]);
                }
                let sides = [Some(left), rights.next()].into_iter().flatten();
                for (side, out) in sides.enumerate() {
                    let port = 2 + k + SENDS * side;
                    let members = connected & (1 << port) != 0;
                    let out = &mut out[start..end];
                    match (members, live) {
                        (false, false) => out.fill(0.0),
                        // The members' sends follow the fader and mute, so the
                        // group acts as one instrument: muted, its echoes stop too.
                        (true, false) => {
                            let members = &inp[port][start..end];
                            for ((o, &m), &g) in out.iter_mut().zip(members).zip(&gain) {
                                *o = m * g;
                            }
                        }
                        (members, true) => {
                            for (j, o) in out.iter_mut().enumerate() {
                                let m = if members { inp[port][start + j] } else { 0.0 };
                                *o = m * gain[j] + source[side][j] * own[j];
                            }
                        }
                    }
                }
            }
            start = end;
        }
        meter[2] /= ctx.frames.max(1) as f32;
        self.meter = meter;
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

    #[test]
    fn a_late_send_carries_the_strip_without_any_member_send() {
        const N: usize = 512;
        let mut p = PARAMS.map(|p| p.default);
        p[SEND_A + 7] = 1.0;
        let mut g = Group::new();
        g.reset(&p);
        let left: Vec<f32> = (0..N).map(|i| math::sin(i as f32 * 0.03)).collect();
        let silence = vec![0.0; N];
        let mut inputs: Vec<&[f32]> = vec![&silence; INPUTS.len()];
        inputs[0] = &left;
        let mut outs: Vec<Vec<f32>> = vec![vec![1.0; N]; OUTPUTS.len()];
        let mut outputs: Vec<&mut [f32]> = outs.iter_mut().map(|o| &mut o[..]).collect();
        let mut queue = confu_sdk::EventQueue::new();
        let transport = confu_sdk::Transport::default();
        g.process(&mut ProcessContext {
            frames: N,
            inputs: &inputs,
            outputs: &mut outputs,
            params: &p,
            connected_inputs: 0b11,
            events: &[],
            events_out: &mut queue,
            transport: &transport,
        });
        assert_eq!(outs[2 + 7], left);
        outs.drain(..2);
        outs.remove(7);
        assert!(outs.iter().all(|o| o.iter().all(|&x| x == 0.0)));
    }
}
