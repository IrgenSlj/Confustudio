//! `confu.seq`: a step sequencer with [`PATTERNS`] patterns of 64 steps.
//!
//! Reads the transport and emits events on its event output: notes, and
//! per-step locks (param overrides for the receiving module, applied by the
//! engine on the exact sample).
//!
//! **Data.** `write_data(pattern * 64 + step, fields)`; each step has
//! [`FIELDS`] values. Writing a single step may give only the first few
//! fields (the rest take defaults); multi-step writes give all of them.
//!
//! | # | field         | meaning                                               |
//! | - | ------------- | ----------------------------------------------------- |
//! | 0 | `pitch`       | octaves relative to C4                                |
//! | 1 | `velocity`    | `0..=1`; `0` means the step is off                    |
//! | 2 | `probability` | `0..=1`, chance the step plays when its condition is met |
//! | 3 | `micro`       | `-0.5..=0.5` of a step, early or late                 |
//! | 4 | `length`      | gate length in steps, `0.05..=64`                     |
//! | 5 | `condition`   | see [`Condition::from_code`]                          |
//! | 6 | `ratchet`     | hits in the step, `1..=8`                             |
//! | 7.. | locks       | four `(param, value)` pairs; `param < 0` is unused    |
//! | 15.. | chord        | five extra notes in semitones from `pitch`; `0` is unused |
//!
//! Records written before chords (15 fields) still decode: missing fields
//! take their defaults, so they play no chord. Every chord note shares the
//! step's timing, gate, ratchets and velocity.
//!
//! **Played hits.** A step can keep up to [`STEP_HITS`] hits as they were
//! played, `write_data(HITS_BASE + pattern * 64 + step, hits)`, each
//! `[time, pitch, velocity, length]`: steps from where the step plays,
//! octaves from its pitch, its share of the step's velocity, and its gate in
//! steps. They play in place of the step's own note, chord and ratchet; its
//! condition, chance, micro and locks hold for them all. A write whose
//! length is no multiple of [`HIT_FIELDS`] takes them away.
//!
//! **Timing** is computed from the transport's anchored clock, never
//! accumulated, so a pattern renders identically at any block size.
//! Probability rolls are a pure hash of (seed, loop, step).
//!
//! **Swing** moves every second step late, up to half a step, or with
//! `grid` = 1 every second eighth, up to half an eighth.
//!
//! **Patterns** each loop at their own length, `write_data(LENGTH_BASE +
//! pattern, [steps])`, `1..=64`; `0` (or nothing written) plays the
//! `length` param. A requested pattern starts when the current one
//! completes a loop, so a change always lands on its downbeat.
//!
//! **Fills** a pattern plays by itself: `write_data(FILL_BASE + pattern,
//! [steps in the loop, step, step...])` names the steps that play as if
//! `fill` were on, of a loop that may be longer than the pattern is here.
//! The song's rows say so over their patterns: `write_data(SONG_FILL_BASE,
//! [row, sixteenth, state, ...])` holds, in order, up to [`SONG_FILLS`]
//! changes, each from a sixteenth of a row on: 0 off, 1 on, 2 as the pattern
//! has it.
//!
//! **Song mode** (`song` = 1): the pattern comes from an arrangement of up
//! to [`SONG_ROWS`] rows, each `[pattern, bars, eighths in a bar, given]`
//! written at `SONG_BASE + row`. The eighths are 8 when left out; `given` is
//! the pattern the row gives the other tracks, left out when this track plays
//! it too. A row with 0 bars ends the arrangement, which then loops. Each row starts its pattern on the
//! row's first bar and loops it until the row ends, cut short if it runs
//! over. What plays is a pure function of the playhead, so every sequencer
//! agrees on it and seeking lands in the right place.

use confu_sdk::{
    Block, Curve, Event, EventKind, Family, Module, ModuleDescriptor, ModuleKind, Notch, NoteId,
    PPQ, Page, ParamDescriptor, Placed, PrepareContext, ProcessContext, Section, Smoothing,
    Transport, Unit,
};

mod fills;
mod hits;
mod step;

use fills::{Fills, SongFills};
pub use hits::Hit;
use hits::Hits;
use step::OFF;
pub use step::{Condition, Step};

