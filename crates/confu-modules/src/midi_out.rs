//! `confu.midi_out`: an external instrument on a host MIDI port (H2).
//!
//! It stands where a track's instrument would, so the sequencer, live
//! notes and note repeat reach it as they reach any instrument; it sends
//! them to a port and channel instead of sounding. Four controls turn the
//! gear's own knobs, so a step can lock them; each sends its value on the
//! frame it changes, ahead of that frame's notes. Its outputs are silent:
//! the gear's own sound, when it comes back on an input pair, is an input
//! track's.

use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
    midi::{CONTROLS, MidiOut as Encoder},
};

const PORT: usize = 0;
const CHANNEL: usize = 1;
/// The first control's value; the others follow, then their numbers.
const VALUES: usize = 2;
const NUMBERS: usize = VALUES + CONTROLS;

/// The least time between two values of one control, in seconds: a cable
/// carries about a thousand messages a second, and notes need their share.
const APART: f32 = 0.005;

/// A number from `min` to `max`.
const fn number(
    id: &'static str,
    name: &'static str,
    range: [u8; 2],
    default: u8,
) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit: Unit::None,
        min: range[0] as f32,
        max: range[1] as f32,
        default: default as f32,
        curve: Curve::Stepped((range[1] - range[0]) as u16 + 1),
        smoothing: Smoothing::None,
        labels: &[],
    }
}

/// What a control is sent: nothing until it is turned up from its least.
const fn value(id: &'static str, name: &'static str) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit: Unit::Midi,
        min: -1.0,
        max: 127.0,
        default: -1.0,
        curve: Curve::Stepped(129),
        smoothing: Smoothing::None,
        labels: &[],
    }
}

/// The last number that is a control; those above switch the gear itself.
const LAST: u8 = 119;

/// The numbers start as most gear reads them: cutoff, resonance, attack
/// and release.
const PARAMS: [ParamDescriptor; 10] = [
    number("port", "Port", [1, 16], 1),
    number("channel", "Channel", [1, 16], 1),
    value("a", "Control A"),
    value("b", "Control B"),
    value("c", "Control C"),
    value("d", "Control D"),
    number("a_number", "A CC", [0, LAST], 74),
    number("b_number", "B CC", [0, LAST], 71),
    number("c_number", "C CC", [0, LAST], 73),
    number("d_number", "D CC", [0, LAST], 72),
];

/// A side of its strip.
const fn silent(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

/// Descriptor for `confu.midi_out`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.midi_out",
    name: "MIDI Out",
    version: 2,
    kind: ModuleKind::Instrument,
    params: &PARAMS,
    inputs: &[],
    outputs: &[silent("l", "Left"), silent("r", "Right")],
    block: Block {
        family: Family::Sound,
        input: Some(Notch::Events),
        output: Some(Notch::Sound),
        controls: &["a", "b", "c", "d"],
        pages: &[
            Page {
                name: "MIDI",
                params: &["port", "channel"],
            },
            Page {
                name: "Controls",
                params: &["a", "b", "c", "d"],
            },
            Page {
                name: "Numbers",
                params: &["a_number", "b_number", "c_number", "d_number"],
            },
        ],
    },
};

/// The port and channel (both from 0) that params 1–16 name.
fn target(params: &[f32]) -> (u8, u8) {
    let zero_based = |v: f32| (libm::roundf(v).clamp(1.0, 16.0) - 1.0) as u8;
    (zero_based(params[PORT]), zero_based(params[CHANNEL]))
}

/// One control of the gear: what it was last sent, and when.
#[derive(Clone, Copy, Debug, Default)]
struct Sent {
    /// Its number and value; `None` before the first.
    last: Option<(u8, u8)>,
    /// The first frame it may be sent another.
    free: u64,
}

/// The external instrument.
#[derive(Debug)]
pub struct MidiOut {
    out: Encoder,
    controls: [Sent; CONTROLS],
    /// Frames between two values of one control.
    apart: u64,
    /// A value waits for its turn.
    waits: bool,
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
            controls: [Sent::default(); CONTROLS],
            apart: 0,
            waits: false,
        }
    }

    /// Sends to the port and channel `params` name; gear that was not
    /// listening is sent every control again.
    fn aim(&mut self, params: &[f32]) {
        let to = target(params);
        if to != (self.out.port(), self.out.channel()) {
            self.controls = [Sent::default(); CONTROLS];
        }
        self.out.set_target(0, to.0, to.1);
    }

    /// Sends each control whose value or number changed, at its turn in the
    /// `frames` from `frame` on.
    fn turn(&mut self, params: &[f32], frame: u64, frames: usize) {
        self.waits = false;
        for (i, sent) in self.controls.iter_mut().enumerate() {
            let value = libm::roundf(params[VALUES + i]);
            if value < 0.0 {
                continue;
            }
            let now = (libm::roundf(params[NUMBERS + i]) as u8, value as u8);
            if sent.last == Some(now) {
                continue;
            }
            let offset = sent.free.saturating_sub(frame);
            if offset >= frames as u64 {
                self.waits = true;
                continue;
            }
            self.out.control(offset as u32, now.0, now.1);
            *sent = Sent {
                last: Some(now),
                free: frame + offset + self.apart,
            };
        }
    }
}

