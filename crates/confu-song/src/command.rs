//! Commands: the only way to change a [`Project`].
//!
//! Every command is an assignment ("this place now holds this value"), so
//! applying one returns its exact inverse, the assignment of the old value,
//! taken from the project at apply time. No inverse is ever written by hand,
//! which is what makes undo exact by construction.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::automation::{Lane, Lfo, check_lanes, check_lfos};
use crate::compile::{ACCENT_PARAM, accent_lock_index};
use crate::error::ProjectError;
use crate::project::{
    BAR_STEPS, BARS, DEFAULT_TEMPO, MAX_BARS, MAX_LOCKS, MAX_PATTERNS, MAX_SONGS, PATTERN_NAME,
    Pattern, PatternId, Project, Row, SCENES, SONG_NAME, SONG_ROWS, STEPS, Scene, Sequence, Song,
    SongId, Step, Steps, TEMPO_RANGE, Track, check_name, check_range,
};
use crate::project::{Input, check_midi_channel};
use crate::{BlockId, TopologyEdit};

/// A change to a project.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Bind one immutable PCM asset to a sampler.
    SetSample {
        /// Stable instrument ID.
        block: BlockId,
        /// New sample or none.
        sample: Option<crate::project::SampleRef>,
    },
    /// A song's tempo in BPM, within [`TEMPO_RANGE`].
    SetTempo {
        /// The song.
        song: SongId,
        /// Beats per minute.
        tempo: f64,
    },
    /// A song's swing, `0..=1`.
    SetSwing {
        /// The song.
        song: SongId,
        /// Swing.
        swing: f64,
    },
    /// Change the display name of a track without replacing its audio graph.
    SetTrackName {
        /// Stable track ID.
        track: BlockId,
        /// Display name.
        name: String,
    },
    /// Change a track's colour; `None` returns it to its role's colour.
    SetTrackColour {
        /// Stable track ID.
        track: BlockId,
        /// A palette name or `#rrggbb`.
        colour: Option<String>,
    },
    /// Claim a MIDI channel for a track; `None` follows the selection.
    SetTrackMidiChannel {
        /// Stable track ID.
        track: BlockId,
        /// 1 to 16.
        channel: Option<u8>,
    },
    /// Set the audio input a track samples or hears its gear on; `None`
    /// takes none.
    SetTrackInput {
        /// Stable track ID.
        track: BlockId,
        /// Logical inputs.
        input: Option<Input>,
    },
    /// A param override for a block; `None` removes it (the
    /// descriptor default applies).
    SetParam {
        /// Stable document block ID.
        block: u32,
        /// Param id.
        id: String,
        /// New value, or none.
        value: Option<f64>,
    },
    /// One step; `None` clears it.
    SetStep {
        /// Stable track ID.
        track: BlockId,
        /// The pattern.
        pattern: PatternId,
        /// Step index.
        step: usize,
        /// New step, or none.
        value: Option<Step>,
    },
    /// Move a melodic note to an empty step, or change its pitch in place.
    MoveNote {
        /// Stable track ID.
        track: BlockId,
        /// The pattern.
        pattern: PatternId,
        /// Original step.
        from: usize,
        /// Destination step.
        to: usize,
        /// Destination note, in semitones above the track's root.
        note: i32,
    },
    /// Change one property of a step, as a gesture on its pad does. An empty
    /// step starts from the track's default step. The inverse restores the
    /// whole old step, so undo is exact.
    EditStep {
        /// Stable track ID.
        track: BlockId,
        /// The pattern.
        pattern: PatternId,
        /// Step index.
        step: usize,
        /// The change.
        edit: StepEdit,
    },
    /// All the steps of one track's sequence in a pattern (paste, clear).
    SetSteps {
        /// Stable track ID.
        track: BlockId,
        /// The pattern.
        pattern: PatternId,
        /// The steps.
        steps: Steps,
    },
    /// One bar of one track's sequence (bar paste). Only those
    /// [`BAR_STEPS`] steps change; the rest of the sequence is kept.
    SetBar {
        /// Stable track ID.
        track: BlockId,
        /// The pattern.
        pattern: PatternId,
        /// Bar index, `< BARS`.
        bar: usize,
        /// The bar's steps.
        steps: Box<[Option<Step>; BAR_STEPS]>,
    },
    /// How many steps a track's sequence in a pattern plays, `1..=STEPS`.
    /// Steps past the length are kept.
    SetLength {
        /// Stable track ID.
        track: BlockId,
        /// The pattern.
        pattern: PatternId,
        /// Steps.
        length: u32,
    },
    /// A sequence's automation lanes, whole (they are small; drawing a
    /// curve replaces them, and a drag is one gesture).
    SetLanes {
        /// Stable track ID.
        track: BlockId,
        /// The pattern.
        pattern: PatternId,
        /// The lanes.
        lanes: Vec<Lane>,
    },
    /// A track's LFOs, whole; they run in every pattern.
    SetLfos {
        /// Stable track ID.
        track: BlockId,
        /// The LFOs.
        lfos: Vec<Lfo>,
    },
    /// A song's rows, whole (a short list; edits replace it).
    SetRows {
        /// The song.
        song: SongId,
        /// The rows.
        rows: Vec<Row>,
    },
    /// A new pattern in the bank: a copy of `copy`'s sequences (the two
    /// then change apart), or every track's default sequence.
    AddPattern {
        /// Its ID, unused so far.
        pattern: PatternId,
        /// Its name.
        name: String,
        /// The pattern to copy, if any.
        copy: Option<PatternId>,
        /// Its place in the bank's display order.
        at: usize,
    },
    /// Remove a pattern, and every song row that plays it. The bank keeps
    /// at least one.
    RemovePattern(PatternId),
    /// Rename a pattern.
    RenamePattern {
        /// The pattern.
        pattern: PatternId,
        /// Its new name.
        name: String,
    },
    /// Move a pattern in the bank's display order.
    MovePattern {
        /// The pattern.
        pattern: PatternId,
        /// Its new place.
        at: usize,
    },
    /// A new song: a copy of `copy`'s tempo, swing and rows, or an empty
    /// song at [`DEFAULT_TEMPO`].
    AddSong {
        /// Its ID, unused so far.
        song: SongId,
        /// Its name.
        name: String,
        /// The song to copy, if any.
        copy: Option<SongId>,
        /// Its place in display order.
        at: usize,
    },
    /// Remove a song. The project keeps at least one.
    RemoveSong(SongId),
    /// Rename a song.
    RenameSong {
        /// The song.
        song: SongId,
        /// Its new name.
        name: String,
    },
    /// Move a song in display order.
    MoveSong {
        /// The song.
        song: SongId,
        /// Its new place.
        at: usize,
    },
    /// One scene, whole (capture, clear).
    SetScene {
        /// Scene index, `< SCENES`.
        index: usize,
        /// The scene.
        scene: Box<Scene>,
    },
    /// An edit to the signal chains or sequencer lanes.
    Topology(TopologyEdit),
    /// The exact inverse of a successful structural edit, used by history.
    #[doc(hidden)]
    RestoreProject(Box<Project>),
    /// Several commands applied as one: all or nothing, undone as one.
    Batch(Vec<Command>),
}

