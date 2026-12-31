//! The project document (format [`VERSION`]) and its JSON form.
//! Reading validates everything the engine and the commands rely on, and
//! names the offending path on failure.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::fmt;

use confu_json::Value;
use confu_json::few::{keyed, set_of};
use confu_modules::seq;
use confu_sdk::{ModuleDescriptor, ParamDescriptor, Signature};

use crate::automation::{self, Curves, Drawing, Every};
use crate::error::ProjectError;
use crate::key::KeySource;
use crate::layout::Slot;
use crate::modulators::{modulator_value, route_value};
use crate::pages::PAGE_STEPS;
use crate::scale::Scale;
use crate::topology::{Block, BlockId, Group, MISSING, Return, Topology, Voice};
use crate::tuning::Tuning;
use crate::write;

/// Current document version. v16 leaves the eight-band EQ's inner bands
/// (2, 4, 5 and 7) off; v17 turns the two fixed returns into return
/// channels A–H that each hold one pedal; v18 makes the document a project
/// of songs and a pattern bank; v19 gives tracks a MIDI channel and an audio
/// input and saves [`MIN_READER`]; v20 says what a pedal's key is; v21 lets
/// a track and a group swing, and a song swing on eighths, and gives songs
/// and rows their time signature; v22 makes a track's LFOs modulators with
/// routes, gives a track its stick and a song its scale, and holds sixteen
/// scenes and which sit on A and B; v23 lets a pattern automate the mixes'
/// Punch FX and FILL; v24 keeps a pattern's curves by block and param, in
/// the control's own unit, with holds and gaps; v25 lets a song's row give a
/// track its own pattern and draw curves over the whole section; v26 keeps
/// a bank of sounds cut from the song's recordings, and tracks whose notes
/// are pads; v27 keeps what a track rolls in a pattern; v28 tunes a track;
/// v29 keeps what the knobs of MIDI gear turn; v30 tunes the keys of a song
/// or a track to a scale file; v31 lets a pattern's curve go round each bar
/// or beat, and keeps one that is off; v32 tunes a track up to a whole key
/// off; see `migrate`.
pub const VERSION: u32 = 32;
/// The oldest format whose reader reads every save this build writes,
/// saved as `minReader` (C5). Older readers refuse a newer save unless its
/// `minReader` is theirs or older, so a change older readers would refuse
/// or misread raises it: a key always written, a retired key, a new
/// meaning. A key written only when used keeps it, and a save that uses
/// the key names its version instead. Never below 19, the first format
/// to save it.
pub const MIN_READER: u32 = 19;
/// The format whose readers know every kind of key.
const KEYED: u32 = 20;
/// The format whose readers know every level of swing, its grid, time
/// signatures and played hits.
const CLOCKED: u32 = 21;
/// The format whose readers know modulators, routes, the stick, a song's
/// scale, scenes past the eighth and which sit on A and B.
const MODULATED: u32 = 22;
/// The format whose readers know a pattern's curves.
const DRAWN: u32 = 24;
/// The format whose readers know what a song's section has of its own.
const SECTIONED: u32 = 25;
/// The format whose readers know the bank of sounds and kit tracks.
const BANKED: u32 = 26;
/// The format whose readers know what a track rolls.
const ROLLED: u32 = 27;
/// The format whose readers know a track's fine tuning, up to [`NEAR`].
const TUNED: u32 = 28;
/// The furthest its readers tune a track either way, in cents.
const NEAR: f64 = 50.0;
/// The format whose readers know the knobs of MIDI gear.
const LEARNED: u32 = 29;
/// The format whose readers know a tuning from a scale file.
const SCALED: u32 = 30;
/// The format whose readers know curves that go round and are off.
const ROUND: u32 = 31;
/// The format whose readers tune a track further than [`NEAR`].
const WIDE: u32 = 32;
/// Keys the format once used, by object: a later format never takes one
/// again, so no reader can mistake an old meaning for a new one. Only
/// ever added to.
pub const RETIRED: [(&str, &[&str]); 4] = [
    // v18 moved them into songs and patterns.
    // v26 keeps recordings, sounds and who plays them apart.
    ("project", &["tempo", "swing", "arrangement", "samples"]),
    ("track", &["length", "patterns", "automation"]),
    // v24 keeps every curve of a pattern in one place.
    ("sequence", &["lanes"]),
    ("pattern", &["mixes"]),
];
/// Logical audio inputs a song can name (B6): eight analog inputs, two
/// optical ports at 48 kHz and a digital pair fit. The host's device
/// setup says which device channel each one is.
pub const INPUTS: u8 = 32;
/// MIDI channels a track can claim: 1 to 16.
pub const MIDI_CHANNELS: u8 = 16;
/// Steps a sequence holds; a track plays the first [`Sequence::length`].
pub const STEPS: usize = seq::STEPS;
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
    /// The hits as they were played, ascending by time and then note, at
    /// most [`MAX_HITS`]. They play in place of the step's own note, chord,
    /// ratchet and gate. Since v21.
    pub hits: Vec<Hit>,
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
        if !s.hits.is_empty() {
            let hit = |h: &Hit| {
                Value::Array(vec![
                    num(h.time),
                    Value::Number(f64::from(h.note)),
                    num(h.velocity),
                    num(h.length),
                ])
            };
            f.push(("hits", Value::Array(s.hits.iter().map(hit).collect())));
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
            hits: Vec::new(),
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
        /// Semitone above C4 that selects the voice (0 kick … 4 clap); on a
        /// MIDI out, the key.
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
    /// Pads, each a sound of its own: a step's note is a pad, and note `n`
    /// plays `n` semitones above C4, as [`Region::pad`] and a drum's note do.
    Kit,
}

