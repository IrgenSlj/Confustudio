//! One open song and what surrounds it but is never saved: the revisioned
//! log of changes, the undo history, the transport and record state
//! machine, the crash journal, the selection, the clipboard, the mutes and
//! the gestures under way.
//!
//! `no_std` (with `alloc`): the host passes in its clock, so the session
//! is a pure function of its inputs.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod capture;
mod clipboard;
mod cue;
mod follow;
mod history;
mod journal;
mod mutes;
mod recorder;
mod selection;
mod session;
mod transport;

pub use clipboard::{Clip, clear};
pub use history::{History, LIMIT};
pub use journal::{Recovered, upgraded};
pub use mutes::Mutes;
pub use recorder::Heard;
pub use selection::{Picks, Select, Selection};
pub use session::{Actor, Change, LEASE_MS, LOG_LIMIT, Session, SessionError};
pub use transport::{Clock, Effect, Input, State, TAPE_HOLD, TAPE_SLACK, Tape, Transport};