/// Steps in a pattern.
pub const STEPS: usize = 64;
/// Patterns per sequencer: the whole bank, so an edit reaches any pattern
/// without rebuilding the sequencer.
pub const PATTERNS: usize = 64;
/// Locks per step.
pub const LOCKS: usize = 4;
/// Extra notes a step can stack on its own (a six-note chord).
pub const CHORD: usize = 5;
/// Values per step.
pub const FIELDS: usize = 7 + 2 * LOCKS + CHORD;
/// Field index of the first chord note.
const CHORD_FIELD: usize = 7 + 2 * LOCKS;
/// Arrangement rows.
pub const SONG_ROWS: usize = 64;
/// Data offset of arrangement row 0.
pub const SONG_BASE: usize = PATTERNS * STEPS;
/// Data offset of pattern 0's length.
pub const LENGTH_BASE: usize = SONG_BASE + SONG_ROWS;
/// Data offset of the hits of pattern 0's first step.
pub const HITS_BASE: usize = LENGTH_BASE + PATTERNS;
/// Data offset of pattern 0's fills.
pub const FILL_BASE: usize = HITS_BASE + PATTERNS * STEPS;
/// Data offset of the song's fills.
pub const SONG_FILL_BASE: usize = FILL_BASE + PATTERNS;
/// Most changes of FILL in the song's rows: one write to the engine.
pub const SONG_FILLS: usize = 128;
/// Values a hit is written as.
pub const HIT_FIELDS: usize = 4;
/// Most hits a step keeps: six notes, repeated in 1/32 triplets over a step
/// of an eighth, and room for more.
pub const STEP_HITS: usize = 64;
/// Most hits a track's patterns may keep together.
pub const TRACK_HITS: usize = 2048;
/// Ticks per eighth note, what song rows are counted in.
const EIGHTH: f64 = PPQ / 2.0;

/// Most hits a ratcheted step plays.
pub const MAX_RATCHET: u32 = 8;

const LENGTH: usize = 0;
const RATE: usize = 1;
const SWING: usize = 2;
const TRANSPOSE: usize = 3;
const SEED: usize = 4;
/// Index of the `pattern` param (the pattern to play, queued to loop end).
pub const PATTERN: usize = 5;
/// Index of the `fill` param (held for fills).
pub const FILL: usize = 6;
/// Index of the `song` param (1 = follow the arrangement).
pub const SONG: usize = 7;
/// Index of the `mute` param (1 = trigs are silent; sounding notes still
/// end on time). Hosts schedule it to land on a bar.
pub const MUTE: usize = 8;
/// Index of the `grid` param: what swing leans on, every second step (0)
/// or every second eighth (1).
const GRID: usize = 9;

const fn stepped(id: &'static str, name: &'static str, max: f32, default: f32) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit: Unit::None,
        min: 0.0,
        max,
        default,
        curve: Curve::Stepped(max as u16 + 1),
        smoothing: Smoothing::None,
        labels: &[],
    }
}

const PARAMS: [ParamDescriptor; 10] = [
    ParamDescriptor {
        min: 1.0,
        curve: Curve::Stepped(64),
        ..stepped("length", "Length", 64.0, 16.0)
    },
    ParamDescriptor {
        labels: &["1/8", "1/16", "1/32"],
        ..stepped("rate", "Rate", 2.0, 1.0)
    },
    ParamDescriptor {
        unit: Unit::Percent,
        curve: Curve::Linear,
        ..stepped("swing", "Swing", 1.0, 0.0)
    },
    ParamDescriptor {
        unit: Unit::Semitones,
        min: -24.0,
        curve: Curve::Stepped(49),
        ..stepped("transpose", "Transpose", 24.0, 0.0)
    },
    stepped("seed", "Seed", 255.0, 0.0),
    stepped("pattern", "Pattern", (PATTERNS - 1) as f32, 0.0),
    stepped("fill", "Fill", 1.0, 0.0),
    stepped("song", "Song Mode", 1.0, 0.0),
    stepped("mute", "Mute", 1.0, 0.0),
    ParamDescriptor {
        labels: &["Step", "1/8"],
        ..stepped("grid", "Swing Grid", 1.0, 0.0)
    },
];

/// Descriptor for `confu.seq`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.seq",
    name: "Step Sequencer",
    version: 9,
    kind: ModuleKind::Sequencer,
    params: &PARAMS,
    inputs: &[],
    outputs: &[],
    block: Block {
        family: Family::Time,
        input: None,
        output: Some(Notch::Events),
        controls: &["length", "rate", "swing", "transpose"],
        pages: &[
            Page {
                name: "Pattern",
                params: &["pattern", "length", "rate", "swing", "grid"],
            },
            Page {
                name: "Play",
                params: &["transpose", "seed", "fill", "song", "mute"],
            },
        ],
    },
};

