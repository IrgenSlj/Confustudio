//! MIDI 1.0 for host ports: in ([`MidiIn`], H1) and out (H2).
//!
//! A module that plays an external instrument owns a [`MidiOut`]: it turns
//! the note events it receives into channel messages and remembers which
//! notes it holds, so a stop, a channel change or the module's removal
//! releases every one of them. The engine stamps each message with the
//! frame it belongs to and hands it to the host, which converts frames to
//! device time with a per-port offset.
//!
//! Pitch rounds to the nearest key (C4 is note 60); a velocity rounds to
//! 1–127, since a note-on of 0 is a note-off. One key sounds once per
//! channel: a note on a key already held releases the older note first,
//! and that note's own release then sends nothing. A note holds one key:
//! a second start on the same id releases the first. A bend goes out as the
//! channel's pitch wheel; other expression waits for MIDI 2.0.

use alloc::vec::Vec;

use crate::{EventKind, Expr, NoteId};

mod input;

pub use input::{MidiIn, MidiInput, bipolar14, unit7};

/// Keys on a channel.
pub const KEYS: usize = 128;
/// Host ports a module can name.
pub const PORTS: usize = 16;
/// Release velocity when there is none to send: the specification's
/// default.
pub const RELEASE_VELOCITY: u8 = 64;

/// One channel message for a host port.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MidiMessage {
    /// Frame within the block.
    pub offset: u32,
    /// Host port, from 0.
    pub port: u8,
    /// Status and two data bytes.
    pub bytes: [u8; 3],
}

/// The key a pitch plays: octaves from C4, rounded, clamped to 0–127.
pub fn key(pitch: f32) -> u8 {
    let key = libm::roundf(60.0 + 12.0 * pitch);
    if key.is_nan() {
        60
    } else {
        key.clamp(0.0, 127.0) as u8
    }
}

/// A note-on velocity: 0–1 to 1–127.
pub fn velocity(velocity: f32) -> u8 {
    let v = libm::roundf(velocity * 127.0);
    if v.is_nan() {
        1
    } else {
        v.clamp(1.0, 127.0) as u8
    }
}

/// How far gear bends at the ends of its wheel, in semitones, as MIDI has it
/// until told.
pub const BEND_RANGE: f32 = 2.0;
/// A pitch wheel at rest.
const BEND_CENTRE: u16 = 0x2000;

/// A bend from -1 to 1 as a pitch wheel's 14 bits: [`bipolar14`] undone.
fn bend14(bend: f32) -> u16 {
    let bend = if bend.is_nan() {
        0.0
    } else {
        bend.clamp(-1.0, 1.0)
    };
    let half = if bend < 0.0 { 8_192.0 } else { 8_191.0 };
    (libm::roundf(bend * half) + 8_192.0) as u16
}

/// The controls of its gear one instrument turns.
pub const CONTROLS: usize = 4;

/// Note events to MIDI 1.0 messages for one port and channel.
#[derive(Clone, Debug)]
pub struct MidiOut {
    port: u8,
    channel: u8,
    /// The note each key holds, if any.
    held: [Option<NoteId>; KEYS],
    /// The newest note, while it is held: the channel's one bend is its.
    newest: Option<NoteId>,
    /// The bend the gear was last sent.
    bend: u16,
    queue: Vec<MidiMessage>,
    dropped: u64,
}

impl MidiOut {
    /// Room for `capacity` messages between drains: twice the events a
    /// block can carry, plus a release of every key. Allocates.
    pub fn new(capacity: usize) -> Self {
        Self {
            port: 0,
            channel: 0,
            held: [None; KEYS],
            newest: None,
            bend: BEND_CENTRE,
            queue: Vec::with_capacity(capacity.max(KEYS)),
            dropped: 0,
        }
    }

    /// Room for every message a block of `max_block` frames can make, so
    /// one cleared after each `process` call never drops. Allocates.
    pub fn for_block(max_block: usize) -> Self {
        Self::new(block_capacity(max_block))
    }

    /// Grows the room to [`MidiOut::for_block`]'s, keeping the held keys
    /// and the messages not yet taken. Allocates.
    pub fn reserve_for_block(&mut self, max_block: usize) {
        let capacity = block_capacity(max_block);
        self.queue
            .reserve_exact(capacity.saturating_sub(self.queue.len()));
    }

    /// Sends from `offset` on to `port` (below [`PORTS`]) and `channel`
    /// (0–15), releasing what the old target holds.
    pub fn set_target(&mut self, offset: u32, port: u8, channel: u8) {
        let port = port.min(PORTS as u8 - 1);
        let channel = channel.min(15);
        if (port, channel) != (self.port, self.channel) {
            self.release_all(offset);
            self.port = port;
            self.channel = channel;
        }
    }

    /// The host port.
    pub fn port(&self) -> u8 {
        self.port
    }

    /// The channel, 0–15.
    pub fn channel(&self) -> u8 {
        self.channel
    }

