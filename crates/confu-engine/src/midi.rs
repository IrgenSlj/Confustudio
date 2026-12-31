//! MIDI for host ports (H2): a fixed queue the host drains, in frame order,
//! that never loses a release.
//!
//! When the host falls behind and the queue fills, starts and other
//! messages are lost and counted, but a release is owed: one bit per port,
//! channel and key, sent at the first block with room, and always before a
//! newer start on its key. So an external instrument may miss notes under
//! overload, and never keeps one sounding.

use confu_sdk::Module;
use confu_sdk::midi::{PORTS, RELEASE_VELOCITY};

/// MIDI messages the engine holds for the host between drains.
pub const MIDI_QUEUE: usize = 4096;

/// Channels on a port.
const CHANNELS: usize = 16;

/// A MIDI 1.0 channel message for a host port, on the engine frame it
/// plays at (H2). The host turns the frame into device time with the
/// port's offset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MidiEvent {
    /// Engine frame.
    pub frame: u64,
    /// Host port, from 0.
    pub port: u8,
    /// Status and two data bytes.
    pub bytes: [u8; 3],
}

impl MidiEvent {
    /// The owed-release cell (port and channel) and bit (key) it touches.
    fn key_bit(&self) -> (usize, u128) {
        let port = usize::from(self.port).min(PORTS - 1);
        let channel = usize::from(self.bytes[0] & 0x0F);
        (port * CHANNELS + channel, 1 << (self.bytes[1] & 0x7F))
    }
}

/// The engine's MIDI queue. Every method is allocation-free.
pub(crate) struct MidiQueue {
    events: Vec<MidiEvent>,
    /// Room to merge a block's messages by frame.
    scratch: Vec<MidiEvent>,
    /// Releases that did not fit, one bit per key, by port and channel.
    owed: Box<[u128; PORTS * CHANNELS]>,
    owing: bool,
    dropped: u64,
    /// The program's latency, which every message waits for once.
    pub(crate) late: u64,
    /// The last frame a message left on: a latency that falls takes none
    /// back before it.
    last: u64,
}

impl MidiQueue {
    /// Reserves [`MIDI_QUEUE`] messages. Allocates.
    pub(crate) fn new() -> Self {
        Self {
            events: Vec::with_capacity(MIDI_QUEUE),
            scratch: Vec::with_capacity(MIDI_QUEUE),
            owed: Box::new([0; PORTS * CHANNELS]),
            owing: false,
            dropped: 0,
            late: 0,
            last: 0,
        }
    }

    /// Messages waiting for the host.
    pub(crate) fn len(&self) -> usize {
        self.events.len()
    }

    /// Messages that missed their frame since the engine was created.
    pub(crate) fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Moves what `module` sent into the queue, stamped from `frame` (the
    /// first frame of the call that made it).
    pub(crate) fn take(&mut self, module: &mut dyn Module, frame: u64) {
        let Some(out) = module.midi_out() else {
            return;
        };
        self.dropped += out.take_dropped();
        for m in out.messages() {
            self.push(MidiEvent {
                frame: frame + self.late + u64::from(m.offset),
                port: m.port,
                bytes: m.bytes,
            });
        }
        out.clear();
    }

    /// Queues `bytes` of `frame` for each port with its bit in `ports`.
    pub(crate) fn send(&mut self, frame: u64, ports: u16, bytes: [u8; 3]) {
        let frame = frame + self.late;
        for port in (0..PORTS as u8).filter(|port| ports >> port & 1 == 1) {
            self.push(MidiEvent { frame, port, bytes });
        }
    }

    fn room(&self) -> usize {
        MIDI_QUEUE - self.events.len()
    }

    fn push(&mut self, e: MidiEvent) {
        let (cell, bit) = e.key_bit();
        match e.bytes[0] & 0xF0 {
            0x80 => {
                if self.room() == 0 {
                    self.owed[cell] |= bit;
                    self.owing = true;
                    self.dropped += 1;
                } else {
                    self.owed[cell] &= !bit;
                    self.events.push(e);
                }
            }
            0x90 if self.owed[cell] & bit != 0 => {
                if self.room() < 2 {
                    self.dropped += 1;
                } else {
                    self.owed[cell] &= !bit;
                    self.events.push(release(e.frame, cell, e.bytes[1]));
                    self.events.push(e);
                }
            }
            _ if self.room() == 0 => self.dropped += 1,
            _ => self.events.push(e),
        }
    }

    /// Sends the releases owed, at `frame`, as far as there is room.
    pub(crate) fn pay(&mut self, frame: u64) {
        if !self.owing {
            return;
        }
        let mut owing = false;
        for cell in 0..self.owed.len() {
            while self.owed[cell] != 0 && self.room() > 0 {
                let key = self.owed[cell].trailing_zeros() as u8;
                self.owed[cell] &= !(1 << key);
                self.events.push(release(frame + self.late, cell, key));
            }
            owing |= self.owed[cell] != 0;
        }
        self.owing = owing;
    }

    /// Orders the messages from `start` on by frame, keeping the order of
    /// messages on one frame: a bottom-up merge through the scratch, so
    /// O(n log n) however many modules interleave.
    pub(crate) fn sort_from(&mut self, start: usize) {
        self.merge_from(start);
        for e in &mut self.events[start..] {
            self.last = self.last.max(e.frame);
            e.frame = self.last;
        }
    }

    fn merge_from(&mut self, start: usize) {
        let items = &mut self.events[start..];
        if items.windows(2).all(|w| w[0].frame <= w[1].frame) {
            return;
        }
        let n = items.len();
        self.scratch.clear();
        self.scratch.extend_from_slice(items);
        let mut in_scratch = true;
        let mut width = 1;
        while width < n {
            if in_scratch {
                merge_pass(&self.scratch, items, width);
            } else {
                merge_pass(items, &mut self.scratch, width);
            }
            in_scratch = !in_scratch;
            width *= 2;
        }
        if in_scratch {
            items.copy_from_slice(&self.scratch);
        }
    }

    /// Takes every message, oldest first. Dropping the iterator early
    /// still empties the queue (as `Vec::drain` does).
    pub(crate) fn drain(&mut self) -> std::vec::Drain<'_, MidiEvent> {
        self.events.drain(..)
    }
}

