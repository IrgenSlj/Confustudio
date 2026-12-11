//! `confu.osc`: a band-limited oscillator with waveform, pulse width,
//! frequency and level.
//!
//! The proof module that carries one signal through every layer of the
//! platform; the full synth voice arrives in M6.

use confu_dsp::{
    osc::{LATENCY, Oscillator, Waveform},
    smooth::Smoother,
};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

/// Index of the frequency param.
pub const FREQ: usize = 0;
/// Index of the level param.
pub const LEVEL: usize = 1;
/// Display labels of the `waveform` positions, shared with `confu.synth`.
pub const WAVEFORMS: [&str; 4] = ["saw", "pulse", "tri", "sine"];

/// Index of the waveform param.
pub const WAVEFORM: usize = 2;
/// Index of the pulse-width param.
pub const PULSE_WIDTH: usize = 3;

const PARAMS: [ParamDescriptor; 4] = [
    ParamDescriptor {
        id: "freq",
        name: "Frequency",
        unit: Unit::Hz,
        min: 20.0,
        max: 20_000.0,
        default: 110.0,
        curve: Curve::Exponential,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "level",
        name: "Level",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.5,
        curve: Curve::Fader,
        smoothing: Smoothing::Linear { ms: 10.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "waveform",
        name: "Waveform",
        unit: Unit::None,
        min: 0.0,
        max: 3.0,
        default: 0.0,
        curve: Curve::Stepped(4),
        smoothing: Smoothing::None,
        labels: &WAVEFORMS,
    },
    ParamDescriptor {
        id: "pulse_width",
        name: "Pulse Width",
        unit: Unit::Percent,
        min: 0.01,
        max: 0.99,
        default: 0.5,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 5.0 },
        labels: &[],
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
    version: 4,
    kind: ModuleKind::Instrument,
    params: &PARAMS,
    inputs: &[],
    outputs: &OUTPUTS,
    block: Block {
        family: Family::Sound,
        input: None,
        output: Some(Notch::Sound),
        controls: &["freq", "waveform", "pulse_width", "level"],
        pages: &[Page {
            name: "Oscillator",
            params: &["waveform", "pulse_width", "freq", "level"],
        }],
    },
};

fn smoother(index: usize, sample_rate: f32) -> Smoother {
    Smoother::new(PARAMS[index].smoothing, PARAMS[index].default, sample_rate)
}

/// The oscillator module. Output is delayed by [`Osc::LATENCY`] samples.
#[derive(Debug)]
pub struct Osc {
    osc: Oscillator,
    freq: Smoother,
    level: Smoother,
    pulse_width: Smoother,
    sample_rate: f32,
}

impl Osc {
    /// Output latency in samples.
    pub const LATENCY: usize = LATENCY;

    /// A new oscillator at default params. Call `prepare` before `process`.
    pub fn new() -> Self {
        let sr = 48_000.0;
        Self {
            osc: Oscillator::new(Waveform::Saw),
            freq: smoother(FREQ, sr),
            level: smoother(LEVEL, sr),
            pulse_width: smoother(PULSE_WIDTH, sr),
            sample_rate: sr,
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

    fn latency_frames(&self) -> usize {
        LATENCY
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        self.freq = smoother(FREQ, ctx.sample_rate);
        self.level = smoother(LEVEL, ctx.sample_rate);
        self.pulse_width = smoother(PULSE_WIDTH, ctx.sample_rate);
    }

    fn reset(&mut self, params: &[f32]) {
        self.osc.reset(0.0);
        self.osc
            .set_waveform(Waveform::from_index(params[WAVEFORM]));
        self.freq.reset(params[FREQ]);
        self.level.reset(params[LEVEL]);
        self.pulse_width.reset(params[PULSE_WIDTH]);
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        self.osc
            .set_waveform(Waveform::from_index(ctx.params[WAVEFORM]));
        self.freq.set_target(ctx.params[FREQ]);
        self.level.set_target(ctx.params[LEVEL]);
        self.pulse_width.set_target(ctx.params[PULSE_WIDTH]);
        for sample in ctx.outputs[0][..ctx.frames].iter_mut() {
            self.osc.set_frequency(self.freq.tick(), self.sample_rate);
            self.osc.set_pulse_width(self.pulse_width.tick());
            *sample = self.osc.tick() * self.level.tick();
        }
    }
}
