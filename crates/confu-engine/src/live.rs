//! Live input on its own frame (B6): events the host stamps with the engine
//! frame they belong to wait here for the block that holds that frame.
//!
//! - An event whose frame has already been rendered plays at the start of
//!   the next block and counts as late (G3).
//! - A live note lasts at least one frame. A block puts a release before a
//!   start on a shared offset (A2), so a press and release that play on one
//!   frame would leave the note stuck: a release moves one frame past a
//!   start of its note that is still waiting. Both are compared where they
//!   will play, so a late start and a release stamped on the next block's
//!   first frame keep their order too.
//! - A full store refuses starts and everything else, never a release: a
//!   release whose start is still waiting cancels it, and any other plays
//!   at once.

use confu_sdk::{EventKind, NoteId};

/// Live events that can wait for their frame.
pub const LIVE_EVENTS: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Waiting {
    frame: u64,
    slot: usize,
    kind: EventKind,
}

/// What became of a pushed event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Push {
    /// Waits for its frame.
    Queued,
    /// The store is full: a release whose start never played took the
    /// start with it.
    Cancelled,
    /// The store is full: a release to play at once.
    Now,
    /// The store is full: the event is lost.
    Refused,
}

/// The waiting events, in frame order. Allocates only in [`LiveQueue::new`].
pub(crate) struct LiveQueue {
    waiting: Vec<Waiting>,
    /// The first frame not yet rendered: no event plays before it.
    next: u64,
    late: u64,
}

impl LiveQueue {
    /// Reserves [`LIVE_EVENTS`]. Allocates.
    pub(crate) fn new() -> Self {
        Self {
            waiting: Vec::with_capacity(LIVE_EVENTS),
            next: 0,
            late: 0,
        }
    }

    /// Events that played after their frame, since the engine was created.
    pub(crate) fn late(&self) -> u64 {
        self.late
    }

    /// Queues `kind` for `slot` at `frame`, after any event already waiting
    /// on that frame. A frame already rendered counts as late.
    pub(crate) fn push(&mut self, slot: usize, mut frame: u64, kind: EventKind) -> Push {
        let start = release_of(&kind).and_then(|id| {
            self.waiting
                .iter()
                .rposition(|w| w.slot == slot && starts(&w.kind, id))
        });
        if self.waiting.len() == LIVE_EVENTS {
            return match (start, release_of(&kind)) {
                (Some(i), _) => {
                    self.waiting.remove(i);
                    Push::Cancelled
                }
                (None, Some(_)) => Push::Now,
                (None, None) => Push::Refused,
            };
        }
        if frame < self.next {
            self.late += 1;
            frame = self.next;
        }
        if let Some(i) = start {
            frame = frame.max(self.waiting[i].frame + 1);
        }
        let at = self.waiting.partition_point(|w| w.frame <= frame);
        self.waiting.insert(at, Waiting { frame, slot, kind });
        Push::Queued
    }

    /// Hands each event due in the block of frames `start..end` to
    /// `deliver` with its offset, oldest first. Blocks follow each other.
    pub(crate) fn take(
        &mut self,
        start: u64,
        end: u64,
        mut deliver: impl FnMut(usize, u32, EventKind),
    ) {
        self.next = end;
        let due = self.waiting.partition_point(|w| w.frame < end);
        for w in self.waiting.drain(..due) {
            // Saturates only if a block skipped frames.
            let offset = u32::try_from(w.frame.saturating_sub(start)).unwrap_or(0);
            deliver(w.slot, offset, w.kind);
        }
    }

    /// Forgets every waiting event.
    pub(crate) fn clear(&mut self) {
        self.waiting.clear();
    }

    /// Moves each waiting event to its module's slot in a new graph, given
    /// by `new_for_old`; the events of a module that left go with it.
    pub(crate) fn remap(&mut self, new_for_old: &[Option<usize>]) {
        self.waiting.retain_mut(|w| {
            let Some(slot) = new_for_old.get(w.slot).copied().flatten() else {
                return false;
            };
            w.slot = slot;
            true
        });
    }
}

/// The note a release ends.
fn release_of(kind: &EventKind) -> Option<NoteId> {
    match *kind {
        EventKind::NoteOff { id, .. } | EventKind::NoteChoke { id } => Some(id),
        _ => None,
    }
}

