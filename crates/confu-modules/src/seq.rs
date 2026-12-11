//! `confu.seq`: a step sequencer with 16 patterns of 64 steps.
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
//! **Timing** is computed from the transport's anchored clock, never
//! accumulated, so a pattern renders identically at any block size.
//! Probability rolls are a pure hash of (seed, loop, step).
//!
//! **Patterns** switch when the current one completes a loop, so a change
//! always lands on the downbeat.
//!
//! **Song mode** (`song` = 1): the pattern comes from an arrangement of up
//! to [`SONG_ROWS`] rows, each `[pattern, bars]`, written at
//! `write_data(SONG_BASE + row, [pattern, bars])`; a row with 0 bars ends
//! the arrangement, which then loops. The row is a pure function of the
//! playhead (4/4 bars), so every sequencer agrees on it and seeking lands
//! in the right place. Changes still land at the end of a loop.

use confu_sdk::{
    Block, Curve, Event, EventKind, Family, Module, ModuleDescriptor, ModuleKind, Notch, NoteId,
    PPQ, Page, ParamDescriptor, PrepareContext, ProcessContext, Smoothing, Transport, Unit,
};

/// Steps in a pattern.
pub const STEPS: usize = 64;
/// Patterns per sequencer.
pub const PATTERNS: usize = 16;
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
/// Ticks in a 4/4 bar.
const BAR_TICKS: f64 = 4.0 * PPQ;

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

const PARAMS: [ParamDescriptor; 9] = [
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
    stepped("pattern", "Pattern", 15.0, 0.0),
    stepped("fill", "Fill", 1.0, 0.0),
    stepped("song", "Song Mode", 1.0, 0.0),
    stepped("mute", "Mute", 1.0, 0.0),
];

/// Descriptor for `confu.seq`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.seq",
    name: "Step Sequencer",
    version: 6,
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
                params: &["pattern", "length", "rate", "swing"],
            },
            Page {
                name: "Play",
                params: &["transpose", "seed", "fill", "song", "mute"],
            },
        ],
    },
};

/// When a step plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    /// Every loop.
    Always,
    /// Only while fill is held.
    Fill,
    /// Only while fill is not held.
    NotFill,
    /// Only on the first loop after play or a pattern change.
    First,
    /// On every loop but the first.
    NotFirst,
    /// On loop `a` of every `b` (1-based): `Every { a: 2, b: 4 }` plays on
    /// the 2nd, 6th, 10th… loop.
    Every {
        /// Which loop of the cycle.
        a: u8,
        /// Cycle length, `2..=8`.
        b: u8,
    },
}

impl Condition {
    /// Decodes a condition field: `0` always, `1` fill, `2` not fill,
    /// `3` first, `4` not first, `10·b + a` for loop `a` of every `b`
    /// (`b` in `2..=8`, `a` in `1..=b`). Anything else plays always.
    pub fn from_code(code: f32) -> Self {
        let c = libm::roundf(code) as i32;
        match c {
            1 => Self::Fill,
            2 => Self::NotFill,
            3 => Self::First,
            4 => Self::NotFirst,
            21..=88 => {
                let (b, a) = ((c / 10) as u8, (c % 10) as u8);
                if (2..=8).contains(&b) && (1..=b).contains(&a) {
                    Self::Every { a, b }
                } else {
                    Self::Always
                }
            }
            _ => Self::Always,
        }
    }

    /// The field value for this condition.
    pub fn code(self) -> f32 {
        match self {
            Self::Always => 0.0,
            Self::Fill => 1.0,
            Self::NotFill => 2.0,
            Self::First => 3.0,
            Self::NotFirst => 4.0,
            Self::Every { a, b } => f32::from(10 * b + a),
        }
    }

