//! MIDI 1.0 in from host ports (H1).
//!
//! The host hands over each complete channel message, in the order they
//! came, with the port it came from and the engine frame it belongs to.
//! [`MidiIn`] keeps what every port and channel holds and turns the message
//! into note events, or into a controller value for learn and modulation;
//! placing them in blocks is the host's. It never allocates after
//! [`MidiIn::new`], so it can run on the audio thread.
//!
//! - A note's id is its port, channel and key ([`NoteId::midi`]); key 60 is
//!   pitch 0. A note on a key that still sounds ends the older note first,
//!   so one key sounds once per channel, as on the way out.
//! - A note lasts at least one frame: an end on the frame the note started
//!   moves to the next one, as a block plays releases before starts on a
//!   shared frame. A second start of a key on that frame is ignored.
//! - 7- and 14-bit values become `f32` by min-centre-max scaling: the lowest,
//!   centre and highest values land on 0, ½ and 1 (bipolar: −1, 0, 1), the
//!   same numbers a MIDI 2.0 sender's higher resolution gives.
//! - Pitch bend and channel pressure reach every sounding note of the
//!   channel as per-note expression, and a note that starts while they are
//!   away from rest gets them right after its start. Poly pressure reaches
//!   its own key. The bend range is the port's ([`MidiIn::set_range`], 2
//!   semitones until set) until a sender sets registered parameter 0.
//! - The hold pedal (controller 64, on from 64) keeps released keys
//!   sounding until it lifts, all-notes-off included (123, and the mode
//!   messages 124–127 that also act as it). All-sound-off (120) chokes every
//!   note; reset-all-controllers (121) lifts the pedal and returns bend and
//!   both pressures to rest, keeping the bend range. The modulation wheel
//!   (controller 1) passes on and goes to rest with them, and as its device
//!   goes. Other controllers passed on keep their values: what they drive is
//!   a song's, not the sender's.
//! - Every message acts on its own port and channel only.
//! - Other controllers pass on. Program changes and system messages
//!   (SysEx, clock) are ignored; running status is the transport's to
//!   expand.

use alloc::vec;
use alloc::vec::Vec;

use crate::{EventKind, Expr, NoteId};

/// What one message asks of whatever the port and channel play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MidiInput {
    /// A live note event (its [`Flags::LIVE`] is the host's to set).
    Note {
        /// Host port, from 0.
        port: u8,
        /// 0–15.
        channel: u8,
        /// Engine frame: the message's, or one later for an end that would
        /// share its note's first frame.
        frame: u64,
        /// A start, end, choke or expression of [`NoteId::midi`] note.
        kind: EventKind,
    },
    /// A controller this map leaves to learn and modulation.
    Control {
        /// Host port, from 0.
        port: u8,
        /// 0–15.
        channel: u8,
        /// Engine frame.
        frame: u64,
        /// 0–119.
        controller: u8,
        /// `0.0..=1.0`.
        value: f32,
    },
}

/// MIDI 1.0 channel messages to note events, for a fixed number of ports.
#[derive(Clone, Debug)]
pub struct MidiIn {
    /// Sixteen per port.
    channels: Vec<Channel>,
    /// Each port's bend range in cents, until a sender sets its own.
    ranges: Vec<u16>,
}

impl MidiIn {
    /// State for ports `0..ports` (at most 256); messages from any other
    /// port are ignored. Allocates.
    pub fn new(ports: usize) -> Self {
        Self {
            channels: vec![Channel::REST; ports.min(256) * 16],
            ranges: vec![Channel::REST.range; ports.min(256)],
        }
    }

