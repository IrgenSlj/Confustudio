//! A bounded single-producer, single-consumer ring.
//!
//! Capacity is rounded up to a power of two. `push` and `pop` are wait-free
//! and never allocate. Items still queued when both halves are gone are
//! dropped by whichever half goes last.

#![allow(unsafe_code, reason = "a lock-free single-writer ring")]

use crate::sync::{Arc, AtomicUsize, CachePadded, Ordering, UnsafeCell};
use alloc::boxed::Box;
use core::mem::MaybeUninit;

struct Shared<T> {
    /// Next slot to read; written by the consumer only.
    head: CachePadded<AtomicUsize>,
    /// Next slot to write; written by the producer only.
    tail: CachePadded<AtomicUsize>,
    mask: usize,
    slots: Box<[UnsafeCell<MaybeUninit<T>>]>,
}

// SAFETY: a slot is touched by one side at a time. The producer writes only
// slots outside `head..tail` and publishes them with a release store of
// `tail`; the consumer reads only slots inside `head..tail` (acquired) and
// hands them back with a release store of `head`.
unsafe impl<T: Send> Sync for Shared<T> {}
// SAFETY: as above; the items themselves are `Send`.
unsafe impl<T: Send> Send for Shared<T> {}

impl<T> Drop for Shared<T> {
    fn drop(&mut self) {
        let mut i = self.head.load(Ordering::Acquire);
        let tail = self.tail.load(Ordering::Acquire);
        while i != tail {
            // SAFETY: both halves are gone, so nothing else touches the
            // slots, and every slot in `head..tail` holds an item.
            self.slots[i & self.mask].with_mut(|p| unsafe { (*p).assume_init_drop() });
            i = i.wrapping_add(1);
        }
    }
}

/// The writing half.
pub struct Producer<T> {
    shared: Arc<Shared<T>>,
    tail: usize,
}

/// The reading half.
pub struct Consumer<T> {
    shared: Arc<Shared<T>>,
    head: usize,
}

/// A ring holding at least `capacity` items (at least one).
pub fn channel<T: Send>(capacity: usize) -> (Producer<T>, Consumer<T>) {
    let size = capacity.max(1).next_power_of_two();
    let slots = (0..size)
        .map(|_| UnsafeCell::new(MaybeUninit::uninit()))
        .collect();
    let shared = Arc::new(Shared {
        head: CachePadded(AtomicUsize::new(0)),
        tail: CachePadded(AtomicUsize::new(0)),
        mask: size - 1,
        slots,
    });
    (
        Producer {
            shared: shared.clone(),
            tail: 0,
        },
        Consumer { shared, head: 0 },
    )
}

impl<T> Producer<T> {
    /// Queues `value`, or hands it back when the ring is full.
    pub fn push(&mut self, value: T) -> Result<(), T> {
        let head = self.shared.head.load(Ordering::Acquire);
        if self.tail.wrapping_sub(head) > self.shared.mask {
            return Err(value);
        }
        let slot = &self.shared.slots[self.tail & self.shared.mask];
        // SAFETY: the slot is outside `head..tail`: the consumer is done
        // with it and will not read it before the store below.
        slot.with_mut(|p| unsafe { (*p).write(value) });
        self.tail = self.tail.wrapping_add(1);
        self.shared.tail.store(self.tail, Ordering::Release);
        Ok(())
    }

    /// Slots free right now (more may free up at any moment).
    pub fn free(&self) -> usize {
        let head = self.shared.head.load(Ordering::Acquire);
        self.capacity() - self.tail.wrapping_sub(head)
    }

    /// Total slots.
    pub fn capacity(&self) -> usize {
        self.shared.mask + 1
    }
}

impl<T> Consumer<T> {
    /// The oldest item, if any.
    pub fn pop(&mut self) -> Option<T> {
        let tail = self.shared.tail.load(Ordering::Acquire);
        if self.head == tail {
            return None;
        }
        let slot = &self.shared.slots[self.head & self.shared.mask];
        // SAFETY: the slot is inside `head..tail`: written and published by
        // the producer, which will not reuse it before `head` moves past.
        let value = slot.with(|p| unsafe { (*p).assume_init_read() });
        self.head = self.head.wrapping_add(1);
        self.shared.head.store(self.head, Ordering::Release);
        Some(value)
    }

    /// Items queued right now (more may arrive at any moment).
    pub fn len(&self) -> usize {
        self.shared
            .tail
            .load(Ordering::Acquire)
            .wrapping_sub(self.head)
    }

    /// `true` when nothing is queued right now.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Total slots.
    pub fn capacity(&self) -> usize {
        self.shared.mask + 1
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::VecDeque;
    use std::rc::Rc;
    use std::vec::Vec;

    #[test]
    fn capacity_rounds_up_and_full_hands_the_value_back() {
        let (mut tx, mut rx) = channel(3);
        assert_eq!(tx.capacity(), 4);
        for i in 0..4 {
            tx.push(i).unwrap();
        }
        assert_eq!(tx.push(9), Err(9));
        assert_eq!(rx.pop(), Some(0));
        tx.push(4).unwrap();
        let rest: Vec<i32> = core::iter::from_fn(|| rx.pop()).collect();
        assert_eq!(rest, [1, 2, 3, 4]);
    }

    #[test]
    fn queued_items_drop_with_the_ring() {
        let item = Rc::new(());
        {
            // Rc is not Send; wrap it to count drops in a single thread.
            struct Counted(#[allow(dead_code)] Rc<()>);
            // SAFETY: the test never leaves this thread.
            unsafe impl Send for Counted {}
            let (mut tx, rx) = channel(4);
            tx.push(Counted(item.clone())).ok().unwrap();
            tx.push(Counted(item.clone())).ok().unwrap();
            drop(rx);
            assert_eq!(Rc::strong_count(&item), 3);
        }
        assert_eq!(Rc::strong_count(&item), 1);
    }

    #[test]
    fn items_cross_threads_in_order() {
        let (mut tx, mut rx) = channel(16);
        let writer = std::thread::spawn(move || {
            for i in 0..100_000u32 {
                let mut v = i;
                while let Err(back) = tx.push(v) {
                    v = back;
                    std::hint::spin_loop();
                }
            }
        });
        let mut next = 0u32;
        while next < 100_000 {
            if let Some(v) = rx.pop() {
                assert_eq!(v, next);
                next += 1;
            }
        }
        writer.join().unwrap();
    }

    proptest! {
        /// The ring behaves like a bounded queue for any push/pop sequence.
        #[test]
        fn matches_a_bounded_queue(capacity in 1usize..20, ops in proptest::collection::vec(any::<Option<u8>>(), 0..200)) {
            let (mut tx, mut rx) = channel(capacity);
            let cap = tx.capacity();
            let mut model = VecDeque::new();
            for op in ops {
                match op {
                    Some(v) => {
                        let pushed = tx.push(v).is_ok();
                        prop_assert_eq!(pushed, model.len() < cap);
                        if pushed { model.push_back(v); }
                    }
                    None => prop_assert_eq!(rx.pop(), model.pop_front()),
                }
                prop_assert_eq!(rx.len(), model.len());
                prop_assert_eq!(tx.free(), cap - model.len());
            }
        }
    }
}