impl TrackKind {
    /// Pitch of note 0 in octaves relative to C4, and the notes a step may
    /// hold; none for a drum, whose steps have no note.
    pub fn notes(&self) -> Option<(f64, (f64, f64))> {
        match self {
            Self::Drum { .. } => None,
            Self::Melodic { root, .. } => {
                let midi = 60.0 + root * 12.0;
                Some((*root, (-midi, 127.0 - midi)))
            }
            Self::Kit => Some((0.0, (0.0, PADS as f64 - 1.0))),
        }
    }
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

/// A song: patterns in order, each played for some bars, at one tempo.
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    /// Identity.
    pub id: SongId,
    /// Display name, 1 to [`SONG_NAME`] characters.
    pub name: String,
    /// Beats per minute, within [`TEMPO_RANGE`].
    pub tempo: f64,
    /// Swing, `0..=1`, under every group's and track's own
    /// ([`Project::swing`]).
    pub swing: f64,
    /// What swing leans on.
    pub grid: SwingGrid,
    /// Its time signature, for every row without its own.
    pub signature: Signature,
    /// Its key and scale; `None` is chromatic on C ([`Project::scale`]).
    pub scale: Option<Scale>,
    /// Which pitch each key plays on every track without its own; `None` is
    /// equal temperament ([`Project::tuning`]).
    pub tuning: Option<Arc<Tuning>>,
    /// At most [`SONG_ROWS`]. Empty: the song loops the cued pattern.
    pub rows: Vec<Row>,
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

mod clock;
mod dress;
pub use clock::SwingGrid;
pub use cut::Place;
mod hits;
pub(crate) use hits::hits_in;
pub use hits::{HIT_LENGTH, HIT_TIME, Hit, MAX_HITS, TRACK_HITS};
mod knobs;
pub use knobs::{CONTROLLERS, Knob, Turned};
mod pads;
mod pattern;
pub use pattern::{FILL, Pattern, Sequence};
pub(crate) use pattern::{draw, drawable};
pub(crate) use read::no_curve;
mod section;
pub use section::{Row, SECTION_STEPS, SONG_FILLS, Span};
mod scenes;
pub use scenes::{End, SCENES, Scene};
mod cut;
mod sounds;
pub use sounds::{PADS, RECORDINGS, REGION_GAIN, REGION_TUNE, Region, SOUNDS, SampleRef, Sound};
mod track;
pub(crate) use track::check_fine;
pub use track::{FINE, Input, TRACK_COLOURS, Track, check_colour, check_midi_channel};

/// A project: songs, the pattern bank they arrange, and the one sound
/// every pattern plays through (tracks, routing, params, sounds, scenes).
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
    /// Each `< RECORDINGS`.
    pub(crate) recordings: BTreeMap<u32, SampleRef>,
    /// The bank, each `< SOUNDS`.
    pub(crate) sounds: BTreeMap<u32, Sound>,
    /// Sampler → the sound of the bank it plays.
    pub(crate) samplers: BTreeMap<BlockId, u32>,
    /// What each knob of MIDI gear turns.
    pub(crate) knobs: BTreeMap<Knob, Turned>,
    /// Exactly [`SCENES`] scenes.
    pub(crate) scenes: Vec<Scene>,
    /// The scenes on A and B, each `< SCENES`.
    pub(crate) ends: [usize; 2],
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