/// A focused edit to a step.
#[derive(Clone, Debug, PartialEq)]
pub enum StepEdit {
    /// Back to the track's default step (root note, normal velocity).
    Reset,
    /// `0..=1`.
    Velocity(f64),
    /// Melodic note, in semitones above the track's root.
    Note(i32),
    /// Replace the notes and velocity from one performance gesture.
    Played {
        /// Root of the played notes relative to the track root.
        note: i32,
        /// Remaining notes as canonical intervals from `note`.
        chord: Vec<i32>,
        /// The gesture's velocity.
        velocity: f64,
    },
    /// Timing offset, `-0.5..=0.5` of a step.
    Micro(f64),
    /// Chance the step plays, `0..=1`.
    Chance(f64),
    /// Trig condition code.
    Condition(u32),
    /// Hits in the step.
    Ratchet(u32),
    /// The note's own gate in steps; `None` plays the track's gate.
    Length(Option<f64>),
    /// Accent.
    Accent(bool),
    /// Pitch in semitones from the voice's current tuning, as a lock on the
    /// track's [`crate::Track::pitch_param`]; 0 removes the lock.
    Pitch(f64),
    /// Lock a param of the track's instrument; `None` unlocks it.
    Lock(String, Option<f64>),
    /// The step's chord: extra notes in semitones from its note (canonical
    /// form, see [`Step::chord`]); empty plays the note alone.
    Chord(Vec<i32>),
}

/// The target of a batch that only edits steps of one sequence.
fn steps_target(commands: &[Command]) -> Option<Target> {
    let mut at = None;
    let mut steps = Vec::with_capacity(commands.len());
    for command in commands {
        let Some(Target::Step(track, pattern, step)) = command.target() else {
            return None;
        };
        if *at.get_or_insert((track, pattern)) != (track, pattern) {
            return None;
        }
        steps.push(step);
    }
    let (track, pattern) = at?;
    steps.sort_unstable();
    steps.dedup();
    Some(Target::Steps(track, pattern, steps))
}