/// Ticks per step for the `rate` param: 1/8, 1/16, 1/32.
pub fn step_ticks(rate: f32) -> f64 {
    match libm::roundf(rate) as i32 {
        i32::MIN..=0 => PPQ / 2.0,
        1 => PPQ / 4.0,
        _ => PPQ / 8.0,
    }
}

/// `ticks` to the nearest 1/1024: a played hit's time crosses in 32 bits,
/// and this puts a grid line, a triplet's too, back on its own tick.
fn snap(ticks: f64) -> f64 {
    libm::round(ticks * 1024.0) / 1024.0
}

/// How late, in ticks, swing plays step `index` of a pattern. On the step
/// grid every second step waits up to half a step; on the eighth grid every
/// second eighth waits up to half an eighth, and the steps around it keep
/// their share of the way there.
fn lean(swing: f64, eighths: bool, index: usize, st: f64) -> f64 {
    if !eighths {
        return if index % 2 == 1 {
            swing * 0.5 * st
        } else {
            0.0
        };
    }
    const EIGHTH: f64 = PPQ / 2.0;
    let into = (index as f64 * st) % PPQ;
    swing * 0.5 * into.min(PPQ - into).min(EIGHTH)
}

/// How late, in steps, swing plays step `index` of a pattern of sixteenths,
/// leaning on every second `eighths` or on every second step.
pub fn late(swing: f64, eighths: bool, index: usize) -> f64 {
    const STEP: f64 = PPQ / 4.0;
    lean(swing, eighths, index, STEP) / STEP
}

