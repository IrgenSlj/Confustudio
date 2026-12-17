//! The project document (format [`VERSION`]) and its JSON form.
//! Reading validates everything the engine and the commands rely on, and
//! names the offending path on failure.

use alloc::borrow::ToOwned;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::fmt;

use confu_json::Value;
use confu_modules::seq;
use confu_sdk::{ModuleDescriptor, ParamDescriptor};

use crate::automation::{self, Lane, Lfo};
use crate::error::ProjectError;
use crate::layout::Slot;
use crate::topology::{Block, BlockId, Group, MISSING, Return, Topology, Voice};
use crate::write;

/// Current document version. v16 leaves the eight-band EQ's inner bands
/// (2, 4, 5 and 7) off; v17 turns the two fixed returns into return
/// channels A–H that each hold one pedal; v18 makes the document a project
/// of songs and a pattern bank; v19 gives tracks a MIDI channel and an audio
/// input and saves [`MIN_READER`]; see `migrate`.
pub const VERSION: u32 = 19;
/// The oldest format whose reader reads every save this build writes,
/// saved as `minReader` (C5). Older readers refuse a newer save unless its
/// `minReader` is theirs or older, so a change older readers would refuse
/// or misread raises it: a key always written, a retired key, a new
/// meaning. A key written only when used keeps it, and a save that uses
/// the key names its version instead. Never below 19, the first format
/// to save it.
pub const MIN_READER: u32 = 19;
/// Keys the format once used, by object: a later format never takes one
/// again, so no reader can mistake an old meaning for a new one. Only
/// ever added to.
pub const RETIRED: [(&str, &[&str]); 2] = [
    // v18 moved them into songs and patterns.
    ("project", &["tempo", "swing", "arrangement"]),
    ("track", &["length", "patterns", "automation"]),
];
/// Logical audio inputs a song can name (B6): eight analog inputs, two
/// optical ports at 48 kHz and a digital pair fit. The host's device
/// setup says which device channel each one is.
pub const INPUTS: u8 = 32;
/// MIDI channels a track can claim: 1 to 16.
pub const MIDI_CHANNELS: u8 = 16;
/// Scenes per project.
pub const SCENES: usize = 8;
/// Steps a sequence holds; a track plays the first [`Sequence::length`].
pub const STEPS: usize = seq::STEPS;
/// Steps in one bar of a pattern (sixteenth notes in 4/4).
pub const BAR_STEPS: usize = 16;
/// Bars a pattern holds.
pub const BARS: usize = STEPS / BAR_STEPS;
/// Velocity of a fresh or reset step.
pub const DEFAULT_VELOCITY: f64 = 0.8;
/// Length of a new sequence and of songs saved before v6, in steps.
pub const DEFAULT_LENGTH: u32 = 16;
/// Most patterns in a project: one sequencer slot each.
pub const MAX_PATTERNS: usize = seq::PATTERNS;
/// Most songs in a project.
pub const MAX_SONGS: usize = 64;
/// Longest pattern name, in characters: what a pad label shows.
pub const PATTERN_NAME: usize = 8;
/// Longest song name, in characters.
pub const SONG_NAME: usize = 32;
/// Locks per step.
pub const MAX_LOCKS: usize = seq::LOCKS;
/// Range of a note's own gate, in steps (the sequencer's `length` field).
pub const NOTE_LENGTH: (f64, f64) = (0.05, 64.0);

/// Most hits in a ratcheted step.
pub const MAX_RATCHET: u32 = seq::MAX_RATCHET;
/// Rows in a song.
pub const SONG_ROWS: usize = seq::SONG_ROWS;
/// Most extra notes a step stacks on its own note (a six-note chord).
pub const MAX_CHORD: usize = seq::CHORD;
/// Widest chord interval, in semitones either side of the step's note.
pub const CHORD_SPAN: i32 = 24;
/// Longest song row, in bars.
pub const MAX_BARS: u32 = 64;
/// Tempo range a song may have (the transport's).
pub const TEMPO_RANGE: (f64, f64) = (20.0, 400.0);
/// The tempo of a new, empty song.
pub const DEFAULT_TEMPO: f64 = 120.0;
/// Longest track name a client may give, in characters: what a pad
/// label shows.
pub const TRACK_NAME: usize = 8;
/// Longest sample name, in characters.
pub const SAMPLE_NAME: usize = 120;
/// Range of a step's timing offset, in steps.
pub const MICRO_RANGE: (f64, f64) = (-0.5, 0.5);
/// Every trig condition code the sequencer knows, ascending: 0 always,
/// 1 fill, 2 not fill, 3 first, 4 not first, and `10·b + a` for "the a-th
/// of every b loops" with `2 ≤ b ≤ 8` and `1 ≤ a ≤ b`.
pub const CONDITIONS: [u32; 40] = {
    let mut codes = [0; 40];
    let mut n = 0;
    while n < 5 {
        codes[n] = n as u32;
        n += 1;
    }
    let mut b = 2;
    while b <= 8 {
        let mut a = 1;
        while a <= b {
            codes[n] = 10 * b + a;
            n += 1;
            a += 1;
        }
        b += 1;
    }
    assert!(n == codes.len());
    codes
};

/// One step that plays. An empty step is `None` in its sequence.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// `0..=1`.
    pub velocity: f64,
    /// Whether this trigger receives the GB-1 accent boost.
    pub accent: bool,
    /// Melodic tracks: semitones above the track's root, any note in the
    /// MIDI range (the track's `rows` are only its display scale). Absent
    /// plays the root. Since v12; v11 and older stored a row index.
    pub note: Option<i32>,
    /// Chance the step plays when its condition is met, `0..=1`.
    pub chance: f64,
    /// Trig condition code (see [`condition_is_valid`]).
    pub condition: u32,
    /// Hits in the step, `1..=MAX_RATCHET`.
    pub ratchet: u32,
    /// Timing offset as a fraction of a step, `-0.5..=0.5`.
    pub micro: f64,
    /// This note's gate in steps ([`NOTE_LENGTH`]); absent plays the track's
    /// gate. Since v10.
    pub length: Option<f64>,
    /// Param id of the track's instrument → value, held for this trig.
    /// Ordered; at most [`MAX_LOCKS`] reach the engine.
    pub locks: Vec<(String, f64)>,
    /// Melodic tracks: extra notes played with this one, in semitones from
    /// it, strictly ascending, never 0, at most [`MAX_CHORD`], each within
    /// [`CHORD_SPAN`]. Empty plays the note alone. Since v13.
    pub chord: Vec<i32>,
}

impl Step {
    /// The step as saved.
    pub fn to_value(&self) -> Value {
        let num = Value::Number;
        let int = |n: u32| Value::Number(f64::from(n));
        let s = self;
        let mut f = vec![
            ("velocity", num(s.velocity)),
            ("chance", num(s.chance)),
            ("condition", int(s.condition)),
            ("ratchet", int(s.ratchet)),
            ("micro", num(s.micro)),
            (
                "locks",
                Value::Object(s.locks.iter().map(|(k, v)| (k.clone(), num(*v))).collect()),
            ),
        ];
        if s.accent {
            f.push(("accent", Value::Bool(true)));
        }
        if let Some(n) = s.note {
            f.push(("note", Value::Number(f64::from(n))));
        }
        if let Some(length) = s.length {
            f.push(("length", num(length)));
        }
        if !s.chord.is_empty() {
            f.push((
                "chord",
                Value::Array(
                    s.chord
                        .iter()
                        .map(|&c| Value::Number(f64::from(c)))
                        .collect(),
                ),
            ));
        }
        write::object(f)
    }

    /// A plain step.
    pub fn new(velocity: f64) -> Self {
        Self {
            velocity,
            accent: false,
            note: None,
            chance: 1.0,
            condition: 0,
            ratchet: 1,
            micro: 0.0,
            length: None,
            locks: Vec::new(),
            chord: Vec::new(),
        }
    }

    /// A plain step on a melodic note, in semitones above the root.
    pub fn on_note(velocity: f64, note: i32) -> Self {
        Self {
            note: Some(note),
            ..Self::new(velocity)
        }
    }
}

/// Whether `code` is a trig condition the sequencer knows ([`CONDITIONS`]).
pub fn condition_is_valid(code: u32) -> bool {
    CONDITIONS.binary_search(&code).is_ok()
}

/// What a track plays.
#[derive(Clone, Debug, PartialEq)]
pub enum TrackKind {
    /// One drum voice.
    Drum {
        /// Semitone above C4 that selects the voice (0 kick … 4 clap).
        note: u32,
    },
    /// Pitched notes from a scale.
    Melodic {
        /// Pitch of the lowest row, in octaves relative to C4.
        root: f64,
        /// Semitones above the root for each row, low to high.
        rows: Vec<f64>,
        /// Gate length in steps.
        gate: f64,
    },
}

/// A pattern's identity, `< MAX_PATTERNS`: kept through reordering and
/// renaming, and the sequencer slot the engine plays the pattern from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PatternId(pub u32);

/// A song's identity, `< MAX_SONGS`: kept through reordering and renaming.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SongId(pub u32);

impl fmt::Display for PatternId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl fmt::Display for SongId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The [`STEPS`] steps of one sequence. Steps past the length are kept
/// (shortening hides them, lengthening brings them back).
///
/// Copy on write: clones share the steps until one side writes, so an undo
/// snapshot of the whole project holds no step data of its own. An empty
/// sequence allocates nothing until a step is written.
#[derive(Clone, Debug, Default)]
pub struct Steps(Option<Arc<[Option<Step>; STEPS]>>);

/// What an empty [`Steps`] reads as.
static NO_STEPS: [Option<Step>; STEPS] = [const { None }; STEPS];

impl PartialEq for Steps {
    fn eq(&self, other: &Self) -> bool {
        // Shared steps are equal without looking: comparing two snapshots
        // costs only the sequences that were written.
        self.shares(other) || **self == **other
    }
}

