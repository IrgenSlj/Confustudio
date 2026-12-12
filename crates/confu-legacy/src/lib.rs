//! Opens every song format the first version wrote (1 to 17; 14 was never
//! written) as a project. Each older format migrates on the JSON value to
//! version 17, its last, and then to the current project format, which
//! `confu-song` alone reads and validates.
//!
//! `no_std` (with `alloc`), like the song itself.

#![no_std]

extern crate alloc;

mod migrate;

pub use migrate::migrate;

use confu_song::{Project, ProjectError};

/// Reads a saved project, or a song of any older version.
pub fn open(text: &str) -> Result<Project, ProjectError> {
    let value = confu_json::parse(text).map_err(ProjectError::Json)?;
    Project::from_value(&migrate(&value)?)
}
