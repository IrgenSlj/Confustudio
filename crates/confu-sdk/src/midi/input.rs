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
//!   its own key. The bend range is registered parameter 0 (2 semitones
//!   until a sender sets it).
//! - The hold pedal (controller 64, on from 64) keeps released keys
//!   sounding until it lifts, all-notes-off included (123, and the mode
//!   messages 124–127 that also act as it). All-sound-off (120) chokes every
//!   note; reset-all-controllers (121) lifts the pedal and returns bend and
//!   both pressures to rest, keeping the bend range. Controllers passed on
//!   keep their values: what they drive is a song's, not the sender's.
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
}

impl MidiIn {
    /// State for ports `0..ports` (at most 256); messages from any other
    /// port are ignored. Allocates.
    pub fn new(ports: usize) -> Self {
        Self {
            channels: vec![Channel::REST; ports.min(256) * 16],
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
            *state = Channel::REST;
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
            _ => (to.out)(MidiInput::Control {
                port: to.port,
                channel: to.channel,
                frame: to.frame,
                controller,
                value: unit7(value),
            }),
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
mod tests {
    use super::*;
    use crate::midi::{key, velocity};
    use std::vec::Vec;

    /// A map and the frame its last message came on.
    struct Rig {
        m: MidiIn,
        frame: u64,
    }

    impl Rig {
        fn new(ports: usize) -> Self {
            Self {
                m: MidiIn::new(ports),
                frame: 0,
            }
        }

        /// Sends `message` on the next frame.
        fn send(&mut self, port: u8, message: &[u8]) -> Vec<MidiInput> {
            self.at(self.frame + 1, port, message)
        }

        fn at(&mut self, frame: u64, port: u8, message: &[u8]) -> Vec<MidiInput> {
            self.frame = frame;
            let mut out = Vec::new();
            self.m.receive(port, frame, message, &mut |i| out.push(i));
            out
        }

        fn release_port(&mut self, port: u8) -> Vec<MidiInput> {
            self.frame += 1;
            let mut out = Vec::new();
            self.m.release_port(port, self.frame, &mut |i| out.push(i));
            out
        }
    }

    fn kinds(inputs: &[MidiInput]) -> Vec<EventKind> {
        timed(inputs).into_iter().map(|(_, k)| k).collect()
    }

    fn timed(inputs: &[MidiInput]) -> Vec<(u64, EventKind)> {
        inputs
            .iter()
            .map(|i| match *i {
                MidiInput::Note { frame, kind, .. } => (frame, kind),
                MidiInput::Control { .. } => panic!("a controller: {i:?}"),
            })
            .collect()
    }

    fn id(key: u8) -> NoteId {
        NoteId::midi(0, 0, key)
    }

    fn on(key: u8, velocity: f32) -> EventKind {
        EventKind::NoteOn {
            id: id(key),
            pitch: pitch(key),
            velocity,
        }
    }

    fn off(key: u8) -> EventKind {
        EventKind::NoteOff {
            id: id(key),
            pitch: pitch(key),
        }
    }

    fn choke(key: u8) -> EventKind {
        EventKind::NoteChoke { id: id(key) }
    }

    fn expr(key: u8, expr: Expr, value: f32) -> EventKind {
        EventKind::NoteExpr {
            id: id(key),
            expr,
            value,
        }
    }

    #[test]
    fn values_keep_their_lowest_centre_and_highest() {
        assert_eq!((unit7(0), unit7(64), unit7(127)), (0.0, 0.5, 1.0));
        assert_eq!(unit7(1), 1.0 / 128.0);
        assert_eq!(
            (bipolar14(0), bipolar14(8192), bipolar14(16383)),
            (-1.0, 0.0, 1.0)
        );
        assert!((0..127).all(|v| unit7(v) < unit7(v + 1)));
        assert!((0..16383).all(|v| bipolar14(v) < bipolar14(v + 1)));
    }

    #[test]
    fn a_key_and_velocity_come_back_out_unchanged() {
        for k in 0..128 {
            assert_eq!(key(pitch(k)), k);
        }
        for v in 1..128 {
            assert_eq!(velocity(unit7(v)), v);
        }
    }

    #[test]
    fn notes_start_and_end_on_their_frame_with_both_kinds_of_off() {
        let mut r = Rig::new(1);
        assert_eq!(timed(&r.at(7, 0, &[0x90, 60, 127])), [(7, on(60, 1.0))]);
        assert_eq!(timed(&r.at(9, 0, &[0x90, 60, 0])), [(9, off(60))]);
        r.send(0, &[0x90, 62, 64]);
        assert_eq!(kinds(&r.send(0, &[0x80, 62, 40])), [off(62)]);
        // A release for a key nobody holds is nothing.
        assert!(r.send(0, &[0x80, 62, 40]).is_empty());
        assert_eq!(r.m.sounding(0, 0), 0);
    }

    #[test]
    fn a_note_lasts_at_least_one_frame() {
        let mut r = Rig::new(1);
        r.at(5, 0, &[0x90, 60, 100]);
        assert!(r.at(5, 0, &[0x90, 60, 127]).is_empty(), "a second start");
        assert_eq!(timed(&r.at(5, 0, &[0x80, 60, 0])), [(6, off(60))]);
        // Struck again on that next frame, it starts after the end.
        assert_eq!(timed(&r.at(6, 0, &[0x90, 60, 64])), [(6, on(60, 0.5))]);
        // A key that started before ends where asked.
        r.at(7, 0, &[0x90, 62, 100]);
        assert_eq!(timed(&r.at(7, 0, &[0x80, 60, 0])), [(7, off(60))]);
        // So do ends from the pedal, a choke and a lost port.
        r.at(8, 0, &[0x90, 64, 100]);
        r.at(8, 0, &[0xB0, 64, 127]);
        r.at(8, 0, &[0x80, 64, 0]);
        assert_eq!(timed(&r.at(8, 0, &[0xB0, 64, 0])), [(9, off(64))]);
        r.at(9, 0, &[0x90, 65, 100]);
        assert_eq!(
            timed(&r.at(9, 0, &[0xB0, 120, 0])),
            [(9, choke(62)), (10, choke(65))]
        );
        r.at(10, 0, &[0x90, 67, 100]);
        r.frame = 9;
        assert_eq!(timed(&r.release_port(0)), [(11, off(67))]);
    }

    #[test]
    fn ports_and_channels_keep_their_notes_apart() {
        let mut r = Rig::new(2);
        let mut started = Vec::new();
        for (port, status) in [(0, 0x90), (0, 0x93), (1, 0x90)] {
            match r.send(port, &[status, 60, 100])[..] {
                [
                    MidiInput::Note {
                        port,
                        channel,
                        kind: EventKind::NoteOn { id, .. },
                        ..
                    },
                ] => started.push((port, channel, id)),
                ref other => panic!("{other:?}"),
            }
        }
        assert_eq!(
            started,
            [
                (0, 0, NoteId::midi(0, 0, 60)),
                (0, 3, NoteId::midi(0, 3, 60)),
                (1, 0, NoteId::midi(1, 0, 60))
            ]
        );
        // All-notes-off on one channel leaves the others sounding.
        assert_eq!(r.send(0, &[0xB3, 123, 0]).len(), 1);
        assert_eq!(
            (r.m.sounding(0, 0), r.m.sounding(0, 3), r.m.sounding(1, 0)),
            (1, 0, 1)
        );
        // A port beyond the ones made is ignored.
        assert!(r.send(2, &[0x90, 60, 100]).is_empty());
    }

    #[test]
    fn a_second_start_on_a_sounding_key_ends_the_first() {
        let mut r = Rig::new(1);
        r.send(0, &[0x90, 60, 64]);
        assert_eq!(
            timed(&r.at(4, 0, &[0x90, 60, 127])),
            [(4, off(60)), (4, on(60, 1.0))]
        );
        assert_eq!(kinds(&r.send(0, &[0x80, 60, 0])), [off(60)]);
        assert!(r.send(0, &[0x80, 60, 0]).is_empty());
    }

    #[test]
    fn the_pedal_keeps_released_notes_until_it_lifts() {
        let mut r = Rig::new(1);
        r.send(0, &[0x90, 64, 100]);
        r.send(0, &[0x90, 60, 100]);
        assert!(r.send(0, &[0xB0, 64, 64]).is_empty(), "64 is down");
        assert!(r.send(0, &[0x80, 64, 0]).is_empty());
        // All-notes-off waits for the pedal too.
        assert!(r.send(0, &[0xB0, 123, 0]).is_empty());
        assert_eq!(r.m.sounding(0, 0), 2);
        // A kept key struck again restarts, and is held, not kept.
        assert_eq!(kinds(&r.send(0, &[0x90, 60, 127])), [off(60), on(60, 1.0)]);
        assert!(r.send(0, &[0xB0, 64, 100]).is_empty(), "still down");
        assert_eq!(kinds(&r.send(0, &[0xB0, 64, 63])), [off(64)]);
        assert_eq!(r.m.sounding(0, 0), 1);
        assert_eq!(kinds(&r.send(0, &[0x80, 60, 0])), [off(60)]);
    }

    #[test]
    fn the_mode_messages_also_release_every_held_note() {
        for mode in 123..=127 {
            let mut r = Rig::new(1);
            r.send(0, &[0x90, 67, 100]);
            r.send(0, &[0x90, 60, 100]);
            let out = r.send(0, &[0xB0, mode, 0]);
            assert_eq!(kinds(&out), [off(60), off(67)], "{mode}");
            assert_eq!(r.m.sounding(0, 0), 0);
        }
    }

    #[test]
    fn all_sound_off_chokes_held_and_kept_notes_alike() {
        let mut r = Rig::new(1);
        r.send(0, &[0x90, 60, 100]);
        r.send(0, &[0xB0, 64, 127]);
        r.send(0, &[0x80, 60, 0]);
        r.send(0, &[0x90, 62, 100]);
        assert_eq!(kinds(&r.send(0, &[0xB0, 120, 0])), [choke(60), choke(62)]);
        assert_eq!(r.m.sounding(0, 0), 0);
        assert!(r.send(0, &[0x80, 62, 0]).is_empty());
    }

    #[test]
    fn bend_reaches_every_sounding_note_and_each_new_one() {
        let mut r = Rig::new(1);
        r.send(0, &[0x90, 60, 100]);
        r.send(0, &[0xB0, 64, 127]);
        r.send(0, &[0x80, 60, 0]);
        r.send(0, &[0x90, 62, 100]);
        // Full up, at the default range of two semitones.
        let up = 2.0 / 12.0;
        assert_eq!(
            kinds(&r.send(0, &[0xE0, 0x7F, 0x7F])),
            [expr(60, Expr::Pitch, up), expr(62, Expr::Pitch, up)]
        );
        assert_eq!(
            kinds(&r.send(0, &[0x90, 64, 64])),
            [on(64, 0.5), expr(64, Expr::Pitch, up)]
        );
        // Back to the centre: every note hears it; a new one hears nothing.
        assert_eq!(r.send(0, &[0xE0, 0x00, 0x40]).len(), 3);
        assert_eq!(kinds(&r.send(0, &[0x90, 65, 64])), [on(65, 0.5)]);
    }

    #[test]
    fn the_bend_range_follows_registered_parameter_zero_only() {
        let mut r = Rig::new(1);
        r.send(0, &[0x90, 60, 100]);
        r.send(0, &[0xE0, 0x00, 0x00]);
        let range = |r: &mut Rig, message: &[u8]| -> Option<f32> {
            match r.send(0, message)[..] {
                [] => None,
                [
                    MidiInput::Note {
                        kind: EventKind::NoteExpr { value, .. },
                        ..
                    },
                ] => Some(-value * 12.0),
                ref other => panic!("{other:?}"),
            }
        };
        // Data entry with nothing selected changes nothing.
        assert_eq!(range(&mut r, &[0xB0, 6, 12]), None);
        r.send(0, &[0xB0, 101, 0]);
        r.send(0, &[0xB0, 100, 0]);
        assert_eq!(range(&mut r, &[0xB0, 6, 12]), Some(12.0));
        assert_eq!(range(&mut r, &[0xB0, 38, 50]), Some(12.5));
        // A new MSB zeroes the cents.
        assert_eq!(range(&mut r, &[0xB0, 6, 1]), Some(1.0));
        // Another registered parameter, or a non-registered one, is not the
        // range.
        r.send(0, &[0xB0, 100, 1]);
        assert_eq!(range(&mut r, &[0xB0, 6, 24]), None);
        r.send(0, &[0xB0, 100, 0]);
        r.send(0, &[0xB0, 99, 0]);
        assert_eq!(range(&mut r, &[0xB0, 6, 24]), None);
        r.send(0, &[0xB0, 101, 0]);
        r.send(0, &[0xB0, 100, 0]);
        assert_eq!(range(&mut r, &[0xB0, 6, 24]), Some(24.0));
        // At rest, a new range has nothing to move.
        r.send(0, &[0xE0, 0x00, 0x40]);
        assert_eq!(range(&mut r, &[0xB0, 6, 12]), None);
    }

    #[test]
    fn pressure_reaches_its_channel_or_its_key() {
        let mut r = Rig::new(1);
        r.send(0, &[0x90, 60, 100]);
        r.send(0, &[0x90, 62, 100]);
        assert_eq!(
            kinds(&r.send(0, &[0xD0, 127])),
            [expr(60, Expr::Pressure, 1.0), expr(62, Expr::Pressure, 1.0)]
        );
        assert_eq!(
            kinds(&r.send(0, &[0xA0, 62, 64])),
            [expr(62, Expr::Pressure, 0.5)]
        );
        assert!(r.send(0, &[0xA0, 61, 64]).is_empty());
        assert_eq!(
            kinds(&r.send(0, &[0x90, 64, 127])),
            [on(64, 1.0), expr(64, Expr::Pressure, 1.0)]
        );
    }

    #[test]
    fn reset_lifts_the_pedal_and_rests_bend_and_pressure_but_keeps_the_range() {
        let mut r = Rig::new(1);
        for message in [
            [0xB0, 101, 0],
            [0xB0, 100, 0],
            [0xB0, 6, 12],
            [0x90, 60, 100],
            [0xB0, 64, 127],
            [0x80, 60, 0],
            [0x90, 62, 100],
            [0xE0, 0, 0],
        ] {
            r.send(0, &message);
        }
        r.send(0, &[0xD0, 100]);
        assert_eq!(
            kinds(&r.send(0, &[0xB0, 121, 0])),
            [
                off(60),
                expr(62, Expr::Pitch, 0.0),
                expr(62, Expr::Pressure, 0.0)
            ]
        );
        assert_eq!(kinds(&r.send(0, &[0x80, 62, 0])), [off(62)]);
        // The range stays; the selection does not.
        r.send(0, &[0x90, 62, 100]);
        assert!(r.send(0, &[0xB0, 6, 2]).is_empty());
        assert_eq!(
            kinds(&r.send(0, &[0xE0, 0, 0])),
            [expr(62, Expr::Pitch, -1.0)]
        );
    }

    #[test]
    fn reset_rests_each_key_its_own_pressure_left_up() {
        let mut r = Rig::new(1);
        for message in [
            [0x90, 60, 100],
            [0x90, 62, 100],
            [0x90, 64, 100],
            [0xA0, 62, 90],
            [0xA0, 64, 90],
            [0xA0, 64, 0],
            // A note that ended is not reset.
            [0xA0, 60, 90],
            [0x80, 60, 0],
        ] {
            r.send(0, &message);
        }
        assert_eq!(
            kinds(&r.send(0, &[0xB0, 121, 0])),
            [expr(62, Expr::Pressure, 0.0)]
        );
        assert!(r.send(0, &[0xB0, 121, 0]).is_empty());
        // Channel pressure overrides every key's own.
        r.send(0, &[0xA0, 62, 90]);
        r.send(0, &[0xD0, 0]);
        assert!(r.send(0, &[0xB0, 121, 0]).is_empty());
        // A key struck again starts at the channel's pressure.
        r.send(0, &[0xA0, 62, 90]);
        r.send(0, &[0x90, 62, 100]);
        assert!(r.send(0, &[0xB0, 121, 0]).is_empty());
    }

    #[test]
    fn other_controllers_pass_on_scaled() {
        let mut r = Rig::new(1);
        assert_eq!(
            r.at(5, 0, &[0xB2, 74, 64]),
            [MidiInput::Control {
                port: 0,
                channel: 2,
                frame: 5,
                controller: 74,
                value: 0.5
            }]
        );
    }

    #[test]
    fn a_lost_port_releases_everything_it_held_and_starts_over() {
        let mut r = Rig::new(2);
        r.send(1, &[0x90, 60, 100]);
        r.send(1, &[0xB0, 64, 127]);
        r.send(1, &[0x80, 60, 0]);
        r.send(1, &[0x95, 61, 100]);
        r.send(1, &[0xE5, 0, 0]);
        r.send(0, &[0x90, 60, 100]);
        let ends: Vec<_> = r
            .release_port(1)
            .into_iter()
            .map(|i| match i {
                MidiInput::Note {
                    port,
                    channel,
                    frame,
                    kind: EventKind::NoteOff { id, .. },
                } => (port, channel, frame, id),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            ends,
            [
                (1, 0, 7, NoteId::midi(1, 0, 60)),
                (1, 5, 7, NoteId::midi(1, 5, 61))
            ]
        );
        assert_eq!(
            (r.m.sounding(0, 0), r.m.sounding(1, 0), r.m.sounding(1, 5)),
            (1, 0, 0)
        );
        // The pedal and bend went with it: a new note starts unbent and
        // ends on release.
        assert_eq!(r.send(1, &[0x95, 61, 127]).len(), 1);
        r.send(1, &[0x90, 60, 127]);
        assert_eq!(r.send(1, &[0x80, 60, 0]).len(), 1);
        assert!(r.release_port(9).is_empty());
    }

    proptest::proptest! {
        /// Whatever arrives, the events played in block order (by frame,
        /// then kind) pair up: every note that starts ends once, after its
        /// start and by the time its port goes; nothing ends that is not
        /// sounding, and expression reaches only notes sounding or ending on
        /// that frame (block order plays its end first; the release rings).
        #[test]
        fn every_started_note_ends_once_in_block_order(
            noise in proptest::collection::vec(
                (0u8..3, proptest::collection::vec(proptest::prelude::any::<u8>(), 0..4)),
                0..100,
            ),
            messages in proptest::collection::vec(
                (0u64..3, 0u8..3, 0x80u8..0xF0, 0u8..4, 0u8..128),
                0..300,
            ),
        ) {
            let mut m = MidiIn::new(2);
            let events = core::cell::RefCell::new(Vec::new());
            let mut frame = 0;
            let mut push = |i: MidiInput| {
                if let MidiInput::Note { frame, kind, .. } = i {
                    events.borrow_mut().push((frame, kind));
                }
            };
            for (port, bytes) in &noise {
                m.receive(*port, 0, bytes, &mut push);
            }
            // Well-formed messages, biased to notes and the controllers
            // that end them, often several on one frame.
            for &(step, port, status, pick, data) in &messages {
                frame += step;
                let control = [64, 120, 121, 123, 127, 6, 101, 100][usize::from(data & 7)];
                let message = match pick {
                    0 => [status & 0x9F, data & 7, data & 1],
                    1 => [0xB0 | status & 15, control, data],
                    _ => [status, data & 7, data],
                };
                m.receive(port, frame, &message, &mut push);
            }
            let left: usize = (0..2)
                .flat_map(|p| (0..16).map(move |c| (p, c)))
                .map(|(p, c)| m.sounding(p, c))
                .sum();
            let emitted = events.borrow().clone();
            let started = emitted.iter().filter(|(_, k)| matches!(k, EventKind::NoteOn { .. })).count();
            let ended = emitted.iter().filter(|(_, k)| matches!(k, EventKind::NoteOff { .. } | EventKind::NoteChoke { .. })).count();
            proptest::prop_assert_eq!(left, started - ended);
            for port in 0..3 {
                m.release_port(port, frame, &mut push);
            }
            // A stable sort by frame and kind is how blocks play them.
            let mut events = events.into_inner();
            events.sort_by_key(|(frame, kind)| (*frame, kind.order()));
            let mut sounding = std::collections::BTreeMap::new();
            let mut ended = std::collections::BTreeMap::new();
            for (frame, kind) in events {
                match kind {
                    EventKind::NoteOn { id, .. } => {
                        proptest::prop_assert!(sounding.insert(id.0, frame).is_none());
                    }
                    EventKind::NoteOff { id, .. } | EventKind::NoteChoke { id } => {
                        let start = sounding.remove(&id.0);
                        proptest::prop_assert!(start.is_some_and(|s| s < frame));
                        ended.insert(id.0, frame);
                    }
                    EventKind::NoteExpr { id, value, .. } => {
                        proptest::prop_assert!(
                            sounding.contains_key(&id.0) || ended.get(&id.0) == Some(&frame)
                        );
                        proptest::prop_assert!(value.is_finite());
                    }
                    other => proptest::prop_assert!(false, "{other:?}"),
                }
            }
            proptest::prop_assert!(sounding.is_empty());
        }
    }

    #[test]
    fn malformed_and_system_messages_are_ignored() {
        let mut r = Rig::new(1);
        for message in [
            &[][..],
            &[0x40, 60, 100],
            &[0x90, 60],
            &[0x90, 60, 100, 0],
            &[0x90, 0x80, 100],
            &[0x90, 60, 0x80],
            &[0xD0, 1, 2],
            &[0xC0, 5],
            &[0xF8],
            &[0xF0, 0x7E, 0xF7],
            &[0xB0, 200, 0],
        ] {
            assert!(r.send(0, message).is_empty(), "{message:?}");
        }
        assert_eq!(r.m.sounding(0, 0), 0);
    }
}
