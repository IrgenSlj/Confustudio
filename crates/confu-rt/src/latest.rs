//! A latest-value buffer (a triple buffer).
//!
//! The writer publishes whole values and never waits; the reader always
//! sees the newest complete value, skipping any it was too slow for. Used
//! for telemetry: meters, scopes, the playhead.

#![allow(unsafe_code, reason = "a triple buffer shares cells without locks")]

use crate::sync::{Arc, AtomicU8, CachePadded, Ordering, UnsafeCell};

/// Set in `back` when it holds a value the reader has not taken.
const FRESH: u8 = 0b100;
const INDEX: u8 = 0b011;

struct Shared<T> {
    slots: [UnsafeCell<T>; 3],
    /// The spare slot's index, with [`FRESH`] when it holds a new value.
    back: CachePadded<AtomicU8>,
}

// SAFETY: the writer owns one slot, the reader owns another, and the third
// changes hands only through atomic swaps of `back` (acquire-release), so
// no slot is ever reachable from both sides at once.
unsafe impl<T: Send> Sync for Shared<T> {}
// SAFETY: as above.
unsafe impl<T: Send> Send for Shared<T> {}

/// The publishing half.
pub struct Writer<T> {
    shared: Arc<Shared<T>>,
    index: u8,
}

/// The reading half.
pub struct Reader<T> {
    shared: Arc<Shared<T>>,
    index: u8,
}

/// A buffer whose three slots start as `initial`.
pub fn channel<T: Clone + Send>(initial: T) -> (Writer<T>, Reader<T>) {
    let shared = Arc::new(Shared {
        slots: [
            UnsafeCell::new(initial.clone()),
            UnsafeCell::new(initial.clone()),
            UnsafeCell::new(initial),
        ],
        back: CachePadded(AtomicU8::new(1)),
    });
    (
        Writer {
            shared: shared.clone(),
            index: 0,
        },
        Reader { shared, index: 2 },
    )
}

impl<T> Writer<T> {
    /// Fills the writer's slot in place and publishes it. The slot holds
    /// an older value: `fill` must set everything it means to publish.
    pub fn write(&mut self, fill: impl FnOnce(&mut T)) {
        // SAFETY: the writer's slot is reachable only from this half.
        self.shared.slots[usize::from(self.index)].with_mut(|p| fill(unsafe { &mut *p }));
        let old = self.shared.back.swap(self.index | FRESH, Ordering::AcqRel);
        self.index = old & INDEX;
    }

    /// Publishes `value`.
    pub fn publish(&mut self, value: T) {
        self.write(|slot| *slot = value);
    }
}

impl<T> Reader<T> {
    /// Takes the newest value if one arrived; returns whether it did.
    pub fn update(&mut self) -> bool {
        if self.shared.back.load(Ordering::Relaxed) & FRESH == 0 {
            return false;
        }
        let old = self.shared.back.swap(self.index, Ordering::AcqRel);
        self.index = old & INDEX;
        true
    }

    /// Runs `f` on the newest value.
    pub fn read<R>(&mut self, f: impl FnOnce(&T) -> R) -> R {
        self.update();
        // SAFETY: the reader's slot is reachable only from this half.
        self.shared.slots[usize::from(self.index)].with(|p| f(unsafe { &*p }))
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;

    #[test]
    fn the_reader_sees_the_newest_value_once() {
        let (mut w, mut r) = channel(0u32);
        assert!(!r.update());
        w.publish(1);
        w.publish(2);
        assert_eq!(r.read(|v| *v), 2);
        assert!(!r.update());
        assert_eq!(r.read(|v| *v), 2);
        w.write(|v| *v = 3);
        assert!(r.update());
        assert_eq!(r.read(|v| *v), 3);
    }

    #[test]
    fn values_stay_whole_across_threads() {
        let (mut w, mut r) = channel([0u64; 8]);
        let writer = std::thread::spawn(move || {
            for i in 1..=50_000u64 {
                w.publish([i; 8]);
            }
        });
        let mut last = 0;
        while last < 50_000 {
            let v = r.read(|v| *v);
            assert!(v.iter().all(|&x| x == v[0]), "torn read {v:?}");
            assert!(v[0] >= last, "went back from {last} to {}", v[0]);
            last = v[0];
        }
        writer.join().unwrap();
    }
}
