//! A chunk-lending pool for recording.
//!
//! The real-time side copies samples into lent chunks; each full chunk goes
//! to a writer, which stores it and hands it back. Nothing is allocated
//! after construction. When the writer falls behind and no chunk is free,
//! samples are counted as lost, never waited for.

use crate::ring::{self, Consumer, Producer};
use alloc::boxed::Box;
use alloc::vec;

/// A filled chunk on its way to the writer.
pub struct Chunk<T> {
    data: Box<[T]>,
    len: usize,
}

impl<T> Chunk<T> {
    /// The samples written into this chunk.
    pub fn as_slice(&self) -> &[T] {
        &self.data[..self.len]
    }
}

/// The real-time half.
pub struct Lender<T> {
    free: Consumer<Chunk<T>>,
    full: Producer<Chunk<T>>,
    current: Option<Chunk<T>>,
    lost: u64,
}

/// The writer's half.
pub struct Collector<T> {
    free: Producer<Chunk<T>>,
    full: Consumer<Chunk<T>>,
}

/// `chunks` chunks of `len` samples each (both at least one).
pub fn pool<T: Copy + Default + Send>(chunks: usize, len: usize) -> (Lender<T>, Collector<T>) {
    let chunks = chunks.max(1);
    let (mut free_tx, free_rx) = ring::channel(chunks);
    let (full_tx, full_rx) = ring::channel(chunks);
    for _ in 0..chunks {
        let chunk = Chunk {
            data: vec![T::default(); len.max(1)].into_boxed_slice(),
            len: 0,
        };
        if free_tx.push(chunk).is_err() {
            unreachable!("the ring holds every chunk");
        }
    }
    (
        Lender {
            free: free_rx,
            full: full_tx,
            current: None,
            lost: 0,
        },
        Collector {
            free: free_tx,
            full: full_rx,
        },
    )
}

impl<T: Copy> Lender<T> {
    /// Copies `samples` into chunks, handing each full one to the writer.
    /// Returns how many were kept; the rest count as lost.
    pub fn write(&mut self, mut samples: &[T]) -> usize {
        let total = samples.len();
        while !samples.is_empty() {
            if self.current.is_none() {
                self.current = self.free.pop();
            }
            let Some(chunk) = self.current.as_mut() else {
                self.lost += samples.len() as u64;
                return total - samples.len();
            };
            let n = (chunk.data.len() - chunk.len).min(samples.len());
            chunk.data[chunk.len..chunk.len + n].copy_from_slice(&samples[..n]);
            chunk.len += n;
            samples = &samples[n..];
            if chunk.len == chunk.data.len() {
                self.submit();
            }
        }
        total
    }

    /// Hands a partly filled chunk to the writer (at the end of a take).
    pub fn flush(&mut self) {
        if self.current.as_ref().is_some_and(|c| c.len > 0) {
            self.submit();
        }
    }

    fn submit(&mut self) {
        if let Some(chunk) = self.current.take()
            && let Err(chunk) = self.full.push(chunk)
        {
            // Cannot happen: the full ring holds every chunk. Keep it.
            self.current = Some(chunk);
        }
    }

    /// Samples lost since the last call, then resets.
    pub fn take_lost(&mut self) -> u64 {
        core::mem::take(&mut self.lost)
    }
}

impl<T> Collector<T> {
    /// The next full chunk, if any.
    pub fn take(&mut self) -> Option<Chunk<T>> {
        self.full.pop()
    }

    /// Returns a stored chunk to the lender.
    pub fn recycle(&mut self, mut chunk: Chunk<T>) {
        chunk.len = 0;
        if self.free.push(chunk).is_err() {
            unreachable!("the free ring holds every chunk");
        }
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;
    use std::vec::Vec;

    #[test]
    fn samples_arrive_in_order_and_overflow_is_counted() {
        let (mut lend, mut collect) = pool::<i32>(2, 4);
        let input: Vec<i32> = (0..10).collect();
        assert_eq!(lend.write(&input), 8);
        assert_eq!(lend.take_lost(), 2);
        let mut out = Vec::new();
        while let Some(chunk) = collect.take() {
            out.extend_from_slice(chunk.as_slice());
            collect.recycle(chunk);
        }
        assert_eq!(out, (0..8).collect::<Vec<_>>());
        assert_eq!(lend.write(&[8, 9]), 2);
        lend.flush();
        let chunk = collect.take().unwrap();
        assert_eq!(chunk.as_slice(), [8, 9]);
        assert_eq!(lend.take_lost(), 0);
    }
}
