//! Real-time transfer primitives (B9).
//!
//! Every primitive moves data between exactly one real-time side and one
//! other side without locks, allocation or system calls on the real-time
//! side. Memory is allocated once, at construction.
//!
//! - [`ring`]: a single-producer, single-consumer ring (events, records).
//! - [`latest`]: a latest-value buffer (telemetry): the writer never
//!   waits and the reader sees the newest complete value.
//! - [`params`]: a collapsing parameter queue: many sets of one parameter
//!   between two reads arrive as its last value.
//! - [`pool`]: chunks lent to the real-time side, filled, and handed to a
//!   writer that returns them (recording).
//! - [`trash`]: a deferred-drop queue: the real-time side hands off what
//!   it replaced, and another side frees it.
//!
//! The concurrency is model-checked with loom:
//! `RUSTFLAGS="--cfg loom" cargo test -p confu-rt --release --test loom`.

#![cfg_attr(not(loom), no_std)]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod latest;
pub mod params;
pub mod pool;
pub mod ring;
mod sync;
pub mod trash;

pub use sync::CachePadded;