/// Uniform `[0, 1)` from (seed, loop, step); a fixed integer hash.
fn roll(seed: u32, lap: u64, step: usize) -> f32 {
    let mut x = (lap as u32)
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add((step as u32).wrapping_mul(0x85EB_CA77))
        .wrapping_add(seed.wrapping_mul(0xC2B2_AE3D));
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// Notes held at once; a note beyond this releases the oldest early.
const MAX_HELD: usize = 32;

/// How many steps back a block looks for steps that swing, micro-timing or
/// ratchets push into it.
const LOOKBACK: u64 = 4;

/// Decided steps remembered, so a step seen by two blocks is decided once.
const MEMORY: usize = 64;

#[derive(Clone, Copy, Debug, Default)]
struct Held {
    id: NoteId,
    pitch: f32,
    /// Engine frame of the release.
    off_frame: u64,
}

/// What was decided for one global step index.
#[derive(Clone, Copy, Debug, Default)]
struct Decision {
    k: u64,
    pattern: u8,
    /// Step within the pattern.
    index: u8,
    /// Loops of this pattern completed since it started.
    lap: u64,
    /// The pattern plays it as a fill.
    fill: bool,
    /// The song's sections decided it.
    sung: bool,
}

/// The sequencer.
#[derive(Debug)]
pub struct Seq {
    steps: Box<[Step]>,
    /// The steps' hits as played.
    played: Hits,
    /// Each pattern's loop in steps; 0 plays the `length` param.
    lengths: [u8; PATTERNS],
    fills: [Fills; PATTERNS],
    song_fills: SongFills,
    held: [Held; MAX_HELD],
    held_len: usize,
    /// Next note id to mint.
    next_id: u32,
    /// Params locked by the last trig, to unlock at the next.
    locked: [Option<u16>; LOCKS],
    /// Pattern playing and the global step it started on (its arrangement
    /// row's first step in song mode), which laps count from.
    current: u8,
    started_at: u64,
    /// The step its fills count from: the same, but for a start within a
    /// loop longer than its own.
    filled_from: u64,
    /// First step playback decides after it starts or seeks.
    origin: u64,
    /// In song mode, playing the arrangement's place rather than joining it
    /// at the current pattern's loop end.
    following: bool,
    /// Ticks per step, the `swing`, `grid` and `length` params, as the last
    /// block saw them.
    st: f64,
    swing: f64,
    eighths: bool,
    param_len: u64,
    /// The tick playback last started or resumed from: earlier hits are
    /// not played, so a resume never repeats the step under the playhead.
    from_tick: f64,
    /// Steps decided so far: every `k < decided_until` is in `memory`.
    decided_until: u64,
    memory: [Decision; MEMORY],
    /// Arrangement: `(pattern, eighths)`; ends at the first empty row.
    song: [(u8, u32); SONG_ROWS],
    /// The pattern each row gives the tracks without one of their own there.
    given: [u8; SONG_ROWS],
    /// The step under the playhead at the end of the last block, if playing.
    now: Option<Decision>,
    /// If the last block was a stopped one: its `song` and `pattern` params.
    stopped: Option<(bool, u8)>,
    /// Hits played since it was built, wrapping ([`Module::hits`]).
    hits: u16,
}

/// Values [`Seq`] writes from [`Module::telemetry`]: pattern, step index in
/// the pattern, and loops of the pattern completed (what trig conditions
/// count). Nothing is written while stopped.
pub const TELEMETRY: usize = 3;

impl Default for Seq {
    fn default() -> Self {
        Self::new()
    }
}

impl Seq {
    /// Empty patterns.
    pub fn new() -> Self {
        Self {
            // Built on the heap: the bank is too big for a stack temporary.
            steps: vec![OFF; PATTERNS * STEPS].into_boxed_slice(),
            played: Hits::new(),
            lengths: [0; PATTERNS],
            fills: [Fills::default(); PATTERNS],
            song_fills: SongFills::default(),
            held: [Held::default(); MAX_HELD],
            held_len: 0,
            next_id: 0,
            locked: [None; LOCKS],
            current: 0,
            started_at: 0,
            filled_from: 0,
            origin: 0,
            following: false,
            st: step_ticks(PARAMS[RATE].default),
            swing: 0.0,
            eighths: false,
            param_len: PARAMS[LENGTH].default as u64,
            from_tick: 0.0,
            decided_until: 0,
            memory: [Decision::default(); MEMORY],
            song: [(0, 0); SONG_ROWS],
            given: [0; SONG_ROWS],
            now: None,
            stopped: None,
            hits: 0,
        }
    }

    /// The arrangement row playing at `tick`, as `(row, pattern)`, or
    /// `None` without an arrangement. Loops after the last row.
    pub fn song_row_at(&self, tick: f64) -> Option<(usize, u8)> {
        let eighth = libm::floor(tick.max(0.0) / EIGHTH) as u64;
        self.row_in(eighth).map(|(row, pattern, _)| (row, pattern))
    }

    /// The row playing at `eighth`: `(row, pattern, the eighth it began on)`.
    fn row_in(&self, eighth: u64) -> Option<(usize, u8, u64)> {
        let rows = self.song.iter().take_while(|(_, long)| *long > 0);
        let total: u64 = rows.clone().map(|(_, long)| u64::from(*long)).sum();
        if total == 0 {
            return None;
        }
        let mut start = eighth - eighth % total;
        for (i, &(pattern, long)) in rows.enumerate() {
            let end = start + u64::from(long);
            if eighth < end {
                return Some((i, pattern, start));
            }
            start = end;
        }
        None
    }

    /// In song mode, the arrangement's pattern at global step `k` and the
    /// step its row began on; `None` in pattern mode or without rows.
    fn song_at(&self, k: u64, per_eighth: u64, song_mode: bool) -> Option<(u8, u64)> {
        let (_, pattern, eighth) = self.row_in(k / per_eighth).filter(|_| song_mode)?;
        Some((pattern, eighth * per_eighth))
    }

    /// Steps `pattern` loops over.
    fn len_of(&self, pattern: u8) -> u64 {
        match self.lengths[usize::from(pattern)] {
            0 => self.param_len,
            n => u64::from(n),
        }
    }

    /// Steps in an eighth.
    fn per_eighth(&self) -> u64 {
        libm::round(EIGHTH / self.st) as u64
    }

    /// Starts at the block's first frame.
    fn start_from(&mut self, t: &Transport, per_eighth: u64, song_mode: bool, param: u8) {
        let tick = t.tick_at(t.frame);
        let now = libm::floor(tick / self.st).max(0.0) as u64;
        self.start_at(now, per_eighth, song_mode, param);
        self.from_tick = tick;
        self.stopped = (!t.playing).then_some((song_mode, param));
    }

    /// Places playback starting at global step `now`. In song mode the
    /// arrangement decides every step, so deciding starts a few steps back
    /// and their late hits sound as if playback had run through. Otherwise
    /// the requested pattern starts on its loop grid from step 0.
    fn start_at(&mut self, now: u64, per_eighth: u64, song_mode: bool, param: u8) {
        if let Some((pattern, row)) = self.song_at(now, per_eighth, song_mode) {
            self.current = pattern;
            self.started_at = row;
            self.filled_from = row;
            self.origin = now.saturating_sub(LOOKBACK);
            self.following = true;
        } else {
            self.current = param;
            self.started_at = now - now % self.len_of(param);
            let fills = u64::from(self.fills[usize::from(param)].steps);
            self.filled_from = now - now % fills.max(self.len_of(param));
            self.origin = self.started_at;
            self.following = false;
        }
        self.decided_until = self.origin;
    }

    /// Step `index` of `pattern`.
    pub fn step(&self, pattern: usize, index: usize) -> Option<&Step> {
        self.steps.get(pattern * STEPS + index)
    }

    fn emit(ctx: &mut ProcessContext<'_, '_>, offset: u64, kind: EventKind) {
        ctx.events_out.push(Event::new(offset as u32, kind));
    }

    fn release_all(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        for h in &self.held[..self.held_len] {
            Self::emit(
                ctx,
                0,
                EventKind::NoteOff {
                    id: h.id,
                    pitch: h.pitch,
                },
            );
        }
        self.held_len = 0;
        for param in self.locked.iter_mut().filter_map(Option::take) {
            Self::emit(ctx, 0, EventKind::Unlock { param });
        }
    }

    /// Holds a new note until `off_frame` and returns its id.
    fn hold(
        &mut self,
        ctx: &mut ProcessContext<'_, '_>,
        at: u64,
        pitch: f32,
        off_frame: u64,
    ) -> NoteId {
        let start = ctx.transport.frame;
        // Same pitch already held: release it at its own end or at this
        // trig, whichever comes first, so the new note retriggers.
        if let Some(i) = self.held[..self.held_len]
            .iter()
            .position(|h| h.pitch == pitch)
        {
            let (id, off) = (self.held[i].id, self.held[i].off_frame.min(at));
            Self::emit(ctx, off - start, EventKind::NoteOff { id, pitch });
            self.remove(i);
        }
        if self.held_len == MAX_HELD {
            Self::emit(
                ctx,
                at - start,
                EventKind::NoteOff {
                    id: self.held[0].id,
                    pitch: self.held[0].pitch,
                },
            );
            self.remove(0);
        }
        // Sequenced ids stay below 2^31; the host mints live ones above.
        let id = NoteId(self.next_id & !NoteId::LIVE.0);
        self.next_id = self.next_id.wrapping_add(1);
        self.held[self.held_len] = Held {
            id,
            pitch,
            off_frame,
        };
        self.held_len += 1;
        id
    }

    /// Starts a note at `at`, released at `off` or a frame later.
    fn start(
        &mut self,
        ctx: &mut ProcessContext<'_, '_>,
        (at, off): (u64, u64),
        pitch: f32,
        velocity: f32,
    ) {
        let id = self.hold(ctx, at, pitch, off.max(at + 1));
        let on = EventKind::NoteOn {
            id,
            pitch,
            velocity,
        };
        Self::emit(ctx, at - ctx.transport.frame, on);
    }

    fn remove(&mut self, i: usize) {
        self.held.copy_within(i + 1..self.held_len, i);
        self.held_len -= 1;
    }

    /// Applies a trig's locks at `offset`: unlock what the previous trig
    /// locked and this one does not, then lock this one's.
    fn lock(&mut self, ctx: &mut ProcessContext<'_, '_>, offset: u64, step: &Step) {
        for slot in &mut self.locked {
            if let Some(param) = *slot
                && !step.locks.iter().flatten().any(|(p, _)| *p == param)
            {
                Self::emit(ctx, offset, EventKind::Unlock { param });
                *slot = None;
            }
        }
        for (param, value) in step.locks.iter().flatten() {
            Self::emit(
                ctx,
                offset,
                EventKind::Lock {
                    param: *param,
                    value: *value,
                },
            );
            if !self.locked.contains(&Some(*param))
                && let Some(free) = self.locked.iter_mut().find(|l| l.is_none())
            {
                *free = Some(*param);
            }
        }
    }

    /// A step this run decided (memory from before a seek is stale).
    fn remembered_decision(&self, k: u64) -> Option<Decision> {
        let d = self.memory[(k % MEMORY as u64) as usize];
        ((self.origin..self.decided_until).contains(&k) && d.k == k).then_some(d)
    }

    /// Pattern, step index and lap for global step `k`, deciding steps in
    /// order. A requested pattern starts at the current one's loop end. In
    /// song mode each row starts its pattern on its first step; joining the
    /// arrangement waits for the current loop to end, then lands where the
    /// playhead is in it.
    fn decide(&mut self, k: u64, per_eighth: u64, song_mode: bool, param: u8) -> Decision {
        while self.decided_until <= k {
            let j = self.decided_until;
            let since = j.saturating_sub(self.started_at);
            let looped = j > self.started_at && since.is_multiple_of(self.len_of(self.current));
            if let Some((pattern, row)) = self.song_at(j, per_eighth, song_mode) {
                if self.following || looped {
                    self.following = true;
                    self.current = pattern;
                    self.started_at = row;
                    self.filled_from = row;
                }
            } else {
                self.following = false;
                if looped && param != self.current {
                    self.current = param;
                    self.started_at = j;
                    self.filled_from = j;
                }
            }
            let since = j.saturating_sub(self.started_at);
            let len = self.len_of(self.current);
            let filled = self.fills[usize::from(self.current)];
            let sung = (self.following && !self.song_fills.is_empty())
                .then(|| self.row_in(j / per_eighth))
                .flatten()
                .and_then(|(row, _, _)| {
                    let sixteenths = since as f64 * self.st / step_ticks(1.0);
                    self.song_fills.at(row, sixteenths as f32)
                });
            self.memory[(j % MEMORY as u64) as usize] = Decision {
                k: j,
                pattern: self.current,
                index: (since % len) as u8,
                lap: since / len,
                fill: sung.unwrap_or_else(|| filled.at(j.saturating_sub(self.filled_from))),
                sung: self.following,
            };
            self.decided_until += 1;
        }
        let d = self.memory[(k % MEMORY as u64) as usize];
        debug_assert_eq!(d.k, k, "step {k} fell out of the decision memory");
        d
    }
}

impl Module for Seq {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, _ctx: &PrepareContext) {}

    fn reset(&mut self, params: &[f32]) {
        self.held_len = 0;
        self.next_id = 0;
        self.locked = [None; LOCKS];
        self.current = (params[PATTERN] as usize).min(PATTERNS - 1) as u8;
        self.started_at = 0;
        self.filled_from = 0;
        self.origin = 0;
        self.following = false;
        self.decided_until = 0;
        self.now = None;
        self.stopped = None;
    }

    /// The step that plays nearest `tick`, so a note just ahead of a step
    /// lands on it, as players lean into the beat; halfway, the one before.
    /// Swing moves the steps it is measured from. None before the run's
    /// first step and for steps too old or too new to be remembered.
    fn record_target(&self, tick: f64) -> Option<Placed> {
        if tick < 0.0 {
            return None;
        }
        let under = libm::floor(tick / self.st) as u64;
        self.remembered_decision(under)?;
        (under.saturating_sub(1)..=under + 1)
            .filter_map(|k| {
                let d = self.remembered_decision(k)?;
                let at = k as f64 * self.st
                    + lean(self.swing, self.eighths, usize::from(d.index), self.st);
                Some(Placed {
                    pattern: d.pattern,
                    step: d.index,
                    count: k as u32,
                    at,
                    time: (tick - at) / self.st,
                    steps: self.st,
                })
            })
            .min_by(|a, b| a.time.abs().total_cmp(&b.time.abs()))
    }

    /// The decision rendered for the step under `tick`; before the first
    /// decision of a run (stopped, say), the pattern parked at the playhead.
    fn loop_at(&self, tick: f64) -> Option<(u8, f64)> {
        let at = tick.max(0.0) / self.st;
        let k = libm::floor(at) as u64;
        let (pattern, index) = match self.remembered_decision(k) {
            Some(d) => (d.pattern, d.index),
            None if k >= self.started_at => {
                let since = k - self.started_at;
                (self.current, (since % self.len_of(self.current)) as u8)
            }
            None => return None,
        };
        Some((pattern, f64::from(index) + (at - k as f64)))
    }

    fn section_at(&self, tick: f64) -> Option<Section> {
        let tick = tick.max(0.0);
        let k = libm::floor(tick / self.st) as u64;
        let sung = match self.remembered_decision(k) {
            Some(d) => d.sung,
            None => self.following && k >= self.started_at,
        };
        let (row, _, from) = self.row_in((tick / EIGHTH) as u64).filter(|_| sung)?;
        let since = tick - from as f64 * EIGHTH;
        let pattern = self.given[row];
        Some(Section {
            row: row as u8,
            at: since / step_ticks(1.0),
            pattern,
            step: (since / self.st) % self.len_of(pattern) as f64,
        })
    }

    fn hits(&self) -> u16 {
        self.hits
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let Some(d) = self.now else { return 0 };
        let values = [f32::from(d.pattern), f32::from(d.index), d.lap as f32];
        let n = values.len().min(out.len());
        out[..n].copy_from_slice(&values[..n]);
        n
    }

    fn write_data(&mut self, offset: usize, data: &[f32]) -> bool {
        if (LENGTH_BASE..LENGTH_BASE + PATTERNS).contains(&offset) {
            // Consecutive patterns' lengths.
            let Some(lengths) = self
                .lengths
                .get_mut(offset - LENGTH_BASE..)
                .and_then(|l| l.get_mut(..data.len()))
            else {
                return false;
            };
            for (length, &v) in lengths.iter_mut().zip(data) {
                *length = if v.is_finite() {
                    libm::roundf(v).clamp(0.0, STEPS as f32) as u8
                } else {
                    0
                };
            }
            return true;
        }
        if offset == SONG_FILL_BASE {
            return self.song_fills.write(data);
        }
        if offset >= FILL_BASE {
            let fills = self.fills.get_mut(offset - FILL_BASE);
            return fills.map(|f| *f = Fills::decode(data)).is_some();
        }
        if offset >= HITS_BASE {
            return self.played.write(offset - HITS_BASE, data);
        }
        if (SONG_BASE..SONG_BASE + SONG_ROWS).contains(&offset) {
            // One arrangement row: [pattern, bars, eighths in a bar, the
            // pattern of the tracks without one of their own].
            let row = &mut self.song[offset - SONG_BASE];
            let pattern = data.first().copied().unwrap_or(0.0);
            let bars = data.get(1).copied().unwrap_or(0.0);
            let eighths = data.get(2).copied().unwrap_or(8.0);
            let long = bars.clamp(0.0, 999.0) * eighths.clamp(0.0, 15.0);
            // A number that is none casts to 0: no row.
            let slot = |pattern: f32| pattern.clamp(0.0, (PATTERNS - 1) as f32) as u8;
            *row = (slot(pattern), long as u32);
            self.given[offset - SONG_BASE] = slot(data.get(3).copied().unwrap_or(pattern));
            return true;
        }
        if data.len() <= FIELDS {
            // One step; missing fields take defaults.
            return match self.steps.get_mut(offset) {
                Some(s) => {
                    *s = Step::decode(data);
                    true
                }
                None => false,
            };
        }
        if !data.len().is_multiple_of(FIELDS) || offset + data.len() / FIELDS > PATTERNS * STEPS {
            return false;
        }
        for (i, f) in data.chunks_exact(FIELDS).enumerate() {
            self.steps[offset + i] = Step::decode(f);
        }
        true
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let t: Transport = *ctx.transport;
        let param = (ctx.params[PATTERN] as usize).min(PATTERNS - 1) as u8;
        let song_mode = ctx.params[SONG] >= 0.5;
        self.param_len = libm::roundf(ctx.params[LENGTH]).clamp(1.0, STEPS as f32) as u64;
        let st = step_ticks(ctx.params[RATE]);
        self.st = st;
        let per_eighth = self.per_eighth();
        // A newly built lane can join a running transport during a live
        // graph replacement. Start on its current loop without walking
        // through every step since tick zero.
        if !t.playing || t.restarted || self.decided_until == 0 {
            self.release_all(ctx);
            self.start_from(&t, per_eighth, song_mode, param);
            if !t.playing {
                self.now = None;
                return;
            }
        }
        self.stopped = None;
        let (first, end) = (t.frame, t.frame + ctx.frames as u64);
        let swing = f64::from(ctx.params[SWING]);
        let eighths = ctx.params[GRID] >= 0.5;
        (self.swing, self.eighths) = (swing, eighths);
        let transpose = ctx.params[TRANSPOSE] / 12.0;
        let seed = ctx.params[SEED] as u32;
        let fill = ctx.params[FILL] >= 0.5;
        let muted = ctx.params[MUTE] >= 0.5;
        let (t0, t1) = (t.tick_at(first), t.tick_at(end));
        let k0 = (libm::floor(t0 / st) as i64 - LOOKBACK as i64)
            .max(self.decided_until.saturating_sub(MEMORY as u64 - 1) as i64)
            .max(0) as u64;
        let k1 = libm::floor(t1 / st).max(0.0) as u64 + 1;
        for k in k0..=k1 {
            // Steps before the start are not played; steps before a pattern
            // switch still sound their late hits.
            if k < self.origin {
                continue;
            }
            let d = self.decide(k, per_eighth, song_mode, param);
            let index = usize::from(d.index);
            let offset = usize::from(d.pattern) * STEPS + index;
            let step = self.steps[offset];
            if step.velocity <= 0.0 {
                continue;
            }
            let shift = lean(swing, eighths, index, st);
            let base = (k as f64 * st + shift + f64::from(step.micro) * st).max(0.0);
            let spacing = st / f64::from(step.ratchet);
            let gate = if step.ratchet > 1 {
                (0.5 * spacing).min(f64::from(step.length) * st)
            } else {
                f64::from(step.length) * st
            };
            // Condition and chance are decided once per step.
            let mut decided = None;
            let mut plays = || {
                *decided.get_or_insert_with(|| {
                    !muted
                        && step.condition.passes(d.lap, fill || d.fill)
                        && roll(seed, d.lap, index) < step.probability
                })
            };
            let root = step.pitch + transpose;
            let first_hit = self.played.first(offset);
            let mut next_hit = first_hit;
            let mut struck = None;
            while let Some((hit, next)) = self.played.at(next_hit) {
                let leads = next_hit == first_hit;
                next_hit = next;
                let late = f64::from(step.micro) + f64::from(hit.time);
                let tick = snap(k as f64 * st + shift + late.max(-1.0) * st);
                // Hits ahead of the song's start move onto it together, but
                // go when the step has others: they are the last lap's end.
                if tick < 0.0 && self.played.last(first_hit) + step.micro >= 0.0 {
                    continue;
                }
                let tick = tick.max(0.0);
                let at = t.frame_of(tick);
                if at < first || at >= end || tick < self.from_tick {
                    continue;
                }
                if !plays() {
                    break;
                }
                // Notes struck together are one hit.
                if struck.replace(at) != Some(at) {
                    self.hits = self.hits.wrapping_add(1);
                }
                if leads {
                    self.lock(ctx, at - first, &step);
                }
                let off = t.frame_of(tick + snap(f64::from(hit.length) * st));
                let velocity = step.velocity * hit.velocity;
                self.start(ctx, (at, off), root + hit.pitch, velocity);
            }
            if self.played.at(first_hit).is_some() {
                continue;
            }
            for hit in 0..step.ratchet {
                let tick = base + f64::from(hit) * spacing;
                let at = t.frame_of(tick);
                if at < first || at >= end || tick < self.from_tick {
                    continue;
                }
                if !plays() {
                    break;
                }
                self.hits = self.hits.wrapping_add(1);
                if hit == 0 {
                    self.lock(ctx, at - first, &step);
                }
                let off = t.frame_of(tick + gate);
                // Ratchet hits fade slightly, so repeats read as a roll.
                let velocity = step.velocity * (1.0 - 0.12 * hit as f32).max(0.3);
                let chord = step.chord.iter().filter(|&&n| n != 0);
                for pitch in
                    core::iter::once(root).chain(chord.map(|&n| root + f32::from(n) / 12.0))
                {
                    self.start(ctx, (at, off), pitch, velocity);
                }
            }
        }

        let last_step = libm::floor(t.tick_at(end - 1) / st).max(0.0) as u64;
        self.now = self.remembered_decision(last_step);

        // Releases due in this block (after the steps, which release a held
        // pitch themselves when they retrigger it).
        let mut i = 0;
        while i < self.held_len {
            let h = self.held[i];
            if h.off_frame < end {
                Self::emit(
                    ctx,
                    h.off_frame.max(first) - first,
                    EventKind::NoteOff {
                        id: h.id,
                        pitch: h.pitch,
                    },
                );
                self.remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// Stopped, with nothing held: only its place moves on.
    fn at_rest(&self) -> bool {
        self.stopped.is_some() && self.held_len == 0 && self.locked == [None; LOCKS]
    }

    fn skip(&mut self, transport: &Transport, _: usize) {
        if let Some((song_mode, param)) = self.stopped {
            self.start_from(transport, self.per_eighth(), song_mode, param);
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod telemetry_tests;