impl Steps {
    /// Whether `self` and `other` share their steps (a clone neither has
    /// written since, or both empty without storage).
    pub fn shares(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    /// Whether no step is set.
    pub fn is_empty(&self) -> bool {
        self.iter().all(Option::is_none)
    }

    /// Steps worth saving: up to the last set step, and at least `length`.
    pub fn stored_len(&self, length: u32) -> usize {
        let last = self.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
        last.max(length as usize).min(STEPS)
    }
}

impl core::ops::Deref for Steps {
    type Target = [Option<Step>; STEPS];
    fn deref(&self) -> &Self::Target {
        self.0.as_deref().unwrap_or(&NO_STEPS)
    }
}

impl core::ops::DerefMut for Steps {
    /// Copies the steps first if another clone still shares them.
    fn deref_mut(&mut self) -> &mut Self::Target {
        Arc::make_mut(
            self.0
                .get_or_insert_with(|| Arc::new([const { None }; STEPS])),
        )
    }
}

impl<'a> IntoIterator for &'a Steps {
    type Item = &'a Option<Step>;
    type IntoIter = core::slice::Iter<'a, Option<Step>>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut Steps {
    type Item = &'a mut Option<Step>;
    type IntoIter = core::slice::IterMut<'a, Option<Step>>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

/// What one track plays in one pattern.
#[derive(Clone, Debug, PartialEq)]
pub struct Sequence {
    /// Steps played before the sequence loops, `1..=STEPS`. Sequences of
    /// different lengths run as polymeters.
    pub length: u32,
    /// The steps, [`STEPS`] of them.
    pub steps: Steps,
    /// Drawn automation of the track instrument's params over the loop.
    pub lanes: Vec<Lane>,
}

impl Default for Sequence {
    fn default() -> Self {
        Self {
            length: DEFAULT_LENGTH,
            steps: Steps::default(),
            lanes: Vec::new(),
        }
    }
}

impl Sequence {
    /// Whether this is what a new track or pattern starts with (and what
    /// a save leaves out).
    pub fn is_default(&self) -> bool {
        self.length == DEFAULT_LENGTH && self.lanes.is_empty() && self.steps.is_empty()
    }
}

/// A pattern: one sequence for every track of the project. The tracks'
/// sound (instrument, routing, params) is the project's; a pattern varies
/// it only through step locks and lanes.
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    /// Identity.
    pub id: PatternId,
    /// Display name, 1 to [`PATTERN_NAME`] characters.
    pub name: String,
    /// Track ID → its sequence; every track of the project has one.
    pub tracks: BTreeMap<BlockId, Sequence>,
}

impl Pattern {
    /// `track`'s sequence.
    pub fn sequence(&self, track: BlockId) -> Option<&Sequence> {
        self.tracks.get(&track)
    }
}

/// A song: patterns in order, each played for some bars, at one tempo.
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    /// Identity.
    pub id: SongId,
    /// Display name, 1 to [`SONG_NAME`] characters.
    pub name: String,
    /// Beats per minute, within [`TEMPO_RANGE`].
    pub tempo: f64,
    /// Swing, `0..=1`, shared by every sequencer.
    pub swing: f64,
    /// At most [`SONG_ROWS`]. Empty: the song loops the cued pattern.
    pub rows: Vec<Row>,
}

/// A song row: a pattern played for some bars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// The pattern every track plays.
    pub pattern: PatternId,
    /// Length in 4/4 bars, `1..=MAX_BARS`.
    pub bars: u32,
}

/// Checks a pattern or song name: 1 to `max` characters, none of them a
/// control character.
pub(crate) fn check_name(name: &str, max: usize) -> Result<(), String> {
    let count = name.chars().count();
    if count == 0 || count > max || name.chars().any(char::is_control) {
        return Err(format!(
            "a name has 1 to {max} characters and no control characters"
        ));
    }
    Ok(())
}

/// A sequencer track.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    /// Display name.
    pub name: String,
    /// Stable ID of the sequencer block, also the track's identity.
    pub seq: BlockId,
    /// ID of the instrument the track plays (and its locks address).
    pub target: BlockId,
    /// Registry module of the instrument, derived from the topology.
    pub(crate) target_type: &'static str,
    /// Drum or melodic.
    pub kind: TrackKind,
    /// LFOs on the instrument's params, at most [`automation::LFOS`]: they
    /// run in every pattern.
    pub lfos: Vec<Lfo>,
    /// The owner's colour for the track: a palette name from
    /// [`TRACK_COLOURS`] or `#rrggbb`. `None` takes the colour of the
    /// track's role (drums, bass or lead). Optional, so older songs read.
    pub colour: Option<String>,
    /// The MIDI channel, 1 to [`MIDI_CHANNELS`], the track claims: a note
    /// on it plays this track whatever is selected. `None` follows the
    /// selection.
    pub midi_channel: Option<u8>,
    /// The audio input the track samples, or where the gear it plays
    /// comes back.
    pub input: Option<Input>,
}

/// A track's audio input: logical inputs from 1 to [`INPUTS`], which the
/// host's device setup maps to device channels. No song names a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// One input.
    Mono(u8),
    /// Two inputs: left, then right.
    Stereo(u8, u8),
}

impl Input {
    /// Checks each input is one a song can name and a pair is two.
    pub fn check(self) -> Result<(), String> {
        let named = |n: u8| (1..=INPUTS).contains(&n);
        match self {
            Self::Mono(n) if named(n) => Ok(()),
            Self::Stereo(l, r) if named(l) && named(r) && l != r => Ok(()),
            Self::Stereo(l, r) if l == r => Err(format!("input {l} twice")),
            _ => Err(format!("inputs are 1 to {INPUTS}")),
        }
    }

    /// Saved as `[n]` or `[left, right]`.
    pub fn to_value(self) -> Value {
        let n = |n: u8| Value::Number(f64::from(n));
        Value::Array(match self {
            Self::Mono(m) => vec![n(m)],
            Self::Stereo(l, r) => vec![n(l), n(r)],
        })
    }
}

/// Checks a claimed MIDI channel: 1 to [`MIDI_CHANNELS`].
pub fn check_midi_channel(channel: u8) -> Result<(), String> {
    if (1..=MIDI_CHANNELS).contains(&channel) {
        Ok(())
    } else {
        Err(format!(
            "MIDI channel {channel} outside 1..={MIDI_CHANNELS}"
        ))
    }
}

/// The design palette a track colour can name.
pub const TRACK_COLOURS: [&str; 6] = ["green", "marine", "orange", "ember", "ice", "amber"];

/// Checks a track colour: a palette name or lowercase `#rrggbb`.
pub fn check_colour(colour: &str) -> Result<(), String> {
    let hex = colour.len() == 7
        && colour.starts_with('#')
        && colour[1..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if hex || TRACK_COLOURS.contains(&colour) {
        Ok(())
    } else {
        Err(format!(
            "colour {colour:?} is neither a palette name nor #rrggbb"
        ))
    }
}

impl Track {
    /// Create an empty sequencer lane for an existing or newly added instrument.
    /// The document validates the sequencer settings on insertion.
    pub fn empty(seq: BlockId, name: String, target: BlockId, kind: TrackKind) -> Self {
        Self {
            seq,
            name,
            target,
            kind,
            target_type: "confu.synth",
            lfos: Vec::new(),
            colour: None,
            midi_channel: None,
            input: None,
        }
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        let valid_kind = match &self.kind {
            TrackKind::Drum { note } => *note <= 127,
            TrackKind::Melodic { root, rows, gate } => {
                (-8.0..=8.0).contains(root)
                    && !rows.is_empty()
                    && rows.iter().all(|row| (-128.0..=128.0).contains(row))
                    && (0.05..=64.0).contains(gate)
            }
        };
        if !valid_kind {
            return Err(format!("invalid sequencer settings for track {}", self.seq));
        }
        if let Some(channel) = self.midi_channel {
            check_midi_channel(channel)?;
        }
        if let Some(input) = self.input {
            input.check()?;
        }
        Ok(())
    }

    /// What a fresh or reset step holds: normal velocity, and on a melodic
    /// track the root.
    pub fn default_step(&self) -> Step {
        match &self.kind {
            TrackKind::Drum { .. } => Step::new(DEFAULT_VELOCITY),
            TrackKind::Melodic { .. } => Step::on_note(DEFAULT_VELOCITY, 0),
        }
    }

    /// The instrument param a per-step pitch lock moves, if the track's
    /// voice has one (drum voices; a melodic track changes its row instead).
    pub fn pitch_param(&self) -> Option<&'static str> {
        match (&self.kind, self.target_type) {
            (TrackKind::Drum { note }, "confu.drums") => match note {
                0 => Some("kick_tune"),
                1 => Some("snare_tune"),
                2 | 3 => Some("hat_tone"),
                _ => None,
            },
            _ => None,
        }
    }

    /// Engine pitch of a step, in octaves relative to C4.
    pub fn pitch(&self, step: &Step) -> f64 {
        match &self.kind {
            TrackKind::Drum { .. } => self.voice().expect("a drum track has a voice"),
            TrackKind::Melodic { root, .. } => root + f64::from(step.note.unwrap_or(0)) / 12.0,
        }
    }

    /// The fixed pitch of a drum track's voice, in octaves relative to C4;
    /// `None` for a melodic track.
    pub fn voice(&self) -> Option<f64> {
        match self.kind {
            TrackKind::Drum { note } => Some(f64::from(note) / 12.0),
            TrackKind::Melodic { .. } => None,
        }
    }

    /// Gate length in steps.
    pub fn gate(&self) -> f64 {
        match &self.kind {
            TrackKind::Drum { .. } => 0.5,
            TrackKind::Melodic { gate, .. } => *gate,
        }
    }

    /// The descriptor of the instrument this track plays.
    pub fn target_descriptor(&self) -> &'static ModuleDescriptor {
        descriptor(self.target_type).expect("validated when the song was built")
    }

    /// `step` as this track can play it, for a step copied from another
    /// track. On a drum the note and chord go. A note that leaves the MIDI
    /// range from this root moves by whole octaves until it and its chord
    /// fit. A lock on a param this instrument lacks goes, and a value
    /// beyond the param's range takes the bound the engine would play.
    /// Whatever else is wrong with the step is left for the check to
    /// refuse.
    pub fn fit(&self, mut step: Step) -> Step {
        match &self.kind {
            TrackKind::Drum { .. } => {
                step.note = None;
                step.chord.clear();
            }
            TrackKind::Melodic { root, .. } => {
                let note = step.note.unwrap_or(0);
                let midi = |offset: i32| 60.0 + root * 12.0 + f64::from(note + offset);
                let (low, high) = step
                    .chord
                    .iter()
                    .fold((0, 0), |(lo, hi), &c| (lo.min(c), hi.max(c)));
                let octaves = |semitones: f64| (semitones / 12.0).ceil() as i32 * 12;
                let mut shift = 0;
                if midi(high) > 127.0 {
                    shift -= octaves(midi(high) - 127.0);
                }
                if midi(low + shift) < 0.0 {
                    shift += octaves(-midi(low + shift));
                }
                if shift != 0 {
                    step.note = Some(note + shift);
                }
            }
        }
        let d = self.target_descriptor();
        step.locks = core::mem::take(&mut step.locks)
            .into_iter()
            .filter_map(|(id, value)| {
                let p = &d.params[d.param_index(&id)?];
                let v = value as f32;
                let value = if v < p.min {
                    f64::from(p.min)
                } else if v > p.max {
                    f64::from(p.max)
                } else {
                    value
                };
                Some((id, value))
            })
            .collect();
        step
    }
}