    /// Plays one event at `offset`: notes start and end; a choke ends its
    /// note (MIDI cannot skip a release); all-notes-off releases every key.
    /// A channel has one bend, so the newest note's is sent, or any's once
    /// that has ended, as far as [`BEND_RANGE`]; a note that starts alone
    /// starts straight. Everything else stays inside.
    pub fn send(&mut self, offset: u32, event: &EventKind) {
        match *event {
            EventKind::NoteOn {
                id,
                pitch,
                velocity: v,
            } => {
                if self.held() == 0 {
                    self.bend(offset, 0.0);
                }
                self.newest = Some(id);
                if let Some(old) = self.held.iter().position(|&h| h == Some(id)) {
                    self.held[old] = None;
                    self.push(offset, 0x80, old as u8, RELEASE_VELOCITY);
                }
                let k = key(pitch);
                if self.held[usize::from(k)].is_some() {
                    self.push(offset, 0x80, k, RELEASE_VELOCITY);
                }
                self.held[usize::from(k)] = Some(id);
                self.push(offset, 0x90, k, velocity(v));
            }
            EventKind::NoteOff { id, .. } | EventKind::NoteChoke { id } => {
                self.newest = self.newest.filter(|&n| n != id);
                if let Some(k) = self.held.iter().position(|&h| h == Some(id)) {
                    self.held[k] = None;
                    self.push(offset, 0x80, k as u8, RELEASE_VELOCITY);
                }
            }
            EventKind::NoteExpr {
                id,
                expr: Expr::Pitch,
                value,
            } if self.newest.is_none_or(|n| n == id) && self.held.contains(&Some(id)) => {
                self.bend(offset, value);
            }
            EventKind::AllNotesOff => self.release_all(offset),
            _ => {}
        }
    }

    /// Sends `value` for the gear's control `number` at `offset`.
    pub fn control(&mut self, offset: u32, number: u8, value: u8) {
        self.push(offset, 0xB0, number, value);
    }

    /// Bends the gear `octaves` from its keys, where it is not already.
    fn bend(&mut self, offset: u32, octaves: f32) {
        let bend = bend14(octaves * 12.0 / BEND_RANGE);
        if self.bend != bend {
            self.bend = bend;
            self.push(offset, 0xE0, (bend & 0x7F) as u8, (bend >> 7) as u8);
        }
    }

    /// Releases every held key at `offset`, lowest first, and lets the bend
    /// go.
    pub fn release_all(&mut self, offset: u32) {
        for k in 0..KEYS {
            if self.held[k].take().is_some() {
                self.push(offset, 0x80, k as u8, RELEASE_VELOCITY);
            }
        }
        self.newest = None;
        self.bend(offset, 0.0);
    }

    /// Keys held now.
    pub fn held(&self) -> usize {
        self.held.iter().flatten().count()
    }

    /// The messages since the last [`MidiOut::clear`], in order.
    pub fn messages(&self) -> &[MidiMessage] {
        &self.queue
    }

    /// Forgets the messages (the engine has taken them).
    pub fn clear(&mut self) {
        self.queue.clear();
    }

    /// Messages lost to a full queue since the last call.
    pub fn take_dropped(&mut self) -> u64 {
        core::mem::take(&mut self.dropped)
    }

    fn push(&mut self, offset: u32, status: u8, key: u8, value: u8) {
        if self.queue.len() == self.queue.capacity() {
            self.dropped += 1;
            return;
        }
        self.queue.push(MidiMessage {
            offset,
            port: self.port,
            bytes: [status | self.channel, key, value],
        });
    }
}

