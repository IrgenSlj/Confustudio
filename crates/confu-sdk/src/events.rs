//! One event stream (A2): notes with ids and per-note expression, param
//! changes and gestures; a queue sized at prepare; sample-accurate splitting.

use alloc::boxed::Box;
use alloc::vec;

/// A timed event inside one block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    /// Frame offset from the start of the block.
    pub offset: u32,
    /// What happens.
    pub kind: EventKind,
    /// Where it came from.
    pub flags: Flags,
}

impl Event {
    /// An event with no flags.
    pub const fn new(offset: u32, kind: EventKind) -> Self {
        Self {
            offset,
            kind,
            flags: Flags::NONE,
        }
    }
}

/// Where an event came from, as bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags(pub u8);

impl Flags {
    /// No flags.
    pub const NONE: Self = Self(0);
    /// Played by a person now (pads, keys, MIDI in), not read from the song.
    pub const LIVE: Self = Self(1);
    /// Already in the song (sequencer playback): recording skips it, so an
    /// overdub never doubles.
    pub const DONT_RECORD: Self = Self(2);

    /// Both sets of bits.
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// `true` if every bit of `other` is set.
    pub const fn has(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

/// One sounding note. MIDI 1 (channel, key), MPE and MIDI 2.0 per-note
/// addressing map onto it at the host edge; the host keeps the map.
/// Sequencers mint ids below 2^31, the host mints live ids with
/// [`NoteId::LIVE`] set, so the two never collide in one instrument.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct NoteId(pub u32);

impl NoteId {
    /// The bit set on every id the host mints for live input.
    pub const LIVE: Self = Self(1 << 31);
    /// Set beside [`NoteId::LIVE`] on the ids of MIDI input notes.
    const MIDI: u32 = 1 << 30;

    /// The id of a live note addressed by pitch alone (pads and keys): the
    /// same pitch always gets the same id, so its release finds it.
    pub const fn live(pitch: f32) -> Self {
        Self(Self::LIVE.0 | (pitch.to_bits() >> 2))
    }

    /// The id of a MIDI 1.0 note: its input port, channel (0–15) and key
    /// (0–127). Two keyboards, two channels and a pad never share one.
    pub const fn midi(port: u8, channel: u8, key: u8) -> Self {
        Self(
            Self::LIVE.0
                | Self::MIDI
                | (port as u32) << 11
                | ((channel & 15) as u32) << 7
                | (key & 127) as u32,
        )
    }

    /// Copy `n` (below 2048) of a [`NoteId::midi`] note that plays on
    /// several tracks, so each copy ends and changes on its own. Copy 0 is
    /// the note itself.
    pub const fn copy(self, n: u16) -> Self {
        Self(self.0 | ((n & 0x7FF) as u32) << 19)
    }
}

/// What a per-note expression changes. Values are absolute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expr {
    /// Octaves added to the note's start pitch.
    Pitch,
    /// `0.0..=1.0`.
    Pressure,
    /// `0.0..=1.0` (the MPE "slide" axis).
    Timbre,
    /// `-1.0..=1.0`.
    Pan,
    /// Scales the note's velocity, `0.0..=2.0`: 1.0 plays it as it
    /// started.
    Gain,
}

/// Event payloads.
///
/// Pitch is in octaves relative to C4 (1.0 per octave), so `0.0` is C4 and
/// `0.75` is A4 (with equal temperament, 440 Hz). It carries tuning, so a
/// note needs no separate key and cents.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EventKind {
    /// Start a note.
    NoteOn {
        /// Which note, for its release and expression.
        id: NoteId,
        /// Octaves relative to C4.
        pitch: f32,
        /// `0.0..=1.0`.
        velocity: f32,
    },
    /// Release a note.
    NoteOff {
        /// Which note.
        id: NoteId,
        /// Octaves relative to C4: instruments that match by pitch use it.
        pitch: f32,
    },
    /// Silence a note now, skipping its release (a choke group, a steal).
    NoteChoke {
        /// Which note.
        id: NoteId,
    },
    /// Change one dimension of one sounding note.
    NoteExpr {
        /// Which note.
        id: NoteId,
        /// Which dimension.
        expr: Expr,
        /// Absolute value.
        value: f32,
    },
    /// Sent by an instrument when a note's voice has gone silent, so the
    /// host can free its id. Hosts must not rely on it: the queue may drop it.
    NoteEnd {
        /// Which note.
        id: NoteId,
    },
    /// A person started moving a param: what follows is recorded as one
    /// automation pass and one undo step. Handled by the host.
    GestureBegin {
        /// Param index.
        param: u16,
    },
    /// The gesture on a param ended.
    GestureEnd {
        /// Param index.
        param: u16,
    },
    /// Release every sounding note (transport stop).
    AllNotesOff,
    /// Override a param of the receiving module from this sample on, until
    /// an [`EventKind::Unlock`]. Handled by the host: modules never see it,
    /// they just get different `params` from that sample on.
    Lock {
        /// Param index in the receiving module's descriptor.
        param: u16,
        /// Value (clamped by the host).
        value: f32,
    },
    /// Ends a [`EventKind::Lock`]: the param returns to its base value.
    Unlock {
        /// Param index.
        param: u16,
    },
    /// Sets a param's base value from this sample on (a scheduled host
    /// change, e.g. a mute quantized to the bar). Handled by the host like
    /// [`EventKind::Lock`], but permanent.
    Set {
        /// Param index.
        param: u16,
        /// Value (clamped by the host).
        value: f32,
    },
}