/// A scene: param values for some blocks (block ID → param ID →
/// value). Morphing between two scenes moves exactly the params either one
/// holds; the rest keep their song value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    /// Block ID → param ID → value. Never holds an empty map.
    pub params: BTreeMap<u32, BTreeMap<String, f64>>,
}

/// A stored sample assignment. PCM lives in the project's asset store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SampleRef {
    /// Lowercase hex SHA-256 of the canonical PCM file.
    pub hash: String,
    /// File name for display.
    pub name: String,
    /// Canonical file size including its header.
    pub bytes: usize,
}

/// A project: songs, the pattern bank they arrange, and the one sound
/// every pattern plays through (tracks, routing, params, samples, scenes).
/// It changes only through [`crate::Command`]s, which keep every invariant
/// checked here.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    /// 1 to [`MAX_SONGS`], in display order.
    pub(crate) songs: Vec<Song>,
    /// 1 to [`MAX_PATTERNS`], in display order.
    pub(crate) patterns: Vec<Pattern>,
    pub(crate) tracks: Vec<Track>,
    pub(crate) topology: Topology,
    /// Param overrides: block ID → param ID → value. Never holds an empty map.
    pub(crate) params: BTreeMap<u32, BTreeMap<String, f64>>,
    pub(crate) samples: BTreeMap<BlockId, SampleRef>,
    /// Exactly [`SCENES`] scenes.
    pub(crate) scenes: Vec<Scene>,
    /// Data other tools keep in the project, an object this build never
    /// reads: kept as it is, so a save does not lose it.
    pub(crate) extensions: Option<Value>,
}

impl Project {
    /// The songs, in display order.
    pub fn songs(&self) -> &[Song] {
        &self.songs
    }

    /// The song with this ID.
    pub fn song(&self, id: SongId) -> Option<&Song> {
        self.songs.iter().find(|s| s.id == id)
    }

    /// The pattern bank, in display order.
    pub fn patterns(&self) -> &[Pattern] {
        &self.patterns
    }

    /// The pattern with this ID.
    pub fn pattern(&self, id: PatternId) -> Option<&Pattern> {
        self.patterns.iter().find(|p| p.id == id)
    }

    /// What `track` plays in `pattern`.
    pub fn sequence(&self, track: BlockId, pattern: PatternId) -> Option<&Sequence> {
        self.pattern(pattern)?.sequence(track)
    }

    /// The smallest pattern ID no pattern uses, if the bank has room.
    pub fn fresh_pattern_id(&self) -> Option<PatternId> {
        (0..MAX_PATTERNS as u32)
            .map(PatternId)
            .find(|&id| self.pattern(id).is_none())
    }

    /// The smallest song ID no song uses, if there is room for a song.
    pub fn fresh_song_id(&self) -> Option<SongId> {
        (0..MAX_SONGS as u32)
            .map(SongId)
            .find(|&id| self.song(id).is_none())
    }

    /// The tracks, in display order.
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// The editable audio routing.
    pub fn topology(&self) -> &Topology {
        &self.topology
    }

