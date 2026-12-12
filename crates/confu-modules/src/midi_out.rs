//! `confu.midi_out`: an external instrument on a host MIDI port (H2).
//!
//! It stands where a track's instrument would, so the sequencer, live
//! notes and note repeat reach it as they reach any instrument; it sends
//! them to a port and channel instead of sounding. Its audio, when the
//! instrument's outputs come back on an input pair, is an input track's.

use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PrepareContext, ProcessContext, Smoothing, Unit, midi::MidiOut as Encoder,
};

const PORT: usize = 0;
const CHANNEL: usize = 1;

const PARAMS: [ParamDescriptor; 2] = [
    ParamDescriptor {
        id: "port",
        name: "Port",
        unit: Unit::None,
        min: 1.0,
        max: 16.0,
        default: 1.0,
        curve: Curve::Stepped(16),
        smoothing: Smoothing::None,
        labels: &[],
    },
    ParamDescriptor {
        id: "channel",
        name: "Channel",
        unit: Unit::None,
        min: 1.0,
        max: 16.0,
        default: 1.0,
        curve: Curve::Stepped(16),
        smoothing: Smoothing::None,
        labels: &[],
    },
];

/// Descriptor for `confu.midi_out`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.midi_out",
    name: "MIDI Out",
    version: 1,
    kind: ModuleKind::Instrument,
    params: &PARAMS,
    inputs: &[],
    outputs: &[],
    block: Block {
        family: Family::Sound,
        input: Some(Notch::Events),
        output: None,
        controls: &["port", "channel"],
        pages: &[Page {
            name: "MIDI",
            params: &["port", "channel"],
        }],
    },
};

/// The port and channel (both from 0) that params 1–16 name.
fn target(params: &[f32]) -> (u8, u8) {
    let zero_based = |v: f32| (libm::roundf(v).clamp(1.0, 16.0) - 1.0) as u8;
    (zero_based(params[PORT]), zero_based(params[CHANNEL]))
}

/// The external instrument.
#[derive(Debug)]
pub struct MidiOut {
    out: Encoder,
}

impl Default for MidiOut {
    fn default() -> Self {
        Self::new()
    }
}

impl MidiOut {
    /// Port 1, channel 1, room for a 128-frame block.
    pub fn new() -> Self {
        Self {
            out: Encoder::for_block(128),
        }
    }
}

impl Module for MidiOut {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        let (port, channel) = (self.out.port(), self.out.channel());
        self.out = Encoder::for_block(ctx.max_block);
        self.out.set_target(0, port, channel);
    }

    /// A fresh module holds no keys: release them, so none hangs.
    fn reset(&mut self, params: &[f32]) {
        self.out.release_all(0);
        let (port, channel) = target(params);
        self.out.set_target(0, port, channel);
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let (port, channel) = target(ctx.params);
        self.out.set_target(0, port, channel);
        for event in ctx.events {
            self.out.send(event.offset, &event.kind);
        }
    }

    /// It changes only with events and params, both of which wake it.
    fn at_rest(&self) -> bool {
        true
    }

    fn midi_out(&mut self) -> Option<&mut Encoder> {
        Some(&mut self.out)
    }
}