    /// The control `param` of `block`, for which a pattern can draw a curve.
    pub fn drawable(&self, block: BlockId, param: &str) -> Option<&'static ParamDescriptor> {
        pattern::drawable(&self.topology, block, param)
    }

    /// Whether the control `param` of `block` is `track`'s own: its
    /// instrument's, its pedals', its LFOs' or its channel's on the mixer.
    /// The rest are a mix's, as Punch FX are wherever they stand.
    pub fn owns(&self, track: &Track, block: BlockId, param: &str) -> bool {
        let topology = &self.topology;
        if block == topology.mixer {
            let channel = |p: &str| p.strip_prefix("ch")?.split_once('_')?.0.parse().ok();
            let voice = topology.voice(track.target);
            return voice.is_some_and(|v| channel(param) == Some(v.channel + 1));
        }
        let pedal = |b: &Block| b.id == block && b.module != "confu.punch";
        track.target == block
            || (topology.voice(track.target)).is_some_and(|v| v.effects.iter().any(pedal))
            || (topology.modulators.iter()).any(|m| m.block.id == block && m.track == track.seq)
    }

    /// The track whose loop the curve of `block`'s `param` runs over in
    /// `pattern`: the longest that [`Self::owns`] it, or of all for a mix.
    pub fn clock(&self, block: BlockId, param: &str, pattern: PatternId) -> Option<BlockId> {
        let track = |id| self.tracks.iter().find(|t| t.seq == id);
        let plays = |id| track(id).is_some_and(|t| self.owns(t, block, param));
        let pattern = self.pattern(pattern)?;
        pattern.longest(plays).or_else(|| pattern.clock())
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

    /// The scenes on A and B, by index: what the fader goes between.
    pub fn ends(&self) -> [usize; 2] {
        self.ends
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

    /// The first mixer channel no voice plays on: where a new voice goes.
    pub fn free_channel(&self) -> Option<usize> {
        (0..confu_modules::mixer::CHANNELS)
            .find(|c| self.topology.voices.iter().all(|v| v.channel != *c))
    }

    /// Block IDs that no block or track uses, smallest first: the IDs a new
    /// block or track may take. An ID freed by a removal is offered again,
    /// which is safe because a removal forgets everything stored under it.
    pub fn fresh_ids(&self) -> impl Iterator<Item = BlockId> + use<> {
        self.fresh_ids_from(0)
    }

    /// [`Self::fresh_ids`] from `first` on.
    pub fn fresh_ids_from(&self, first: BlockId) -> impl Iterator<Item = BlockId> + use<> {
        let blocks = self.topology.blocks().map(|block| block.id);
        let used = set_of(blocks.chain(self.tracks.iter().map(|track| track.seq)));
        (first..=BlockId::MAX).filter(move |id| !used.contains(id))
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
        let notes = track.kind.notes().map(|(_, notes)| notes);
        let plays = |n: i32| notes.is_some_and(|(low, high)| (low..=high).contains(&f64::from(n)));
        match s.note {
            Some(_) if notes.is_none() => return Err("a drum step has no note".to_owned()),
            Some(n) if !plays(n) => {
                return Err(format!("note {n} leaves the range of this track"));
            }
            _ => {}
        }
        if !s.chord.is_empty() {
            if notes.is_none() {
                return Err("a drum step has no chord".to_owned());
            }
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
                if !plays(note + c) {
                    return Err(format!("chord note {c} leaves the range of this track"));
                }
            }
        }
        s.check_hits(track)?;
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
                        let mut fields = vec![
                            ("strip", block(&group.strip)),
                            ("name", Value::from(group.name.as_str())),
                            ("effects", chain(&group.effects)),
                        ];
                        if group.swing != 0.0 {
                            fields.push(("swing", Value::Number(group.swing)));
                        }
                        write::object(fields)
                    })
                    .collect(),
            ),
        ));
    }
    if !topology.modulators.is_empty() {
        let list = topology.modulators.iter().map(modulator_value).collect();
        fields.push(("modulators", Value::Array(list)));
    }
    if !topology.routes.is_empty() {
        let list = topology.routes.iter().map(route_value).collect();
        fields.push(("routes", Value::Array(list)));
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
            && d.id != confu_modules::clubstrip::DESCRIPTOR.id
            && d.id != confu_modules::clubreturn::DESCRIPTOR.id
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

mod factory;
mod persistence;
mod read;
pub use read::Reader;

#[cfg(test)]
mod tests;