impl EventKind {
    /// Order among events at the same offset: releases before starts (a
    /// note that ends and restarts on one sample retriggers), param changes
    /// before notes (a note starts with its locked sound), and expression
    /// after the note it shapes. Also the priority in a full queue: a lower
    /// order matters more.
    pub const fn order(&self) -> u8 {
        match self {
            Self::AllNotesOff => 0,
            Self::NoteOff { .. } | Self::NoteChoke { .. } => 1,
            Self::GestureBegin { .. } => 2,
            Self::Unlock { .. } => 3,
            Self::Set { .. } => 4,
            Self::Lock { .. } => 5,
            Self::GestureEnd { .. } => 6,
            Self::NoteOn { .. } => 7,
            Self::NoteExpr { .. } => 8,
            Self::NoteEnd { .. } => 9,
        }
    }

    /// `true` for events the host applies to params instead of passing on.
    pub const fn is_param(&self) -> bool {
        matches!(
            self,
            Self::Lock { .. }
                | Self::Unlock { .. }
                | Self::Set { .. }
                | Self::GestureBegin { .. }
                | Self::GestureEnd { .. }
        )
    }

    /// `true` for a release that must never be lost.
    const fn is_release(&self) -> bool {
        matches!(self, Self::NoteOff { .. } | Self::NoteChoke { .. })
    }
}

const EMPTY: Event = Event::new(0, EventKind::AllNotesOff);

/// A bounded list of events. Allocates once, in [`EventQueue::with_capacity`]
/// (called from `prepare`); never grows.
#[derive(Clone, Debug)]
pub struct EventQueue {
    events: Box<[Event]>,
    len: usize,
    dropped: u32,
    mark: usize,
}

impl Default for EventQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl EventQueue {
    /// Capacity of [`EventQueue::new`]: 256 notes in 128 frames is far
    /// beyond any musical use; extra events are dropped and counted.
    pub const CAPACITY: usize = 256;

    /// An empty queue of [`EventQueue::CAPACITY`] events.
    pub fn new() -> Self {
        Self::with_capacity(Self::CAPACITY)
    }

    /// An empty queue for a block of up to `max_block` frames: two events
    /// per frame, at least [`EventQueue::CAPACITY`]. Allocates.
    pub fn for_block(max_block: usize) -> Self {
        Self::with_capacity(max_block.saturating_mul(2).max(Self::CAPACITY))
    }