    /// Whether a step with this condition plays on loop `lap` (0-based).
    pub fn passes(self, lap: u64, fill: bool) -> bool {
        match self {
            Self::Always => true,
            Self::Fill => fill,
            Self::NotFill => !fill,
            Self::First => lap == 0,
            Self::NotFirst => lap > 0,
            Self::Every { a, b } => lap % u64::from(b) == u64::from(a - 1),
        }
    }
}

/// One step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// Octaves relative to C4.
    pub pitch: f32,
    /// `0` = off.
    pub velocity: f32,
    /// Chance to play.
    pub probability: f32,
    /// Offset in steps, `-0.5..=0.5`.
    pub micro: f32,
    /// Gate length in steps.
    pub length: f32,
    /// When it plays.
    pub condition: Condition,
    /// Hits in the step.
    pub ratchet: u32,
    /// `(param, value)` overrides for the receiving module.
    pub locks: [Option<(u16, f32)>; LOCKS],
    /// Extra notes in semitones above (or below) `pitch`; `0` is unused.
    pub chord: [i8; CHORD],
}

const OFF: Step = Step {
    pitch: 0.0,
    velocity: 0.0,
    probability: 1.0,
    micro: 0.0,
    length: 0.5,
    condition: Condition::Always,
    ratchet: 1,
    locks: [None; LOCKS],
    chord: [0; CHORD],
};

impl Step {
    fn decode(f: &[f32]) -> Self {
        let get = |i: usize, default: f32| match f.get(i) {
            Some(v) if v.is_finite() => *v,
            _ => default,
        };
        let mut locks = [None; LOCKS];
        for (k, lock) in locks.iter_mut().enumerate() {
            let param = get(7 + 2 * k, -1.0);
            if (0.0..65_536.0).contains(&param) {
                *lock = Some((param as u16, get(8 + 2 * k, 0.0)));
            }
        }
        let mut chord = [0i8; CHORD];
        for (k, note) in chord.iter_mut().enumerate() {
            *note = libm::roundf(get(CHORD_FIELD + k, 0.0)).clamp(-48.0, 48.0) as i8;
        }
        Self {
            chord,
            pitch: get(0, 0.0).clamp(-5.0, 5.0),
            velocity: get(1, 0.0).clamp(0.0, 1.0),
            probability: get(2, 1.0).clamp(0.0, 1.0),
            micro: get(3, 0.0).clamp(-0.5, 0.5),
            length: get(4, 0.5).clamp(0.05, 64.0),
            condition: Condition::from_code(get(5, 0.0)),
            ratchet: (get(6, 1.0) as u32).clamp(1, MAX_RATCHET),
            locks,
        }
    }
}

/// Ticks per step for the `rate` param: 1/8, 1/16, 1/32.
fn step_ticks(rate: f32) -> f64 {
    match libm::roundf(rate) as i32 {
        i32::MIN..=0 => PPQ / 2.0,
        1 => PPQ / 4.0,
        _ => PPQ / 8.0,
    }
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
const LOOKBACK: u64 = 3;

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
}

#[derive(Clone, Copy, Debug, Default)]
struct RecordStep {
    first: u64,
    pattern: u8,
    step: u8,
}