fn starts(kind: &EventKind, note: NoteId) -> bool {
    matches!(*kind, EventKind::NoteOn { id, .. } if id == note)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn on(id: u32) -> EventKind {
        EventKind::NoteOn {
            id: NoteId(id),
            pitch: 0.0,
            velocity: 1.0,
        }
    }

    const fn off(id: u32) -> EventKind {
        EventKind::NoteOff {
            id: NoteId(id),
            pitch: 0.0,
        }
    }

    fn take(q: &mut LiveQueue, start: u64, end: u64) -> Vec<(usize, u32, EventKind)> {
        let mut got = Vec::new();
        q.take(start, end, |slot, offset, kind| {
            got.push((slot, offset, kind))
        });
        got
    }

    #[test]
    fn events_wait_for_the_block_that_holds_their_frame() {
        let mut q = LiveQueue::new();
        assert_eq!(q.push(1, 300, on(1)), Push::Queued);
        assert_eq!(q.push(0, 130, on(2)), Push::Queued);
        assert_eq!(q.push(2, 130, off(3)), Push::Queued);
        // The first frame after a block belongs to the next one.
        assert_eq!(q.push(3, 128, on(4)), Push::Queued);
        assert_eq!(take(&mut q, 0, 128), []);
        assert_eq!(
            take(&mut q, 128, 256),
            [(3, 0, on(4)), (0, 2, on(2)), (2, 2, off(3))]
        );
        assert_eq!(take(&mut q, 256, 384), [(1, 44, on(1))]);
        assert_eq!(q.late(), 0);
    }

    #[test]
    fn a_late_event_plays_at_the_next_block_start_and_counts() {
        let mut q = LiveQueue::new();
        assert_eq!(take(&mut q, 0, 128), []);
        q.push(0, 100, on(1));
        q.push(0, 128, off(1));
        q.push(0, 128, on(2));
        q.push(0, 127, off(3));
        // The late start plays on 128, so its release moves to 129.
        assert_eq!(
            take(&mut q, 128, 256),
            [(0, 0, on(1)), (0, 0, on(2)), (0, 0, off(3)), (0, 1, off(1))]
        );
        assert_eq!(q.late(), 2);
    }

    #[test]
    fn a_note_lasts_at_least_one_frame() {
        let mut q = LiveQueue::new();
        // On one frame, or the release stamped first: it moves past the
        // start, whichever slot or note waits beside it.
        q.push(0, 10, on(1));
        q.push(1, 10, on(1));
        q.push(0, 10, on(2));
        q.push(0, 10, off(1));
        q.push(0, 4, EventKind::NoteChoke { id: NoteId(2) });
        q.push(1, 12, off(1));
        assert_eq!(
            take(&mut q, 0, 128),
            [
                (0, 10, on(1)),
                (1, 10, on(1)),
                (0, 10, on(2)),
                (0, 11, off(1)),
                (0, 11, EventKind::NoteChoke { id: NoteId(2) }),
                (1, 12, off(1)),
            ]
        );
        // A start already played leaves its release where it is.
        q.push(0, 128, off(1));
        assert_eq!(take(&mut q, 128, 256), [(0, 0, off(1))]);
        // The latest start of a note sets the bound.
        q.push(0, 300, on(5));
        q.push(0, 310, on(5));
        q.push(0, 300, off(5));
        assert_eq!(take(&mut q, 256, 384)[2], (0, 55, off(5)));
    }

    #[test]
    fn a_full_store_refuses_starts_and_keeps_every_release() {
        let mut q = LiveQueue::new();
        for i in 0..LIVE_EVENTS as u32 {
            assert_eq!(q.push(0, 1_000, on(i)), Push::Queued);
        }
        assert_eq!(q.push(0, 0, on(9_999)), Push::Refused);
        assert_eq!(q.push(1, 0, on(9_999)), Push::Refused);
        assert_eq!(q.push(0, 0, EventKind::AllNotesOff), Push::Refused);
        // A release whose start waits takes it away; any other plays now.
        assert_eq!(q.push(0, 2_000, off(7)), Push::Cancelled);
        assert_eq!(q.push(0, 2_000, off(7)), Push::Queued);
        assert_eq!(q.push(1, 2_000, off(8)), Push::Now);
        let got = take(&mut q, 1_000, 3_000);
        assert_eq!(got.len(), LIVE_EVENTS);
        assert!(!got.contains(&(0, 0, on(7))));
        assert_eq!(got.last(), Some(&(0, 1_000, off(7))));
        q.push(0, 5_000, on(1));
        q.clear();
        assert_eq!(take(&mut q, 4_000, 6_000), []);
    }

    #[test]
    fn events_follow_their_module_to_its_new_slot() {
        let mut q = LiveQueue::new();
        q.push(0, 10, on(1));
        q.push(1, 20, on(2));
        q.push(2, 30, on(3));
        q.push(3, 40, on(4));
        // Slot 0 moves to 2, slot 1 stays, slot 2 leaves, slot 3 is past
        // the map.
        q.remap(&[Some(2), Some(1), None]);
        assert_eq!(take(&mut q, 0, 128), [(2, 10, on(1)), (1, 20, on(2))]);
    }
}
