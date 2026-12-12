//! One open song and what surrounds it but is never saved: the revisioned
//! log of changes, the undo history; selection, leases and the transport
//! and record state machines next.
//!
//! `no_std` (with `alloc`): the host passes in its clock, so the session
//! is a pure function of its inputs.

#![no_std]

extern crate alloc;

mod history;
mod session;

pub use history::{COALESCE_MS, History, LIMIT};
pub use session::{Actor, Change, LOG_LIMIT, Session, SessionError};