    /// Reads one complete message from `port`, due at engine `frame`, and
    /// hands what it asks for to `out` in order. Malformed messages are
    /// ignored.
    pub fn receive(
        &mut self,
        port: u8,
        frame: u64,
        message: &[u8],
        out: &mut impl FnMut(MidiInput),
    ) {
        let Some((&status, data)) = message.split_first() else {
            return;
        };
        let len = match status & 0xF0 {
            0xC0 | 0xD0 => 1,
            0x80..=0xE0 => 2,
            _ => return,
        };
        if data.len() != len || data.iter().any(|&b| b > 0x7F) {
            return;
        }
        let channel = status & 0x0F;
        let Some(state) = self
            .channels
            .get_mut(usize::from(port) * 16 + usize::from(channel))
        else {
            return;
        };
        let mut to = To {
            port,
            channel,
            frame,
            out,
        };
        match (status & 0xF0, data[0], data.get(1).copied().unwrap_or(0)) {
            (0x80, key, _) | (0x90, key, 0) => state.note_off(key, &mut to),
            (0x90, key, velocity) => state.note_on(key, velocity, &mut to),
            (0xA0, key, value) if state.sounding(key) => {
                state.pressed.set(key, value != 0);
                to.expr(key, Expr::Pressure, unit7(value));
            }
            (0xB0, controller, value) => state.control(controller, value, &mut to),
            (0xD0, value, _) => {
                state.pressure = value;
                state.pressed = Keys::NONE;
                state.each_sounding(&mut to, |to, key| {
                    to.expr(key, Expr::Pressure, unit7(value));
                });
            }
            (0xE0, lsb, msb) => {
                state.bend = u16::from(msb) << 7 | u16::from(lsb);
                state.send_bend(&mut to);
            }
            _ => {}
        }
    }

    /// Ends every note `port` holds at `frame`, as its device has gone, and
    /// forgets the port's pedal, bend, pressure and bend range.
    pub fn release_port(&mut self, port: u8, frame: u64, out: &mut impl FnMut(MidiInput)) {
        let start = usize::from(port) * 16;
        let Some(channels) = self.channels.get_mut(start..start + 16) else {
            return;
        };
        for (channel, state) in (0..).zip(channels) {
            let mut to = To {
                port,
                channel,
                frame,
                out,
            };
            for key in state.held.union(state.kept).iter() {
                state.end(key, false, &mut to);
            }
            state.turn_wheel(0, &mut to);
            *state = Channel {
                range: self.ranges[usize::from(port)],
                ..Channel::REST
            };
        }
    }

    /// Sets how far `port`'s pitch wheels bend, in semitones, at `frame`:
    /// notes they bend now move with it.
    pub fn set_range(
        &mut self,
        port: u8,
        semitones: u8,
        frame: u64,
        out: &mut impl FnMut(MidiInput),
    ) {
        let start = usize::from(port) * 16;
        let Some(channels) = self.channels.get_mut(start..start + 16) else {
            return;
        };
        let range = u16::from(semitones) * 100;
        self.ranges[usize::from(port)] = range;
        for (channel, state) in (0..).zip(channels) {
            let mut to = To {
                port,
                channel,
                frame,
                out,
            };
            state.range = range;
            state.bend_moved(&mut to);
        }
    }

    /// Notes sounding on `port` and `channel`, held or kept by the pedal.
    pub fn sounding(&self, port: u8, channel: u8) -> usize {
        self.channels
            .get(usize::from(port) * 16 + usize::from(channel & 15))
            .map_or(0, |c| c.held.union(c.kept).count())
    }
}

/// Where a message's results go.
struct To<'a, F> {
    port: u8,
    channel: u8,
    frame: u64,
    out: &'a mut F,
}

impl<F: FnMut(MidiInput)> To<'_, F> {
    fn note(&mut self, frame: u64, kind: EventKind) {
        (self.out)(MidiInput::Note {
            port: self.port,
            channel: self.channel,
            frame,
            kind,
        });
    }

    fn expr(&mut self, key: u8, expr: Expr, value: f32) {
        let id = self.id(key);
        self.note(self.frame, EventKind::NoteExpr { id, expr, value });
    }

    fn pass(&mut self, controller: u8, value: u8) {
        (self.out)(MidiInput::Control {
            port: self.port,
            channel: self.channel,
            frame: self.frame,
            controller,
            value: unit7(value),
        });
    }

    fn id(&self, key: u8) -> NoteId {
        NoteId::midi(self.port, self.channel, key)
    }
}