/// What a command assigns to. Two commands with the same target overwrite
/// each other, which is what lets a gesture hold it and keep its values
/// as one undo step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A song's tempo.
    Tempo(SongId),
    /// A song's swing.
    Swing(SongId),
    /// The display name of a track.
    TrackName(BlockId),
    /// The colour of a track.
    TrackColour(BlockId),
    /// The MIDI channel a track claims.
    TrackMidiChannel(BlockId),
    /// A track's audio input.
    TrackInput(BlockId),
    /// One param override.
    Param(u32, String),
    /// One step.
    Step(BlockId, PatternId, usize),
    /// Several steps of one sequence, edited together (sorted).
    Steps(BlockId, PatternId, Vec<usize>),
    /// All the steps of one sequence.
    Sequence(BlockId, PatternId),
    /// A sequence's length.
    Length(BlockId, PatternId),
    /// A sequence's lanes.
    Lanes(BlockId, PatternId),
    /// A track's LFOs.
    Lfos(BlockId),
    /// A song's rows.
    Rows(SongId),
    /// A pattern's name.
    PatternName(PatternId),
    /// A song's name.
    SongName(SongId),
    /// One scene.
    Scene(usize),
}

impl Target {
    /// Whether an edit to `self` can change what an edit to `other` reads
    /// or writes. Two commands whose targets do not overlap commute, so
    /// their undo steps may interleave. Step edits restore the whole step,
    /// and a sequence's length and lanes reach every step, so the parts of
    /// one sequence overlap by step.
    pub fn overlaps(&self, other: &Target) -> bool {
        use Target::{Lanes, Length, Sequence, Step, Steps};
        fn steps(t: &Target) -> Option<(BlockId, PatternId, Option<&[usize]>)> {
            match t {
                Step(track, pattern, step) => {
                    Some((*track, *pattern, Some(core::slice::from_ref(step))))
                }
                Steps(track, pattern, steps) => Some((*track, *pattern, Some(steps))),
                Sequence(track, pattern) | Length(track, pattern) | Lanes(track, pattern) => {
                    Some((*track, *pattern, None))
                }
                _ => None,
            }
        }
        match (steps(self), steps(other)) {
            (Some((t, p, a)), Some((u, q, b))) => {
                (t, p) == (u, q)
                    && match (a, b) {
                        (Some(a), Some(b)) => a.iter().any(|s| b.contains(s)),
                        _ => true,
                    }
            }
            _ => self == other,
        }
    }
}

impl Command {
    /// Every place this command assigns to, a batch's included; `None`
    /// when it changes the song's structure, which no target names.
    pub fn places(&self) -> Option<Vec<Target>> {
        match self {
            Self::Batch(commands) => {
                let mut places = Vec::with_capacity(commands.len());
                for command in commands {
                    places.extend(command.places()?);
                }
                Some(places)
            }
            Self::EditStep {
                track,
                pattern,
                step,
                edit: StepEdit::Played { .. },
            } => Some(vec![Target::Step(*track, *pattern, *step)]),
            _ => Some(vec![self.target()?]),
        }
    }

    /// What this command assigns to; `None` for a batch.
    pub fn target(&self) -> Option<Target> {
        Some(match self {
            Self::SetTempo { song, .. } => Target::Tempo(*song),
            Self::SetSwing { song, .. } => Target::Swing(*song),
            Self::SetTrackName { track, .. } => Target::TrackName(*track),
            Self::SetTrackColour { track, .. } => Target::TrackColour(*track),
            Self::SetTrackMidiChannel { track, .. } => Target::TrackMidiChannel(*track),
            Self::SetTrackInput { track, .. } => Target::TrackInput(*track),
            Self::SetParam { block, id, .. } => Target::Param(*block, id.clone()),
            Self::SetStep {
                track,
                pattern,
                step,
                ..
            } => Target::Step(*track, *pattern, *step),
            Self::EditStep {
                edit: StepEdit::Played { .. },
                ..
            } => return None,
            Self::EditStep {
                track,
                pattern,
                step,
                ..
            } => Target::Step(*track, *pattern, *step),
            Self::SetSteps { track, pattern, .. } => Target::Sequence(*track, *pattern),
            Self::SetLength { track, pattern, .. } => Target::Length(*track, *pattern),
            Self::SetLanes { track, pattern, .. } => Target::Lanes(*track, *pattern),
            Self::SetLfos { track, .. } => Target::Lfos(*track),
            Self::SetRows { song, .. } => Target::Rows(*song),
            Self::RenamePattern { pattern, .. } => Target::PatternName(*pattern),
            Self::RenameSong { song, .. } => Target::SongName(*song),
            Self::SetScene { index, .. } => Target::Scene(*index),
            // A lock dragged across picked steps: one batch per move, all
            // one gesture while they touch the same steps.
            Self::Batch(commands) => return steps_target(commands),
            Self::SetSample { .. }
            | Self::SetBar { .. }
            | Self::MoveNote { .. }
            | Self::AddPattern { .. }
            | Self::RemovePattern(_)
            | Self::MovePattern { .. }
            | Self::AddSong { .. }
            | Self::RemoveSong(_)
            | Self::MoveSong { .. }
            | Self::Topology(_)
            | Self::RestoreProject(_) => {
                return None;
            }
        })
    }