    /// An empty queue holding up to `capacity` events (at least one). Allocates.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            events: vec![EMPTY; capacity.max(1)].into_boxed_slice(),
            len: 0,
            dropped: 0,
            mark: 0,
        }
    }

    /// Most events this queue holds.
    pub fn capacity(&self) -> usize {
        self.events.len()
    }

    /// Appends an event. On a full queue the event takes the place of the
    /// latest queued event that matters less (a larger [`EventKind::order`]:
    /// a note start before a lock, a lock before a release). If only releases
    /// remain, a distinct release escalates to All Notes Off so a playing
    /// voice cannot be stranded. Returns `false` when the new event had no
    /// effect on the queue. Every loss counts in [`EventQueue::take_dropped`].
    pub fn push(&mut self, mut event: Event) -> bool {
        if self.len < self.capacity() {
            self.events[self.len] = event;
            self.len += 1;
            return true;
        }
        self.dropped = self.dropped.saturating_add(1);
        let rank = event.kind.order();
        // `max_by_key` keeps the last maximum: the latest such event.
        let victim = (0..self.len)
            .filter(|&i| self.events[i].kind.order() > rank)
            .max_by_key(|&i| self.events[i].kind.order());
        let i = match victim {
            Some(i) => i,
            None if event.kind.is_release() => {
                // When a module is rendering a piece, older events before
                // the mark use different offsets until shift_marked runs.
                let already_covered = self.as_slice().iter().skip(self.mark).any(|queued| {
                    queued.offset == event.offset
                        && (queued.kind == event.kind || queued.kind == EventKind::AllNotesOff)
                });
                if already_covered {
                    return false;
                }
                let Some(i) = self.as_slice().iter().rposition(|e| e.kind.is_release()) else {
                    return false;
                };
                event.kind = EventKind::AllNotesOff;
                i
            }
            None => return false,
        };
        // Keep insertion order: close the gap, append at the end.
        self.events.copy_within(i + 1..self.len, i);
        self.events[self.len - 1] = event;
        if i < self.mark {
            self.mark -= 1;
        }
        true
    }

    /// Remembers the current end, so [`EventQueue::shift_marked`] can rebase
    /// exactly the events pushed after it (even if a full queue displaced
    /// older ones in between).
    pub fn mark(&mut self) {
        self.mark = self.len;
    }

    /// Adds `by` to the offset of every event pushed since
    /// [`EventQueue::mark`]. Hosts use it to rebase the events a module
    /// emitted while processing part of a block.
    pub fn shift_marked(&mut self, by: u32) {
        self.shift(self.mark, by);
    }

    /// Events lost to a full queue since the last call, then resets.
    pub fn take_dropped(&mut self) -> u32 {
        core::mem::take(&mut self.dropped)
    }

    /// Removes every event.
    pub fn clear(&mut self) {
        self.len = 0;
        self.mark = 0;
    }

    /// Number of events.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// `true` if there are no events.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The events, in insertion order (sorted once [`EventQueue::sort`] ran).
    pub fn as_slice(&self) -> &[Event] {
        &self.events[..self.len]
    }

    /// Stable sort by offset, then [`EventKind::order`]. Insertion sort: the
    /// queue is short and usually already sorted, and it never allocates.
    pub fn sort(&mut self) {
        let key = |e: &Event| (e.offset, e.kind.order());
        for i in 1..self.len {
            let mut j = i;
            while j > 0 && key(&self.events[j - 1]) > key(&self.events[j]) {
                self.events.swap(j - 1, j);
                j -= 1;
            }
        }
    }

    /// Adds `by` to the offset of every event from index `from` on (hosts
    /// use it to rebase events a module emitted while processing part of a
    /// block).
    pub fn shift(&mut self, from: usize, by: u32) {
        for e in &mut self.events[from.min(self.len)..self.len] {
            e.offset += by;
        }
    }

    /// Keeps only the events `keep` accepts, in order.
    pub fn retain(&mut self, mut keep: impl FnMut(&mut Event) -> bool) {
        let mut kept = 0;
        for i in 0..self.len {
            let mut e = self.events[i];
            if keep(&mut e) {
                self.events[kept] = e;
                kept += 1;
            }
        }
        self.len = kept;
    }
}

/// One piece of a block split at its events.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment<'e> {
    /// Render frames `start..end`.
    Render {
        /// First frame.
        start: usize,
        /// One past the last frame.
        end: usize,
    },
    /// Apply this event before rendering further.
    Event(&'e Event),
}

