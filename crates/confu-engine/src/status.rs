//! What a host reports to its page after a block: transport, the
//! engine's counters and the host's (G3), the load (B10) and the output
//! peak since the last report. The page passes it on to the interface.
//!
//! Little-endian, and like the hello ([`crate::hello`]) it only ever
//! grows at the end, so every page reads every engine's status:
//!
//! | offset | field                                                |
//! | ------ | ---------------------------------------------------- |
//! | 0      | `u16` length of the status in bytes (2156 now)       |
//! | 2      | `u16` flags: bit 0 playing, bit 1 counting in, bits  |
//! |        | 2–3 the overload step (0 full, 2 draft)              |
//! | 4      | `u32` guard trips                                    |
//! | 8      | `u64` frames rendered                                |
//! | 16     | `f64` position in ticks                              |
//! | 24     | `u64` late events                                    |
//! | 32     | `u64` dropped events                                 |
//! | 40     | `u64` dropped MIDI                                   |
//! | 48     | `u64` lost MIDI                                      |
//! | 56     | `f32` × 2 output peak, left and right                |
//! | 64     | `f32` load meter: 1.0 spends the whole period        |
//! | 68     | `f32` the longest block so far, as a share of it     |
//! | 72     | `u64` device underruns reported                      |
//! | 80     | `u64` frames the device played without audio         |
//! | 88     | `u64` timer errors: readings no block can have taken |
//! | 96     | `u16` sequencers reported, at most [`PLAYHEADS`]     |
//! | 98     | `u16` zero                                           |
//! | 100    | [`PLAYHEADS`] × `u16` slot, `u8` pattern, `u8` step: |
//! |        | where each sequencer is, in slot order; the rest 0   |
//! | 356    | [`PLAYHEADS`] × `u16` hits: each one's count, in the |
//! |        | playheads' order, of the hits it has played          |
//! | 484    | `f32` the whole callback's load meter, as at 64      |
//! | 488    | `f32` the longest callback so far, as a share of it  |
//! | 492    | `u64` callbacks that took their whole budget or more |
//! | 500    | `f32` the steady load: the render's mean over ~2 s   |
//! | 504    | `u16` channels reported, at most [`LEVELS`]          |
//! | 506    | `u8` clips of the output, as a channel's; `u8` zero  |
//! | 508    | [`LEVELS`] × `u16` slot, `u8` channel, `u8` clips,   |
//! |        | `f32` peak: how loud each mixer channel and return   |
//! |        | was since the last report; the rest 0                |
//! | 764    | `u16` gains reported, at most [`GAINS`]; `u16` zero  |
//! | 768    | [`GAINS`] × `u16` slot, `u16` zero, `f32` gain: what |
//! |        | turns the sound down now, and to what; the rest 0    |
//! | 1024   | `u16` slot of the module watched; `u16` its bands,   |
//! |        | [`SPECTRUM_BANDS`], or 0 when none is                |
//! | 1028   | [`SPECTRUM_BANDS`] × `u8` how loud it is now, from   |
//! |        | 20 Hz to 20 kHz, in half decibels over [`FLOOR_DB`]  |
//! | 1092   | `u16` loudness readings, 3, or 0 while none is       |
//! |        | measured; `u16` zero                                 |
//! | 1096   | 3 × `f32` the program's loudness in LUFS: the last   |
//! |        | 400 ms, the last 3 s, and since the transport began  |
//! | 1108   | `u16` slot of the module the screen shows; `u16` its |
//! |        | picture: 0 none, 1 a waveform, 2 a spectrum          |
//! | 1112   | `f32` its RMS over about a tenth of a second         |
//! | 1116   | the picture: [`SCOPE_COLUMNS`] × 2 × `i8`, each      |
//! |        | column's lowest and highest sample in 127ths, or     |
//! |        | [`SPECTRUM_BANDS`] × `u8` as at 1028; the rest 0     |
//! | 1436   | `u16` notes heard ([`Heard`]), at most [`HEARD`];    |
//! |        | `u16` 1 while the engine listens, or has some left   |
//! | 1440   | `u16` slot of the instrument heard; `u16` zero       |
//! | 1444   | [`HEARD`] × `u8` pattern, `u8` step, `u8` 1 when the |
//! |        | engine made it, `u8` zero, `u32` step count, `f32`   |
//! |        | time, pitch, velocity, length; the rest 0            |
//! | 1828   | `u16` number of the newest trip told, 0 none         |
//! |        | ([`crate::trip`]); `u16` its slot                    |
//! | 1832   | `u16` params, at most [`trip::PARAMS`]; `u16` zero   |
//! | 1836   | [`trip::PARAMS`] × `f32` its params that last played |
//! |        | clean, in the module's order; the rest 0             |
//!
//! The load at 64 holds a spike for seconds; the steady load at 500 is
//! what playing costs. Both time the engine's render alone; the callback's around
//! everything the host does in one (edits, staging, collecting the output,
//! the status), so the gap between the two is the host's own cost.
//!
//! A channel's peak is after its fader. One that has been silent since the
//! last report and has never clipped is left out. Clips count reports that
//! reached full scale, from 1 again after 255, as a page may skip a report:
//! a count that changed is a new clip, and 0 is none since it was built.
//!
//! `tests/protocol/status.hex` pins it for the page's decoder.

