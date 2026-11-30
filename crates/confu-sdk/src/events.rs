//! Note events, a fixed-capacity event queue, and sample-accurate splitting.

/// A timed event inside one block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    /// Frame offset from the start of the block.
    pub offset: u32,
    /// What happens.
    pub kind: EventKind,
}

/// Event payloads.
///
/// Pitch is in octaves relative to C4 (1.0 per octave), so `0.0` is C4 and
/// `0.75` is A4 (with equal temperament, 440 Hz).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EventKind {
    /// Start a note.
    NoteOn {
        /// Octaves relative to C4.
        pitch: f32,
        /// `0.0..=1.0`.
        velocity: f32,
    },
    /// Release a note.
    NoteOff {
        /// Octaves relative to C4.
        pitch: f32,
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
    /// note that ends and restarts on one sample retriggers), and param
    /// changes before notes (a note starts with its locked sound).
    pub const fn order(&self) -> u8 {
        match self {
            Self::AllNotesOff => 0,
            Self::NoteOff { .. } => 1,
            Self::Unlock { .. } => 2,
            Self::Set { .. } => 3,
            Self::Lock { .. } => 4,
            Self::NoteOn { .. } => 5,
        }
    }

    /// `true` for events the host applies to params instead of passing on.
    pub const fn is_param(&self) -> bool {
        matches!(
            self,
            Self::Lock { .. } | Self::Unlock { .. } | Self::Set { .. }
        )
    }
}

const EMPTY: Event = Event {
    offset: 0,
    kind: EventKind::AllNotesOff,
};

/// A fixed-capacity list of events. Never allocates after construction.
#[derive(Clone, Debug)]
pub struct EventQueue {
    events: [Event; Self::CAPACITY],
    len: usize,
}

impl Default for EventQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl EventQueue {
    /// Most events one queue holds per block. 256 notes in 128 frames is far
    /// beyond any musical use; extra events are dropped and reported.
    pub const CAPACITY: usize = 256;

    /// An empty queue.
    pub const fn new() -> Self {
        Self {
            events: [EMPTY; Self::CAPACITY],
            len: 0,
        }
    }

    /// Appends an event. Returns `false` (and drops it) when full.
    pub fn push(&mut self, event: Event) -> bool {
        if self.len == Self::CAPACITY {
            return false;
        }
        self.events[self.len] = event;
        self.len += 1;
        true
    }

    /// Removes every event.
    pub fn clear(&mut self) {
        self.len = 0;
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
    use std::vec::Vec;

    fn on(offset: u32) -> Event {
        Event {
            offset,
            kind: EventKind::NoteOn {
                pitch: 0.0,
                velocity: 1.0,
            },
        }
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

    #[test]
    fn sort_is_stable_and_puts_releases_first() {
        let mut q = EventQueue::new();
        q.push(on(5));
        q.push(Event {
            offset: 5,
            kind: EventKind::NoteOff { pitch: 0.0 },
        });
        q.push(on(1));
        q.sort();
        let kinds: Vec<(u32, u8)> = q
            .as_slice()
            .iter()
            .map(|e| (e.offset, e.kind.order()))
            .collect();
        let (note_on, note_off) = (
            on(0).kind.order(),
            EventKind::NoteOff { pitch: 0.0 }.order(),
        );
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
}