/// The sequencer.
#[derive(Debug)]
pub struct Seq {
    steps: Box<[Step; PATTERNS * STEPS]>,
    held: [Held; MAX_HELD],
    held_len: usize,
    /// Next note id to mint.
    next_id: u32,
    /// Params locked by the last trig, to unlock at the next.
    locked: [Option<u16>; LOCKS],
    /// Pattern playing and the global step it started on.
    current: u8,
    started_at: u64,
    /// The tick playback last started or resumed from: earlier hits are
    /// not played, so a resume never repeats the step under the playhead.
    from_tick: f64,
    /// Steps decided so far: every `k < decided_until` is in `memory`.
    decided_until: u64,
    memory: [Decision; MEMORY],
    /// Arrangement: `(pattern, bars)`; ends at the first 0-bar row.
    song: [(u8, u32); SONG_ROWS],
    /// The step under the playhead at the end of the last block, if playing.
    now: Option<Decision>,
    record_steps: [RecordStep; MEMORY],
    record_count: usize,
    record_end: u64,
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
            steps: Box::new([OFF; PATTERNS * STEPS]),
            held: [Held::default(); MAX_HELD],
            held_len: 0,
            next_id: 0,
            locked: [None; LOCKS],
            current: 0,
            started_at: 0,
            from_tick: 0.0,
            decided_until: 0,
            memory: [Decision::default(); MEMORY],
            song: [(0, 0); SONG_ROWS],
            now: None,
            record_steps: [RecordStep::default(); MEMORY],
            record_count: 0,
            record_end: 0,
        }
    }

    /// The arrangement row playing at `tick`, as `(row, pattern)`, or
    /// `None` without an arrangement. Loops after the last row.
    pub fn song_row_at(&self, tick: f64) -> Option<(usize, u8)> {
        let rows = self.song.iter().take_while(|(_, bars)| *bars > 0);
        let total: u64 = rows.clone().map(|(_, b)| u64::from(*b)).sum();
        if total == 0 {
            return None;
        }
        let mut bar = (libm::floor(tick.max(0.0) / BAR_TICKS) as u64) % total;
        for (i, (pattern, bars)) in rows.enumerate() {
            if bar < u64::from(*bars) {
                return Some((i, *pattern));
            }
            bar -= u64::from(*bars);
        }
        None
    }

    /// The pattern wanted at global step `k`: the arrangement's in song
    /// mode, otherwise the `pattern` param.
    fn wanted(&self, k: u64, st: f64, song_mode: bool, param: u8) -> u8 {
        if song_mode && let Some((_, p)) = self.song_row_at(k as f64 * st) {
            return p;
        }
        param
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

    fn remember_record_step(&mut self, first: u64, decision: Decision) {
        if self.record_count > 0 {
            let previous = self.record_steps[(self.record_count - 1) % MEMORY];
            if (previous.pattern, previous.step) == (decision.pattern, decision.index) {
                return;
            }
        }
        self.record_steps[self.record_count % MEMORY] = RecordStep {
            first,
            pattern: decision.pattern,
            step: decision.index,
        };
        self.record_count += 1;
    }

    fn remembered_decision(&self, k: u64) -> Option<Decision> {
        let d = self.memory[(k % MEMORY as u64) as usize];
        (k < self.decided_until && d.k == k).then_some(d)
    }

    /// Pattern, step index and lap for global step `k`, deciding steps in
    /// order so pattern switches happen exactly at loop boundaries.
    fn decide(&mut self, k: u64, len: u64, st: f64, song_mode: bool, param: u8) -> Decision {
        while self.decided_until <= k {
            let j = self.decided_until;
            let requested = self.wanted(j, st, song_mode, param);
            let since = j.saturating_sub(self.started_at);
            if j > self.started_at && since.is_multiple_of(len) && requested != self.current {
                self.current = requested;
                self.started_at = j;
            }
            let since = j - self.started_at.min(j);
            self.memory[(j % MEMORY as u64) as usize] = Decision {
                k: j,
                pattern: self.current,
                index: (since % len) as u8,
                lap: since / len,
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
        self.current = params[PATTERN] as u8;
        self.started_at = 0;
        self.decided_until = 0;
        self.now = None;
        self.record_count = 0;
    }

    /// The step nearest `frame`: a note played just ahead of a step lands
    /// on it, as players lean into the beat. Boundaries are the rendered
    /// steps' own frames, so swing and tempo changes move them too. `None`
    /// when the frame is not rendered yet, or is past the middle of the last
    /// rendered step (the next one decides; ask again once it renders).
    fn record_target(&self, frame: u64) -> Option<(u8, u8)> {
        if frame >= self.record_end {
            return None;
        }
        let oldest = self.record_count.saturating_sub(MEMORY);
        let index = (oldest..self.record_count)
            .rev()
            .find(|&index| self.record_steps[index % MEMORY].first <= frame)?;
        let here = self.record_steps[index % MEMORY];
        let target = if index + 1 < self.record_count {
            let next = self.record_steps[(index + 1) % MEMORY];
            if 2 * (frame - here.first) >= next.first - here.first {
                next
            } else {
                here
            }
        } else if index > oldest {
            // The newest rendered step: its length is not known yet, so
            // judge by the step before it.
            let previous = self.record_steps[(index - 1) % MEMORY];
            if 2 * (frame - here.first) >= here.first - previous.first {
                return None;
            }
            here
        } else {
            here
        };
        Some((target.pattern, target.step))
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let Some(d) = self.now else { return 0 };
        let values = [f32::from(d.pattern), f32::from(d.index), d.lap as f32];
        let n = values.len().min(out.len());
        out[..n].copy_from_slice(&values[..n]);
        n
    }

    fn write_data(&mut self, offset: usize, data: &[f32]) -> bool {
        if (SONG_BASE..SONG_BASE + SONG_ROWS).contains(&offset) {
            // One arrangement row: [pattern, bars].
            let row = &mut self.song[offset - SONG_BASE];
            let pattern = data.first().copied().unwrap_or(0.0);
            let bars = data.get(1).copied().unwrap_or(0.0);
            *row = (
                pattern.clamp(0.0, (PATTERNS - 1) as f32) as u8,
                if bars.is_finite() {
                    bars.clamp(0.0, 999.0) as u32
                } else {
                    0
                },
            );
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
        let len = libm::roundf(ctx.params[LENGTH]).clamp(1.0, STEPS as f32) as u64;
        let st = step_ticks(ctx.params[RATE]);
        // A newly built lane can join a running transport during a live
        // graph replacement. Start on its current loop without walking
        // through every step since tick zero.
        if !t.playing || t.restarted || self.decided_until == 0 {
            self.release_all(ctx);
            self.record_count = 0;
            // Start (or restart) on the requested pattern, aligned to the
            // loop grid from tick 0, so a seek lands mid-pattern correctly.
            let now = libm::floor(t.tick_at(t.frame) / st).max(0.0) as u64;
            self.started_at = now - now % len;
            self.current = self.wanted(self.started_at, st, song_mode, param);
            self.decided_until = self.started_at;
            self.from_tick = t.tick_at(t.frame);
            if !t.playing {
                self.now = None;
                return;
            }
        }
        let (first, end) = (t.frame, t.frame + ctx.frames as u64);
        let swing = f64::from(ctx.params[SWING]) * 0.5 * st;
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
            if k < self.started_at {
                continue;
            }
            let d = self.decide(k, len, st, song_mode, param);
            let index = usize::from(d.index);
            let step = self.steps[usize::from(d.pattern) * STEPS + index];
            if step.velocity <= 0.0 {
                continue;
            }
            let shift = if index % 2 == 1 { swing } else { 0.0 };
            let base = (k as f64 * st + shift + f64::from(step.micro) * st).max(0.0);
            let spacing = st / f64::from(step.ratchet);
            let gate = if step.ratchet > 1 {
                (0.5 * spacing).min(f64::from(step.length) * st)
            } else {
                f64::from(step.length) * st
            };
            let mut decided = None;
            for hit in 0..step.ratchet {
                let tick = base + f64::from(hit) * spacing;
                let at = t.frame_of(tick);
                if at < first || at >= end || tick < self.from_tick {
                    continue;
                }
                // Condition and chance are decided once per step.
                let plays = *decided.get_or_insert_with(|| {
                    !muted
                        && step.condition.passes(d.lap, fill)
                        && roll(seed, d.lap, index) < step.probability
                });
                if !plays {
                    break;
                }
                if hit == 0 {
                    self.lock(ctx, at - first, &step);
                }
                let root = step.pitch + transpose;
                let off = t.frame_of(tick + gate).max(at + 1);
                // Ratchet hits fade slightly, so repeats read as a roll.
                let velocity = step.velocity * (1.0 - 0.12 * hit as f32).max(0.3);
                let chord = step.chord.iter().filter(|&&n| n != 0);
                for pitch in
                    core::iter::once(root).chain(chord.map(|&n| root + f32::from(n) / 12.0))
                {
                    let id = self.hold(ctx, at, pitch, off);
                    Self::emit(
                        ctx,
                        at - first,
                        EventKind::NoteOn {
                            id,
                            pitch,
                            velocity,
                        },
                    );
                }
            }
        }

        // Save grid transitions, using the same sample boundary as the
        // sequencer scheduler. Most blocks extend the latest entry only.
        let first_step = libm::floor(t0 / st).max(0.0) as u64;
        let last_step = libm::floor(t.tick_at(end - 1) / st).max(0.0) as u64;
        for k in first_step..=last_step {
            if let Some(decision) = self.remembered_decision(k) {
                self.remember_record_step(
                    t.frame_of(k as f64 * st).clamp(first, end - 1),
                    decision,
                );
            }
        }
        self.record_end = end;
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_sdk::EventQueue;

    const SR: f64 = 48_000.0;
    /// At 187.5 BPM a frame is exactly 1/16 tick and a 1/16 step is 3840
    /// frames.
    const TEMPO: f64 = 187.5;
    const STEP_FRAMES: u64 = 3_840;

    fn params() -> Vec<f32> {
        PARAMS.iter().map(|p| p.default).collect()
    }

    /// Plays `frames` in blocks of `block`; returns (absolute frame, event).
    fn run(
        seq: &mut Seq,
        frames: u64,
        block: u64,
        mut params_at: impl FnMut(u64) -> Vec<f32>,
    ) -> Vec<(u64, EventKind)> {
        let mut out = Vec::new();
        let mut q = EventQueue::new();
        let mut frame = 0;
        while frame < frames {
            let n = block.min(frames - frame);
            let transport = Transport {
                playing: true,
                tempo: TEMPO,
                sample_rate: SR,
                frame,
                restarted: frame == 0,
                ..Transport::default()
            };
            q.clear();
            let p = params_at(frame);
            seq.process(&mut ProcessContext {
                connected_inputs: 0,
                frames: n as usize,
                params: &p,
                events: &[],
                events_out: &mut q,
                transport: &transport,
                inputs: &[],
                outputs: &mut [],
            });
            q.sort();
            out.extend(
                q.as_slice()
                    .iter()
                    .map(|e| (frame + u64::from(e.offset), e.kind)),
            );
            frame += n;
        }
        out
    }

    #[test]
    fn recording_uses_rendered_short_lane_decisions_at_sample_boundaries() {
        for block in [127, 128, 257] {
            let mut seq = Seq::new();
            run(&mut seq, 5 * STEP_FRAMES, block, |frame| {
                let mut p = params();
                p[LENGTH] = 3.0;
                if frame > 0 {
                    p[PATTERN] = 2.0;
                }
                p
            });
            assert_eq!(seq.record_target(0), Some((0, 0)));
            // Nearest step: just ahead of a step is that step.
            assert_eq!(seq.record_target(STEP_FRAMES / 2 - 1), Some((0, 0)));
            assert_eq!(seq.record_target(STEP_FRAMES / 2), Some((0, 1)));
            assert_eq!(seq.record_target(STEP_FRAMES - 1), Some((0, 1)));
            assert_eq!(seq.record_target(STEP_FRAMES), Some((0, 1)));
            assert_eq!(seq.record_target(3 * STEP_FRAMES - 1), Some((2, 0)));
            assert_eq!(seq.record_target(3 * STEP_FRAMES), Some((2, 0)));
            // The newest step's second half waits for the step after it.
            assert_eq!(seq.record_target(4 * STEP_FRAMES + 100), Some((2, 1)));
            assert_eq!(seq.record_target(5 * STEP_FRAMES - 1), None);
            assert_eq!(seq.record_target(5 * STEP_FRAMES), None);
            seq.reset(&params());
            assert_eq!(seq.record_target(3 * STEP_FRAMES), None);
        }
    }

    fn ons(events: &[(u64, EventKind)]) -> Vec<u64> {
        events
            .iter()
            .filter(|(_, k)| matches!(k, EventKind::NoteOn { .. }))
            .map(|(f, _)| *f)
            .collect()
    }

    fn step(fields: &[f32]) -> Seq {
        let mut s = Seq::new();
        assert!(s.write_data(0, fields));
        s
    }

    #[test]
    fn a_chord_starts_every_note_together_and_releases_each_at_the_gate() {
        // C4 with a minor triad on top: 0, +3, +7, and +12, gate half a step.
        let mut fields = [0.0f32; FIELDS];
        fields[..5].copy_from_slice(&[0.0, 0.8, 1.0, 0.0, 0.5]);
        fields[6] = 2.0; // two ratchet hits
        for k in 0..LOCKS {
            fields[7 + 2 * k] = -1.0;
        }
        fields[CHORD_FIELD..CHORD_FIELD + 3].copy_from_slice(&[3.0, 7.0, 12.0]);
        let mut s = step(&fields);
        let events = run(&mut s, STEP_FRAMES, 128, |_| params());
        let on_at = |frame: u64| -> Vec<f32> {
            events
                .iter()
                .filter_map(|(f, k)| match k {
                    EventKind::NoteOn { pitch, .. } if *f == frame => Some(*pitch),
                    _ => None,
                })
                .collect()
        };
        let chord = [0.0, 0.25, 7.0 / 12.0, 1.0];
        assert_eq!(on_at(0), chord);
        assert_eq!(on_at(1_920), chord, "the ratchet repeats the whole chord");
        // Every note is released before its retrigger, none left hanging.
        let offs = events
            .iter()
            .filter(|(_, k)| matches!(k, EventKind::NoteOff { .. }))
            .count();
        assert_eq!(offs, 8);
    }

    #[test]
    fn records_from_before_chords_play_no_chord() {
        // The 15-field layout older patches carry.
        let mut fields = [0.0f32; 7 + 2 * LOCKS];
        fields[..5].copy_from_slice(&[0.0, 0.8, 1.0, 0.0, 0.5]);
        fields[6] = 1.0;
        for k in 0..LOCKS {
            fields[7 + 2 * k] = -1.0;
        }
        let mut s = step(&fields);
        assert_eq!(ons(&run(&mut s, STEP_FRAMES, 128, |_| params())), [0]);
        // A multi-step write must use the full layout.
        let mut two = Seq::new();
        assert!(!two.write_data(0, &[fields, fields].concat()));
    }

    #[test]
    fn ratchets_split_the_step_evenly() {
        let mut s = step(&[0.0, 1.0, 1.0, 0.0, 0.5, 0.0, 4.0]);
        let on = ons(&run(&mut s, STEP_FRAMES, 128, |_| params()));
        assert_eq!(on, [0, 960, 1_920, 2_880]);
    }

    #[test]
    fn mute_silences_trigs_but_lets_sounding_notes_end() {
        // A long note on step 0 of every loop; muted from loop 2 on.
        let loop_frames = 16 * STEP_FRAMES;
        let mut s = step(&[0.0, 1.0, 1.0, 0.0, 8.0]);
        let events = run(&mut s, 4 * loop_frames, 128, |f| {
            let mut p = params();
            p[MUTE] = f32::from(u8::from(f >= loop_frames + 128));
            p
        });
        assert_eq!(ons(&events), [0, loop_frames]);
        let offs: Vec<u64> = events
            .iter()
            .filter(|(_, k)| matches!(k, EventKind::NoteOff { .. }))
            .map(|(f, _)| *f)
            .collect();
        assert_eq!(offs, [8 * STEP_FRAMES, loop_frames + 8 * STEP_FRAMES]);
    }

    #[test]
    fn conditions_choose_loops() {
        let loop_frames = 16 * STEP_FRAMES;
        let loops_played = |code: f32, fill: bool| {
            let mut s = step(&[0.0, 1.0, 1.0, 0.0, 0.5, code]);
            let on = ons(&run(&mut s, 8 * loop_frames, 512, |_| {
                let mut p = params();
                p[FILL] = f32::from(u8::from(fill));
                p
            }));
            on.iter().map(|f| f / loop_frames).collect::<Vec<_>>()
        };
        assert_eq!(loops_played(0.0, false), [0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(
            loops_played(Condition::Every { a: 2, b: 4 }.code(), false),
            [1, 5]
        );
        assert_eq!(
            loops_played(Condition::Every { a: 1, b: 3 }.code(), false),
            [0, 3, 6]
        );
        assert_eq!(loops_played(Condition::First.code(), false), [0]);
        assert_eq!(
            loops_played(Condition::NotFirst.code(), false),
            [1, 2, 3, 4, 5, 6, 7]
        );
        assert_eq!(
            loops_played(Condition::Fill.code(), false),
            Vec::<u64>::new()
        );
        assert_eq!(loops_played(Condition::Fill.code(), true).len(), 8);
        assert_eq!(
            loops_played(Condition::NotFill.code(), true),
            Vec::<u64>::new()
        );
        for c in [
            Condition::Always,
            Condition::Fill,
            Condition::NotFill,
            Condition::First,
            Condition::NotFirst,
            Condition::Every { a: 3, b: 8 },
        ] {
            assert_eq!(Condition::from_code(c.code()), c);
        }
    }

    #[test]
    fn a_requested_pattern_starts_on_the_next_downbeat() {
        let mut s = Seq::new();
        s.write_data(0, &[0.0, 1.0]); // pattern 0, step 0
        s.write_data(STEPS + 2, &[0.5, 1.0]); // pattern 1, step 2
        let loop_frames = 16 * STEP_FRAMES;
        // Request pattern 1 a quarter of the way into the first loop.
        let events = run(&mut s, 3 * loop_frames, 128, |frame| {
            let mut p = params();
            p[PATTERN] = if frame >= loop_frames / 4 { 1.0 } else { 0.0 };
            p
        });
        let on = ons(&events);
        assert_eq!(
            on,
            [
                0,
                loop_frames + 2 * STEP_FRAMES,
                2 * loop_frames + 2 * STEP_FRAMES
            ]
        );
    }

    #[test]
    fn song_mode_follows_the_arrangement_and_loops() {
        let mut s = Seq::new();
        s.write_data(0, &[0.0, 1.0]); // pattern 0: step 0
        s.write_data(STEPS + 8, &[0.5, 1.0]); // pattern 1: step 8
        s.write_data(SONG_BASE, &[0.0, 1.0]); // 1 bar of pattern 0
        s.write_data(SONG_BASE + 1, &[1.0, 2.0]); // 2 bars of pattern 1
        let bar = 16 * STEP_FRAMES;
        let on = ons(&run(&mut s, 5 * bar, 333, |_| {
            let mut p = params();
            p[SONG] = 1.0;
            p
        }));
        // Bar 0: pattern 0; bars 1, 2: pattern 1 (step 8); bar 3: loops to 0.
        assert_eq!(
            on,
            [
                0,
                bar + 8 * STEP_FRAMES,
                2 * bar + 8 * STEP_FRAMES,
                3 * bar,
                4 * bar + 8 * STEP_FRAMES
            ]
        );
        assert_eq!(s.song_row_at(2.5 * BAR_TICKS), Some((1, 1)));
        assert_eq!(Seq::new().song_row_at(0.0), None);
    }

    #[test]
    fn locks_land_with_their_trig_and_release_at_the_next() {
        let mut s = Seq::new();
        // Step 0 locks param 3 to 2000; step 4 has no lock.
        s.write_data(0, &[0.0, 1.0, 1.0, 0.0, 0.5, 0.0, 1.0, 3.0, 2_000.0]);
        s.write_data(4, &[0.0, 1.0]);
        let events = run(&mut s, 5 * STEP_FRAMES, 128, |_| params());
        let at0: Vec<u8> = events
            .iter()
            .filter(|(f, _)| *f == 0)
            .map(|(_, k)| k.order())
            .collect();
        assert!(events.contains(&(
            0,
            EventKind::Lock {
                param: 3,
                value: 2_000.0
            }
        )));
        let lock = EventKind::Lock {
            param: 0,
            value: 0.0,
        }
        .order();
        let note = EventKind::NoteOn {
            id: confu_sdk::NoteId(0),
            pitch: 0.0,
            velocity: 1.0,
        }
        .order();
        assert_eq!(at0, [lock, note], "lock before note on the same sample");
        assert!(events.contains(&(4 * STEP_FRAMES, EventKind::Unlock { param: 3 })));
    }

    #[test]
    fn output_does_not_depend_on_block_size() {
        let mut fields = Vec::new();
        for i in 0..16 {
            let f = i as f32;
            fields.extend([
                f / 12.0,                           // pitch
                if i % 3 == 0 { 0.0 } else { 0.9 }, // velocity
                0.7,                                // probability
                (f / 16.0) - 0.4,                   // micro
                0.3,                                // length
                [0.0, 21.0, 3.0, 4.0][i % 4],       // condition
                1.0 + (i % 4) as f32,               // ratchet
                2.0,
                f, // a lock
                -1.0,
                0.0,
                -1.0,
                0.0,
                -1.0,
                0.0,
            ]);
        }
        let render = |block: u64| {
            let mut s = Seq::new();
            assert!(s.write_data(0, &fields));
            run(&mut s, 3 * 16 * STEP_FRAMES, block, |_| {
                let mut p = params();
                p[SWING] = 0.4;
                p[SEED] = 9.0;
                p
            })
        };
        let reference = render(128);
        assert!(ons(&reference).len() > 40);
        for block in [1, 37, 1_000, 4_096] {
            assert_eq!(render(block), reference, "block {block}");
        }
    }
}

#[cfg(test)]
mod telemetry_tests {
    use super::*;
    use confu_sdk::EventQueue;

    #[test]
    fn telemetry_reports_the_step_and_lap_under_the_playhead() {
        // 187.5 BPM: one 1/16 step is 3840 frames. A 5-step track.
        let mut seq = Seq::new();
        let mut p: Vec<f32> = PARAMS.iter().map(|p| p.default).collect();
        p[LENGTH] = 5.0;
        let mut q = EventQueue::new();
        let mut out = [0.0; 4];
        assert_eq!(seq.telemetry(&mut out), 0, "nothing while stopped");
        let mut frame = 0;
        // Run to the middle of global step 12: lap 2, step 2.
        while frame < 12 * 3_840 + 1_000 {
            let transport = Transport {
                playing: true,
                tempo: 187.5,
                sample_rate: 48_000.0,
                frame,
                restarted: frame == 0,
                ..Transport::default()
            };
            seq.process(&mut ProcessContext {
                connected_inputs: 0,
                frames: 128,
                params: &p,
                events: &[],
                events_out: &mut q,
                transport: &transport,
                inputs: &[],
                outputs: &mut [],
            });
            q.clear();
            frame += 128;
        }
        assert_eq!(seq.telemetry(&mut out), TELEMETRY);
        assert_eq!(&out[..3], &[0.0, 2.0, 2.0]);
    }
}