use confu_dsp::display::{FLOOR_DB, SCOPE_COLUMNS, SPECTRUM_BANDS};
pub use confu_dsp::loudness::SILENCE_LUFS;

use crate::Step;
use crate::counters::Counters;
use crate::trip::{self, Trip};

/// Bytes in this version of the status.
pub const LEN: usize = TRIP_AT + trip::LEN;

/// Sequencers the status reports at most: past them, the rest of a song's
/// tracks go unreported.
pub const PLAYHEADS: usize = 64;

/// Channels the status reports at most: sixteen of a mixer, its eight
/// returns and four groups fit.
pub const LEVELS: usize = 32;

/// Modules turning the sound down the status reports at most.
pub const GAINS: usize = 32;

/// Where the playheads start, and the bytes of each.
const HEADS_AT: usize = 100;
const HEAD_LEN: usize = 4;

/// Where the playheads' hit counts start, two bytes each.
const HITS_AT: usize = HEADS_AT + PLAYHEADS * HEAD_LEN;

/// Where the whole callback's timing starts.
const CALLBACK_AT: usize = HITS_AT + PLAYHEADS * 2;

/// Where the steady load is.
const STEADY_AT: usize = CALLBACK_AT + 16;

/// Where the count of levels, the output's clips and the levels are, and
/// the bytes of each level.
const COUNT_AT: usize = STEADY_AT + 4;
const LEVELS_AT: usize = COUNT_AT + 4;
const LEVEL_LEN: usize = 8;

/// Where the count of gains and the gains are, and the bytes of each.
const GAIN_COUNT_AT: usize = LEVELS_AT + LEVELS * LEVEL_LEN;
const GAINS_AT: usize = GAIN_COUNT_AT + 4;
const GAIN_LEN: usize = 8;

/// Where the watched module's bands are, its slot and their count first.
const BANDS_AT: usize = GAINS_AT + GAINS * GAIN_LEN;

/// Where the program's loudness is, the count of its readings first.
const LOUDNESS_AT: usize = BANDS_AT + 4 + SPECTRUM_BANDS;

/// Where what the screen shows is: its slot, kind and RMS, then the picture.
const SIGHT_AT: usize = LOUDNESS_AT + 16;

/// Most notes heard that one status reports: 480 a second at the host's 30
/// reports, over the 360 of six notes repeated in 1/32 triplets at 300 BPM.
pub const HEARD: usize = 16;

/// Where the notes heard are: their count, whether the engine listens and
/// its slot, then the notes, and the bytes of each.
const HEARD_AT: usize = SIGHT_AT + 8 + SCOPE_COLUMNS * 2;
const HEARD_LEN: usize = 24;

/// Where the trip told is.
const TRIP_AT: usize = HEARD_AT + 8 + HEARD * HEARD_LEN;

/// Flag: the transport is playing.
pub const PLAYING: u16 = 1;

/// Flag: the metronome is counting in.
pub const COUNTING_IN: u16 = 2;

/// Where the overload step sits in the flags, two bits wide.
const STEP_SHIFT: u16 = 2;

/// Flag: the host should ease what nobody hears (B10).
pub const EASED: u16 = 1 << 4;

/// Flag: the instrument could not keep time and takes a break, silent and
/// stopped, until the player picks how to go on (B10).
pub const RESTING: u16 = 1 << 5;

/// `step` as a number: 0 full, 2 draft.
#[must_use]
pub fn step_number(step: Step) -> u32 {
    match step {
        Step::Full => 0,
        Step::Draft => 2,
    }
}

/// The flags' bits for `step`.
#[must_use]
pub fn step_flags(step: Step) -> u16 {
    (step_number(step) as u16) << STEP_SHIFT
}

