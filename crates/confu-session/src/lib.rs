//! One open song and what surrounds it but is never saved: the undo
//! history now; selection, leases and the transport and record state
//! machines next.
//!
//! `no_std` (with `alloc`): the host passes in its clock, so the session
//! is a pure function of its inputs.

#![no_std]

extern crate alloc;

mod history;

pub use history::{COALESCE_MS, History, LIMIT};