    /// The descriptor for a block present in this song.
    pub fn block_descriptor(&self, id: BlockId) -> Option<&'static ModuleDescriptor> {
        if self.tracks.iter().any(|track| track.seq == id) {
            return Some(&seq::DESCRIPTOR);
        }
        descriptor(self.topology.blocks().find(|block| block.id == id)?.module)
    }

    /// All param overrides.
    pub fn params(&self) -> &BTreeMap<u32, BTreeMap<String, f64>> {
        &self.params
    }

    /// The scenes ([`SCENES`] of them; unused ones are empty).
    pub fn scenes(&self) -> &[Scene] {
        &self.scenes
    }

    /// A param's override, if the song sets one.
    pub fn param(&self, block: BlockId, id: &str) -> Option<f64> {
        self.params.get(&block)?.get(id).copied()
    }

    /// Where a step's pitch lock on `track` moves from: the param it
    /// locks, the value that plays without a lock, and the param's range.
    /// None when the voice has no pitch to lock.
    pub fn pitch_base(&self, track: &Track) -> Option<(&'static str, f64, (f64, f64))> {
        let id = track.pitch_param()?;
        let d = track.target_descriptor();
        let p = &d.params[d.param_index(id)?];
        let base = (self.param(track.target, id))
            .unwrap_or_else(|| self.parameter_default(track.target, p));
        Some((id, base, (f64::from(p.min), f64::from(p.max))))
    }

    /// `step`'s pitch lock on `track` in whole semitones from where the
    /// voice plays without one. None without a lock.
    pub fn pitch_lock(&self, track: &Track, step: &Step) -> Option<i32> {
        let (id, base, _) = self.pitch_base(track)?;
        let (_, locked) = step.locks.iter().find(|(k, _)| k == id)?;
        (base > 0.0 && *locked > 0.0).then(|| (12.0 * (locked / base).log2()).round() as i32)
    }

    /// The default in this routing context. Inserts keep a dry path; a
    /// return channel's pedal is wet only (the dry signal is already in the
    /// mix). A space pedal built for returns (its dry rests at zero) starts
    /// a third wet on an insert; a pedal built for inserts keeps its own
    /// blend there.
    pub fn parameter_default(&self, block: BlockId, param: &ParamDescriptor) -> f64 {
        let is_return = self.topology.is_return(block);
        match param.id {
            "dry" if is_return => 0.0,
            "mix" if is_return => 1.0,
            "dry" if !is_return => 1.0,
            "mix"
                if !is_return
                    && self
                        .block_descriptor(block)
                        .and_then(|d| d.param_index("dry").map(|i| d.params[i].default))
                        .is_some_and(|dry| dry == 0.0) =>
            {
                0.35
            }
            _ => f64::from(param.default),
        }
    }

    /// The factory project: a groove that shows off the sequencer, every
    /// drum on its own mixer channel.
    pub fn factory() -> Self {
        let mut project = Self::legacy_factory();
        project.split_kit();
        // Gain staging follows common studio practice: channels peak around
        // -10 to -6 dBFS, the mix bus keeps ~6 dB of headroom, and the master
        // gain drives the final limiter only lightly (-1 dBTP ceiling).
        // Balanced with `confu render`'s per-slot peaks. Each drum saturates
        // on its own, so quiet hits keep the drive's makeup gain; hats and
        // clap sit a little off centre.
        //
        // Sends stay light and only where they flatter: the bass and lead
        // synths and the hats. Kick, snare and clap are dry, so the low end
        // stays tight and the returns never smear the groove.
        #[rustfmt::skip]
        let balance = [
            ("ch1_gain", -3.0),
            ("ch2_gain", -6.0), ("ch2_send_b", 0.05),
            ("ch3_gain", -8.0), ("ch3_send_a", 0.15), ("ch3_send_b", 0.12),
            ("ch4_gain", -9.0), ("ch5_gain", -10.0), ("ch5_pan", -0.08),
            ("ch6_gain", -8.0), ("ch6_pan", 0.18), ("ch6_send_a", 0.05), ("ch6_send_b", 0.06),
            ("ch7_gain", -9.0), ("ch7_pan", -0.12), ("ch7_send_b", 0.08),
        ];
        let mixer = project.params.entry(Slot::MIXER).or_default();
        mixer.retain(|id, _| !id.contains("_send_"));
        for (id, value) in balance {
            mixer.insert(id.to_owned(), value);
        }
        // The bus's 6 dB of headroom, made up before the limiter: about
        // -16 LUFS integrated, the level AES TD1008 suggests for delivery.
        project
            .params
            .entry(Slot::MASTER)
            .or_default()
            .insert("gain".to_owned(), 6.0);
        project
    }

    /// The factory project as v1–v4 laid it out: one shared drum kit voice.
    /// Migration builds older saves on it.
    pub fn legacy_factory() -> Self {
        const MINOR: [f64; 8] = [0.0, 2.0, 3.0, 5.0, 7.0, 8.0, 10.0, 12.0];
        let drum = |name: &str, note: u32, k: usize, hits: &dyn Fn(usize) -> f64| {
            let mut steps = Steps::default();
            for (i, step) in steps.iter_mut().take(DEFAULT_LENGTH as usize).enumerate() {
                let v = hits(i);
                if v > 0.0 {
                    *step = Some(Step::new(v));
                }
            }
            let track = Track {
                name: name.to_owned(),
                seq: Slot::DRUM_SEQS[k],
                target: Slot::DRUMS,
                target_type: "confu.drums",
                kind: TrackKind::Drum { note },
                lfos: Vec::new(),
                colour: None,
                midi_channel: None,
                input: None,
            };
            (track, steps)
        };
        let at = |hits: &'static [usize]| move |i| if hits.contains(&i) { 0.85 } else { 0.0 };
        let melodic = |name: &str,
                       seq_slot,
                       target,
                       root,
                       gate,
                       rows: [Option<u32>; DEFAULT_LENGTH as usize]| {
            let mut steps = Steps::default();
            for (step, row) in steps.iter_mut().zip(rows) {
                *step = row.map(|r| Step::on_note(0.85, MINOR[r as usize] as i32));
            }
            let track = Track {
                name: name.to_owned(),
                seq: seq_slot,
                target,
                target_type: "confu.synth",
                kind: TrackKind::Melodic {
                    root,
                    rows: MINOR.to_vec(),
                    gate,
                },
                lfos: Vec::new(),
                colour: None,
                midi_channel: None,
                input: None,
            };
            (track, steps)
        };

        let mut kick = drum("Kick", 0, 0, &at(&[0, 4, 8, 12]));
        // A ratchet into the downbeat on the last step, every second loop.
        kick.1[15] = Some(Step {
            ratchet: 3,
            condition: 22,
            ..Step::new(0.6)
        });
        let mut hat = drum("Hat", 2, 3, &|i| match i {
            10 => 0.0,
            i if i % 2 == 0 => 0.8,
            _ => 0.45,
        });
        for i in [1, 5, 9, 13] {
            if let Some(s) = &mut hat.1[i] {
                s.chance = 0.75;
            }
        }
        let (n, x) = (None, Some);
        #[rustfmt::skip]
        let bass = melodic("Bass", Slot::BASS_SEQ, Slot::BASS, -2.25, 0.6,
            [x(0), n, n, x(0), n, n, x(7), n, x(2), n, x(0), x(6), n, n, x(4), n]);
        #[rustfmt::skip]
        let lead = melodic("Lead", Slot::LEAD_SEQ, Slot::LEAD, 0.75, 0.4,
            [x(0), n, n, x(4), n, n, x(2), n, x(6), n, x(0), n, n, x(2), x(4), n]);
        let (tracks, steps): (Vec<Track>, Vec<Steps>) = [
            kick,
            drum("Snare", 1, 1, &at(&[4, 12])),
            drum("Clap", 4, 2, &at(&[12])),
            hat,
            drum("Open", 3, 4, &at(&[10])),
            bass,
            lead,
        ]
        .into_iter()
        .unzip();
        let pattern = Pattern {
            id: PatternId(0),
            name: "P1".to_owned(),
            tracks: tracks
                .iter()
                .zip(steps)
                .map(|(track, steps)| {
                    let sequence = Sequence {
                        steps,
                        ..Sequence::default()
                    };
                    (track.seq, sequence)
                })
                .collect(),
        };

        let map = |pairs: &[(&str, f64)]| -> BTreeMap<String, f64> {
            pairs.iter().map(|&(k, v)| (k.to_owned(), v)).collect()
        };
        #[rustfmt::skip]
        let params = BTreeMap::from([
            (Slot::BASS, map(&[("waveform", 0.0), ("detune", 0.05), ("cutoff", 260.0), ("resonance", 0.45), ("env_amount", 3.5), ("filter_decay", 180.0), ("attack", 1.0), ("decay", 250.0), ("sustain", 0.4), ("release", 80.0), ("level", 1.0)])),
            (Slot::LEAD, map(&[("waveform", 1.0), ("pulse_width", 0.35), ("cutoff", 1400.0), ("resonance", 0.3), ("env_amount", 2.5), ("filter_decay", 220.0), ("attack", 2.0), ("decay", 220.0), ("sustain", 0.2), ("release", 300.0), ("level", 0.5)])),
            (Slot::MIXER, map(&[("ch1_send_b", 0.08), ("ch3_gain", -5.0), ("ch3_pan", 0.2), ("ch3_send_a", 0.35), ("ch3_send_b", 0.3)])),
            (Slot::DELAY, map(&[("time", 2.0), ("feedback", 0.4)])),
            (Slot::REVERB, map(&[("size", 0.7), ("decay", 2.5)])),
            (Slot::MASTER, map(&[("gain", 3.0)])),
        ]);

        Self {
            songs: vec![Song {
                id: SongId(0),
                name: "Song 1".to_owned(),
                tempo: 122.0,
                swing: 0.2,
                rows: Vec::new(),
            }],
            patterns: vec![pattern],
            tracks,
            topology: Topology::legacy(),
            params,
            samples: BTreeMap::new(),
            scenes: vec![Scene::default(); SCENES],
            extensions: None,
        }
    }

    /// Gives every drum lane but the first its own voice and mixer channel,
    /// so each drum has a strip, inserts and sends of its own. The factory
    /// song is the legacy layout after this.
    pub fn split_kit(&mut self) {
        let next_id = |project: &Self| {
            project
                .topology
                .blocks()
                .map(|b| b.id)
                .chain(project.tracks.iter().map(|t| t.seq))
                .max()
                .map_or(0, |id| id + 1)
        };
        loop {
            let Some(track) = self
                .tracks
                .iter()
                .filter(|t| t.target_type == "confu.drums")
                .skip(1)
                .find(|t| self.tracks.iter().filter(|o| o.target == t.target).count() > 1)
                .map(|t| t.seq)
            else {
                return;
            };
            let Some(channel) = self.free_channel() else {
                return;
            };
            let edit = crate::TopologyEdit::SplitTrack {
                track,
                instrument: next_id(self),
                channel,
            };
            edit.apply(self)
                .expect("a shared drum lane splits onto a free channel");
        }
    }

    /// Reads a song saved in the current format ([`VERSION`]). Older
    /// formats open through `confu-legacy`, which brings them to this one.
    pub fn from_json(text: &str) -> Result<Self, ProjectError> {
        let value = confu_json::parse(text).map_err(ProjectError::Json)?;
        Self::from_value(&value)
    }

    /// Reads a song value in the current format ([`VERSION`]), or a newer
    /// one whose `minReader` is this format or older ([`MIN_READER`]); a
    /// host opens a newer song read-only. Every key must be one this build
    /// reads; other tools keep their data under `extensions`.
    pub fn from_value(v: &Value) -> Result<Self, ProjectError> {
        let root = Reader::root(v);
        let version = root.field("version")?.number()?;
        if version > f64::from(VERSION) {
            let needs = root.field("minReader")?.number()?;
            if needs > f64::from(VERSION) {
                return Err(ProjectError::Newer(needs.to_string()));
            }
        } else if version != f64::from(VERSION) {
            return Err(ProjectError::UnknownVersion(version.to_string()));
        }
        Reader::strict(v, Self::read)
    }

    /// The first mixer channel no voice plays on: where a new voice goes.
    pub fn free_channel(&self) -> Option<usize> {
        (0..confu_modules::mixer::CHANNELS)
            .find(|c| self.topology.voices.iter().all(|v| v.channel != *c))
    }

    /// Block IDs that no block or track uses, smallest first: the IDs a new
    /// block or track may take. An ID freed by a removal is offered again,
    /// which is safe because a removal forgets everything stored under it.
    pub fn fresh_ids(&self) -> impl Iterator<Item = BlockId> + use<> {
        let used: BTreeSet<BlockId> = self
            .topology
            .blocks()
            .map(|block| block.id)
            .chain(self.tracks.iter().map(|track| track.seq))
            .collect();
        (0..=BlockId::MAX).filter(move |id| !used.contains(id))
    }

    /// Checks every invariant a saved song must hold (ranges, references,
    /// routing without cycles, lengths) and that it saves losslessly: it
    /// must read back from its own save, equal to itself. One check, the
    /// reader's, so loading and editing can never disagree on what is valid.
    pub fn validate(&self) -> Result<(), ProjectError> {
        let read = Self::from_value(&self.to_value())?;
        if read == *self {
            Ok(())
        } else {
            Err(ProjectError::Invalid(
                "the song does not read back equal to itself".into(),
            ))
        }
    }

    /// The song as JSON, in the current version's format.
    pub fn to_json(&self) -> String {
        self.to_value().to_string()
    }

    /// The project as a JSON value.
    pub fn to_value(&self) -> Value {
        let track = |t: &Track| {
            let mut f = write::track_head(t);
            if !t.lfos.is_empty() {
                f.push(("lfos", automation::lfos_value(&t.lfos)));
            }
            if let Some(colour) = &t.colour {
                f.push(("colour", Value::from(colour.as_str())));
            }
            if let Some(channel) = t.midi_channel {
                f.push(("midiChannel", write::int(channel)));
            }
            if let Some(input) = t.input {
                f.push(("input", input.to_value()));
            }
            write::object(f)
        };
        let sampler = self
            .topology
            .voices
            .iter()
            .any(|voice| voice.instrument.module == "confu.sampler");
        let mut fields = vec![
            ("version", write::int(VERSION)),
            ("minReader", write::int(MIN_READER)),
            (
                "songs",
                Value::Array(self.songs.iter().map(write::song).collect()),
            ),
            (
                "patterns",
                Value::Array(self.patterns.iter().map(write::pattern).collect()),
            ),
            (
                "tracks",
                Value::Array(self.tracks.iter().map(track).collect()),
            ),
            ("routing", topology_value(&self.topology)),
            ("params", write::params(&self.params)),
            (
                "scenes",
                Value::Array(
                    self.scenes
                        .iter()
                        .map(|s| write::object(vec![("params", write::params(&s.params))]))
                        .collect(),
                ),
            ),
        ];
        if sampler {
            fields.push((
                "samples",
                Value::Array(
                    self.samples
                        .iter()
                        .map(|(&block, sample)| {
                            let mut fields = vec![("block", write::id(block))];
                            fields.extend(write::sample(sample));
                            write::object(fields)
                        })
                        .collect(),
                ),
            ));
        }
        if let Some(extensions) = &self.extensions {
            fields.push(("extensions", extensions.clone()));
        }
        write::object(fields)
    }

    /// Reads a song value of the current version (no migration).
    fn read(r: &Reader<'_>) -> Result<Self, ProjectError> {
        let topology = r.field("routing")?.topology()?;
        let tracks = r
            .field("tracks")?
            .items()?
            .iter()
            .map(|track| track.track(&topology))
            .collect::<Result<Vec<_>, _>>()?;
        topology
            .check(&tracks)
            .map_err(|m| r.field("routing").unwrap().error(&m))?;
        let patterns = r.field("patterns")?.patterns(&tracks)?;
        let songs = r.field("songs")?.songs(&patterns)?;
        let mut project = Self {
            songs,
            patterns,
            tracks,
            topology,
            params: BTreeMap::new(),
            samples: BTreeMap::new(),
            scenes: Vec::new(),
            extensions: r
                .optional("extensions")
                .map(|e| match e.value {
                    Value::Object(_) => Ok(e.keep()),
                    _ => Err(e.error("expected an object")),
                })
                .transpose()?,
        };
        // `from_value` has checked the version.
        r.field("version")?.number()?;
        r.field("minReader")?.integer_in(MIN_READER, VERSION)?;
        // Written only when a sampler holds a sample (absent: none).
        let samples = r.optional("samples");
        for entry in samples
            .as_ref()
            .map(|s| s.items())
            .transpose()?
            .unwrap_or_default()
        {
            let block = entry.field("block")?.block_id()?;
            if project.samples.contains_key(&block) {
                return Err(entry.error("duplicate sample assignment"));
            }
            let sample = entry.sample_ref()?;
            project
                .set_sample(block, Some(sample))
                .map_err(|why| entry.error(why))?;
        }
        project.params = r
            .field("params")?
            .params(|block, id, value| project.check_stored_param(block, id, value))?;
        project.scenes = r
            .field("scenes")?
            .items()?
            .iter()
            .map(|s| s.scene(&project))
            .collect::<Result<_, _>>()?;
        if project.scenes.len() != SCENES {
            return Err(r
                .field("scenes")?
                .error(&format!("expected {SCENES} scenes")));
        }
        Ok(project)
    }

    pub(crate) fn set_sample(
        &mut self,
        block: BlockId,
        sample: Option<SampleRef>,
    ) -> Result<Option<SampleRef>, &'static str> {
        if self
            .block_descriptor(block)
            .is_none_or(|d| d.id != "confu.sampler")
        {
            return Err("Sample assignment requires a sampler.");
        }
        let Some(sample) = sample else {
            return Ok(self.samples.remove(&block));
        };
        if confu_assets::parse_key(&sample.hash).is_none()
            || sample.name.is_empty()
            || sample.name.chars().count() > SAMPLE_NAME
            || sample.name.chars().any(char::is_control)
            || !(confu_assets::HEADER_BYTES + 4
                ..=confu_assets::HEADER_BYTES + confu_assets::MAX_SAMPLE_BYTES)
                .contains(&sample.bytes)
            || !sample.bytes.is_multiple_of(4)
        {
            return Err("Invalid sample reference.");
        }

        let mut unique = BTreeMap::new();
        unique.insert(&sample.hash, sample.bytes);
        for (&id, other) in &self.samples {
            if id == block {
                continue;
            }
            if unique
                .insert(&other.hash, other.bytes)
                .is_some_and(|size| size != other.bytes)
            {
                return Err("Duplicate sample hash has inconsistent size.");
            }
        }
        if unique.values().sum::<usize>() > confu_assets::MAX_PROJECT_BYTES {
            return Err("Project samples exceed 32 MiB.");
        }
        Ok(self.samples.insert(block, sample))
    }

    /// Checks a step against `track` (used by reading and by commands).
    pub(crate) fn check_step(track: &Track, s: &Step) -> Result<(), String> {
        let unit = |x: f64| (0.0..=1.0).contains(&x);
        if !unit(s.velocity) {
            return Err(format!("velocity {} outside 0..=1", s.velocity));
        }
        if !unit(s.chance) {
            return Err(format!("chance {} outside 0..=1", s.chance));
        }
        if !(MICRO_RANGE.0..=MICRO_RANGE.1).contains(&s.micro) {
            return Err(format!("micro {} outside {MICRO_RANGE:?}", s.micro));
        }
        if let Some(length) = s.length
            && !(NOTE_LENGTH.0..=NOTE_LENGTH.1).contains(&length)
        {
            return Err(format!(
                "note length {length} outside {NOTE_LENGTH:?} steps"
            ));
        }
        if !(1..=MAX_RATCHET).contains(&s.ratchet) {
            return Err(format!("ratchet {} outside 1..={MAX_RATCHET}", s.ratchet));
        }
        if !condition_is_valid(s.condition) {
            return Err(format!("unknown condition {}", s.condition));
        }
        match (&track.kind, s.note) {
            (TrackKind::Melodic { root, .. }, Some(n)) => {
                let midi = 60.0 + root * 12.0 + f64::from(n);
                if !(0.0..=127.0).contains(&midi) {
                    return Err(format!("note {n} leaves the MIDI range from this root"));
                }
            }
            (TrackKind::Drum { .. }, Some(_)) => return Err("a drum step has no note".to_owned()),
            _ => {}
        }
        if !s.chord.is_empty() {
            let TrackKind::Melodic { root, .. } = &track.kind else {
                return Err("a drum step has no chord".to_owned());
            };
            if s.chord.len() > MAX_CHORD {
                return Err(format!("a chord adds at most {MAX_CHORD} notes"));
            }
            if s.chord.windows(2).any(|w| w[0] >= w[1]) || s.chord.contains(&0) {
                return Err(
                    "chord notes must be distinct, ascending and not the step's own".to_owned(),
                );
            }
            let note = s.note.unwrap_or(0);
            for &c in &s.chord {
                if c.abs() > CHORD_SPAN {
                    return Err(format!(
                        "chord note {c} is more than {CHORD_SPAN} semitones away"
                    ));
                }
                let midi = 60.0 + root * 12.0 + f64::from(note + c);
                if !(0.0..=127.0).contains(&midi) {
                    return Err(format!("chord note {c} leaves the MIDI range"));
                }
            }
        }
        let d = track.target_descriptor();
        for (k, (id, v)) in s.locks.iter().enumerate() {
            if d.param_index(id).is_none() {
                return Err(format!("{} has no param `{id}` to lock", d.id));
            }
            if !(*v as f32).is_finite() {
                return Err(format!("lock `{id}` is not a number"));
            }
            if s.locks[..k].iter().any(|(other, _)| other == id) {
                return Err(format!("`{id}` locked twice"));
            }
        }
        if s.locks.len() > MAX_LOCKS {
            return Err(format!("more than {MAX_LOCKS} locks"));
        }
        Ok(())
    }

    /// Checks a param override (used by reading and by commands).
    pub(crate) fn check_param(&self, block: BlockId, id: &str, value: f64) -> Result<(), String> {
        let d = self
            .block_descriptor(block)
            .filter(|d| d.id != seq::DESCRIPTOR.id)
            .ok_or_else(|| format!("block {block} takes no param overrides"))?;
        check_param_value(d, id, value)
    }
}

