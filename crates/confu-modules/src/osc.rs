//! `confu.osc`: a band-limited sawtooth with smoothed frequency and level.
//!
//! The M0 proof module. It exists to carry one signal through every layer of
//! the platform, not to be a finished instrument.

use confu_dsp::{
    osc::{Oscillator, Waveform},
    smooth::OnePole,
};
use confu_sdk::{
    Curve, Module, ModuleDescriptor, ModuleKind, ParamDescriptor, PortDescriptor, PortKind,
    PrepareContext, ProcessContext, Unit,
};

/// Index of the frequency param.
pub const FREQ: usize = 0;
/// Index of the level param.
pub const LEVEL: usize = 1;

const PARAMS: [ParamDescriptor; 2] = [
    ParamDescriptor {
        id: "freq",
        name: "Frequency",
        unit: Unit::Hz,
        min: 20.0,
        max: 20_000.0,
        default: 110.0,
        curve: Curve::Exponential,
        smoothing_ms: 20.0,
    },
    ParamDescriptor {
        id: "level",
        name: "Level",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.5,
        curve: Curve::Linear,
        smoothing_ms: 10.0,
    },
];

const OUTPUTS: [PortDescriptor; 1] = [PortDescriptor {
    id: "out",
    name: "Out",
    kind: PortKind::Audio,
    channels: 1,
}];

/// Descriptor for `confu.osc`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.osc",
    name: "Oscillator",
    version: 1,
    kind: ModuleKind::Instrument,
    params: &PARAMS,
    inputs: &[],
    outputs: &OUTPUTS,
};

/// The oscillator module.
#[derive(Debug)]
pub struct Osc {
    osc: Oscillator,
    freq: OnePole,
    level: OnePole,
    sample_rate: f32,
}

impl Osc {
    /// A new oscillator at default params. Call `prepare` before `process`.
    pub fn new() -> Self {
        Self {
            osc: Oscillator::new(Waveform::Saw),
            freq: OnePole::new(PARAMS[FREQ].default),
            level: OnePole::new(PARAMS[LEVEL].default),
            sample_rate: 48_000.0,
        }
    }
}

impl Default for Osc {
    fn default() -> Self {
        Self::new()
    }
}

impl Module for Osc {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        self.freq
            .set_time(PARAMS[FREQ].smoothing_ms, ctx.sample_rate);
        self.level
            .set_time(PARAMS[LEVEL].smoothing_ms, ctx.sample_rate);
    }

    fn reset(&mut self, params: &[f32]) {
        self.osc.reset(0.0);
        self.freq.reset(params[FREQ]);
        self.level.reset(params[LEVEL]);
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        self.freq.set_target(ctx.params[FREQ]);
        self.level.set_target(ctx.params[LEVEL]);
        for sample in ctx.outputs[0][..ctx.frames].iter_mut() {
            self.osc.set_frequency(self.freq.tick(), self.sample_rate);
            *sample = self.osc.tick() * self.level.tick();
        }
    }
}
