//! `confu.master`: the stereo master bus.
//!
//! Sums the main input and the two stereo returns and applies master gain.
//! The master inserts follow it, then `confu.limiter` as the last stage.

use confu_dsp::{math, smooth::Smoother};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

const GAIN: usize = 0;
const RETURN_A: usize = 1;
const RETURN_B: usize = 2;

const PARAMS: [ParamDescriptor; 3] = [
    ParamDescriptor {
        id: "gain",
        name: "Gain",
        unit: Unit::Db,
        min: -60.0,
        max: 12.0,
        default: 0.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: 10.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "return_a",
        name: "Return A",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 1.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: 10.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "return_b",
        name: "Return B",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 1.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: 10.0 },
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

const INPUTS: [PortDescriptor; 6] = [
    port("l", "Left"),
    port("r", "Right"),
    port("return_a_l", "Return A Left"),
    port("return_a_r", "Return A Right"),
    port("return_b_l", "Return B Left"),
    port("return_b_r", "Return B Right"),
];

const OUTPUTS: [PortDescriptor; 2] = [port("l", "Left"), port("r", "Right")];

/// Descriptor for `confu.master`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.master",
    name: "Master",
    version: 4,
    kind: ModuleKind::Mixer,
    params: &PARAMS,
    inputs: &INPUTS,
    outputs: &OUTPUTS,
    block: Block {
        family: Family::Utility,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["gain", "return_a", "return_b"],
        pages: &[Page {
            name: "Master",
            params: &["gain", "return_a", "return_b"],
        }],
    },
};

/// The master bus.
#[derive(Debug)]
pub struct Master {
    smoothers: [Smoother; 3],
}

impl Default for Master {
    fn default() -> Self {
        Self::new()
    }
}

impl Master {
    /// A master bus at default params.
    pub fn new() -> Self {
        Self {
            smoothers: [GAIN, RETURN_A, RETURN_B]
                .map(|i| Smoother::new(PARAMS[i].smoothing, PARAMS[i].default, 48_000.0)),
        }
    }
}

impl Module for Master {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.smoothers = [GAIN, RETURN_A, RETURN_B]
            .map(|i| Smoother::new(PARAMS[i].smoothing, PARAMS[i].default, ctx.sample_rate));
    }

    fn reset(&mut self, params: &[f32]) {
        for (s, i) in self.smoothers.iter_mut().zip([GAIN, RETURN_A, RETURN_B]) {
            s.reset(params[i]);
        }
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        for (s, i) in self.smoothers.iter_mut().zip([GAIN, RETURN_A, RETURN_B]) {
            s.set_target(ctx.params[i]);
        }
        let inp = ctx.inputs;
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        for i in 0..ctx.frames {
            let [gain_db, ra, rb] = self.smoothers.each_mut().map(Smoother::tick);
            let g = confu_sdk::fader_gain(gain_db);
            out_l[i] = g * (inp[0][i] + ra * inp[2][i] + rb * inp[4][i]);
            out_r[i] = g * (inp[1][i] + ra * inp[3][i] + rb * inp[5][i]);
        }
    }
}