/// Splits a block at its event offsets so instruments start notes on the
/// exact sample: renders up to each event, applies it, and continues.
///
/// `events` must be sorted by offset (as [`crate::ProcessContext::events`]
/// is); offsets past `frames` are applied at the end.
pub fn segments<'e>(frames: usize, events: &'e [Event], mut f: impl FnMut(Segment<'e>)) {
    let mut pos = 0;
    for event in events {
        let at = (event.offset as usize).min(frames);
        if at > pos {
            f(Segment::Render {
                start: pos,
                end: at,
            });
            pos = at;
        }
        f(Segment::Event(event));
    }
    if pos < frames {
        f(Segment::Render {
            start: pos,
            end: frames,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::vec::Vec;

    #[test]
    fn pad_and_midi_ids_never_meet() {
        let pitches = [0.0, -0.0, 1.0, -1.0, 0.5 / 12.0, f32::MAX, f32::MIN];
        for p in pitches
            .into_iter()
            .chain([f32::INFINITY, -f32::INFINITY, f32::NAN])
        {
            let id = NoteId::live(p).0;
            assert_eq!(id & (NoteId::LIVE.0 | NoteId::MIDI), NoteId::LIVE.0, "{p}");
        }
        let mut seen = BTreeSet::new();
        for port in [0, 1, 255] {
            for channel in 0..16 {
                for key in 0..128 {
                    let id = NoteId::midi(port, channel, key).0;
                    assert_eq!(id >> 30, 0b11);
                    assert!(seen.insert(id), "{port} {channel} {key}");
                }
            }
        }
        // Copies of every note stay apart from every other note and copy.
        let notes: Vec<_> = seen.iter().copied().collect();
        for n in [1, 2, 1000, 2047] {
            for &id in &notes {
                let copy = NoteId(id).copy(n).0;
                assert_eq!(copy >> 30, 0b11);
                assert!(seen.insert(copy), "{id:#x} copy {n}");
            }
        }
        assert_eq!(NoteId(7).copy(0), NoteId(7));
    }

    fn on(offset: u32) -> Event {
        Event::new(
            offset,
            EventKind::NoteOn {
                id: NoteId(offset),
                pitch: 0.0,
                velocity: 1.0,
            },
        )
    }

    #[test]
    fn segments_cover_the_block_and_place_events_exactly() {
        let events = [on(0), on(37), on(37), on(100)];
        let mut seen = Vec::new();
        segments(128, &events, |s| seen.push(s));
        assert_eq!(
            seen,
            [
                Segment::Event(&events[0]),
                Segment::Render { start: 0, end: 37 },
                Segment::Event(&events[1]),
                Segment::Event(&events[2]),
                Segment::Render {
                    start: 37,
                    end: 100
                },
                Segment::Event(&events[3]),
                Segment::Render {
                    start: 100,
                    end: 128
                },
            ]
        );
    }

    fn off(offset: u32) -> Event {
        Event::new(offset, OFF)
    }

    const OFF: EventKind = EventKind::NoteOff {
        id: NoteId(0),
        pitch: 0.0,
    };

    #[test]
    fn a_full_queue_keeps_releases_and_counts_losses() {
        let mut q = EventQueue::new();
        for i in 0..EventQueue::CAPACITY as u32 {
            assert!(q.push(on(i % 128)));
        }
        // A start cannot displace a start: it is dropped.
        assert!(!q.push(on(5)));
        // A release displaces the latest start, keeping the others in order.
        assert!(q.push(off(7)));
        assert!(q.push(Event::new(9, EventKind::AllNotesOff)));
        assert_eq!(q.len(), EventQueue::CAPACITY);
        let events = q.as_slice();
        assert_eq!(events[EventQueue::CAPACITY - 2], off(7));
        assert_eq!(
            events[EventQueue::CAPACITY - 1].kind,
            EventKind::AllNotesOff
        );
        assert_eq!(events[EventQueue::CAPACITY - 3], on(125));
        assert_eq!(q.take_dropped(), 3);
        assert_eq!(q.take_dropped(), 0);
    }

    #[test]
    fn a_displacement_keeps_the_mark_on_the_new_events() {
        let mut q = EventQueue::new();
        for _ in 0..EventQueue::CAPACITY - 1 {
            q.push(on(0));
        }
        q.mark();
        q.push(off(3));
        // Full: this release displaces the latest start, which sits before
        // the mark, so both new events still get rebased.
        q.push(off(4));
        q.shift_marked(100);
        let tail = &q.as_slice()[EventQueue::CAPACITY - 2..];
        assert_eq!(tail, [off(103), off(104)]);
    }

    #[test]
    fn a_queue_full_of_releases_drops_a_redundant_release() {
        let mut q = EventQueue::new();
        for i in 0..EventQueue::CAPACITY as u32 {
            q.push(off(i % 128));
        }
        assert!(!q.push(off(1)));
        assert!(q.as_slice().iter().all(|e| e.kind == OFF));
        assert_eq!(q.take_dropped(), 1);
    }

    #[test]
    fn an_overflow_release_is_rebased_with_its_piece() {
        let mut q = EventQueue::new();
        for _ in 0..EventQueue::CAPACITY {
            assert!(q.push(off(1)));
        }
        q.mark();
        assert!(q.push(off(1)));
        assert!(!q.push(off(1)));
        q.shift_marked(64);
        assert_eq!(
            q.as_slice().last(),
            Some(&Event::new(65, EventKind::AllNotesOff))
        );
        assert_eq!(q.take_dropped(), 2);
    }

    #[test]
    fn sort_is_stable_and_puts_releases_first() {
        let mut q = EventQueue::new();
        q.push(on(5));
        q.push(off(5));
        q.push(on(1));
        q.sort();
        let kinds: Vec<(u32, u8)> = q
            .as_slice()
            .iter()
            .map(|e| (e.offset, e.kind.order()))
            .collect();
        let (note_on, note_off) = (on(0).kind.order(), OFF.order());
        assert!(note_off < note_on);
        assert_eq!(kinds, [(1, note_on), (5, note_off), (5, note_on)]);
    }

    #[test]
    fn a_full_queue_drops_instead_of_growing() {
        let mut q = EventQueue::new();
        for i in 0..EventQueue::CAPACITY {
            assert!(q.push(on(i as u32)));
        }
        assert!(!q.push(on(0)));
        assert_eq!(q.len(), EventQueue::CAPACITY);
    }

    #[test]
    fn the_legacy_kinds_keep_their_relative_order() {
        let set = |param| EventKind::Set { param, value: 0.0 };
        let legacy = [
            EventKind::AllNotesOff,
            OFF,
            EventKind::Unlock { param: 0 },
            set(0),
            EventKind::Lock {
                param: 0,
                value: 0.0,
            },
            on(0).kind,
        ];
        assert!(legacy.windows(2).all(|w| w[0].order() < w[1].order()));
    }

    #[test]
    fn a_choke_escalates_like_a_release() {
        let mut q = EventQueue::with_capacity(4);
        for _ in 0..4 {
            q.push(off(1));
        }
        assert!(q.push(Event::new(2, EventKind::NoteChoke { id: NoteId(7) })));
        assert_eq!(q.as_slice()[3].kind, EventKind::AllNotesOff);
    }

    #[test]
    fn expression_follows_its_note_at_one_offset() {
        let mut q = EventQueue::new();
        let expr = EventKind::NoteExpr {
            id: NoteId(3),
            expr: Expr::Pressure,
            value: 0.5,
        };
        q.push(Event::new(4, expr));
        q.push(on(4));
        q.sort();
        assert_eq!(q.as_slice()[1].kind, expr);
    }

    #[test]
    fn a_queue_sized_for_the_block_holds_two_events_per_frame() {
        assert_eq!(EventQueue::for_block(64).capacity(), EventQueue::CAPACITY);
        assert_eq!(EventQueue::for_block(4096).capacity(), 8192);
    }

    #[test]
    fn flags_combine() {
        let f = Flags::LIVE.with(Flags::DONT_RECORD);
        assert!(f.has(Flags::LIVE) && f.has(Flags::DONT_RECORD));
        assert!(!Flags::LIVE.has(Flags::DONT_RECORD));
    }
}