/// One port's channel.
#[derive(Clone, Copy, Debug)]
struct Channel {
    /// Keys down.
    held: Keys,
    /// Keys let go while the pedal is down: still sounding, never held.
    kept: Keys,
    /// Sounding keys whose own pressure is above zero.
    pressed: Keys,
    /// Keys that started on frame `start`.
    started: Keys,
    start: u64,
    pedal: bool,
    /// 14-bit, [`BEND_CENTRE`] at rest.
    bend: u16,
    /// Bend range in cents.
    range: u16,
    pressure: u8,
    /// The modulation wheel.
    wheel: u8,
    /// The registered parameter data entry sets, MSB then LSB;
    /// [`NO_RPN`] when none is selected or a non-registered one is.
    rpn: [u8; 2],
}

const BEND_CENTRE: u16 = 0x2000;
const NO_RPN: [u8; 2] = [0x7F, 0x7F];
const BEND_RANGE: [u8; 2] = [0, 0];

impl Channel {
    const REST: Self = Self {
        held: Keys::NONE,
        kept: Keys::NONE,
        pressed: Keys::NONE,
        started: Keys::NONE,
        start: 0,
        pedal: false,
        bend: BEND_CENTRE,
        range: 200,
        pressure: 0,
        wheel: 0,
        rpn: NO_RPN,
    };

    fn sounding(&self, key: u8) -> bool {
        self.held.has(key) || self.kept.has(key)
    }

    fn each_sounding<F>(&self, to: &mut To<'_, F>, mut f: impl FnMut(&mut To<'_, F>, u8)) {
        for key in self.held.union(self.kept).iter() {
            f(to, key);
        }
    }

    /// Ends a sounding note: on the message's frame, or the one after the
    /// note's first. Leaves the key's sets to the caller.
    fn end<F: FnMut(MidiInput)>(&self, key: u8, choke: bool, to: &mut To<'_, F>) {
        let frame = if self.started.has(key) && to.frame <= self.start {
            self.start + 1
        } else {
            to.frame
        };
        let id = to.id(key);
        to.note(
            frame,
            if choke {
                EventKind::NoteChoke { id }
            } else {
                EventKind::NoteOff {
                    id,
                    pitch: pitch(key),
                }
            },
        );
    }

    fn note_on<F: FnMut(MidiInput)>(&mut self, key: u8, velocity: u8, to: &mut To<'_, F>) {
        if to.frame != self.start {
            self.started = Keys::NONE;
            self.start = to.frame;
        } else if self.started.has(key) {
            return;
        }
        if self.sounding(key) {
            self.end(key, false, to);
            self.kept.remove(key);
        }
        self.held.insert(key);
        self.started.insert(key);
        self.pressed.remove(key);
        let id = to.id(key);
        to.note(
            to.frame,
            EventKind::NoteOn {
                id,
                pitch: pitch(key),
                velocity: unit7(velocity),
            },
        );
        if self.bend != BEND_CENTRE {
            to.expr(key, Expr::Pitch, self.bend_octaves());
        }
        if self.pressure != 0 {
            to.expr(key, Expr::Pressure, unit7(self.pressure));
        }
    }

    fn note_off<F: FnMut(MidiInput)>(&mut self, key: u8, to: &mut To<'_, F>) {
        if !self.held.has(key) {
            return;
        }
        self.held.remove(key);
        if self.pedal {
            self.kept.insert(key);
        } else {
            self.end(key, false, to);
        }
    }

    fn control<F: FnMut(MidiInput)>(&mut self, controller: u8, value: u8, to: &mut To<'_, F>) {
        match controller {
            1 => self.turn_wheel(value, to),
            6 if self.rpn == BEND_RANGE => {
                // A data entry MSB zeroes the LSB.
                self.range = u16::from(value) * 100;
                self.bend_moved(to);
            }
            38 if self.rpn == BEND_RANGE => {
                self.range = self.range / 100 * 100 + u16::from(value);
                self.bend_moved(to);
            }
            6 | 38 => {}
            64 => self.set_pedal(value >= 64, to),
            98 | 99 => self.rpn = NO_RPN,
            100 => self.rpn[1] = value,
            101 => self.rpn[0] = value,
            120 => {
                for key in self.held.union(self.kept).iter() {
                    self.end(key, true, to);
                }
                self.held = Keys::NONE;
                self.kept = Keys::NONE;
            }
            121 => {
                self.set_pedal(false, to);
                self.turn_wheel(0, to);
                if self.bend != BEND_CENTRE {
                    self.bend = BEND_CENTRE;
                    self.send_bend(to);
                }
                let sounding = self.held.union(self.kept);
                let pressed = if self.pressure != 0 {
                    sounding
                } else {
                    sounding.intersect(self.pressed)
                };
                for key in pressed.iter() {
                    to.expr(key, Expr::Pressure, 0.0);
                }
                self.pressure = 0;
                self.pressed = Keys::NONE;
                self.rpn = NO_RPN;
            }
            123..=127 => {
                for key in self.held.iter() {
                    self.note_off(key, to);
                }
            }
            _ => to.pass(controller, value),
        }
    }

    /// Passes the modulation wheel on where it moved.
    fn turn_wheel<F: FnMut(MidiInput)>(&mut self, value: u8, to: &mut To<'_, F>) {
        if self.wheel != value {
            self.wheel = value;
            to.pass(1, value);
        }
    }

    fn set_pedal<F: FnMut(MidiInput)>(&mut self, down: bool, to: &mut To<'_, F>) {
        self.pedal = down;
        if !down {
            for key in self.kept.iter() {
                self.end(key, false, to);
            }
            self.kept = Keys::NONE;
        }
    }

    fn bend_moved<F: FnMut(MidiInput)>(&self, to: &mut To<'_, F>) {
        if self.bend != BEND_CENTRE {
            self.send_bend(to);
        }
    }

    fn send_bend<F: FnMut(MidiInput)>(&self, to: &mut To<'_, F>) {
        let octaves = self.bend_octaves();
        self.each_sounding(to, |to, key| to.expr(key, Expr::Pitch, octaves));
    }

    fn bend_octaves(&self) -> f32 {
        bipolar14(self.bend) * f32::from(self.range) / 1200.0
    }
}