    /// Applies a command a client sent and returns its inverse. It must
    /// match its [`crate::registry`] entry, and each param value or lock it
    /// brings must lie in the param's range, unless that value is already
    /// in its place: a project may hold values outside a range (narrowed
    /// since it was saved), and keeping one is not bringing it in.
    pub fn admit(self, project: &mut Project) -> Result<Command, ProjectError> {
        crate::registry::check(&self.to_value())?;
        self.run(project, true)
    }

    /// Applies the command and returns its inverse. On error the project is
    /// unchanged (a batch rolls back the commands it already applied).
    pub fn apply(self, project: &mut Project) -> Result<Command, ProjectError> {
        self.run(project, false)
    }

    /// [`Self::apply`]; for a `client`, with [`Self::admit`]'s ranges.
    fn run(self, project: &mut Project, client: bool) -> Result<Command, ProjectError> {
        match self {
            Self::SetSample { block, sample } => Ok(Self::SetSample {
                block,
                sample: project
                    .set_sample(block, sample)
                    .map_err(|why| invalid(why.into()))?,
            }),
            Self::SetTempo { song, tempo } => {
                if !(TEMPO_RANGE.0..=TEMPO_RANGE.1).contains(&tempo) {
                    return Err(out_of_range(format!(
                        "tempo {tempo} outside {TEMPO_RANGE:?}"
                    )));
                }
                let s = song_mut(project, song)?;
                Ok(Self::SetTempo {
                    song,
                    tempo: core::mem::replace(&mut s.tempo, tempo),
                })
            }
            Self::SetSwing { song, swing } => {
                if !(0.0..=1.0).contains(&swing) {
                    return Err(out_of_range(format!("swing {swing} outside 0..=1")));
                }
                let s = song_mut(project, song)?;
                Ok(Self::SetSwing {
                    song,
                    swing: core::mem::replace(&mut s.swing, swing),
                })
            }
            Self::SetTrackName { track, name } => {
                let lane = project
                    .tracks
                    .iter_mut()
                    .find(|lane| lane.seq == track)
                    .ok_or_else(|| not_found(format!("no track {track}")))?;
                Ok(Self::SetTrackName {
                    track,
                    name: core::mem::replace(&mut lane.name, name),
                })
            }
            Self::SetTrackColour { track, colour } => {
                if let Some(colour) = &colour {
                    crate::project::check_colour(colour).map_err(invalid)?;
                }
                let lane = project
                    .tracks
                    .iter_mut()
                    .find(|lane| lane.seq == track)
                    .ok_or_else(|| not_found(format!("no track {track}")))?;
                Ok(Self::SetTrackColour {
                    track,
                    colour: core::mem::replace(&mut lane.colour, colour),
                })
            }
            Self::SetTrackMidiChannel { track, channel } => {
                if let Some(channel) = channel {
                    check_midi_channel(channel).map_err(out_of_range)?;
                }
                let lane = track_mut(project, track)?;
                Ok(Self::SetTrackMidiChannel {
                    track,
                    channel: core::mem::replace(&mut lane.midi_channel, channel),
                })
            }
            Self::SetTrackInput { track, input } => {
                if let Some(input) = input {
                    input.check().map_err(out_of_range)?;
                }
                let lane = track_mut(project, track)?;
                Ok(Self::SetTrackInput {
                    track,
                    input: core::mem::replace(&mut lane.input, input),
                })
            }
            Self::SetParam { block, id, value } => {
                project
                    .check_param(block, &id, value.unwrap_or(0.0))
                    .map_err(invalid)?;
                if client
                    && let Some(v) = value
                    && project.param(block, &id) != Some(v)
                    && let Some(d) = project.block_descriptor(block)
                {
                    check_range(d, &id, v).map_err(out_of_range)?;
                }
                let old = match value {
                    Some(v) => project
                        .params
                        .entry(block)
                        .or_default()
                        .insert(id.clone(), v),
                    None => {
                        let map = project.params.get_mut(&block);
                        let old = map.and_then(|m| m.remove(&id));
                        if project.params.get(&block).is_some_and(|m| m.is_empty()) {
                            project.params.remove(&block);
                        }
                        old
                    }
                };
                Ok(Self::SetParam {
                    block,
                    id,
                    value: old,
                })
            }
            Self::SetStep {
                track,
                pattern,
                step,
                value,
            } => {
                if step >= STEPS {
                    return Err(not_found(format!("no step {step}")));
                }
                let (t, sequence) = sequence_mut(project, track, pattern)?;
                if let Some(s) = &value {
                    Project::check_step(t, s).map_err(invalid)?;
                    if client {
                        check_locks(t, s, sequence.steps[step].as_ref())?;
                    }
                }
                // Writing what is there keeps shared or empty steps as they are.
                let old = if sequence.steps[step] == value {
                    value
                } else {
                    core::mem::replace(&mut sequence.steps[step], value)
                };
                Ok(Self::SetStep {
                    track,
                    pattern,
                    step,
                    value: old,
                })
            }
            Self::SetSteps {
                track,
                pattern,
                mut steps,
            } => {
                let (t, sequence) = sequence_mut(project, track, pattern)?;
                for (i, s) in steps.iter().enumerate() {
                    if let Some(s) = s {
                        Project::check_step(t, s).map_err(invalid)?;
                        if client {
                            check_locks(t, s, sequence.steps[i].as_ref())?;
                        }
                    }
                }
                core::mem::swap(&mut sequence.steps, &mut steps);
                Ok(Self::SetSteps {
                    track,
                    pattern,
                    steps,
                })
            }
            Self::SetBar {
                track,
                pattern,
                bar,
                mut steps,
            } => {
                if bar >= BARS {
                    return Err(not_found(format!("no bar {bar}")));
                }
                let (t, sequence) = sequence_mut(project, track, pattern)?;
                let start = bar * BAR_STEPS;
                for (i, s) in steps.iter().enumerate() {
                    if let Some(s) = s {
                        Project::check_step(t, s).map_err(invalid)?;
                        if client {
                            check_locks(t, s, sequence.steps[start + i].as_ref())?;
                        }
                    }
                }
                sequence.steps[start..start + BAR_STEPS].swap_with_slice(&mut steps[..]);
                Ok(Self::SetBar {
                    track,
                    pattern,
                    bar,
                    steps,
                })
            }
            Self::MoveNote {
                track,
                pattern,
                from,
                to,
                note,
            } => {
                if from >= STEPS || to >= STEPS {
                    return Err(out_of_range("note move is outside the sequence".into()));
                }
                let (lane, sequence) = sequence_mut(project, track, pattern)?;
                if !matches!(lane.kind, crate::TrackKind::Melodic { .. }) {
                    return Err(invalid("only melodic tracks have notes".into()));
                }
                if from != to && sequence.steps[to].is_some() {
                    return Err(invalid("that step already has a note".into()));
                }
                let original = sequence.steps[from]
                    .clone()
                    .ok_or_else(|| not_found("no note at the original step".into()))?;
                let next = Step {
                    note: Some(note),
                    ..original.clone()
                };
                Project::check_step(lane, &next).map_err(invalid)?;
                let steps = &mut sequence.steps;
                steps[from] = None;
                steps[to] = Some(next);
                let restore = Self::SetStep {
                    track,
                    pattern,
                    step: from,
                    value: Some(original),
                };
                Ok(if from == to {
                    restore
                } else {
                    Self::Batch(alloc::vec![
                        Self::SetStep {
                            track,
                            pattern,
                            step: to,
                            value: None
                        },
                        restore
                    ])
                })
            }
            Self::EditStep {
                track,
                pattern,
                step,
                edit,
            } => {
                if step >= STEPS {
                    return Err(not_found(format!("no step {step}")));
                }
                let lane = track_ref(project, track)?;
                let sequence = project
                    .sequence(track, pattern)
                    .ok_or_else(|| not_found(format!("no pattern {pattern}")))?;
                let current = &sequence.steps[step];
                let mut next = current.clone().unwrap_or_else(|| lane.default_step());
                let has_accent = accent_lock_index(lane, &next).is_some();
                let lock_count = |step: &Step| {
                    step.locks
                        .iter()
                        .filter(|(id, _)| id != ACCENT_PARAM)
                        .count()
                };
                let before = lock_count(&next) + usize::from(has_accent);
                match edit {
                    StepEdit::Reset => next = lane.default_step(),
                    StepEdit::Velocity(v) => next.velocity = v,
                    StepEdit::Note(n) => next.note = Some(n),
                    StepEdit::Played {
                        note,
                        chord,
                        velocity,
                    } => {
                        if step >= sequence.length as usize {
                            return Err(out_of_range(
                                "recording is outside the sequence length".into(),
                            ));
                        }
                        if current.is_some()
                            && next.note == Some(note)
                            && next.chord == chord
                            && next.velocity == velocity
                        {
                            return Ok(Self::EditStep {
                                track,
                                pattern,
                                step,
                                edit: StepEdit::Played {
                                    note,
                                    chord,
                                    velocity,
                                },
                            });
                        }
                        next.note = Some(note);
                        next.chord = chord;
                        next.velocity = velocity;
                    }
                    StepEdit::Micro(m) => next.micro = m,
                    StepEdit::Chance(c) => next.chance = c,
                    StepEdit::Condition(c) => next.condition = c,
                    StepEdit::Ratchet(r) => next.ratchet = r,
                    StepEdit::Length(l) => next.length = l,
                    StepEdit::Accent(a) => next.accent = a,
                    StepEdit::Chord(c) => next.chord = c,
                    StepEdit::Pitch(semitones) => {
                        let (id, base, (min, max)) = project
                            .pitch_base(lane)
                            .ok_or_else(|| invalid("this voice has no pitch to lock".into()))?;
                        let value = (semitones != 0.0)
                            .then(|| (base * libm::exp2(semitones / 12.0)).clamp(min, max));
                        set_lock(&mut next, id, value);
                    }
                    StepEdit::Lock(id, value) => set_lock(&mut next, &id, value),
                }
                if accent_lock_index(lane, &next).is_some() {
                    let after = lock_count(&next) + 1;
                    // Existing files and exact undo can retain an old overflow.
                    if after > MAX_LOCKS && after > before {
                        return Err(invalid(format!(
                            "An accented step fits {} parameter locks. Remove a lock or turn Accent Note off.",
                            MAX_LOCKS - 1
                        )));
                    }
                }
                Self::SetStep {
                    track,
                    pattern,
                    step,
                    value: Some(next),
                }
                .run(project, client)
            }
            Self::SetLength {
                track,
                pattern,
                length,
            } => {
                if !(1..=STEPS as u32).contains(&length) {
                    return Err(out_of_range(format!("length {length} outside 1..={STEPS}")));
                }
                let (_, sequence) = sequence_mut(project, track, pattern)?;
                Ok(Self::SetLength {
                    track,
                    pattern,
                    length: core::mem::replace(&mut sequence.length, length),
                })
            }
            Self::SetLanes {
                track,
                pattern,
                lanes,
            } => {
                let (t, sequence) = sequence_mut(project, track, pattern)?;
                check_lanes(&lanes, t.target_descriptor()).map_err(invalid)?;
                Ok(Self::SetLanes {
                    track,
                    pattern,
                    lanes: core::mem::replace(&mut sequence.lanes, lanes),
                })
            }
            Self::SetLfos { track, lfos } => {
                let t = project
                    .tracks
                    .iter_mut()
                    .find(|t| t.seq == track)
                    .ok_or_else(|| not_found(format!("no track {track}")))?;
                check_lfos(&lfos, t.target_descriptor()).map_err(invalid)?;
                Ok(Self::SetLfos {
                    track,
                    lfos: core::mem::replace(&mut t.lfos, lfos),
                })
            }
            Self::SetRows { song, rows } => {
                if rows.len() > SONG_ROWS {
                    return Err(invalid(format!("more than {SONG_ROWS} rows")));
                }
                for row in &rows {
                    if project.pattern(row.pattern).is_none() {
                        return Err(not_found(format!("no pattern {}", row.pattern)));
                    }
                    if !(1..=MAX_BARS).contains(&row.bars) {
                        return Err(out_of_range(format!(
                            "{} bars outside 1..={MAX_BARS}",
                            row.bars
                        )));
                    }
                }
                let s = song_mut(project, song)?;
                Ok(Self::SetRows {
                    song,
                    rows: core::mem::replace(&mut s.rows, rows),
                })
            }
            Self::AddPattern {
                pattern,
                name,
                copy,
                at,
            } => {
                if pattern.0 as usize >= MAX_PATTERNS || project.pattern(pattern).is_some() {
                    return Err(invalid(format!(
                        "pattern {pattern} is taken or not below {MAX_PATTERNS}"
                    )));
                }
                check_name(&name, PATTERN_NAME).map_err(invalid)?;
                if at > project.patterns.len() {
                    return Err(not_found(format!("no place {at} in the bank")));
                }
                let tracks = match copy {
                    // The copy shares its steps until either side writes.
                    Some(source) => project
                        .pattern(source)
                        .ok_or_else(|| not_found(format!("no pattern {source}")))?
                        .tracks
                        .clone(),
                    None => project
                        .tracks
                        .iter()
                        .map(|t| (t.seq, Sequence::default()))
                        .collect(),
                };
                project.patterns.insert(
                    at,
                    Pattern {
                        id: pattern,
                        name,
                        tracks,
                    },
                );
                Ok(Self::RemovePattern(pattern))
            }
            Self::RemovePattern(pattern) => {
                let index = pattern_index(project, pattern)?;
                if project.patterns.len() == 1 {
                    return Err(invalid("a project keeps at least one pattern".into()));
                }
                // Rows in any song may play it: the inverse is the whole
                // project, which shares its steps with this one.
                let before = project.clone();
                project.patterns.remove(index);
                for song in &mut project.songs {
                    song.rows.retain(|row| row.pattern != pattern);
                }
                Ok(Self::RestoreProject(Box::new(before)))
            }
            Self::RenamePattern { pattern, name } => {
                check_name(&name, PATTERN_NAME).map_err(invalid)?;
                let index = pattern_index(project, pattern)?;
                Ok(Self::RenamePattern {
                    pattern,
                    name: core::mem::replace(&mut project.patterns[index].name, name),
                })
            }
            Self::MovePattern { pattern, at } => {
                let index = pattern_index(project, pattern)?;
                if at >= project.patterns.len() {
                    return Err(not_found(format!("no place {at} in the bank")));
                }
                let moved = project.patterns.remove(index);
                project.patterns.insert(at, moved);
                Ok(Self::MovePattern { pattern, at: index })
            }
            Self::AddSong {
                song,
                name,
                copy,
                at,
            } => {
                if song.0 as usize >= MAX_SONGS || project.song(song).is_some() {
                    return Err(invalid(format!(
                        "song {song} is taken or not below {MAX_SONGS}"
                    )));
                }
                check_name(&name, SONG_NAME).map_err(invalid)?;
                if at > project.songs.len() {
                    return Err(not_found(format!("no place {at} among the songs")));
                }
                let (tempo, swing, rows) = match copy {
                    Some(source) => {
                        let s = project
                            .song(source)
                            .ok_or_else(|| not_found(format!("no song {source}")))?;
                        (s.tempo, s.swing, s.rows.clone())
                    }
                    None => (DEFAULT_TEMPO, 0.0, Vec::new()),
                };
                project.songs.insert(
                    at,
                    Song {
                        id: song,
                        name,
                        tempo,
                        swing,
                        rows,
                    },
                );
                Ok(Self::RemoveSong(song))
            }
            Self::RemoveSong(song) => {
                let index = song_index(project, song)?;
                if project.songs.len() == 1 {
                    return Err(invalid("a project keeps at least one song".into()));
                }
                let Song {
                    name,
                    tempo,
                    swing,
                    rows,
                    ..
                } = project.songs.remove(index);
                Ok(Self::Batch(alloc::vec![
                    Self::AddSong {
                        song,
                        name,
                        copy: None,
                        at: index,
                    },
                    Self::SetTempo { song, tempo },
                    Self::SetSwing { song, swing },
                    Self::SetRows { song, rows },
                ]))
            }
            Self::RenameSong { song, name } => {
                check_name(&name, SONG_NAME).map_err(invalid)?;
                let s = song_mut(project, song)?;
                Ok(Self::RenameSong {
                    song,
                    name: core::mem::replace(&mut s.name, name),
                })
            }
            Self::MoveSong { song, at } => {
                let index = song_index(project, song)?;
                if at >= project.songs.len() {
                    return Err(not_found(format!("no place {at} among the songs")));
                }
                let moved = project.songs.remove(index);
                project.songs.insert(at, moved);
                Ok(Self::MoveSong { song, at: index })
            }
            Self::SetScene { index, mut scene } => {
                if index >= SCENES {
                    return Err(not_found(format!("no scene {index}")));
                }
                // A missing pedal can't be captured: it keeps its values.
                for id in project.topology.missing.keys() {
                    match project.scenes[index].params.get(id) {
                        Some(kept) => scene.params.insert(*id, kept.clone()),
                        None => scene.params.remove(id),
                    };
                }
                for (slot, m) in scene
                    .params
                    .iter()
                    .filter(|(slot, _)| !project.topology.missing.contains_key(slot))
                {
                    if m.is_empty() {
                        return Err(invalid(format!("scene {index}: empty slot {slot}")));
                    }
                    for (id, v) in m {
                        project.check_param(*slot, id, *v).map_err(invalid)?;
                        let stored = project.scenes[index].params.get(slot);
                        if client
                            && project.param(*slot, id) != Some(*v)
                            && stored.and_then(|m| m.get(id)) != Some(v)
                            && let Some(d) = project.block_descriptor(*slot)
                        {
                            check_range(d, id, *v).map_err(out_of_range)?;
                        }
                    }
                }
                core::mem::swap(&mut project.scenes[index], &mut *scene);
                Ok(Self::SetScene { index, scene })
            }
            Self::Topology(edit) => {
                let mut next = project.clone();
                edit.apply(&mut next)?;
                if next == *project {
                    return Ok(Self::Topology(edit));
                }
                Ok(Self::RestoreProject(Box::new(core::mem::replace(
                    project, next,
                ))))
            }
            Self::RestoreProject(next) => Ok(Self::RestoreProject(Box::new(core::mem::replace(
                project, *next,
            )))),
            Self::Batch(commands) => {
                let mut inverses = Vec::with_capacity(commands.len());
                for c in commands {
                    match c.run(project, client) {
                        Ok(inverse) => inverses.push(inverse),
                        Err(e) => {
                            for inverse in inverses.into_iter().rev() {
                                inverse
                                    .apply(project)
                                    .expect("an inverse of an applied command applies");
                            }
                            return Err(e);
                        }
                    }
                }
                inverses.reverse();
                Ok(Self::Batch(inverses))
            }
        }
    }
}

