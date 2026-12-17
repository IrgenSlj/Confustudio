//! Four-channel mixing with a stereo pre-fader cue and a separate program bus.

use confu_dsp::{math, smooth::LinearRamp};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

/// Audio input strips. Narrower consoles use the same strips and settings.
pub const CHANNELS: usize = 4;
const PARAMS_PER_STRIP: usize = 4;
const CROSSFADE: usize = CHANNELS * PARAMS_PER_STRIP;
const FADE_MS: f32 = 5.0;

const fn channel_params(
    ids: [&'static str; PARAMS_PER_STRIP],
) -> [ParamDescriptor; PARAMS_PER_STRIP] {
    [
        ParamDescriptor {
            id: ids[0],
            name: "Trim",
            unit: Unit::Db,
            min: -24.0,
            max: 12.0,
            default: 0.0,
            curve: Curve::Linear,
            smoothing: Smoothing::Linear { ms: FADE_MS },
            labels: &[],
        },
        position(ids[1], "Fader", 1.0),
        ParamDescriptor {
            id: ids[2],
            name: "Cue",
            curve: Curve::Stepped(2),
            smoothing: Smoothing::None,
            labels: &["Off", "On"],
            ..position(ids[2], "Cue", 0.0)
        },
        ParamDescriptor {
            id: ids[3],
            name: "Crossfader assign",
            unit: Unit::None,
            min: 0.0,
            max: 2.0,
            default: 1.0,
            curve: Curve::Stepped(3),
            smoothing: Smoothing::None,
            labels: &["A", "Thru", "B"],
        },
    ]
}

const fn position(id: &'static str, name: &'static str, default: f32) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default,
        curve: Curve::Linear,
        smoothing: Smoothing::Linear { ms: FADE_MS },
        labels: &[],
    }
}

const fn params() -> [ParamDescriptor; CROSSFADE + 1] {
    let mut bank = [position("crossfader", "Crossfader", 0.5); CROSSFADE + 1];
    let channels = [
        channel_params(["ch1_trim", "ch1_fader", "ch1_cue", "ch1_assign"]),
        channel_params(["ch2_trim", "ch2_fader", "ch2_cue", "ch2_assign"]),
        channel_params(["ch3_trim", "ch3_fader", "ch3_cue", "ch3_assign"]),
        channel_params(["ch4_trim", "ch4_fader", "ch4_cue", "ch4_assign"]),
    ];
    let mut i = 0;
    while i < CROSSFADE {
        bank[i] = channels[i / PARAMS_PER_STRIP][i % PARAMS_PER_STRIP];
        i += 1;
    }
    bank
}

const fn port(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

/// The mixer has program and cue outputs. Output protection is a later graph stage.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.clubmixer",
    name: "MX-1",
    version: 1,
    kind: ModuleKind::Mixer,
    params: &params(),
    inputs: &[
        port("ch1_l", "Channel 1 left"),
        port("ch1_r", "Channel 1 right"),
        port("ch2_l", "Channel 2 left"),
        port("ch2_r", "Channel 2 right"),
        port("ch3_l", "Channel 3 left"),
        port("ch3_r", "Channel 3 right"),
        port("ch4_l", "Channel 4 left"),
        port("ch4_r", "Channel 4 right"),
    ],
    outputs: &[
        port("l", "Program left"),
        port("r", "Program right"),
        port("cue_l", "Cue left"),
        port("cue_r", "Cue right"),
    ],
    block: Block {
        family: Family::Utility,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &[
            "ch1_fader",
            "ch2_fader",
            "ch3_fader",
            "ch4_fader",
            "crossfader",
        ],
        pages: &[
            Page {
                name: "Channel 1",
                params: &["ch1_trim", "ch1_fader", "ch1_cue", "ch1_assign"],
            },
            Page {
                name: "Channel 2",
                params: &["ch2_trim", "ch2_fader", "ch2_cue", "ch2_assign"],
            },
            Page {
                name: "Channel 3",
                params: &["ch3_trim", "ch3_fader", "ch3_cue", "ch3_assign"],
            },
            Page {
                name: "Channel 4",
                params: &["ch4_trim", "ch4_fader", "ch4_cue", "ch4_assign"],
            },
            Page {
                name: "Crossfader",
                params: &["crossfader"],
            },
        ],
    },
};

