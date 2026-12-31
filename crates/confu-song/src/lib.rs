//! The project: what the user edits, and what it compiles to.
//!
//! - [`Project`] is plain data, read from and written to JSON in the current
//!   format ([`VERSION`]). Runtime state (play state, playhead, meters,
//!   selection) is never part of it. Older formats open through
//!   `confu-legacy`.
//! - [`Command`] is the only way to change a project. Every command is an
//!   assignment, so applying one returns its exact inverse (the assignment
//!   of the old value), captured at apply time and never written by hand.
//! - [`compile`] turns a project into the [`Patch`] the engine runs, and
//!   [`EngineState`] / [`diff`] move a running engine from one project
//!   to another by sending only what changed ([`changes`] and
//!   [`carried_changes`] look only at the modules an edit touched).
//!
//! `no_std` (with `alloc`): no I/O and no clock, so everything is a pure
//! function of its inputs and runs the same natively, in WASM and in tests.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod automation;
pub mod blend;
mod command;
mod compile;
mod dice;
mod edit;
mod error;
mod graft;
mod key;
mod layout;
mod lights;
mod machine;
pub mod modulators;
mod morph;
mod pages;
pub mod pedalboard;
mod project;
pub mod registry;
mod request;
mod scale;
mod stems;
pub mod stick;
mod struck;
mod sync;
mod tap;
mod topology;
mod trailer;
mod travel;
pub mod tuning;
mod write;

pub use command::{Command, StepEdit, Target};
pub use compile::{
    ACCENT_PARAM, Cue, Endpoint, HELD, Modulation, Module, Patch, adds_latency, bypass_code,
    compile, compile_live, encode_hits, encode_step, has_trails, held_back, module_descriptor,
    row_offset, slot_of, step_offset,
};
pub use dice::{Deal, Dice, Vary, reroll};
pub use edit::TopologyEdit;
pub use error::ProjectError;
pub use key::{KeySource, takes_key};
pub use layout::Slot;
pub use lights::{StepLight, TrigKind, step_lights};
pub use machine::{add_pedal, add_track, lane, starting, starting_track};
pub use morph::morph;
pub use pages::{PAGE_STEPS, Pages};
pub use project::{
    CHORD_SPAN, CONDITIONS, CONTROLLERS, DEFAULT_LENGTH, DEFAULT_TEMPO, DEFAULT_VELOCITY, End,
    FILL, FINE, HIT_LENGTH, HIT_TIME, Hit, INPUTS, Input, Knob, MAX_BARS, MAX_CHORD, MAX_HITS,
    MAX_LOCKS, MAX_PATTERNS, MAX_RATCHET, MAX_SONGS, MICRO_RANGE, MIDI_CHANNELS, MIN_READER,
    NOTE_LENGTH, PADS, PATTERN_NAME, Pattern, PatternId, Place, Project, RECORDINGS, REGION_GAIN,
    REGION_TUNE, RETIRED, Reader, Region, Row, SAMPLE_NAME, SCENES, SECTION_STEPS, SONG_FILLS,
    SONG_NAME, SONG_ROWS, SOUNDS, STEPS, SampleRef, Scene, Sequence, Song, SongId, Sound, Span,
    Step, Steps, SwingGrid, TEMPO_RANGE, TRACK_HITS, TRACK_NAME, Track, TrackKind, Turned, VERSION,
    check_midi_channel, check_param_value, condition_is_valid, descriptor, topology_value,
};
pub use scale::{Scale, Shape};
pub use stems::{Stem, file_name};
pub use struck::Struck;
pub use sync::{EngineOp, EngineState, carried_changes, changes, diff, redrawn};
pub use tap::Tap;
pub use topology::{
    Block, BlockId, Chain, GROUP_NAME, Group, MAX_BLOCKS, MAX_GROUPS, MAX_RETURNS, MISSING, Return,
    Topology, Voice,
};
pub use tuning::Tuning;