/// A note a player was heard to play, against the steps of its sequencer
/// ([`crate::Engine::hear`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Heard {
    /// The pattern the sequencer played.
    pub pattern: u8,
    /// The step of it the note belongs to.
    pub step: u8,
    /// Note repeat or an arpeggio made it, on the engine's clock.
    pub made: bool,
    /// No note of its own: a key still held passed over this step, so the
    /// step gives up what it played before. Only the place, the pitch and
    /// who made the note count.
    pub passed: bool,
    /// Played while the song stood: it is on no step of a pattern. Its
    /// count and time are in sixteenths at the tempo it was played, from
    /// when the engine began, so only what lies between two such notes
    /// tells anything.
    pub free: bool,
    /// The step counted from tick zero, which tells laps apart.
    pub count: u32,
    /// When it started, in steps from where the step plays.
    pub time: f32,
    /// Pitch in octaves, as the host plays it.
    pub pitch: f32,
    /// Velocity 0–1.
    pub velocity: f32,
    /// How long it sounded, in steps.
    pub length: f32,
}

/// The notes heard since the last report.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HeardNotes {
    /// Which time it was told to listen, from 1, while it listens or still
    /// has notes to hand out; else 0. What it heard before the newest time
    /// bears an older number.
    pub ear: u16,
    /// The slot of the instrument it listens to.
    pub slot: u16,
    /// The notes, as many as fit; the rest come with the next report.
    pub notes: Few<Heard, HEARD>,
}

/// Where a sequencer is: the pattern it plays and that pattern's step
/// under the playhead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Playhead {
    /// The sequencer's slot.
    pub slot: u16,
    /// The pattern it plays.
    pub pattern: u8,
    /// The step of the pattern it is on.
    pub step: u8,
    /// The hits it has played since it was built, wrapping (the
    /// module's `hits`).
    pub hits: u16,
}

/// How loud one channel of a module was: a mixer's strip, or a return.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Level {
    /// The module's slot.
    pub slot: u16,
    /// The channel of the module (its `channel_meter`).
    pub channel: u8,
    /// The reports that reached full scale ([`next_clip`]).
    pub clips: u8,
    /// The larger side's peak after the fader, since the last report.
    pub peak: f32,
}

/// How far a compressor, a limiter or a ducker turns the sound down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gain {
    /// The module's slot.
    pub slot: u16,
    /// What it multiplies the sound by (its `display_gain`), under 1.
    pub gain: f32,
}

/// The count of clips after one more: from 1 again after 255, so 0 is
/// always none.
#[must_use]
pub fn next_clip(clips: u8) -> u8 {
    clips.checked_add(1).unwrap_or(1)
}

/// The sequencers' playheads, in slot order, as many as fit.
pub type Playheads = Few<Playhead, PLAYHEADS>;

/// The channels' levels, in the order of slots, then channels, as many as
/// fit.
pub type Levels = Few<Level, LEVELS>;

/// What turns the sound down now, in slot order, as many as fit.
pub type Gains = Few<Gain, GAINS>;

/// Up to `N` entries, kept in place: the audio thread fills it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Few<T, const N: usize> {
    len: usize,
    entries: [T; N],
}

impl<T: Copy + Default, const N: usize> Default for Few<T, N> {
    fn default() -> Self {
        Self {
            len: 0,
            entries: [T::default(); N],
        }
    }
}

impl<T: Copy, const N: usize> Few<T, N> {
    /// Forgets them all.
    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// Adds `entry` after the others; `false` when there is no room.
    pub fn push(&mut self, entry: T) -> bool {
        let Some(at) = self.entries.get_mut(self.len) else {
            return false;
        };
        *at = entry;
        self.len += 1;
        true
    }

    /// The entries reported.
    #[must_use]
    pub fn as_slice(&self) -> &[T] {
        &self.entries[..self.len]
    }
}

impl Playheads {
    /// The playhead of the sequencer in `slot`, if it reported one.
    #[must_use]
    pub fn of(&self, slot: u16) -> Option<Playhead> {
        self.as_slice().iter().copied().find(|h| h.slot == slot)
    }
}

impl Gains {
    /// What the module in `slot` multiplies the sound by: 1 at rest.
    #[must_use]
    pub fn of(&self, slot: u16) -> f32 {
        let at = self.as_slice().iter().find(|g| g.slot == slot);
        at.map_or(1.0, |g| g.gain)
    }
}

/// How loud the watched module is, band by band.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bands {
    /// Its slot.
    pub slot: u16,
    /// Half decibels over [`FLOOR_DB`].
    levels: [u8; SPECTRUM_BANDS],
}

