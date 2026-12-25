//! Four-channel mixing with a stereo pre-fader cue and a separate program bus.

use confu_dsp::{fader, math, smooth::LinearRamp};
use confu_sdk::{Module, ModuleDescriptor, PrepareContext, ProcessContext};

mod descriptor;
mod eq;
mod master;

pub use descriptor::DESCRIPTOR;
use descriptor::{MASTER, STRIP_EFX, STRIP_EFX_LEN};
use eq::{ChannelEq, set};
use master::Master;

/// Audio input strips. Narrower consoles use the same strips and settings.
pub const CHANNELS: usize = 4;
const PARAMS_PER_STRIP: usize = 4;
const CROSSFADE: usize = CHANNELS * PARAMS_PER_STRIP;
const FADE_MS: f32 = 5.0;

struct Strip {
    eq: ChannelEq,
    trim: LinearRamp,
    program: LinearRamp,
    cue: LinearRamp,
    meter: [f32; 3],
}

impl Default for Strip {
    fn default() -> Self {
        Self {
            eq: ChannelEq::default(),
            trim: LinearRamp::new(1.0),
            program: LinearRamp::new(1.0),
            cue: LinearRamp::new(0.0),
            meter: [0.0; 3],
        }
    }
}

impl Strip {
    fn configure(
        &mut self,
        channel: usize,
        params: &[f32],
        cross: [f32; 2],
        rate: f32,
        immediate: bool,
    ) {
        let start = channel * PARAMS_PER_STRIP;
        let (trim, cue) = (params[start], params[start + 2]);
        let fx = STRIP_EFX + channel * STRIP_EFX_LEN;
        let effects = &params[fx..fx + STRIP_EFX_LEN];
        let program = program(channel, params, cross);
        self.eq.set(effects, rate, immediate);
        set(&mut self.trim, math::db_to_gain(trim), immediate);
        set(&mut self.program, program, immediate);
        set(&mut self.cue, cue, immediate);
        self.meter = [0.0; 3];
    }
}

/// A bounded, allocation-free mixer. Fader and assign changes ramp together.
pub struct ClubMixer {
    channels: [Strip; CHANNELS],
    master: Master,
    rate: f32,
}

impl Default for ClubMixer {
    fn default() -> Self {
        Self {
            channels: Default::default(),
            master: Master::default(),
            rate: 48_000.0,
        }
    }
}

/// How much of `channel` its fader, its side of the crossfader and its mute
/// let through.
fn program(channel: usize, params: &[f32], cross: [f32; 2]) -> f32 {
    let start = channel * PARAMS_PER_STRIP;
    let side = match params[start + 3].round() as u8 {
        0 => cross[0],
        2 => cross[1],
        _ => 1.0,
    };
    let open = f32::from(params[STRIP_EFX + channel * STRIP_EFX_LEN + 4] < 0.5);
    fader::channel(params[start + 1], params[MASTER].round() as u8) * side * open
}

/// Whether `channel`, from 0, is on air with the mixer's settings `params`.
#[must_use]
pub fn on_air(channel: usize, params: &[f32]) -> bool {
    program(channel, params, cross(params)) > 0.0
}

fn cross(params: &[f32]) -> [f32; 2] {
    fader::crossfade(params[CROSSFADE], params[MASTER + 1].round() as u8)
}

impl Module for ClubMixer {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.rate = ctx.sample_rate;
        self.master.prepare(self.rate);
        for strip in &mut self.channels {
            strip.eq.prepare(self.rate);
            for ramp in [&mut strip.trim, &mut strip.program, &mut strip.cue] {
                ramp.set_time(FADE_MS, ctx.sample_rate);
            }
        }
    }

    fn reset(&mut self, params: &[f32]) {
        let cross = cross(params);
        for (channel, strip) in self.channels.iter_mut().enumerate() {
            strip.configure(channel, params, cross, self.rate, true);
        }
        self.master.set(&params[MASTER..], self.rate, true);
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let Ok(outputs) = <&mut [&mut [f32]; 8]>::try_from(&mut *ctx.outputs) else {
            return;
        };
        let [left, right, cue_left, cue_right, ..] = &mut *outputs;
        let mut first = true;
        let frames = ctx.frames;
        let cross = cross(ctx.params);
        for (channel, strip) in self.channels.iter_mut().enumerate() {
            let from = 2 * channel;
            let connected = ctx.connected_inputs & (3 << from) != 0;
            strip.configure(channel, ctx.params, cross, self.rate, !connected);
            if !connected {
                continue;
            }
            for i in 0..frames {
                let trim = strip.trim.tick();
                let [l, r] = strip
                    .eq
                    .tick([ctx.inputs[from][i], ctx.inputs[from + 1][i]]);
                let (l, r) = (l * trim, r * trim);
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
        self.master.set(&ctx.params[MASTER..], self.rate, false);
        let mic = CHANNELS * 2;
        self.master.process(
            frames,
            outputs,
            ctx.inputs[mic],
            ctx.connected_inputs & (1 << mic) != 0,
        );
    }

    fn channel_meter(&self, channel: usize) -> Option<[f32; 3]> {
        self.channels.get(channel).map(|strip| strip.meter)
    }
}
