//! The control protocol (docs/CONTROL-PROTOCOL.md): how every caller other
//! than the device's own interface (the command line, tests, agents) reads
//! and changes a session. One dispatcher checks each request whole before
//! anything changes, refuses with a stable code, answers to the caller's
//! grants and keeps the jobs table. It does no I/O and reads no clock: the
//! host frames the lines, passes the time in and runs the jobs.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod capability;
mod controls;
mod diff;
mod envelope;
mod error;
mod find;
mod grant;
mod jobs;
mod load;
pub mod mcp;
mod moves;
mod outline;
mod plain;
mod preset;
mod server;
mod task;
mod tools;

pub use capability::{Capabilities, Capability};
pub use envelope::{MAX_BATCH, MAX_ID, MAX_REPLY, MAX_REQUEST, MAX_STRING};
pub use error::{Code, Error, Retry};
pub use grant::{Caller, Scopes};
pub use jobs::{JobState, MAX_JOBS, MAX_QUEUED, TTL_MS, Work};
pub use load::loaded;
pub use server::{Connection, PROTOCOL, Server};
pub use task::{Analysis, Cut, File, Render, TAIL, Task};