impl Bands {
    /// The bands of the module in `slot`, from decibels.
    #[must_use]
    pub fn new(slot: u16, db: &[f32; SPECTRUM_BANDS]) -> Self {
        let levels = halves(db);
        Self { slot, levels }
    }

    /// Each band in decibels, the lowest first.
    pub fn db(&self) -> impl Iterator<Item = f32> + '_ {
        (self.levels.iter()).map(|&level| decibels(level))
    }
}

/// Decibels as half decibels over the floor.
fn halves(db: &[f32; SPECTRUM_BANDS]) -> [u8; SPECTRUM_BANDS] {
    // A cast to a byte stops at its ends.
    db.map(|db| ((db - FLOOR_DB) * 2.0 + 0.5) as u8)
}

/// Half decibels over the floor as decibels.
fn decibels(half: u8) -> f32 {
    FLOOR_DB + f32::from(half) / 2.0
}

/// What the screen draws of a module.
#[derive(Clone, Copy, Debug, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "made where nothing allocates, one a status"
)]
pub enum Picture {
    /// Its waveform: each column's lowest and highest sample, in 127ths.
    Wave([i8; SCOPE_COLUMNS * 2]),
    /// How loud it is, band by band, in half decibels over [`FLOOR_DB`].
    Bands([u8; SPECTRUM_BANDS]),
}

impl Picture {
    /// A waveform, from each column's lowest and highest sample.
    #[must_use]
    pub fn wave(columns: &[f32; SCOPE_COLUMNS * 2]) -> Self {
        // A cast to a byte stops at its ends.
        Self::Wave(columns.map(|x| (x.clamp(-1.0, 1.0) * 127.0) as i8))
    }

    /// A spectrum, from decibels.
    #[must_use]
    pub fn bands(db: &[f32; SPECTRUM_BANDS]) -> Self {
        Self::Bands(halves(db))
    }

    /// Each column's lowest and highest sample; none of a spectrum.
    pub fn columns(&self) -> impl Iterator<Item = [f32; 2]> + '_ {
        let wave: &[i8] = match self {
            Self::Wave(wave) => wave,
            Self::Bands(_) => &[],
        };
        (wave.chunks_exact(2)).map(|c| [f32::from(c[0]) / 127.0, f32::from(c[1]) / 127.0])
    }

    /// Each band in decibels, the lowest first; none of a waveform.
    pub fn db(&self) -> impl Iterator<Item = f32> + '_ {
        let bands: &[u8] = match self {
            Self::Wave(_) => &[],
            Self::Bands(bands) => bands,
        };
        bands.iter().map(|&half| decibels(half))
    }
}

/// The module the screen shows, as it sounds now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    /// Its slot.
    pub slot: u16,
    /// Its level over about a tenth of a second.
    pub rms: f32,
    /// What is drawn of it.
    pub picture: Picture,
}

/// How loud the program is, in LUFS (EBU R 128); silence reads
/// [`SILENCE_LUFS`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loudness {
    /// Over the last 400 ms.
    pub momentary: f32,
    /// Over the last 3 s.
    pub short_term: f32,
    /// Since the transport started, its quiet parts left out.
    pub integrated: f32,
}

/// One report from the host.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status {
    /// [`PLAYING`], [`COUNTING_IN`], [`EASED`], [`RESTING`] and
    /// [`step_flags`].
    pub flags: u16,
    /// The engine's counts; `frames` is the frame after the last rendered.
    pub counters: Counters,
    /// Position in ticks.
    pub ticks: f64,
    /// The largest output sample, left and right, since the last report.
    pub peak: [f32; 2],
    /// The load meter (B10).
    pub load: f32,
    /// The longest block timed so far, as a share of its budget.
    pub worst: f32,
    /// Device underruns the host reported.
    pub xruns: u64,
    /// Frames the device played without the engine's audio.
    pub dropped_frames: u64,
    /// Readings left out of the load as timer errors.
    pub timer_errors: u64,
    /// Where the sequencers are.
    pub playheads: Playheads,
    /// The whole callback's load meter, as [`Status::load`] is the render's.
    pub callback_load: f32,
    /// The longest callback timed so far, as a share of its budget.
    pub callback_worst: f32,
    /// Callbacks that took their whole budget or more.
    pub callback_over: u64,
    /// The steady load: the render's mean over about 2 s, which a spike
    /// barely moves.
    pub steady: f32,
    /// The output's clips, counted as a channel's.
    pub clips: u8,
    /// How loud the mixer channels and the returns were.
    pub levels: Levels,
    /// What turns the sound down now.
    pub gains: Gains,
    /// The spectrum of the module the page watches.
    pub bands: Option<Bands>,
    /// The program's loudness, while the page has it measured.
    pub loudness: Option<Loudness>,
    /// What the screen shows of a module, while the page has it watched.
    pub sight: Option<Sight>,
    /// What the player was heard to play, while the page records.
    pub heard: HeardNotes,
    /// The last slot the guard silenced, as told so far.
    pub trip: Trip,
}