impl Module for MidiOut {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    /// Grows the encoder in place: a held key stays held, so it can still
    /// be released.
    fn prepare(&mut self, ctx: &PrepareContext) {
        self.out.reserve_for_block(ctx.max_block);
        self.apart = libm::roundf(ctx.sample_rate * APART) as u64;
    }

    /// A fresh module holds no keys: release them, so none hangs.
    fn reset(&mut self, params: &[f32]) {
        self.out.release_all(0);
        self.controls = [Sent::default(); CONTROLS];
        self.aim(params);
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        self.aim(ctx.params);
        self.turn(ctx.params, ctx.transport.frame, ctx.frames);
        for event in ctx.events {
            self.out.send(event.offset, &event.kind);
        }
        for output in &mut *ctx.outputs {
            output[..ctx.frames].fill(0.0);
        }
    }

    /// Only events and params change what it sends, both of which wake it,
    /// and a value that waits for its turn.
    fn at_rest(&self) -> bool {
        !self.waits
    }

    fn midi_out(&mut self) -> Option<&mut Encoder> {
        Some(&mut self.out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_sdk::{Event, EventKind, EventQueue, Flags, NoteId, Transport};

    fn at_rest() -> [f32; 10] {
        core::array::from_fn(|i| PARAMS[i].default)
    }

    /// What `gear` sends in `frames` from `frame` on: the offset and bytes
    /// of each message.
    fn block(
        gear: &mut MidiOut,
        params: &[f32],
        (frame, frames): (u64, usize),
        events: &[Event],
    ) -> Vec<(u32, [u8; 3])> {
        gear.process(&mut ProcessContext {
            frames,
            params,
            events,
            events_out: &mut EventQueue::for_block(frames),
            transport: &Transport {
                frame,
                ..Transport::default()
            },
            connected_inputs: 0,
            inputs: &[],
            outputs: &mut [],
        });
        let sent = gear.out.messages().iter().map(|m| (m.offset, m.bytes));
        let sent = sent.collect();
        gear.out.clear();
        sent
    }

    fn gear(params: &[f32]) -> MidiOut {
        let mut gear = MidiOut::new();
        gear.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: 128,
        });
        gear.reset(params);
        gear
    }

    #[test]
    fn instruments_midi_out_track_a_control_is_sent_when_it_changes() {
        let mut params = at_rest();
        let mut gear = gear(&params);
        assert!(block(&mut gear, &params, (0, 128), &[]).is_empty(), "off");
        params[VALUES] = 64.0;
        let note = Event {
            offset: 0,
            flags: Flags::NONE,
            kind: EventKind::NoteOn {
                id: NoteId(1),
                pitch: 0.0,
                velocity: 1.0,
            },
        };
        assert_eq!(
            block(&mut gear, &params, (128, 128), &[note]),
            [(0, [0xB0, 74, 64]), (0, [0x90, 60, 127])],
            "ahead of the note"
        );
        assert!(
            block(&mut gear, &params, (256, 128), &[]).is_empty(),
            "once"
        );
        // Off again says nothing: the gear keeps what it has.
        params[VALUES] = -1.0;
        assert!(block(&mut gear, &params, (4_096, 128), &[]).is_empty());
        params[VALUES] = 64.0;
        params[NUMBERS] = 11.0;
        assert_eq!(
            block(&mut gear, &params, (8_192, 128), &[]),
            [(0, [0xB0, 11, 64])]
        );
        // Gear on another channel has not heard it.
        params[CHANNEL] = 5.0;
        assert_eq!(
            block(&mut gear, &params, (12_288, 128), &[]),
            [(0, [0x80, 60, 64]), (0, [0xB4, 11, 64])],
            "the held key ends where it began"
        );
    }

    /// A sweep leaves room on the cable for notes, and ends on its last value.
    #[test]
    fn instruments_midi_out_track_a_sweep_is_thinned_and_arrives() {
        let mut params = at_rest();
        let mut gear = gear(&params);
        let mut sent = Vec::new();
        let mut frame = 0;
        for value in 0..=127 {
            params[VALUES + 1] = f32::from(value as u8);
            let out = block(&mut gear, &params, (frame, 8), &[]);
            sent.extend(out.iter().map(|&(o, b)| (frame + u64::from(o), b)));
            frame += 8;
        }
        assert!(!gear.at_rest(), "the last value waits");
        while !gear.at_rest() {
            let out = block(&mut gear, &params, (frame, 8), &[]);
            sent.extend(out.iter().map(|&(o, b)| (frame + u64::from(o), b)));
            frame += 8;
        }
        assert_eq!(sent.last().map(|m| m.1), Some([0xB0, 71, 127]));
        assert!(sent.windows(2).all(|w| w[1].0 - w[0].0 >= 240), "{sent:?}");
        assert!((5..=7).contains(&sent.len()), "{}", sent.len());
    }
}