/// Messages a block of `max_block` frames can make: three for each event
/// [`crate::EventQueue::for_block`] holds (a start may release the note's
/// old key and the key's old note), a release of every key, the bend let go,
/// and one of each control ([`CONTROLS`]).
fn block_capacity(max_block: usize) -> usize {
    let events = max_block.saturating_mul(2).max(crate::EventQueue::CAPACITY);
    events.saturating_mul(3).saturating_add(KEYS + 1 + CONTROLS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(id: u32, pitch: f32, v: f32) -> EventKind {
        EventKind::NoteOn {
            id: NoteId(id),
            pitch,
            velocity: v,
        }
    }

    fn off(id: u32) -> EventKind {
        EventKind::NoteOff {
            id: NoteId(id),
            pitch: 0.0,
        }
    }

    fn bytes(m: &MidiOut) -> Vec<[u8; 3]> {
        m.messages().iter().map(|m| m.bytes).collect()
    }

    #[test]
    fn keys_and_velocities_round_and_clamp() {
        assert_eq!(key(0.0), 60);
        assert_eq!(key(1.0 / 12.0), 61);
        assert_eq!(key(-0.4 / 12.0), 60);
        assert_eq!(key(-10.0), 0);
        assert_eq!(key(10.0), 127);
        assert_eq!(key(f32::NAN), 60);
        assert_eq!(velocity(1.0), 127);
        assert_eq!(velocity(0.5), 64);
        assert_eq!(velocity(0.0), 1, "a note-on of 0 would be a note-off");
    }

    #[test]
    fn a_note_starts_and_ends_on_its_key_and_channel() {
        let mut m = MidiOut::new(16);
        m.set_target(0, 2, 9);
        m.send(3, &on(1, 0.0, 1.0));
        // The pitch a release carries never matters: the id finds the key.
        m.send(9, &off(1));
        m.send(10, &off(1));
        assert_eq!(bytes(&m), [[0x99, 60, 127], [0x89, 60, 64]]);
        assert_eq!(m.messages()[0].offset, 3);
        assert_eq!(m.messages()[1].port, 2);
        assert_eq!(m.held(), 0);
    }

    #[test]
    fn a_held_key_retriggers_and_the_older_release_is_silent() {
        let mut m = MidiOut::new(16);
        m.send(0, &on(1, 0.0, 1.0));
        m.send(4, &on(2, 0.0, 0.5));
        m.send(8, &off(1));
        m.send(12, &off(2));
        assert_eq!(
            bytes(&m),
            [
                [0x90, 60, 127],
                [0x80, 60, 64],
                [0x90, 60, 64],
                [0x80, 60, 64]
            ]
        );
    }

    /// A channel has one bend: the newest note's, as far as gear bends.
    #[test]
    fn midi_expression_the_newest_note_bends_the_gear() {
        let bent = |id, octaves| EventKind::NoteExpr {
            id: NoteId(id),
            expr: Expr::Pitch,
            value: octaves,
        };
        let mut m = MidiOut::new(16);
        m.send(0, &on(1, 0.0, 1.0));
        m.send(1, &on(2, 0.25, 1.0));
        m.send(2, &bent(1, 1.0 / 12.0)); // the older note's: not heard
        m.send(3, &bent(2, 1.0 / 12.0));
        m.send(4, &bent(2, 1.0 / 12.0)); // once
        m.send(5, &bent(2, -1.0)); // past the gear's two semitones
        assert_eq!(&bytes(&m)[2..], [[0xE0, 0, 96], [0xE0, 0, 0]]);
        m.clear();
        // The newest gone, the other's is; it ends bent, as it was played.
        m.send(6, &off(2));
        m.send(7, &bent(1, 2.0 / 12.0));
        m.send(8, &off(1));
        assert_eq!(
            bytes(&m),
            [[0x80, 63, 64], [0xE0, 127, 127], [0x80, 60, 64]]
        );
        m.clear();
        // The next note is straight, and so is gear that is left.
        m.send(9, &on(3, 0.0, 1.0));
        m.send(9, &bent(3, 1.0 / 12.0));
        m.set_target(10, 0, 3);
        assert_eq!(
            bytes(&m),
            [
                [0xE0, 0, 64],
                [0x90, 60, 127],
                [0xE0, 0, 96],
                [0x80, 60, 64],
                [0xE0, 0, 64]
            ]
        );
    }

    #[test]
    fn stopping_or_moving_releases_every_held_key() {
        let mut m = MidiOut::new(16);
        m.send(0, &on(1, 0.0, 1.0));
        m.send(0, &on(2, 0.25, 1.0));
        m.set_target(5, 0, 3);
        assert_eq!(&bytes(&m)[2..], [[0x80, 60, 64], [0x80, 63, 64]]);
        assert_eq!(m.messages()[2].offset, 5);
        m.clear();
        m.send(0, &on(3, 0.0, 1.0));
        m.send(1, &EventKind::AllNotesOff);
        assert_eq!(bytes(&m), [[0x93, 60, 127], [0x83, 60, 64]]);
    }

    #[test]
    fn a_full_queue_counts_what_it_drops_and_never_grows() {
        let mut m = MidiOut::new(0);
        let capacity = m.queue.capacity();
        for k in 0..2 * capacity {
            m.send(0, &on(k as u32, 0.0, 1.0));
        }
        assert_eq!(m.messages().len(), capacity);
        assert_eq!(m.queue.capacity(), capacity);
        assert!(m.take_dropped() > 0);
        assert_eq!(m.take_dropped(), 0);
    }

    #[test]
    fn a_note_restarted_on_a_new_key_lets_go_of_the_old_one() {
        let mut m = MidiOut::new(16);
        m.send(0, &on(1, 0.0, 1.0));
        m.send(4, &on(1, 1.0 / 12.0, 1.0));
        m.send(8, &off(1));
        assert_eq!(
            bytes(&m),
            [
                [0x90, 60, 127],
                [0x80, 60, 64],
                [0x90, 61, 127],
                [0x80, 61, 64]
            ]
        );
        assert_eq!(m.held(), 0);
    }

    #[test]
    fn growing_keeps_held_keys_and_untaken_messages() {
        let mut m = MidiOut::new(0);
        m.set_target(0, 200, 0);
        assert_eq!(m.port(), PORTS as u8 - 1);
        m.send(0, &on(1, 0.0, 1.0));
        m.reserve_for_block(4096);
        assert!(m.queue.capacity() >= block_capacity(4096));
        assert_eq!((m.held(), m.messages().len()), (1, 1));
    }
}