/// The track with this ID.
fn track_ref(project: &Project, track: BlockId) -> Result<&Track, ProjectError> {
    project
        .tracks
        .iter()
        .find(|t| t.seq == track)
        .ok_or_else(|| not_found(format!("no track {track}")))
}

/// `track`, and its sequence in `pattern` to edit.
fn sequence_mut(
    project: &mut Project,
    track: BlockId,
    pattern: PatternId,
) -> Result<(&Track, &mut Sequence), ProjectError> {
    let t = project
        .tracks
        .iter()
        .find(|t| t.seq == track)
        .ok_or_else(|| not_found(format!("no track {track}")))?;
    let sequence = project
        .patterns
        .iter_mut()
        .find(|p| p.id == pattern)
        .ok_or_else(|| not_found(format!("no pattern {pattern}")))?
        .tracks
        .get_mut(&track)
        .expect("every pattern has a sequence for every track");
    Ok((t, sequence))
}

/// Where the pattern with this ID is in the bank.
fn pattern_index(project: &Project, pattern: PatternId) -> Result<usize, ProjectError> {
    project
        .patterns
        .iter()
        .position(|p| p.id == pattern)
        .ok_or_else(|| not_found(format!("no pattern {pattern}")))
}

/// Where the song with this ID is.
fn song_index(project: &Project, song: SongId) -> Result<usize, ProjectError> {
    project
        .songs
        .iter()
        .position(|s| s.id == song)
        .ok_or_else(|| not_found(format!("no song {song}")))
}