impl Status {
    /// The overload step it reports.
    #[must_use]
    pub fn step(&self) -> Step {
        match (self.flags >> STEP_SHIFT) & 3 {
            2 => Step::Draft,
            _ => Step::Full,
        }
    }

    /// Whether the host eases what nobody hears.
    #[must_use]
    pub fn eased(&self) -> bool {
        self.flags & EASED != 0
    }

    /// Whether the instrument stopped for a break.
    #[must_use]
    pub fn resting(&self) -> bool {
        self.flags & RESTING != 0
    }

    /// Whether the engine is short of time: near its limit, or easing off
    /// though the player did not pick the light sound.
    #[must_use]
    pub fn strained(&self) -> bool {
        self.load >= crate::load::HIGH || (self.eased() && self.step() == Step::Full)
    }

    /// The status as bytes.
    #[must_use]
    pub fn encode(&self) -> [u8; LEN] {
        let c = &self.counters;
        let mut b = [0; LEN];
        let mut put = |at: usize, bytes: &[u8]| b[at..at + bytes.len()].copy_from_slice(bytes);
        put(0, &(LEN as u16).to_le_bytes());
        put(2, &self.flags.to_le_bytes());
        put(4, &c.trips.to_le_bytes());
        put(8, &c.frames.to_le_bytes());
        put(16, &self.ticks.to_le_bytes());
        put(24, &c.late_events.to_le_bytes());
        put(32, &c.dropped_events.to_le_bytes());
        put(40, &c.dropped_midi.to_le_bytes());
        put(48, &c.lost_midi.to_le_bytes());
        put(56, &self.peak[0].to_le_bytes());
        put(60, &self.peak[1].to_le_bytes());
        put(64, &self.load.to_le_bytes());
        put(68, &self.worst.to_le_bytes());
        put(72, &self.xruns.to_le_bytes());
        put(80, &self.dropped_frames.to_le_bytes());
        put(88, &self.timer_errors.to_le_bytes());
        let heads = self.playheads.as_slice();
        put(96, &(heads.len() as u16).to_le_bytes());
        for (i, head) in heads.iter().enumerate() {
            let at = HEADS_AT + i * HEAD_LEN;
            put(at, &head.slot.to_le_bytes());
            put(at + 2, &[head.pattern, head.step]);
            put(HITS_AT + i * 2, &head.hits.to_le_bytes());
        }
        put(CALLBACK_AT, &self.callback_load.to_le_bytes());
        put(CALLBACK_AT + 4, &self.callback_worst.to_le_bytes());
        put(CALLBACK_AT + 8, &self.callback_over.to_le_bytes());
        put(STEADY_AT, &self.steady.to_le_bytes());
        put(
            COUNT_AT,
            &(self.levels.as_slice().len() as u16).to_le_bytes(),
        );
        put(COUNT_AT + 2, &[self.clips]);
        for (i, level) in self.levels.as_slice().iter().enumerate() {
            let at = LEVELS_AT + i * LEVEL_LEN;
            put(at, &level.slot.to_le_bytes());
            put(at + 2, &[level.channel, level.clips]);
            put(at + 4, &level.peak.to_le_bytes());
        }
        let gains = self.gains.as_slice();
        put(GAIN_COUNT_AT, &(gains.len() as u16).to_le_bytes());
        for (i, at) in gains.iter().enumerate() {
            let to = GAINS_AT + i * GAIN_LEN;
            put(to, &at.slot.to_le_bytes());
            put(to + 4, &at.gain.to_le_bytes());
        }
        if let Some(bands) = &self.bands {
            put(BANDS_AT, &bands.slot.to_le_bytes());
            put(BANDS_AT + 2, &(SPECTRUM_BANDS as u16).to_le_bytes());
            put(BANDS_AT + 4, &bands.levels);
        }
        if let Some(l) = &self.loudness {
            put(LOUDNESS_AT, &3u16.to_le_bytes());
            for (i, lufs) in [l.momentary, l.short_term, l.integrated].iter().enumerate() {
                put(LOUDNESS_AT + 4 + i * 4, &lufs.to_le_bytes());
            }
        }
        if let Some(sight) = &self.sight {
            put(SIGHT_AT, &sight.slot.to_le_bytes());
            put(SIGHT_AT + 4, &sight.rms.to_le_bytes());
            match &sight.picture {
                Picture::Wave(wave) => {
                    put(SIGHT_AT + 2, &1u16.to_le_bytes());
                    put(SIGHT_AT + 8, &wave.map(|x| x as u8));
                }
                Picture::Bands(bands) => {
                    put(SIGHT_AT + 2, &2u16.to_le_bytes());
                    put(SIGHT_AT + 8, bands);
                }
            }
        }
        let heard = self.heard.notes.as_slice();
        put(HEARD_AT, &(heard.len() as u16).to_le_bytes());
        put(HEARD_AT + 2, &self.heard.ear.to_le_bytes());
        put(HEARD_AT + 4, &self.heard.slot.to_le_bytes());
        for (i, note) in heard.iter().enumerate() {
            let at = HEARD_AT + 8 + i * HEARD_LEN;
            let how = u8::from(note.made) | u8::from(note.passed) << 1 | u8::from(note.free) << 2;
            put(at, &[note.pattern, note.step, how]);
            put(at + 4, &note.count.to_le_bytes());
            let values = [note.time, note.pitch, note.velocity, note.length];
            for (k, value) in values.iter().enumerate() {
                put(at + 8 + k * 4, &value.to_le_bytes());
            }
        }
        self.trip.encode(|at, bytes| put(TRIP_AT + at, bytes));
        b
    }

