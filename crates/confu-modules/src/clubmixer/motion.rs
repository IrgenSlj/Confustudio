//! TRANS, FLANGER and PHASER: the beat effects that move with the beat. They
//! stand in the rack like its pedals, and start their round when they come on.

use confu_dsp::{
    moving::{Flanger, Phaser},
    smooth::LinearRamp,
};
use confu_sdk::{
    Block, Family, Module, ModuleDescriptor, ModuleKind, ParamDescriptor, PrepareContext,
    ProcessContext,
};

use super::descriptor::{choice, port};
use crate::delay::DIVISIONS;

/// Which of them it is.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    /// Cuts the sound for the second half of each beat.
    Trans,
    Flanger,
    Phaser,
}

/// It stays inside the mixer: no graph makes one.
static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.clubmixer.motion",
    name: "Motion",
    version: 1,
    kind: ModuleKind::Effect,
    params: &[ParamDescriptor {
        max: 5.0,
        ..choice("time", "Time", &["1/4", "1/2", "3/4", "1", "3/2", "2"], 3.0)
    }],
    inputs: &[port("l", "Left"), port("r", "Right")],
    outputs: &[port("l", "Left"), port("r", "Right")],
    block: Block {
        family: Family::Effect,
        input: None,
        output: None,
        controls: &[],
        pages: &[],
    },
};

pub(super) struct Motion {
    kind: Kind,
    phaser: [Phaser; 2],
    flanger: [Flanger; 2],
    gate: LinearRamp,
    /// Where its round stands, from 0 to 1.
    phase: f64,
    rate: f32,
}

impl Motion {
    pub(super) fn new(kind: Kind) -> Self {
        Self {
            kind,
            phaser: Default::default(),
            flanger: Default::default(),
            gate: LinearRamp::new(0.0),
            phase: 0.0,
            rate: 48_000.0,
        }
    }
}

/// Up and down again, once a round, from the bottom.
fn sweep(phase: f32) -> f32 {
    1.0 - (2.0 * (phase % 1.0) - 1.0).abs()
}

impl Module for Motion {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.rate = ctx.sample_rate;
        self.gate.set_time(3.0, self.rate);
    }

    fn reset(&mut self, _: &[f32]) {
        self.phaser = Default::default();
        self.flanger
            .iter_mut()
            .for_each(|f| *f = Flanger::default());
        self.gate.reset(0.0);
        self.phase = 0.0;
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        if ctx.transport.restarted {
            self.phase = 0.0;
        }
        // A cut a beat; a sweep in four times as long.
        let rounds = if self.kind == Kind::Trans { 1.0 } else { 4.0 };
        let seconds = 60.0 / ctx.transport.tempo * DIVISIONS[ctx.params[0] as usize] * rounds;
        let step = 1.0 / (seconds * f64::from(self.rate));
        for i in 0..ctx.frames {
            if self.kind == Kind::Trans {
                (self.gate).set_target(f32::from(self.phase >= 0.5));
            }
            let cut = self.gate.tick();
            for side in 0..2 {
                let x = ctx.inputs[side][i];
                // The right side goes a quarter of a round ahead.
                let place = sweep(self.phase as f32 + 0.25 * side as f32);
                ctx.outputs[side][i] = match self.kind {
                    Kind::Trans => -x * cut,
                    Kind::Flanger => self.flanger[side].tick(x, place, self.rate),
                    Kind::Phaser => self.phaser[side].tick(x, place, self.rate),
                };
            }
            self.phase += step;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
            }
        }
    }

    fn at_rest(&self) -> bool {
        match self.kind {
            Kind::Trans => true,
            Kind::Flanger => self.flanger.iter().all(Flanger::is_silent),
            Kind::Phaser => self.phaser.iter().all(Phaser::is_silent),
        }
    }
}
