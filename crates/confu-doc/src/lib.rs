//! The document core: what the user edits, and how edits reach the engine.
//!
//! - [`Song`] is the document. It is plain data, read from and written to
//!   JSON in the format the web app stores (`version` 5); older versions are
//!   migrated on read ([`Song::from_json`]). Runtime state (play state,
//!   playhead, meters, selection) is never part of it.
//! - [`Command`] is the only way to change a song. Every command is an
//!   assignment, so applying one returns its exact inverse (the assignment
//!   of the old value), captured at apply time and never written by hand.
//! - [`History`] is undo/redo over those pairs, with drag coalescing.
//! - [`compile`] turns a song into the engine's `EnginePatch`, and
//!   [`EngineState`] / [`diff`] move a running engine from one song to
//!   another by sending only what changed.
//!
//! `no_std` (with `alloc`): this crate cannot do I/O or read a clock, so
//! everything is a pure function of its inputs and runs the same natively,
//! in WASM, and in tests.

#![no_std]

extern crate alloc;

pub mod automation;
mod command;
mod compile;
mod edit;
mod error;
mod history;
mod layout;
mod lights;
mod migrate;
mod morph;
mod request;
mod song;
mod sync;
mod topology;

pub use automation::Automation;
pub use command::{Command, StepEdit, Target};
pub use compile::{
    Compiled, CompiledLfo, CompiledModulation, CompiledModule, Endpoint, compile, encode_step,
    has_trails, row_offset, step_offset,
};
pub use edit::TopologyEdit;
pub use error::DocError;
pub use history::{COALESCE_MS, History, LIMIT};
pub use layout::Slot;
pub use lights::{StepLight, TrigKind, step_lights};
pub use migrate::migrate;
pub use morph::morph;
pub use song::{
    ArrangementRow, BAR_STEPS, BARS, CHORD_SPAN, DEFAULT_LENGTH, DEFAULT_VELOCITY, MAX_BARS,
    MAX_CHORD, MAX_LOCKS, MAX_RATCHET, PATTERNS, Pattern, SCENES, SONG_ROWS, STEPS, Scene, Song,
    Step, TEMPO_RANGE, Track, TrackKind, VERSION, condition_is_valid,
};
pub use sync::{EngineOp, EngineState, diff};

pub use topology::{
    Block, BlockId, Chain, GROUP_NAME, Group, MAX_BLOCKS, MAX_GROUPS, MAX_RETURNS, MISSING, Return,
    Topology, Voice,
};
