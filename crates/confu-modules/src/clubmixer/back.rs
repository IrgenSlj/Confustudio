//! `confu.clubreturn`: where the pedals on SEND / RETURN come back to their
//! channel, between its [`strip`](super::strip) and the mixer. The strip's
//! send stops when ON goes out, so what is in the pedals rings out here.

use confu_dsp::smooth::LinearRamp;
use confu_sdk::{
    Block, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, PrepareContext,
    ProcessContext,
};

use super::{
    FADE_MS,
    descriptor::{choice, port, position},
    eq::set,
};

pub(super) const ON: usize = 0;
const LEVEL: usize = 1;

/// Descriptor for `confu.clubreturn`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.clubreturn",
    name: "MX-1 return",
    version: 1,
    kind: ModuleKind::Mixer,
    params: &[
        choice("sr_on", "Send and return", &["Off", "On"], 0.0),
        position("sr_level", "Send and return level", 1.0),
    ],
    inputs: &[
        port("l", "Left"),
        port("r", "Right"),
        port("back_l", "Return left"),
        port("back_r", "Return right"),
    ],
    outputs: &[port("l", "Left"), port("r", "Right")],
    block: Block {
        family: Family::Utility,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["sr_on", "sr_level"],
        pages: &[Page {
            name: "Send and return",
            params: &["sr_on", "sr_level"],
        }],
    },
};

/// The channel's own sound gives way to the pedals' by LEVEL while ON is lit.
pub struct ClubReturn {
    dry: LinearRamp,
    wet: LinearRamp,
}

impl Default for ClubReturn {
    fn default() -> Self {
        Self {
            dry: LinearRamp::new(1.0),
            wet: LinearRamp::new(1.0),
        }
    }
}

impl ClubReturn {
    fn set(&mut self, params: &[f32], immediate: bool) {
        let (on, level) = (params[ON].round(), params[LEVEL]);
        set(&mut self.dry, 1.0 - on * level, immediate);
        set(&mut self.wet, level, immediate);
    }
}

impl Module for ClubReturn {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.dry.set_time(FADE_MS, ctx.sample_rate);
        self.wet.set_time(FADE_MS, ctx.sample_rate);
    }

    fn reset(&mut self, params: &[f32]) {
        self.set(params, true);
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        self.set(ctx.params, false);
        let (&[l, r, back_l, back_r], [left, right]) = (ctx.inputs, &mut *ctx.outputs) else {
            return;
        };
        for i in 0..ctx.frames {
            let (dry, wet) = (self.dry.tick(), self.wet.tick());
            left[i] = l[i] * dry + back_l[i] * wet;
            right[i] = r[i] * dry + back_r[i] * wet;
        }
    }
}
