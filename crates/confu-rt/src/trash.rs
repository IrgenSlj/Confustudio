//! Deferred drop.
//!
//! The real-time side never frees memory: what it replaces (a module, a
//! sample, a graph) goes into this queue, and the control side drops it
//! between blocks or on its own thread.

use crate::ring::{self, Consumer, Producer};

/// The real-time half: hands things off for dropping.
pub struct Trash<T> {
    ring: Producer<T>,
}

/// The half that drops them.
pub struct Collector<T> {
    ring: Consumer<T>,
}

/// A queue for at least `capacity` items in flight.
pub fn channel<T: Send>(capacity: usize) -> (Trash<T>, Collector<T>) {
    let (ring, rx) = ring::channel(capacity);
    (Trash { ring }, Collector { ring: rx })
}

impl<T> Trash<T> {
    /// Hands `item` off, or gives it back when the queue is full: the
    /// caller keeps it and must not replace anything this block.
    pub fn defer(&mut self, item: T) -> Result<(), T> {
        self.ring.push(item)
    }

    /// `true` when at least `n` items can be handed off: check before
    /// committing to a swap that will need them.
    pub fn has_room(&self, n: usize) -> bool {
        self.ring.free() >= n
    }
}

impl<T> Collector<T> {
    /// Drops everything handed off so far; returns how many.
    pub fn collect(&mut self) -> usize {
        let mut n = 0;
        while self.ring.pop().is_some() {
            n += 1;
        }
        n
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;
    use alloc::boxed::Box;

    #[test]
    fn replaced_items_drop_on_the_collector_side() {
        let (mut trash, mut collector) = channel::<Box<[f32]>>(2);
        assert!(trash.has_room(2));
        trash.defer(Box::new([1.0])).unwrap();
        trash.defer(Box::new([2.0])).unwrap();
        assert!(trash.defer(Box::new([3.0])).is_err());
        assert_eq!(collector.collect(), 2);
        assert!(trash.has_room(2));
    }
}