/// A note-off for `key` on the port and channel `cell` names.
fn release(frame: u64, cell: usize, key: u8) -> MidiEvent {
    MidiEvent {
        frame,
        port: (cell / CHANNELS) as u8,
        bytes: [0x80 | (cell % CHANNELS) as u8, key, RELEASE_VELOCITY],
    }
}

/// Merges each pair of sorted runs of `width` from `src` into `dst`; on
/// equal frames the left run goes first.
fn merge_pass(src: &[MidiEvent], dst: &mut [MidiEvent], width: usize) {
    let n = src.len();
    let mut start = 0;
    while start < n {
        let mid = (start + width).min(n);
        let end = (start + 2 * width).min(n);
        let (mut i, mut j) = (start, mid);
        for slot in &mut dst[start..end] {
            if j >= end || (i < mid && src[i].frame <= src[j].frame) {
                *slot = src[i];
                i += 1;
            } else {
                *slot = src[j];
                j += 1;
            }
        }
        start = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(frame: u64, status: u8, key: u8) -> MidiEvent {
        MidiEvent {
            frame,
            port: 0,
            bytes: [status, key, 100],
        }
    }

    #[test]
    fn merging_orders_by_frame_and_keeps_ties_in_order() {
        let mut q = MidiQueue::new();
        // Each "module" is in order; together they interleave.
        let runs = [[5, 9, 9, 30], [0, 9, 12, 31], [9, 9, 10, 11]];
        for (r, run) in runs.iter().enumerate() {
            for (i, &f) in run.iter().enumerate() {
                q.push(ev(f, 0xB0, (r * 4 + i) as u8));
            }
        }
        q.sort_from(0);
        let got: Vec<(u64, u8)> = q.drain().map(|e| (e.frame, e.bytes[1])).collect();
        let mut want: Vec<(u64, u8)> = runs
            .iter()
            .enumerate()
            .flat_map(|(r, run)| {
                run.iter()
                    .enumerate()
                    .map(move |(i, &f)| (f, (r * 4 + i) as u8))
            })
            .collect();
        want.sort_by_key(|&(f, _)| f); // stable
        assert_eq!(got, want);
    }

    #[test]
    fn a_release_that_does_not_fit_is_owed_and_paid_before_its_key_restarts() {
        let mut q = MidiQueue::new();
        for i in 0..MIDI_QUEUE {
            q.push(ev(0, 0xB0, (i % 128) as u8));
        }
        q.push(ev(1, 0x80, 60));
        q.push(ev(1, 0x90, 61));
        assert_eq!((q.len(), q.dropped()), (MIDI_QUEUE, 2));
        q.drain().take(1).for_each(drop);
        assert_eq!(q.len(), 0, "a dropped drain still empties");
        // A restart of the owed key releases it first.
        q.push(ev(2, 0x90, 60));
        let got: Vec<[u8; 3]> = q.drain().map(|e| e.bytes).collect();
        assert_eq!(got, [[0x80, 60, RELEASE_VELOCITY], [0x90, 60, 100]]);
        // Otherwise the next block pays it.
        for _ in 0..MIDI_QUEUE {
            q.push(ev(3, 0xB0, 1));
        }
        q.push(ev(3, 0x80, 64));
        q.pay(4);
        assert_eq!(q.len(), MIDI_QUEUE);
        q.drain().for_each(drop);
        q.pay(5);
        let got: Vec<(u64, [u8; 3])> = q.drain().map(|e| (e.frame, e.bytes)).collect();
        assert_eq!(got, [(5, [0x80, 64, RELEASE_VELOCITY])]);
        assert!(!q.owing, "and stops looking");
        q.pay(6);
        assert_eq!(q.len(), 0, "paid once");
    }

    #[test]
    fn an_owed_release_is_as_late_as_the_sound() {
        let mut q = MidiQueue::new();
        while q.room() > 0 {
            q.push(ev(0, 0xB0, 1));
        }
        q.push(ev(1, 0x80, 60));
        q.drain().for_each(drop);
        q.late = 10;
        q.pay(5);
        let frames: Vec<u64> = q.drain().map(|e| e.frame).collect();
        assert_eq!(frames, [15]);
    }

    #[test]
    fn each_key_owes_its_own_release() {
        // Port 5, channel 3: a release is rebuilt from where it was owed.
        let note = |frame, status: u8, key, velocity| MidiEvent {
            frame,
            port: 5,
            bytes: [status | 3, key, velocity],
        };
        let owed = |frame, key| note(frame, 0x80, key, RELEASE_VELOCITY);
        let fill = |q: &mut MidiQueue, room: usize| {
            while q.room() > room {
                q.push(ev(0, 0xB0, 1));
            }
        };
        let mut q = MidiQueue::new();
        fill(&mut q, 0);
        q.push(note(1, 0x80, 60, 0));
        q.push(note(1, 0x80, 64, 0));
        q.drain().for_each(drop);
        // Paying one key's release leaves the other owed.
        q.push(note(2, 0x80, 60, 0));
        q.pay(2);
        let got: Vec<MidiEvent> = q.drain().collect();
        assert_eq!(got, [note(2, 0x80, 60, 0), owed(2, 64)]);
        // A restart needs room for its release too, and just fits.
        fill(&mut q, 0);
        q.push(note(3, 0x80, 62, 0));
        q.drain().for_each(drop);
        fill(&mut q, 2);
        q.push(note(4, 0x90, 62, 100));
        assert_eq!((q.room(), q.dropped()), (0, 3));
        let last: Vec<MidiEvent> = q.drain().skip(MIDI_QUEUE - 2).collect();
        assert_eq!(last, [owed(4, 62), note(4, 0x90, 62, 100)]);
        // Without that room the start is lost, and the release stays owed.
        fill(&mut q, 0);
        q.push(note(5, 0x80, 65, 0));
        q.drain().for_each(drop);
        fill(&mut q, 1);
        q.push(note(6, 0x90, 65, 100));
        assert_eq!((q.room(), q.dropped()), (1, 5));
        q.drain().for_each(drop);
        q.pay(7);
        let got: Vec<MidiEvent> = q.drain().collect();
        assert_eq!(got, [owed(7, 65)]);
    }

    #[test]
    fn a_port_past_the_last_owes_its_release_on_the_last() {
        let mut q = MidiQueue::new();
        while q.room() > 0 {
            q.push(ev(0, 0xB0, 1));
        }
        q.push(MidiEvent {
            frame: 1,
            port: u8::MAX,
            bytes: [0x82, 60, 0],
        });
        q.drain().for_each(drop);
        q.pay(2);
        let got: Vec<MidiEvent> = q.drain().collect();
        let last = MidiEvent {
            frame: 2,
            port: PORTS as u8 - 1,
            bytes: [0x82, 60, RELEASE_VELOCITY],
        };
        assert_eq!(got, [last]);
    }

    #[test]
    fn what_a_module_could_not_send_counts_as_dropped() {
        use confu_sdk::{EventKind, ModuleFactory, NoteId};
        let flood = |module: &mut dyn Module| {
            let out = module.midi_out().unwrap();
            for k in 0..4 * MIDI_QUEUE as u32 {
                let (pitch, velocity) = ((k % 128) as f32 / 12.0 - 5.0, 1.0);
                out.send(
                    0,
                    &EventKind::NoteOn {
                        id: NoteId(k),
                        pitch,
                        velocity,
                    },
                );
            }
        };
        let create = || confu_modules::MODULES.create("confu.midi_out").unwrap();
        let (mut module, mut twin) = (create(), create());
        let mut q = MidiQueue::new();
        let mut lost = 0;
        for _ in 0..2 {
            flood(&mut *twin);
            let out = twin.midi_out().unwrap();
            lost += out.take_dropped();
            out.clear();
            flood(&mut *module);
            q.take(&mut *module, 0);
        }
        assert!(q.len() < MIDI_QUEUE, "the engine's queue lost nothing");
        assert!(lost > 0);
        assert_eq!(q.dropped(), lost);
    }
}