    /// Reads a status of this version or a later, longer one.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let b = bytes.get(..LEN)?;
        let len = usize::from(u16::from_le_bytes([b[0], b[1]]));
        if !(LEN..=bytes.len()).contains(&len) {
            return None;
        }
        let u32_at = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        let u64_at = |at: usize| u64::from(u32_at(at)) | u64::from(u32_at(at + 4)) << 32;
        let f32_at = |at: usize| f32::from_bits(u32_at(at));
        let mut playheads = Playheads::default();
        let count = usize::from(u16::from_le_bytes([b[96], b[97]]));
        for i in 0..count.min(PLAYHEADS) {
            let at = HEADS_AT + i * HEAD_LEN;
            let hits = HITS_AT + i * 2;
            playheads.push(Playhead {
                slot: u16::from_le_bytes([b[at], b[at + 1]]),
                pattern: b[at + 2],
                step: b[at + 3],
                hits: u16::from_le_bytes([b[hits], b[hits + 1]]),
            });
        }
        let mut levels = Levels::default();
        let count = usize::from(u16::from_le_bytes([b[COUNT_AT], b[COUNT_AT + 1]]));
        for i in 0..count.min(LEVELS) {
            let at = LEVELS_AT + i * LEVEL_LEN;
            levels.push(Level {
                slot: u16::from_le_bytes([b[at], b[at + 1]]),
                channel: b[at + 2],
                clips: b[at + 3],
                peak: f32_at(at + 4),
            });
        }
        let mut gains = Gains::default();
        let count = usize::from(u16::from_le_bytes([b[GAIN_COUNT_AT], b[GAIN_COUNT_AT + 1]]));
        for i in 0..count.min(GAINS) {
            let at = GAINS_AT + i * GAIN_LEN;
            gains.push(Gain {
                slot: u16::from_le_bytes([b[at], b[at + 1]]),
                gain: f32_at(at + 4),
            });
        }
        let bands = (b[BANDS_AT + 2] != 0).then(|| Bands {
            slot: u16::from_le_bytes([b[BANDS_AT], b[BANDS_AT + 1]]),
            levels: core::array::from_fn(|i| b[BANDS_AT + 4 + i]),
        });
        let loudness = (b[LOUDNESS_AT] != 0).then(|| Loudness {
            momentary: f32_at(LOUDNESS_AT + 4),
            short_term: f32_at(LOUDNESS_AT + 8),
            integrated: f32_at(LOUDNESS_AT + 12),
        });
        let picture = match b[SIGHT_AT + 2] {
            1 => Some(Picture::Wave(core::array::from_fn(|i| {
                b[SIGHT_AT + 8 + i] as i8
            }))),
            2 => Some(Picture::Bands(core::array::from_fn(|i| {
                b[SIGHT_AT + 8 + i]
            }))),
            _ => None,
        };
        let sight = picture.map(|picture| Sight {
            slot: u16::from_le_bytes([b[SIGHT_AT], b[SIGHT_AT + 1]]),
            rms: f32_at(SIGHT_AT + 4),
            picture,
        });
        let mut heard = HeardNotes {
            ear: u16::from_le_bytes([b[HEARD_AT + 2], b[HEARD_AT + 3]]),
            slot: u16::from_le_bytes([b[HEARD_AT + 4], b[HEARD_AT + 5]]),
            ..HeardNotes::default()
        };
        let count = usize::from(u16::from_le_bytes([b[HEARD_AT], b[HEARD_AT + 1]]));
        for i in 0..count.min(HEARD) {
            let at = HEARD_AT + 8 + i * HEARD_LEN;
            heard.notes.push(Heard {
                pattern: b[at],
                step: b[at + 1],
                made: b[at + 2] & 1 != 0,
                passed: b[at + 2] & 2 != 0,
                free: b[at + 2] & 4 != 0,
                count: u32_at(at + 4),
                time: f32_at(at + 8),
                pitch: f32_at(at + 12),
                velocity: f32_at(at + 16),
                length: f32_at(at + 20),
            });
        }
        Some(Self {
            flags: u16::from_le_bytes([b[2], b[3]]),
            counters: Counters {
                frames: u64_at(8),
                late_events: u64_at(24),
                dropped_events: u64_at(32),
                dropped_midi: u64_at(40),
                lost_midi: u64_at(48),
                trips: u32_at(4),
            },
            ticks: f64::from_bits(u64_at(16)),
            peak: [f32_at(56), f32_at(60)],
            load: f32_at(64),
            worst: f32_at(68),
            xruns: u64_at(72),
            dropped_frames: u64_at(80),
            timer_errors: u64_at(88),
            playheads,
            callback_load: f32_at(CALLBACK_AT),
            callback_worst: f32_at(CALLBACK_AT + 4),
            callback_over: u64_at(CALLBACK_AT + 8),
            steady: f32_at(STEADY_AT),
            clips: b[COUNT_AT + 2],
            levels,
            gains,
            bands,
            loudness,
            sight,
            heard,
            trip: Trip::decode(&b[TRIP_AT..]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The status pinned by `tests/protocol/status.hex`.
    pub(crate) fn pinned() -> Status {
        Status {
            flags: PLAYING | step_flags(Step::Draft),
            counters: Counters {
                frames: 0x0102_0304_0506_0708,
                late_events: 2,
                dropped_events: 3,
                dropped_midi: 4,
                lost_midi: 5,
                trips: 6,
            },
            ticks: 1920.5,
            peak: [0.5, -0.0],
            load: 0.75,
            worst: 1.25,
            xruns: 7,
            dropped_frames: 8,
            timer_errors: 9,
            playheads: heads(&[(3, 1, 5, 0x0201), (9, 0, 63, 0xfffe)]),
            callback_load: 0.5,
            callback_worst: 1.5,
            callback_over: 10,
            steady: 0.25,
            clips: 2,
            levels: levels(&[(5, 3, 0, 0.5), (7, 1, 255, 1.5)]),
            gains: gains(&[(4, 0.5), (0x0102, 0.25)]),
            // Under the floor, on it, and up by 1.5 dB a band.
            bands: Some(Bands::new(
                0x0304,
                &core::array::from_fn(|i| i as f32 * 1.5 - 97.5),
            )),
            loudness: Some(Loudness {
                momentary: -9.5,
                short_term: -12.25,
                integrated: -14.0,
            }),
            // A ramp, its lowest under its highest, out of range at the end.
            sight: Some(Sight {
                slot: 0x0506,
                rms: 0.125,
                picture: Picture::wave(&core::array::from_fn(|i| i as f32 / 300.0 - 0.5)),
            }),
            heard: HeardNotes {
                ear: 0x0201,
                slot: 0x0708,
                notes: notes(2),
            },
            trip: Trip::new(0x0301, 0x0405, &[0.5, -2.0]),
        }
    }

    fn notes(count: u8) -> Few<Heard, HEARD> {
        let mut notes = Few::default();
        for i in 0..count {
            assert!(notes.push(Heard {
                pattern: i,
                step: 63 - i,
                made: i % 2 == 1,
                passed: i % 3 == 1,
                free: i % 2 == 0,
                count: 0x0001_0203 + u32::from(i),
                time: -0.25,
                pitch: f32::from(i) / 12.0,
                velocity: 0.75,
                length: 1.5,
            }));
        }
        notes
    }

    #[test]
    fn the_notes_heard_keep_to_their_room() {
        let mut full = notes(HEARD as u8);
        assert!(!full.push(Heard::default()), "full");
        let status = Status {
            heard: HeardNotes {
                notes: full,
                ..HeardNotes::default()
            },
            ..Status::default()
        };
        // A count past the room reads as many as fit.
        let mut bytes = status.encode();
        bytes[HEARD_AT] = 0xff;
        assert_eq!(Status::decode(&bytes), Some(status));
    }

    fn gains(list: &[(u16, f32)]) -> Gains {
        let mut gains = Gains::default();
        for &(slot, gain) in list {
            assert!(gains.push(Gain { slot, gain }));
        }
        gains
    }

    fn levels(list: &[(u16, u8, u8, f32)]) -> Levels {
        let mut levels = Levels::default();
        for &(slot, channel, clips, peak) in list {
            assert!(levels.push(Level {
                slot,
                channel,
                clips,
                peak,
            }));
        }
        levels
    }

    fn heads(list: &[(u16, u8, u8, u16)]) -> Playheads {
        let mut heads = Playheads::default();
        for &(slot, pattern, step, hits) in list {
            assert!(heads.push(Playhead {
                slot,
                pattern,
                step,
                hits,
            }));
        }
        heads
    }

    fn fixture() -> Vec<u8> {
        let text = include_str!("../../../tests/protocol/status.hex").trim();
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn the_status_matches_the_shared_fixture() {
        assert_eq!(pinned().encode().as_slice(), fixture());
        assert_eq!(Status::decode(&fixture()), Some(pinned()));
        assert_eq!(fixture()[2], 0b1001, "playing, at draft");
        assert_eq!(pinned().step(), Step::Draft);
        assert_eq!(
            pinned().playheads.of(9),
            Some(Playhead {
                slot: 9,
                pattern: 0,
                step: 63,
                hits: 0xfffe,
            })
        );
        assert_eq!(pinned().playheads.of(4), None);
    }

    #[test]
    fn the_playheads_keep_to_their_room() {
        let mut heads = Playheads::default();
        for slot in 0..PLAYHEADS as u16 {
            assert!(heads.push(Playhead {
                slot,
                ..Playhead::default()
            }));
        }
        assert!(!heads.push(Playhead::default()), "full");
        let status = Status {
            playheads: heads,
            ..Status::default()
        };
        assert_eq!(Status::decode(&status.encode()), Some(status));
        // A count past the room reads as many as fit.
        let mut bytes = status.encode();
        bytes[96] = 0xff;
        assert_eq!(Status::decode(&bytes), Some(status));
        heads.clear();
        assert!(heads.as_slice().is_empty());
    }

    #[test]
    fn the_levels_keep_to_their_room_and_a_clip_is_never_none() {
        let mut full = Levels::default();
        for channel in 0..LEVELS as u8 {
            assert!(full.push(Level {
                channel,
                ..Level::default()
            }));
        }
        assert!(!full.push(Level::default()), "full");
        let status = Status {
            levels: full,
            ..Status::default()
        };
        // A count past the room reads as many as fit.
        let mut bytes = status.encode();
        bytes[COUNT_AT] = 0xff;
        assert_eq!(Status::decode(&bytes), Some(status));
        assert_eq!([0, 1, 254, 255].map(next_clip), [1, 2, 255, 1]);
    }

    #[test]
    fn the_gains_keep_to_their_room_and_one_not_reported_is_at_rest() {
        let mut full = Gains::default();
        for slot in 0..GAINS as u16 {
            assert!(full.push(Gain { slot, gain: 0.5 }));
        }
        assert!(!full.push(Gain::default()), "full");
        let status = Status {
            gains: full,
            ..Status::default()
        };
        // A count past the room reads as many as fit.
        let mut bytes = status.encode();
        bytes[GAIN_COUNT_AT] = 0xff;
        assert_eq!(Status::decode(&bytes), Some(status));
        assert_eq!([0, 31, 32].map(|slot| full.of(slot)), [0.5, 0.5, 1.0]);
    }

    #[test]
    fn a_later_longer_status_still_reads_and_a_short_one_does_not() {
        let len = |bytes: &mut Vec<u8>, len: usize| {
            bytes[..2].copy_from_slice(&u16::try_from(len).unwrap().to_le_bytes());
        };
        let mut longer = fixture();
        len(&mut longer, LEN + 8);
        longer.extend([0xee; 8]);
        assert_eq!(Status::decode(&longer), Some(pinned()));
        // A length past the bytes, or short of this version, is refused.
        assert_eq!(Status::decode(&longer[..LEN]), None);
        let mut short = fixture();
        len(&mut short, LEN - 4);
        assert_eq!(Status::decode(&short), None);
        assert_eq!(Status::decode(&fixture()[..LEN - 1]), None);
    }
}