/// The song with this ID, to edit.
fn song_mut(project: &mut Project, song: SongId) -> Result<&mut Song, ProjectError> {
    project
        .songs
        .iter_mut()
        .find(|s| s.id == song)
        .ok_or_else(|| not_found(format!("no song {song}")))
}

/// A client's step: each lock in its param's range, unless the step it
/// replaces holds the same value for that param.
fn check_locks(track: &Track, step: &Step, old: Option<&Step>) -> Result<(), ProjectError> {
    let d = track.target_descriptor();
    for (id, v) in &step.locks {
        let kept = old.is_some_and(|old| old.locks.iter().any(|(k, w)| k == id && w == v));
        if !kept {
            check_range(d, id, *v).map_err(out_of_range)?;
        }
    }
    Ok(())
}

/// Sets or removes one lock, keeping the others in order.
fn set_lock(step: &mut Step, id: &str, value: Option<f64>) {
    match (step.locks.iter_mut().find(|(k, _)| k == id), value) {
        (Some(slot), Some(v)) => slot.1 = v,
        (None, Some(v)) => step.locks.push((id.into(), v)),
        (_, None) => step.locks.retain(|(k, _)| k != id),
    }
}

fn invalid(message: String) -> ProjectError {
    ProjectError::Invalid(message)
}

fn track_mut(project: &mut Project, track: BlockId) -> Result<&mut Track, ProjectError> {
    project
        .tracks
        .iter_mut()
        .find(|lane| lane.seq == track)
        .ok_or_else(|| not_found(format!("no track {track}")))
}

fn not_found(message: String) -> ProjectError {
    ProjectError::NotFound(message)
}

fn out_of_range(message: String) -> ProjectError {
    ProjectError::OutOfRange {
        path: String::new(),
        message,
    }
}

#[cfg(test)]
mod tests;
