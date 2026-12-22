//! Events into a slot whose sound arrives late (B5).
//!
//! A pedal's sound trails the sequencers' clock by the latency of what comes
//! before it, but notes come off the clock itself. A key track's notes
//! therefore wait as long as the pedal's sound does, so a duck lands on the
//! note it answers. A slot fed on time, as every instrument is, holds none.

use confu_sdk::{Event, EventQueue};
use std::boxed::Box;

/// A slot's events on their way in. Allocated off the audio thread.
#[derive(Debug, Default)]
pub(crate) struct Later {
    late: u32,
    /// Events not due yet, their offsets counted from the block to come.
    /// None while the slot is fed on time.
    held: Option<Box<EventQueue>>,
}

impl Later {
    /// For a slot whose sound arrives `late` frames after the clock.
    /// Allocates unless that is 0.
    pub fn new(late: usize) -> Self {
        Self {
            late: late as u32,
            held: (late > 0).then(Box::default),
        }
    }

    /// Takes over the events `old` still holds; without a wait they go.
    pub fn follow(&mut self, old: &Self) {
        if let (Some(held), Some(old)) = (&mut self.held, &old.held) {
            old.as_slice().iter().for_each(|e| _ = held.push(*e));
        }
    }

    /// Forgets what it holds.
    pub fn clear(&mut self) {
        if let Some(held) = &mut self.held {
            held.clear();
        }
    }

    /// An event of this block for the slot: into `now`, or held.
    pub fn push(&mut self, event: Event, now: &mut EventQueue) {
        match &mut self.held {
            Some(held) => held.push(Event {
                offset: event.offset + self.late,
                ..event
            }),
            None => now.push(event),
        };
    }

    /// Moves the events due in this block of `n` frames into `now`. Returns
    /// how many a full queue has lost.
    pub fn due(&mut self, n: usize, now: &mut EventQueue) -> u32 {
        let Some(held) = &mut self.held else {
            return 0;
        };
        let n = n as u32;
        held.retain(|e| {
            if e.offset < n {
                now.push(*e);
                return false;
            }
            e.offset -= n;
            true
        });
        held.take_dropped()
    }
}

#[cfg(test)]
mod tests;
