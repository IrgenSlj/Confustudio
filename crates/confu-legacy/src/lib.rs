//! Opens every older format as a project: the song formats the first
//! version wrote (1 to 17; 14 was never written) and the project formats
//! since (18 on). Each migrates on the JSON value to the next, a song to
//! version 17, its last, and then on to the current project format, which
//! `confu-song` alone reads and validates.
//!
//! `no_std` (with `alloc`), like the song itself.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod curves;
pub mod file;
mod lfos;
mod migrate;

pub use curves::command;
pub use migrate::migrate;

use confu_song::{Project, ProjectError};

/// Reads a saved project, or a song of any older version.
pub fn open(text: &str) -> Result<Project, ProjectError> {
    let value = confu_json::parse(text).map_err(ProjectError::Json)?;
    Project::from_value(&migrate(&value)?)
}