impl Project {
    /// [`Project::check_param`] for a stored song: a missing pedal's params are
    /// kept as they are, for the build that knows the pedal.
    fn check_stored_param(&self, block: BlockId, id: &str, value: f64) -> Result<(), String> {
        if !self.topology.missing.contains_key(&block) {
            return self.check_param(block, id, value);
        }
        if !value.is_finite() {
            return Err(format!("param `{id}` is not a finite number"));
        }
        Ok(())
    }
}

/// Whether `value` is a valid setting of param `id` of module `d`.
pub fn check_param_value(d: &ModuleDescriptor, id: &str, value: f64) -> Result<(), String> {
    if d.param_index(id).is_none() {
        return Err(format!("{} has no param `{id}`", d.id));
    }
    if d.id == confu_modules::mixer::DESCRIPTOR.id && id.ends_with("_bus") {
        return Err(format!("`{id}` follows the channel's group"));
    }
    if !(value as f32).is_finite() {
        return Err(format!("param `{id}` is not a finite audio value"));
    }
    Ok(())
}

/// Checks that a value a client brings lies in param `id`'s range, as the
/// engine holds it (`f32`). A param `d` lacks is left to
/// [`check_param_value`].
pub(crate) fn check_range(d: &ModuleDescriptor, id: &str, value: f64) -> Result<(), String> {
    let Some(p) = d.param_index(id).map(|i| &d.params[i]) else {
        return Ok(());
    };
    let v = value as f32;
    if p.min <= v && v <= p.max {
        Ok(())
    } else {
        Err(format!("`{id}` {value} outside {}..={}", p.min, p.max))
    }
}

