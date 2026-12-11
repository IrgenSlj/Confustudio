//! A collapsing parameter queue.
//!
//! The control side sets parameters by index; the real-time side drains
//! the ones that changed since its last drain, each with its newest value.
//! A thousand sets of one knob between two blocks cost one entry, and the
//! queue can never overflow.

use crate::sync::{Arc, AtomicU32, AtomicU64, Ordering};
use alloc::boxed::Box;

struct Shared {
    values: Box<[AtomicU32]>,
    dirty: Box<[AtomicU64]>,
}

/// The setting half.
pub struct Setter {
    shared: Arc<Shared>,
}

/// The draining half.
pub struct Drain {
    shared: Arc<Shared>,
}

/// A queue for parameters `0..len`, all starting at zero and clean.
pub fn channel(len: usize) -> (Setter, Drain) {
    let shared = Arc::new(Shared {
        values: (0..len).map(|_| AtomicU32::new(0)).collect(),
        dirty: (0..len.div_ceil(64)).map(|_| AtomicU64::new(0)).collect(),
    });
    (
        Setter {
            shared: shared.clone(),
        },
        Drain { shared },
    )
}

impl Setter {
    /// Sets parameter `index`. Returns `false` when it is out of range.
    pub fn set(&self, index: usize, value: f32) -> bool {
        let Some(slot) = self.shared.values.get(index) else {
            return false;
        };
        slot.store(value.to_bits(), Ordering::Relaxed);
        // Release: the value above is visible to whoever sees this bit.
        self.shared.dirty[index / 64].fetch_or(1 << (index % 64), Ordering::Release);
        true
    }

    /// Number of parameters.
    pub fn len(&self) -> usize {
        self.shared.values.len()
    }

    /// `true` for a queue with no parameters.
    pub fn is_empty(&self) -> bool {
        self.shared.values.is_empty()
    }
}

impl Drain {
    /// Calls `f(index, value)` for each parameter set since the last drain,
    /// in index order, with its newest value. A set racing with the drain
    /// may be reported now and again next time, never lost.
    pub fn drain(&mut self, mut f: impl FnMut(usize, f32)) {
        for (word, dirty) in self.shared.dirty.iter().enumerate() {
            let mut bits = dirty.swap(0, Ordering::Acquire);
            while bits != 0 {
                let index = word * 64 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                f(
                    index,
                    f32::from_bits(self.shared.values[index].load(Ordering::Relaxed)),
                );
            }
        }
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;
    use std::vec::Vec;

    #[test]
    fn repeated_sets_collapse_to_the_last_value() {
        let (tx, mut rx) = channel(130);
        assert!(!tx.set(130, 1.0));
        for i in 0..1000 {
            tx.set(7, i as f32);
        }
        tx.set(129, 0.5);
        tx.set(0, -1.0);
        let mut seen = Vec::new();
        rx.drain(|i, v| seen.push((i, v)));
        assert_eq!(seen, [(0, -1.0), (7, 999.0), (129, 0.5)]);
        seen.clear();
        rx.drain(|i, v| seen.push((i, v)));
        assert!(seen.is_empty());
    }

    #[test]
    fn the_last_set_always_arrives_across_threads() {
        let (tx, mut rx) = channel(3);
        let writer = std::thread::spawn(move || {
            for i in 1..=20_000 {
                tx.set(i % 3, i as f32);
            }
        });
        let mut last = [0.0f32; 3];
        loop {
            rx.drain(|i, v| {
                assert!(v >= last[i]);
                last[i] = v;
            });
            if writer.is_finished() {
                rx.drain(|i, v| last[i] = v);
                break;
            }
        }
        writer.join().unwrap();
        assert_eq!(last, [19_998.0, 19_999.0, 20_000.0]);
    }
}