/// A key's pitch in octaves from C4 (key 60).
fn pitch(key: u8) -> f32 {
    (f32::from(key) - 60.0) / 12.0
}

/// A 7-bit value to `0.0..=1.0`, 64 to exactly ½.
pub fn unit7(value: u8) -> f32 {
    let v = f32::from(value.min(127));
    if v <= 64.0 {
        v / 128.0
    } else {
        0.5 + (v - 64.0) / 126.0
    }
}

/// A 14-bit value to `-1.0..=1.0`, 8192 to exactly 0.
pub fn bipolar14(value: u16) -> f32 {
    let v = f32::from(value.min(0x3FFF)) - 8192.0;
    if v <= 0.0 { v / 8192.0 } else { v / 8191.0 }
}

/// A set of keys 0–127.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Keys([u64; 2]);

impl Keys {
    const NONE: Self = Self([0; 2]);

    fn has(self, key: u8) -> bool {
        self.0[usize::from(key >> 6)] & 1 << (key & 63) != 0
    }

    fn insert(&mut self, key: u8) {
        self.0[usize::from(key >> 6)] |= 1 << (key & 63);
    }

    fn remove(&mut self, key: u8) {
        self.0[usize::from(key >> 6)] &= !(1 << (key & 63));
    }

    fn set(&mut self, key: u8, on: bool) {
        if on {
            self.insert(key);
        } else {
            self.remove(key);
        }
    }

    fn union(self, other: Self) -> Self {
        Self([self.0[0] | other.0[0], self.0[1] | other.0[1]])
    }

    fn intersect(self, other: Self) -> Self {
        Self([self.0[0] & other.0[0], self.0[1] & other.0[1]])
    }

    fn count(self) -> usize {
        (self.0[0].count_ones() + self.0[1].count_ones()) as usize
    }

    /// Lowest first.
    fn iter(self) -> impl Iterator<Item = u8> {
        let mut words = self.0;
        core::iter::from_fn(move || {
            let (base, word) = [0u8, 64]
                .into_iter()
                .zip(&mut words)
                .find(|(_, w)| **w != 0)?;
            let bit = word.trailing_zeros() as u8;
            *word &= *word - 1;
            Some(base + bit)
        })
    }
}

#[cfg(test)]
mod tests;