/// The routing as saved.
pub fn topology_value(topology: &Topology) -> Value {
    let block = |block: &Block| {
        let module = topology
            .missing
            .get(&block.id)
            .map_or(block.module, String::as_str);
        write::block(block, module)
    };
    let chain = |effects: &[Block]| Value::Array(effects.iter().map(block).collect());
    let mut fields = vec![
        (
            "voices",
            Value::Array(
                topology
                    .voices
                    .iter()
                    .map(|voice| write::voice(voice, block))
                    .collect(),
            ),
        ),
        ("mixer", write::id(topology.mixer)),
        (
            "returns",
            Value::Array(
                topology
                    .returns
                    .iter()
                    .map(|r| {
                        write::object(vec![
                            ("send", write::int(r.send as u32)),
                            ("effects", chain(&r.effects)),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("bus", write::id(topology.bus)),
        ("limiter", write::id(topology.limiter)),
        ("master", chain(&topology.master)),
    ];
    if !topology.groups.is_empty() {
        fields.push((
            "groups",
            Value::Array(
                topology
                    .groups
                    .iter()
                    .map(|group| {
                        write::object(vec![
                            ("strip", block(&group.strip)),
                            ("name", Value::from(group.name.as_str())),
                            ("effects", chain(&group.effects)),
                        ])
                    })
                    .collect(),
            ),
        ));
    }
    write::object(fields)
}

/// A block's descriptor: a registered module or the [`MISSING`] stand-in.
pub fn descriptor(id: &str) -> Option<&'static ModuleDescriptor> {
    registered(id).or((id == MISSING.id).then_some(&MISSING))
}

/// GB-1's document and controls share this list when validating module IDs.
pub(crate) fn project_descriptors() -> impl Iterator<Item = &'static ModuleDescriptor> {
    confu_modules::REGISTRY.iter().copied().filter(|d| {
        d.id != confu_modules::deck::DESCRIPTOR.id
            && d.id != confu_modules::clubmixer::DESCRIPTOR.id
    })
}

/// A registered module's descriptor: what edits and requests may name.
pub(crate) fn registered(id: &str) -> Option<&'static ModuleDescriptor> {
    project_descriptors().find(|d| d.id == id)
}

pub(crate) fn schema(path: String, message: &str) -> ProjectError {
    ProjectError::Schema {
        path,
        message: message.to_owned(),
    }
}

/// A JSON value with the path that led to it, for errors that say where.
/// Migrations read older saves with it, so their errors name paths too.
#[derive(Clone)]
pub struct Reader<'a> {
    /// The value read.
    pub value: &'a Value,
    path: String,
    /// Where a strict read records each value it reaches.
    seen: Option<&'a RefCell<Vec<usize>>>,
}

/// A value's identity within its document.
fn address(value: &Value) -> usize {
    core::ptr::from_ref(value).addr()
}

/// The path to the first object key under `value` whose value no reader
/// reached, innermost segment first.
fn unread(value: &Value, seen: &[usize]) -> Option<Vec<String>> {
    let mut path = match value {
        Value::Object(fields) => fields.iter().find_map(|(key, v)| {
            if seen.binary_search(&address(v)).is_err() {
                return Some((vec![], key.clone()));
            }
            unread(v, seen).map(|path| (path, key.clone()))
        }),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .find_map(|(i, v)| unread(v, seen).map(|path| (path, i.to_string()))),
        _ => None,
    }?;
    path.0.push(path.1);
    Some(path.0)
}

impl<'a> Reader<'a> {
    /// A boolean.
    pub fn boolean(&self) -> Result<bool, ProjectError> {
        match self.value {
            Value::Bool(b) => Ok(*b),
            _ => Err(self.error("expected a boolean")),
        }
    }

    /// The document root.
    pub fn root(value: &'a Value) -> Self {
        Self {
            value,
            path: String::new(),
            seen: None,
        }
    }

    /// Reads `value` with `read`, then refuses it if it holds a key that
    /// `read` never looked at: a strict read accepts nothing it would
    /// silently drop, at any depth. A duplicate key never gets this far;
    /// the parser refuses it.
    pub fn strict<T>(
        value: &Value,
        read: impl FnOnce(&Reader<'_>) -> Result<T, ProjectError>,
    ) -> Result<T, ProjectError> {
        let seen = RefCell::new(Vec::new());
        let out = read(&Reader {
            value,
            path: String::new(),
            seen: Some(&seen),
        })?;
        let mut seen = seen.into_inner();
        seen.sort_unstable();
        match unread(value, &seen) {
            None => Ok(out),
            Some(mut path) => {
                path.reverse();
                Err(schema(path.join("."), "unexpected key"))
            }
        }
    }

    pub(crate) fn child(&self, key: &str, value: &'a Value) -> Self {
        if let Some(seen) = self.seen {
            seen.borrow_mut().push(address(value));
        }
        let path = if self.path.is_empty() {
            key.to_owned()
        } else {
            format!("{}.{key}", self.path)
        };
        Self {
            value,
            path,
            seen: self.seen,
        }
    }

    /// This value as it is, everything under it counted as read.
    pub fn keep(&self) -> Value {
        fn mark(value: &Value, seen: &mut Vec<usize>) {
            seen.push(address(value));
            match value {
                Value::Object(fields) => fields.iter().for_each(|(_, v)| mark(v, seen)),
                Value::Array(items) => items.iter().for_each(|v| mark(v, seen)),
                _ => {}
            }
        }
        if let Some(seen) = self.seen {
            mark(self.value, &mut seen.borrow_mut());
        }
        self.value.clone()
    }

    /// A schema error at this path.
    pub fn error(&self, message: &str) -> ProjectError {
        let path = if self.path.is_empty() {
            "(root)".to_owned()
        } else {
            self.path.clone()
        };
        schema(path, message)
    }

    /// The value at this path lies outside its range.
    pub fn out_of_range(&self, message: &str) -> ProjectError {
        ProjectError::OutOfRange {
            path: self.path.clone(),
            message: message.into(),
        }
    }

    /// A required field of an object.
    pub fn field(&self, key: &str) -> Result<Self, ProjectError> {
        match self.value {
            Value::Object(_) => self
                .value
                .get(key)
                .map(|v| self.child(key, v))
                .ok_or_else(|| self.error(&format!("missing `{key}`"))),
            _ => Err(self.error("expected an object")),
        }
    }

    /// An optional field of an object; `null` reads as absent.
    pub fn optional(&self, key: &str) -> Option<Self> {
        self.value
            .get(key)
            .map(|v| self.child(key, v))
            .filter(|r| !matches!(r.value, Value::Null))
    }

    /// This value, unless it is `null`.
    pub fn non_null(&self) -> Option<Self> {
        (!matches!(self.value, Value::Null)).then(|| self.clone())
    }

    /// The items of an array.
    pub fn items(&self) -> Result<Vec<Self>, ProjectError> {
        let items = self
            .value
            .as_array()
            .ok_or_else(|| self.error("expected an array"))?;
        Ok(items
            .iter()
            .enumerate()
            .map(|(i, v)| self.child(&i.to_string(), v))
            .collect())
    }

    /// A number.
    pub fn number(&self) -> Result<f64, ProjectError> {
        self.value
            .as_f64()
            .ok_or_else(|| self.error("expected a number"))
    }

    /// A number within `min..=max`.
    pub fn number_in(&self, min: f64, max: f64) -> Result<f64, ProjectError> {
        let n = self.number()?;
        if (min..=max).contains(&n) {
            Ok(n)
        } else {
            Err(self.error(&format!("{n} outside {min}..={max}")))
        }
    }

    /// A whole number of semitones, `-127..=127`.
    pub fn semitones(&self) -> Result<i32, ProjectError> {
        let n = self.number()?;
        if n.fract() == 0.0 && (-127.0..=127.0).contains(&n) {
            Ok(n as i32)
        } else {
            Err(self.error(&format!("{n} is not a whole semitone in -127..=127")))
        }
    }

    /// A whole number within `min..=max`.
    pub fn integer_in(&self, min: u32, max: u32) -> Result<u32, ProjectError> {
        let n = self.number()?;
        if n.fract() == 0.0 && n >= f64::from(min) && n <= f64::from(max) {
            Ok(n as u32)
        } else {
            Err(self.error(&format!("{n} is not an integer in {min}..={max}")))
        }
    }

    /// An index below `len`.
    pub fn index(&self, len: usize) -> Result<u32, ProjectError> {
        let max = u32::try_from(len).unwrap_or(u32::MAX).saturating_sub(1);
        self.integer_in(0, max)
    }

    /// A string.
    pub fn string(&self) -> Result<&'a str, ProjectError> {
        self.value
            .as_str()
            .ok_or_else(|| self.error("expected a string"))
    }

    /// A sample reference.
    pub fn sample_ref(&self) -> Result<SampleRef, ProjectError> {
        Ok(SampleRef {
            hash: self.field("hash")?.string()?.to_owned(),
            name: self.field("name")?.string()?.to_owned(),
            bytes: self.field("bytes")?.integer_in(0, u32::MAX)? as usize,
        })
    }

    /// A block ID.
    pub fn block_id(&self) -> Result<BlockId, ProjectError> {
        self.integer_in(0, u32::MAX)
    }

    /// A routing block.
    pub fn block(&self) -> Result<Block, ProjectError> {
        let module = self.field("module")?;
        let desc =
            registered(module.string()?).ok_or_else(|| module.error("unknown module type"))?;
        self.block_of(desc.id)
    }

    /// An insert in a stored song: a module this build doesn't know becomes
    /// a [`MISSING`] stand-in that remembers it.
    fn insert(&self, missing: &RefCell<BTreeMap<BlockId, String>>) -> Result<Block, ProjectError> {
        let module = self.field("module")?;
        let id = module.string()?;
        if registered(id).is_some() {
            return self.block();
        }
        if id == MISSING.id || id.is_empty() {
            return Err(module.error("unknown module type"));
        }
        let block = self.block_of(MISSING.id)?;
        missing.borrow_mut().insert(block.id, id.to_owned());
        Ok(block)
    }

    fn block_of(&self, module: &'static str) -> Result<Block, ProjectError> {
        let mut block = Block::new(self.field("id")?.block_id()?, module);
        if let Some(bypass) = self.optional("bypass") {
            block.bypass = bypass.boolean()?;
        }
        if let Some(trails) = self.optional("trails") {
            block.trails = trails.boolean()?;
        }
        block.key = self.optional("key").map(|k| k.block_id()).transpose()?;
        Ok(block)
    }

    fn topology(&self) -> Result<Topology, ProjectError> {
        let missing = RefCell::new(BTreeMap::new());
        let effects = |r: Self| {
            r.items()?
                .iter()
                .map(|e| e.insert(&missing))
                .collect::<Result<Vec<_>, _>>()
        };
        let returns = self
            .field("returns")?
            .items()?
            .iter()
            .map(|r| {
                Ok(Return {
                    send: r.field("send")?.index(crate::topology::MAX_RETURNS)? as usize,
                    effects: effects(r.field("effects")?)?,
                })
            })
            .collect::<Result<_, ProjectError>>()?;
        let voices = self
            .field("voices")?
            .items()?
            .iter()
            .map(|v| v.voice_with(|e| e.insert(&missing)))
            .collect::<Result<_, _>>()?;
        Ok(Topology {
            voices,
            mixer: self.field("mixer")?.block_id()?,
            returns,
            bus: self.field("bus")?.block_id()?,
            limiter: self.field("limiter")?.block_id()?,
            master: effects(self.field("master")?)?,
            groups: match self.optional("groups") {
                None => Vec::new(),
                Some(groups) => groups
                    .items()?
                    .iter()
                    .map(|g| {
                        Ok(Group {
                            strip: g.field("strip")?.block()?,
                            name: g.field("name")?.string()?.to_owned(),
                            effects: effects(g.field("effects")?)?,
                        })
                    })
                    .collect::<Result<_, ProjectError>>()?,
            },
            missing: missing.into_inner(),
        })
    }

    fn track(&self, topology: &Topology) -> Result<Track, ProjectError> {
        let r = self;
        let instrument = r.field("instrument")?;
        let target = instrument.block_id()?;
        let target_type = topology
            .voice(target)
            .ok_or_else(|| instrument.error("unknown instrument block"))?
            .instrument
            .module;
        let mut track = r.empty_track()?;
        track.target_type = target_type;
        if let Some(lfos) = r.optional("lfos") {
            track.lfos = automation::read_lfos(&lfos)?;
            automation::check_lfos(&track.lfos, track.target_descriptor())
                .map_err(|m| lfos.error(&m))?;
        }
        if let Some(colour) = r.optional("colour") {
            let named = colour.string()?;
            check_colour(named).map_err(|m| colour.error(&m))?;
            track.colour = Some(named.to_owned());
        }
        if let Some(channel) = r.optional("midiChannel") {
            track.midi_channel = Some(channel.midi_channel()?);
        }
        if let Some(input) = r.optional("input") {
            let read = input.input()?;
            read.check().map_err(|m| input.error(&m))?;
            track.input = Some(read);
        }
        Ok(track)
    }

    /// A claimed MIDI channel.
    pub fn midi_channel(&self) -> Result<u8, ProjectError> {
        Ok(self.integer_in(1, u32::from(MIDI_CHANNELS))? as u8)
    }

    /// A track's audio input: `[n]` or `[left, right]`. A pair of one
    /// input is refused where the song is checked ([`Input::check`]).
    pub fn input(&self) -> Result<Input, ProjectError> {
        let n = |r: &Reader<'_>| Ok(r.integer_in(1, u32::from(INPUTS))? as u8);
        match self.items()?.as_slice() {
            [mono] => Ok(Input::Mono(n(mono)?)),
            [left, right] => Ok(Input::Stereo(n(left)?, n(right)?)),
            _ => Err(self.error("expected one input or two")),
        }
    }

    /// A track as a command brings it: no LFOs, no colour.
    pub fn empty_track(&self) -> Result<Track, ProjectError> {
        Ok(Track::empty(
            self.field("id")?.block_id()?,
            self.field("name")?.string()?.to_owned(),
            self.field("instrument")?.block_id()?,
            self.track_kind()?,
        ))
    }

    /// A track kind.
    pub fn track_kind(&self) -> Result<TrackKind, ProjectError> {
        Ok(match self.field("kind")?.string()? {
            "drum" => TrackKind::Drum {
                note: self.field("note")?.integer_in(0, 127)?,
            },
            "melodic" => TrackKind::Melodic {
                root: self.field("root")?.number_in(-8.0, 8.0)?,
                rows: {
                    let rows: Vec<f64> = self
                        .field("rows")?
                        .items()?
                        .iter()
                        .map(|x| x.number_in(-128.0, 128.0))
                        .collect::<Result<_, _>>()?;
                    if rows.is_empty() {
                        return Err(self.field("rows")?.error("needs at least one row"));
                    }
                    rows
                },
                gate: self
                    .field("gate")?
                    .number_in(NOTE_LENGTH.0, NOTE_LENGTH.1)?,
            },
            _ => return Err(self.field("kind")?.error("expected drum or melodic")),
        })
    }

    /// 1 to [`STEPS`] steps, `null` for empty, each checked against
    /// `track` when given. All `null` allocates nothing.
    pub fn steps(&self, track: Option<&Track>) -> Result<Steps, ProjectError> {
        let items = self.items()?;
        if items.is_empty() || items.len() > STEPS {
            return Err(self.error(&format!("expected 1 to {STEPS} steps")));
        }
        let mut steps = Steps::default();
        for (i, reader) in items.iter().enumerate() {
            if let Some(reader) = reader.non_null() {
                let step = reader.step()?;
                if let Some(track) = track {
                    Project::check_step(track, &step).map_err(|m| reader.error(&m))?;
                }
                steps[i] = Some(step);
            }
        }
        Ok(steps)
    }

    /// A display name of 1 to `max` characters.
    pub fn name(&self, max: usize) -> Result<String, ProjectError> {
        let name = self.string()?;
        check_name(name, max).map_err(|m| self.error(&m))?;
        Ok(name.to_owned())
    }

    /// One track's sequence: its steps checked against `track`, its lanes
    /// against the track's instrument.
    pub fn sequence(&self, track: &Track) -> Result<Sequence, ProjectError> {
        let lanes = match self.optional("lanes") {
            None => Vec::new(),
            Some(r) => {
                let lanes = automation::read_lanes(&r)?;
                automation::check_lanes(&lanes, track.target_descriptor())
                    .map_err(|m| r.error(&m))?;
                lanes
            }
        };
        Ok(Sequence {
            length: self.field("length")?.integer_in(1, STEPS as u32)?,
            steps: self.field("steps")?.steps(Some(track))?,
            lanes,
        })
    }

    /// The pattern bank: 1 to [`MAX_PATTERNS`] patterns with unique IDs,
    /// each holding a sequence for every one of `tracks` (a track the save
    /// leaves out plays the default).
    fn patterns(&self, tracks: &[Track]) -> Result<Vec<Pattern>, ProjectError> {
        let items = self.items()?;
        if items.is_empty() || items.len() > MAX_PATTERNS {
            return Err(self.error(&format!("expected 1 to {MAX_PATTERNS} patterns")));
        }
        let mut patterns: Vec<Pattern> = Vec::with_capacity(items.len());
        for p in &items {
            let id = p.field("id")?;
            let pattern_id = PatternId(id.index(MAX_PATTERNS)?);
            if patterns.iter().any(|other| other.id == pattern_id) {
                return Err(id.error("duplicate pattern ID"));
            }
            let mut sequences = BTreeMap::new();
            for entry in p.field("tracks")?.items()? {
                let key = entry.field("track")?;
                let seq = key.block_id()?;
                let track = tracks
                    .iter()
                    .find(|t| t.seq == seq)
                    .ok_or_else(|| key.error("unknown track"))?;
                if sequences
                    .last_key_value()
                    .is_some_and(|(&last, _)| last >= seq)
                {
                    return Err(key.error("tracks must be unique and in ascending ID order"));
                }
                sequences.insert(seq, entry.sequence(track)?);
            }
            for track in tracks {
                sequences.entry(track.seq).or_default();
            }
            patterns.push(Pattern {
                id: pattern_id,
                name: p.field("name")?.name(PATTERN_NAME)?,
                tracks: sequences,
            });
        }
        Ok(patterns)
    }

    /// Song rows, each naming one of `patterns`.
    pub fn rows(&self, patterns: Option<&[Pattern]>) -> Result<Vec<Row>, ProjectError> {
        let items = self.items()?;
        if items.len() > SONG_ROWS {
            return Err(self.error(&format!("more than {SONG_ROWS} rows")));
        }
        items
            .iter()
            .map(|row| {
                let pattern = row.field("pattern")?;
                let id = PatternId(pattern.index(MAX_PATTERNS)?);
                if patterns.is_some_and(|all| all.iter().all(|p| p.id != id)) {
                    return Err(pattern.error("unknown pattern"));
                }
                Ok(Row {
                    pattern: id,
                    bars: row.field("bars")?.integer_in(1, MAX_BARS)?,
                })
            })
            .collect()
    }

    /// The songs: 1 to [`MAX_SONGS`] with unique IDs.
    fn songs(&self, patterns: &[Pattern]) -> Result<Vec<Song>, ProjectError> {
        let items = self.items()?;
        if items.is_empty() || items.len() > MAX_SONGS {
            return Err(self.error(&format!("expected 1 to {MAX_SONGS} songs")));
        }
        let mut songs: Vec<Song> = Vec::with_capacity(items.len());
        for s in &items {
            let id = s.field("id")?;
            let song_id = SongId(id.index(MAX_SONGS)?);
            if songs.iter().any(|other| other.id == song_id) {
                return Err(id.error("duplicate song ID"));
            }
            songs.push(Song {
                id: song_id,
                name: s.field("name")?.name(SONG_NAME)?,
                tempo: s.field("tempo")?.tempo()?,
                swing: s.field("swing")?.number_in(0.0, 1.0)?,
                rows: s.field("rows")?.rows(Some(patterns))?,
            });
        }
        Ok(songs)
    }

    /// A tempo within [`TEMPO_RANGE`].
    pub fn tempo(&self) -> Result<f64, ProjectError> {
        self.number_in(TEMPO_RANGE.0, TEMPO_RANGE.1)
    }

    /// Exactly one bar of steps, `null` for empty, each checked against
    /// `track` when given.
    pub fn bar(&self, track: Option<&Track>) -> Result<[Option<Step>; BAR_STEPS], ProjectError> {
        let steps = self.items()?;
        if steps.len() != BAR_STEPS {
            return Err(self.error(&format!("expected {BAR_STEPS} steps")));
        }
        let mut bar = [const { None }; BAR_STEPS];
        for (slot, reader) in bar.iter_mut().zip(&steps) {
            if let Some(reader) = reader.non_null() {
                let step = reader.step()?;
                if let Some(track) = track {
                    Project::check_step(track, &step).map_err(|m| reader.error(&m))?;
                }
                *slot = Some(step);
            }
        }
        Ok(bar)
    }

    /// A voice chain.
    pub fn voice(&self) -> Result<Voice, ProjectError> {
        self.voice_with(Self::block)
    }

    fn voice_with(
        &self,
        effect: impl Fn(&Self) -> Result<Block, ProjectError>,
    ) -> Result<Voice, ProjectError> {
        Ok(Voice {
            channel: self
                .field("channel")?
                .index(confu_modules::mixer::CHANNELS)? as usize,
            instrument: {
                let instrument = self.field("instrument")?;
                let block = instrument.block()?;
                if block.bypass {
                    return Err(instrument.error("only inserts can be bypassed"));
                }
                block
            },
            effects: self
                .field("effects")?
                .items()?
                .iter()
                .map(effect)
                .collect::<Result<_, _>>()?,
            group: self.optional("group").map(|g| g.block_id()).transpose()?,
        })
    }

    /// A step.
    pub fn step(&self) -> Result<Step, ProjectError> {
        let locks = self.field("locks")?;
        let fields = locks
            .value
            .as_object()
            .ok_or_else(|| locks.error("expected an object"))?;
        Ok(Step {
            velocity: self.field("velocity")?.number()?,
            accent: match self.optional("accent") {
                None => false,
                Some(reader) => match reader.value {
                    Value::Bool(value) => *value,
                    _ => return Err(reader.error("expected a boolean")),
                },
            },
            note: self.optional("note").map(|r| r.semitones()).transpose()?,
            chance: self.field("chance")?.number()?,
            condition: self.field("condition")?.integer_in(0, 99)?,
            ratchet: self.field("ratchet")?.integer_in(0, 99)?,
            micro: self.field("micro")?.number()?,
            length: self.optional("length").map(|r| r.number()).transpose()?,
            chord: match self.optional("chord") {
                None => Vec::new(),
                Some(r) => r
                    .items()?
                    .iter()
                    .map(Reader::semitones)
                    .collect::<Result<_, _>>()?,
            },
            locks: fields
                .iter()
                .map(|(k, v)| Ok((k.clone(), locks.child(k, v).number()?)))
                .collect::<Result<_, ProjectError>>()?,
        })
    }

    /// A scene of `song`.
    pub fn scene(&self, project: &Project) -> Result<Scene, ProjectError> {
        Ok(Scene {
            params: self
                .field("params")?
                .params(|block, id, value| project.check_stored_param(block, id, value))?,
        })
    }

    /// A param map, `block ID → param ID → value`, each value passed
    /// through `check`. Empty inner maps are dropped.
    pub fn params(
        &self,
        check: impl Fn(BlockId, &str, f64) -> Result<(), String>,
    ) -> Result<BTreeMap<BlockId, BTreeMap<String, f64>>, ProjectError> {
        let slots = self
            .value
            .as_object()
            .ok_or_else(|| self.error("expected an object"))?;
        let mut out = BTreeMap::new();
        for (key, inner) in slots {
            let r = self.child(key, inner);
            let block: BlockId = key.parse().map_err(|_| r.error("keys must be block IDs"))?;
            let fields = inner
                .as_object()
                .ok_or_else(|| r.error("expected an object"))?;
            let mut map = BTreeMap::new();
            for (id, v) in fields {
                let value = r.child(id, v).number()?;
                check(block, id, value).map_err(|m| r.error(&m))?;
                map.insert(id.clone(), value);
            }
            if !map.is_empty() && (key != &block.to_string() || out.insert(block, map).is_some()) {
                return Err(r.error("expected a unique, canonical block ID"));
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request::tests::with_stray_key;

    const RICH: &str = include_str!("../../../tests/project/rich.json");

    /// C4: a project holding a key no reader reads is refused, the error
    /// naming that key, so a save never loses data without saying so.
    #[test]
    fn pattern_c4_a_song_refuses_keys_no_reader_reads() {
        let rich = confu_json::parse(RICH).unwrap();
        Project::from_value(&rich).unwrap();
        for path in [
            "bpm",
            "songs.0.key",
            "songs.0.rows.0.repeat",
            "patterns.0.colour",
            "patterns.1.tracks.5.mute",
            "patterns.1.tracks.5.lanes.0.shape",
            "patterns.1.tracks.0.steps.3.probability",
            "tracks.0.mute",
            "tracks.6.lfos.0.sync",
            "routing.sends",
            "routing.voices.0.instrument.preset",
            "routing.returns.0.level",
            "routing.master.0.preset",
            "scenes.0.name",
        ] {
            assert_eq!(
                Project::from_value(&with_stray_key(rich.clone(), path)),
                Err(schema(path.into(), "unexpected key")),
            );
        }
    }

    /// C4: data other tools keep under `extensions` comes back out exactly
    /// as it went in; anything but an object there is refused.
    #[test]
    fn pattern_c4_extensions_survive_a_round_trip() {
        let with = |extensions: &str| {
            let text = RICH.trim_end().strip_suffix('}').unwrap();
            confu_json::parse(&format!("{text},\"extensions\":{extensions}}}")).unwrap()
        };
        let kept = with(r#"{"other.tool":{"take":[1,{"b":null}],"z":"\u00e9"},"a":true}"#);
        let project = Project::from_value(&kept).unwrap();
        assert_eq!(project.to_value(), kept);
        assert_eq!(Project::from_json(&project.to_json()), Ok(project));
        let none = Project::from_value(&with("null")).unwrap();
        assert_eq!(none.extensions, None);
        assert_eq!(none, Project::from_json(RICH).unwrap());
        assert_eq!(
            Project::from_value(&with("[1]")),
            Err(schema("extensions".into(), "expected an object"))
        );
    }

    /// C6: `validate` refuses a project that breaks any invariant the
    /// reader holds, so an edit can never leave it in a state that would not
    /// load again.
    #[test]
    fn pattern_c6_validate_refuses_each_broken_invariant() {
        let good = Project::from_json(RICH).unwrap();
        good.validate().unwrap();
        fn sequence(s: &mut Project) -> &mut Sequence {
            let track = s.tracks[0].seq;
            s.patterns[0].tracks.get_mut(&track).unwrap()
        }
        type Break = fn(&mut Project);
        let broken: [(&str, Break); 22] = [
            ("tempo out of range", |s| s.songs[0].tempo = 1000.0),
            ("swing out of range", |s| s.songs[0].swing = 1.5),
            ("sequence length zero", |s| sequence(s).length = 0),
            ("velocity out of range", |s| {
                sequence(s).steps[0] = Some(Step::new(2.0));
            }),
            ("no pattern", |s| s.patterns.clear()),
            ("no song", |s| s.songs.clear()),
            ("two patterns with one ID", |s| {
                s.patterns[1].id = PatternId(0)
            }),
            ("two songs with one ID", |s| s.songs[1].id = SongId(0)),
            ("a pattern ID past the bank", |s| {
                s.patterns[1].id = PatternId(MAX_PATTERNS as u32);
            }),
            ("a pattern without a track's sequence", |s| {
                let track = s.tracks[0].seq;
                s.patterns[0].tracks.remove(&track);
            }),
            ("a sequence for a track that does not exist", |s| {
                let sequence = Sequence::default();
                s.patterns[0].tracks.insert(9999, sequence);
            }),
            ("a row playing a missing pattern", |s| {
                s.songs[0].rows[0].pattern = PatternId(9);
            }),
            ("a row of no bars", |s| s.songs[0].rows[0].bars = 0),
            ("an empty pattern name", |s| s.patterns[0].name.clear()),
            ("a lane on a param the instrument lacks", |s| {
                let bass = s.tracks[5].seq;
                let sequence = s.patterns[1].tracks.get_mut(&bass).unwrap();
                sequence.lanes[0].param = "nope".into();
            }),
            ("instrument that is not a block", |s| {
                s.tracks[0].target = 9999
            }),
            ("missing scene", |s| {
                s.scenes.pop();
            }),
            // Stored values need not lie in today's range (the engine clamps,
            // so a song outlives a narrowed range); commands check ranges.
            ("param the module does not have", |s| {
                s.params
                    .entry(Slot::MASTER)
                    .or_default()
                    .insert("nope".into(), 0.5);
            }),
            ("param no audio value can hold", |s| {
                let p = registered("confu.master").unwrap().params[0].id;
                s.params
                    .entry(Slot::MASTER)
                    .or_default()
                    .insert(p.into(), 1e300);
            }),
            ("an empty param map", |s| {
                s.params.insert(Slot::MASTER, BTreeMap::new());
            }),
            // Routing is a tree by construction (voice, group, master; groups
            // do not nest), so a cycle cannot be written; its references can
            // still dangle or collide.
            ("a voice routed to a group that does not exist", |s| {
                s.topology.voices[0].group = Some(9999);
            }),
            ("two blocks with one ID", |s| {
                let instrument = s.topology.voices[0].instrument.id;
                s.topology
                    .master
                    .push(Block::new(instrument, "confu.overdrive"));
            }),
        ];
        for (what, breaks) in broken {
            let mut project = good.clone();
            breaks(&mut project);
            assert!(project.validate().is_err(), "accepted: {what}");
        }
    }

    #[test]
    fn factory_song_reads_back_identically() {
        let project = Project::factory();
        assert_eq!(Project::from_json(&project.to_json()), Ok(project));
    }

    #[test]
    fn a_fitted_step_passes_the_check_of_the_track_it_lands_on() {
        let project = Project::factory();
        let mut tracks = project.tracks().to_vec();
        let melodic = |t: &&Track| matches!(t.kind, TrackKind::Melodic { .. });
        let lead = project.tracks().iter().find(melodic).unwrap();
        for low_or_high in [-5.0, 5.0] {
            let mut track = lead.clone();
            if let TrackKind::Melodic { root, .. } = &mut track.kind {
                *root = low_or_high;
            }
            tracks.push(track);
        }
        let mut steps = Vec::new();
        for source in &tracks {
            let d = source.target_descriptor();
            let locks: Vec<(String, f64)> = (d.params.iter().take(MAX_LOCKS).enumerate())
                .map(|(i, p)| {
                    let v = [p.min - 1.0, p.max + 1.0, p.default][i % 3];
                    (p.id.to_owned(), f64::from(v))
                })
                .collect();
            for note in [None, Some(-127), Some(-40), Some(0), Some(40), Some(127)] {
                for chord in [vec![], vec![-24, 24], vec![-12], vec![3, 7]] {
                    steps.push(Step {
                        note,
                        chord,
                        locks: locks.clone(),
                        ..Step::on_note(0.8, 0)
                    });
                }
            }
        }
        for target in &tracks {
            let d = target.target_descriptor();
            for step in &steps {
                let fitted = target.fit(step.clone());
                if let Err(e) = Project::check_step(target, &fitted) {
                    panic!("{step:?} on {}: {e}", target.name);
                }
                for (id, v) in &fitted.locks {
                    check_range(d, id, *v).unwrap();
                }
                if Project::check_step(target, step).is_ok() {
                    assert_eq!((fitted.note, &fitted.chord), (step.note, &step.chord));
                }
            }
        }
    }

    #[test]
    fn chords_round_trip_and_only_canonical_melodic_chords_pass() {
        use crate::{Command, StepEdit};
        let mut project = Project::factory();
        let bass = project
            .tracks()
            .iter()
            .position(|t| t.name == "Bass")
            .unwrap();
        let id = project.tracks()[bass].seq;
        let p1 = PatternId(0);
        let chord = |c: Vec<i32>| Command::SetStep {
            track: id,
            pattern: p1,
            step: 2,
            value: Some(Step {
                chord: c,
                ..Step::on_note(0.8, 12)
            }),
        };
        // Ascending, distinct, non-zero, within the span: accepted.
        let before = project.clone();
        let undo = chord(vec![-12, 3, 7, 10, 14]).apply(&mut project).unwrap();
        let back = Project::from_json(&project.to_json()).unwrap();
        assert_eq!(back, project);
        assert!(project.to_json().contains("\"chord\":[-12,3,7,10,14]"));
        undo.apply(&mut project).unwrap();
        assert_eq!(project, before, "undo is exact");
        // Not canonical, too many, out of span, out of MIDI, or on a drum.
        for bad in [
            vec![7, 3],
            vec![3, 3],
            vec![0, 4],
            vec![1, 2, 3, 4, 5, 6],
            vec![25],
            vec![-48],
        ] {
            assert!(chord(bad.clone()).apply(&mut project).is_err(), "{bad:?}");
        }
        let kick = Command::SetStep {
            track: project.tracks()[0].seq,
            pattern: p1,
            step: 1,
            value: Some(Step {
                chord: vec![4],
                ..Step::new(0.8)
            }),
        };
        assert!(kick.apply(&mut project).is_err());
        // The step edit sets and clears it, with an exact inverse.
        let edit = |c: Vec<i32>| Command::EditStep {
            track: id,
            pattern: p1,
            step: 0,
            edit: StepEdit::Chord(c),
        };
        let before = project.clone();
        let undo = edit(vec![4, 7]).apply(&mut project).unwrap();
        let steps = &project.sequence(id, p1).unwrap().steps;
        assert_eq!(steps[0].as_ref().unwrap().chord, [4, 7]);
        undo.apply(&mut project).unwrap();
        assert_eq!(project, before);
    }

    #[test]
    fn only_the_current_version_is_read() {
        let current = format!("\"version\":{VERSION}");
        let v12 = Project::factory()
            .to_json()
            .replacen(&current, "\"version\":12", 1);
        assert_eq!(
            Project::from_json(&v12),
            Err(ProjectError::UnknownVersion("12".into()))
        );
    }

    #[test]
    fn conditions_match_the_sequencer() {
        let valid: Vec<u32> = (0..100).filter(|&c| condition_is_valid(c)).collect();
        assert_eq!(&valid[..5], &[0, 1, 2, 3, 4]);
        assert!(valid.contains(&21) && valid.contains(&88) && valid.contains(&22));
        assert!(!valid.contains(&20) && !valid.contains(&23) && !valid.contains(&91));
        for c in valid {
            let engine = seq::Condition::from_code(c as f32);
            assert_eq!(engine.code() as u32, c, "engine disagrees on {c}");
        }
    }

    #[test]
    fn errors_name_the_path() {
        let mut v = Project::factory().to_value();
        let mut at = &mut v;
        for key in ["patterns", "0", "tracks", "0", "steps", "0", "ratchet"] {
            at = match at {
                Value::Object(fields) => &mut fields.iter_mut().find(|(k, _)| k == key).unwrap().1,
                Value::Array(items) => &mut items[key.parse::<usize>().unwrap()],
                _ => unreachable!(),
            };
        }
        *at = Value::Number(12.0);
        let err = Project::from_json(&v.to_string()).unwrap_err();
        assert_eq!(
            err,
            schema(
                "patterns.0.tracks.0.steps.0".to_owned(),
                "ratchet 12 outside 1..=8"
            )
        );
    }

    #[test]
    fn rejects_what_the_engine_cannot_load() {
        let text = Project::factory().to_json();
        let past_the_bank = format!(r#""id":{MAX_PATTERNS},"name":"P1""#);
        for (from, to) in [
            (r#""tempo":122"#, r#""tempo":1000"#),
            (r#""id":0,"name":"P1""#, past_the_bank.as_str()),
            (r#""length":16"#, r#""length":65"#),
            (r#""8":{"#, r#""8":{"nope":1,"#),
            (r#""module":"confu.drums""#, r#""module":"confu.nope""#),
            (r#""id":1,"#, r#""id":0,"#),
            (r#""kind":"drum""#, r#""kind":"flute""#),
        ] {
            assert!(text.contains(from), "{from}");
            let bad = text.replacen(from, to, 1);
            assert!(Project::from_json(&bad).is_err(), "{to} should fail");
        }
    }
}
