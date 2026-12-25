//! Four-channel mixing with a stereo pre-fader cue and a separate program bus.
//! Each channel's trim, isolator and filter stand before it, in a [`strip`] of
//! their own, so that pedals go between the two like anywhere in a graph.

use confu_dsp::{fader, smooth::LinearRamp};
use confu_sdk::{Module, ModuleDescriptor, PrepareContext, ProcessContext, Quality};

pub mod back;
mod descriptor;
pub mod desk;
mod eq;
mod master;
mod motion;
mod pedal;
mod rack;
pub mod strip;

pub use descriptor::DESCRIPTOR;
use descriptor::{MASTER, RACK};
use eq::set;
use master::Master;
use pedal::Clock;
use rack::{PROGRAM, Rack, SLOTS};

/// Audio input strips. Narrower consoles use the same strips and settings.
pub const CHANNELS: usize = 4;
const PARAMS_PER_STRIP: usize = 4;
const CROSSFADE: usize = CHANNELS * PARAMS_PER_STRIP;
const FADE_MS: f32 = 5.0;

struct Strip {
    program: LinearRamp,
    cue: LinearRamp,
    meter: [f32; 3],
}

impl Default for Strip {
    fn default() -> Self {
        Self {
            program: LinearRamp::new(1.0),
            cue: LinearRamp::new(0.0),
            meter: [0.0; 3],
        }
    }
}

impl Strip {
    fn configure(&mut self, channel: usize, params: &[f32], cross: [f32; 2], immediate: bool) {
        let cue = params[channel * PARAMS_PER_STRIP + 1];
        set(
            &mut self.program,
            program(channel, params, cross),
            immediate,
        );
        set(&mut self.cue, cue, immediate);
        self.meter = [0.0; 3];
    }
}

/// A bounded, allocation-free mixer. Fader and assign changes ramp together.
pub struct ClubMixer {
    channels: [Strip; CHANNELS],
    master: Master,
    rack: Rack,
    rate: f32,
}

impl Default for ClubMixer {
    fn default() -> Self {
        Self {
            channels: Default::default(),
            master: Master::default(),
            rack: Rack::default(),
            rate: 48_000.0,
        }
    }
}

/// How much of `channel` its fader and mute let through, and how much its
/// side of the crossfader.
fn gains(channel: usize, params: &[f32], cross: [f32; 2]) -> [f32; 2] {
    let start = channel * PARAMS_PER_STRIP;
    let side = match params[start + 2].round() as u8 {
        0 => cross[0],
        2 => cross[1],
        _ => 1.0,
    };
    let open = f32::from(params[start + 3] < 0.5);
    let fader = fader::channel(params[start], params[MASTER].round() as u8);
    [fader * open, side]
}

/// How much of `channel` reaches the program.
fn program(channel: usize, params: &[f32], cross: [f32; 2]) -> f32 {
    let [open, side] = gains(channel, params, cross);
    open * side
}

/// What the rack may hear: each channel `connected`, and the master.
fn slots(params: &[f32], cross: [f32; 2], connected: u64) -> [Option<[f32; 2]>; SLOTS] {
    core::array::from_fn(|slot| match slot {
        PROGRAM => Some([1.0, 1.0]),
        channel => (connected & (3 << (2 * channel)) != 0).then(|| gains(channel, params, cross)),
    })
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
        self.rack.prepare(ctx);
        for strip in &mut self.channels {
            for ramp in [&mut strip.program, &mut strip.cue] {
                ramp.set_time(FADE_MS, ctx.sample_rate);
            }
        }
    }

    fn reset(&mut self, params: &[f32]) {
        let cross = cross(params);
        for (channel, strip) in self.channels.iter_mut().enumerate() {
            strip.configure(channel, params, cross, true);
        }
        self.master.set(&params[MASTER..], self.rate, true);
        self.rack
            .set(&params[RACK..], slots(params, cross, 0), 0, true);
        self.rack.reset();
    }

    fn set_quality(&mut self, quality: Quality) {
        self.rack.set_quality(quality);
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let Ok(outputs) = <&mut [&mut [f32]; 8]>::try_from(&mut *ctx.outputs) else {
            return;
        };
        let [left, right, cue_left, cue_right, ..] = &mut *outputs;
        let mut first = true;
        let frames = ctx.frames;
        let cross = cross(ctx.params);
        let plugged = slots(ctx.params, cross, ctx.connected_inputs);
        (self.rack).set(&ctx.params[RACK..], plugged, frames, false);
        let mic = CHANNELS * 2;
        let clock = Clock {
            transport: ctx.transport,
            frames,
            held: self.rack.held,
            tempos: core::array::from_fn(|slot| {
                let port = mic + 1 + slot;
                (ctx.connected_inputs & (1 << port) != 0).then(|| ctx.inputs[port])
            }),
        };
        for (channel, strip) in self.channels.iter_mut().enumerate() {
            let from = 2 * channel;
            let connected = ctx.connected_inputs & (3 << from) != 0;
            strip.configure(channel, ctx.params, cross, !connected);
            if !connected {
                continue;
            }
            let (from_l, from_r) = (ctx.inputs[from], ctx.inputs[from + 1]);
            let sends = self.rack.hears(channel);
            for i in 0..frames {
                let (l, r) = (from_l[i], from_r[i]);
                strip.meter[0] = strip.meter[0].max(l.abs());
                strip.meter[1] = strip.meter[1].max(r.abs());
                strip.meter[2] += (l * l + r * r) * 0.5;
                if sends {
                    self.rack.hear(channel, i, [l, r]);
                }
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
        // A channel's effect is music, and ducks with it under a voice.
        let (works, last) = (self.rack.works(), self.rack.last());
        if !works {
            self.rack.skip(ctx.transport, frames);
        }
        if works && !last {
            self.rack.play(&clock, outputs);
        }
        let talks = ctx.connected_inputs & (1 << mic) != 0;
        self.master.speak(frames, outputs, ctx.inputs[mic], talks);
        if works && last {
            if self.rack.hears(PROGRAM) {
                let [left, right, ..] = &*outputs;
                for (i, (&l, &r)) in left.iter().zip(&**right).enumerate().take(frames) {
                    self.rack.hear(PROGRAM, i, [l, r]);
                }
            }
            self.rack.play(&clock, outputs);
        }
        clock.hold(&mut self.rack.held);
        self.master.process(frames, outputs);
    }

    fn channel_meter(&self, channel: usize) -> Option<[f32; 3]> {
        self.channels.get(channel).map(|strip| strip.meter)
    }
}