struct Strip {
    trim: LinearRamp,
    program: LinearRamp,
    cue: LinearRamp,
    meter: [f32; 3],
}

impl Default for Strip {
    fn default() -> Self {
        Self {
            trim: LinearRamp::new(1.0),
            program: LinearRamp::new(1.0),
            cue: LinearRamp::new(0.0),
            meter: [0.0; 3],
        }
    }
}

impl Strip {
    fn targets(frame: &[f32], x: f32) -> [f32; 3] {
        let [trim, fader, cue, assign] = [frame[0], frame[1], frame[2], frame[3]];
        let angle = core::f32::consts::FRAC_PI_2 * x;
        let side = match assign.round() as u8 {
            0 if x == 1.0 => 0.0,
            0 => math::cos(angle),
            2 if x == 0.0 => 0.0,
            2 => math::sin(angle),
            _ => 1.0,
        };
        [math::db_to_gain(trim), fader * fader * side, cue]
    }

    fn set(&mut self, values: [f32; 3], immediate: bool) {
        for (ramp, value) in [&mut self.trim, &mut self.program, &mut self.cue]
            .into_iter()
            .zip(values)
        {
            if immediate {
                ramp.reset(value);
            } else {
                ramp.set_target(value);
            }
        }
    }
}

/// A bounded, allocation-free mixer. Fader and assign changes ramp together.
#[derive(Default)]
pub struct ClubMixer {
    channels: [Strip; CHANNELS],
}

impl Module for ClubMixer {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        for strip in &mut self.channels {
            for ramp in [&mut strip.trim, &mut strip.program, &mut strip.cue] {
                ramp.set_time(FADE_MS, ctx.sample_rate);
            }
        }
    }

    fn reset(&mut self, params: &[f32]) {
        for (strip, frame) in self
            .channels
            .iter_mut()
            .zip(params.chunks_exact(PARAMS_PER_STRIP))
        {
            strip.set(Strip::targets(frame, params[CROSSFADE]), true);
            strip.meter = [0.0; 3];
        }
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let [left, right, cue_left, cue_right] = &mut ctx.outputs else {
            return;
        };
        let mut first = true;
        let frames = ctx.frames;
        for (channel, (strip, params)) in self
            .channels
            .iter_mut()
            .zip(ctx.params.chunks_exact(PARAMS_PER_STRIP))
            .enumerate()
        {
            let from = 2 * channel;
            let connected = ctx.connected_inputs & (3 << from) != 0;
            strip.set(Strip::targets(params, ctx.params[CROSSFADE]), !connected);
            strip.meter = [0.0; 3];
            if !connected {
                continue;
            }
            for i in 0..frames {
                let trim = strip.trim.tick();
                let l = ctx.inputs[from][i] * trim;
                let r = ctx.inputs[from + 1][i] * trim;
                strip.meter[0] = strip.meter[0].max(l.abs());
                strip.meter[1] = strip.meter[1].max(r.abs());
                strip.meter[2] += (l * l + r * r) * 0.5;
                let program = strip.program.tick();
                let cue = strip.cue.tick();
                if first {
                    left[i] = l * program;
                    right[i] = r * program;
                    cue_left[i] = l * cue;
                    cue_right[i] = r * cue;
                } else {
                    left[i] += l * program;
                    right[i] += r * program;
                    cue_left[i] += l * cue;
                    cue_right[i] += r * cue;
                }
            }
            strip.meter[2] /= frames.max(1) as f32;
            first = false;
        }
        if first {
            for bus in [left, right, cue_left, cue_right] {
                bus[..frames].fill(0.0);
            }
        }
    }

    fn channel_meter(&self, channel: usize) -> Option<[f32; 3]> {
        self.channels.get(channel).map(|strip| strip.meter)
    }
}
