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
                        let id = lane
                            .pitch_param()
                            .ok_or_else(|| invalid("this voice has no pitch to lock".into()))?;
                        let d = lane.target_descriptor();
                        let p = &d.params[d.param_index(id).expect("drum tune param")];
                        let base = project
                            .param(lane.target, id)
                            .unwrap_or_else(|| project.parameter_default(lane.target, p));
                        let value = (semitones != 0.0).then(|| {
                            (base * libm::exp2(semitones / 12.0))
                                .clamp(f64::from(p.min), f64::from(p.max))
                        });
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
mod tests {
    use super::*;
    use alloc::borrow::ToOwned;
    use alloc::collections::BTreeMap;

    use crate::Slot;

    const P0: PatternId = PatternId(0);
    const S0: SongId = SongId(0);

    /// Targets overlap where their edits do not commute: by step within
    /// one sequence, by equality elsewhere.
    #[test]
    fn targets_overlap_by_step_within_a_sequence() {
        use Target::*;
        let (t, u, p, q) = (3, 4, P0, PatternId(1));
        let cases = [
            (Step(t, p, 2), Step(t, p, 2), true),
            (Step(t, p, 2), Step(t, p, 3), false),
            (Step(t, p, 2), Step(u, p, 2), false),
            (Step(t, p, 2), Step(t, q, 2), false),
            (Step(t, p, 2), Steps(t, p, vec![1, 2]), true),
            (Steps(t, p, vec![0, 4]), Steps(t, p, vec![1, 2]), false),
            (Sequence(t, p), Step(t, p, 9), true),
            (Length(t, p), Steps(t, p, vec![15]), true),
            (Lanes(t, p), Length(t, p), true),
            (Length(t, p), Length(t, q), false),
            (Param(3, "cutoff".into()), Param(3, "cutoff".into()), true),
            (Param(3, "cutoff".into()), Param(3, "q".into()), false),
            (Param(3, "cutoff".into()), Step(t, p, 0), false),
            (Tempo(S0), Swing(S0), false),
        ];
        for (a, b, overlap) in cases {
            assert_eq!(a.overlaps(&b), overlap, "{a:?} and {b:?}");
            assert_eq!(b.overlaps(&a), overlap, "{b:?} and {a:?}");
        }
        let batch = Command::Batch(vec![
            Command::SetTempo {
                song: S0,
                tempo: 90.0,
            },
            Command::EditStep {
                track: t,
                pattern: p,
                step: 1,
                edit: StepEdit::Played {
                    note: 0,
                    chord: vec![],
                    velocity: 1.0,
                },
            },
        ]);
        assert_eq!(batch.places(), Some(vec![Tempo(S0), Step(t, p, 1)]));
        let structural = Command::Batch(vec![batch, Command::RemovePattern(q)]);
        assert_eq!(structural.places(), None);
    }

    fn steps(project: &Project, track: BlockId) -> &Steps {
        &project.sequence(track, P0).unwrap().steps
    }

    #[test]
    fn inverse_restores_the_project() {
        let original = Project::factory();
        let mut project = original.clone();
        let commands = [
            Command::SetTempo {
                song: S0,
                tempo: 90.0,
            },
            Command::SetSwing {
                song: S0,
                swing: 0.0,
            },
            Command::SetParam {
                block: Slot::DELAY,
                id: "time".to_owned(),
                value: None,
            },
            Command::SetParam {
                block: Slot::DRUMS,
                id: "kick_tune".to_owned(),
                value: Some(60.0),
            },
            Command::SetStep {
                track: 0,
                pattern: P0,
                step: 2,
                value: Some(Step::new(0.5)),
            },
            Command::SetSteps {
                track: 1,
                pattern: P0,
                steps: Steps::default(),
            },
            Command::SetLength {
                track: 1,
                pattern: P0,
                length: 7,
            },
            Command::SetRows {
                song: S0,
                rows: vec![Row {
                    pattern: P0,
                    bars: 8,
                }],
            },
        ];
        for c in commands {
            let inverse = c.clone().apply(&mut project).unwrap();
            assert_ne!(project, original, "{c:?} changed nothing");
            inverse.apply(&mut project).unwrap();
            assert_eq!(project, original, "{c:?} was not undone exactly");
        }
    }

    #[test]
    fn a_bar_paste_changes_only_that_bar_and_undoes_exactly() {
        let mut project = Project::factory();
        let track = project.tracks[0].seq;
        let mut bar: Box<[Option<Step>; BAR_STEPS]> = Box::new([const { None }; BAR_STEPS]);
        bar[3] = Some(Step::new(0.6));
        let before = project.clone();
        let inverse = Command::SetBar {
            track,
            pattern: P0,
            bar: 2,
            steps: bar.clone(),
        }
        .apply(&mut project)
        .unwrap();
        let now = steps(&project, track);
        assert_eq!(now[2 * BAR_STEPS + 3], Some(Step::new(0.6)));
        for (i, (now, was)) in now.iter().zip(steps(&before, track).iter()).enumerate() {
            if !(2 * BAR_STEPS..3 * BAR_STEPS).contains(&i) {
                assert_eq!(now, was, "step {i} outside the bar changed");
            }
        }
        inverse.apply(&mut project).unwrap();
        assert_eq!(project, before);
        let past_end = Command::SetBar {
            track,
            pattern: P0,
            bar: BARS,
            steps: bar,
        };
        assert!(past_end.apply(&mut project).is_err());
        assert_eq!(project, before);
    }

    #[test]
    fn a_failing_batch_changes_nothing() {
        let original = Project::factory();
        let mut project = original.clone();
        let batch = Command::Batch(vec![
            Command::SetTempo {
                song: S0,
                tempo: 100.0,
            },
            Command::SetStep {
                track: 0,
                pattern: P0,
                step: 1,
                value: Some(Step::new(0.3)),
            },
            Command::SetStep {
                track: 0,
                pattern: P0,
                step: 2,
                value: Some(Step {
                    ratchet: 99,
                    ..Step::new(0.3)
                }),
            },
        ]);
        assert!(batch.apply(&mut project).is_err());
        assert_eq!(project, original);
    }

    /// C3: a block's ID is all that names it. Adding a block, a return, a
    /// group or a voice with its lane, setting its params and scene values
    /// and removing it again gives back the project exactly, so an ID freed
    /// by a removal can be offered again without the new block inheriting
    /// anything.
    #[test]
    fn pattern_c3_a_removed_block_leaves_nothing_under_its_id() {
        use crate::{Block, Chain, Track, TrackKind, Voice};
        let base = Project::factory();
        let mut fresh = base.fresh_ids();
        let (id, lane) = (fresh.next().unwrap(), fresh.next().unwrap());
        assert!(base.topology.blocks().all(|b| b.id != id));
        assert!(base.tracks.iter().all(|t| t.seq != id));

        let instrument = base.topology.voices[0].instrument.id;
        let send = (0..crate::MAX_RETURNS)
            .find(|s| base.topology.returns.iter().all(|r| r.send != *s))
            .unwrap();
        let block = Block::new(id, "confu.overdrive");
        let channel = (0..)
            .find(|c| base.topology.voices.iter().all(|v| v.channel != *c))
            .unwrap();
        let added: [(&str, Command, Command); 5] = [
            (
                "voice insert",
                Command::Topology(TopologyEdit::InsertBlock {
                    chain: Chain::Voice(instrument),
                    index: 0,
                    block,
                }),
                Command::Topology(TopologyEdit::RemoveBlock(id)),
            ),
            (
                "master insert",
                Command::Topology(TopologyEdit::InsertBlock {
                    chain: Chain::Master,
                    index: 0,
                    block,
                }),
                Command::Topology(TopologyEdit::RemoveBlock(id)),
            ),
            (
                "return",
                Command::Topology(TopologyEdit::AddReturn { send, block }),
                Command::Topology(TopologyEdit::RemoveReturn(send)),
            ),
            (
                "group",
                Command::Topology(TopologyEdit::GroupTracks {
                    tracks: vec![base.tracks[0].seq],
                    strip: id,
                    name: "Grp".into(),
                }),
                Command::Topology(TopologyEdit::Ungroup(id)),
            ),
            (
                "voice and its lane",
                Command::Topology(TopologyEdit::InsertTrack {
                    index: 0,
                    track: Box::new(Track::empty(
                        lane,
                        "Lane".into(),
                        id,
                        TrackKind::Drum { note: 0 },
                    )),
                    voice: Some(Voice {
                        channel,
                        instrument: Block::new(id, "confu.synth"),
                        effects: Vec::new(),
                        group: None,
                    }),
                }),
                Command::Batch(vec![
                    Command::Topology(TopologyEdit::RemoveTrack(lane)),
                    Command::Topology(TopologyEdit::RemoveVoice(id)),
                ]),
            ),
        ];
        for (what, add, remove) in added {
            let mut project = base.clone();
            add.apply(&mut project).unwrap();
            let d = project.block_descriptor(id).unwrap();
            let p = &d.params[0];
            let value = f64::from(p.min + (p.max - p.min) * 0.37);
            Command::SetParam {
                block: id,
                id: p.id.into(),
                value: Some(value),
            }
            .apply(&mut project)
            .unwrap();
            let mut scene = project.scenes[3].clone();
            scene
                .params
                .entry(id)
                .or_default()
                .insert(p.id.into(), value);
            Command::SetScene {
                index: 3,
                scene: Box::new(scene),
            }
            .apply(&mut project)
            .unwrap();
            assert_ne!(project, base, "{what}");
            remove.apply(&mut project).unwrap();
            assert_eq!(project.to_json(), base.to_json(), "{what}");
        }
    }

    /// Sequences whose steps `a` and `b` share, over every pattern.
    fn shared(a: &Project, b: &Project) -> usize {
        a.patterns
            .iter()
            .zip(&b.patterns)
            .flat_map(|(a, b)| a.tracks.values().zip(b.tracks.values()))
            .filter(|(a, b)| a.steps.shares(&b.steps))
            .count()
    }

    #[test]
    fn pattern_c2_a_structural_undo_shares_every_sequence_and_an_edit_copies_one() {
        use crate::{Block, Chain};
        let mut project = Project::factory();
        let inverse = Command::Topology(TopologyEdit::InsertBlock {
            chain: Chain::Master,
            index: 0,
            block: Block {
                id: 40,
                module: "confu.overdrive",
                bypass: false,
                trails: false,
                key: None,
            },
        })
        .apply(&mut project)
        .unwrap();
        let Command::RestoreProject(before) = &inverse else {
            panic!("a structural edit undoes by snapshot: {inverse:?}");
        };
        let all = project.tracks.len() * project.patterns.len();
        assert_eq!(shared(&project, before), all);

        Command::EditStep {
            track: project.tracks[0].seq,
            pattern: P0,
            step: 0,
            edit: StepEdit::Velocity(0.5),
        }
        .apply(&mut project)
        .unwrap();
        assert_eq!(shared(&project, before), all - 1);
        let kick = project.tracks[0].seq;
        assert_eq!(steps(before, kick), steps(&Project::factory(), kick));
    }

    #[test]
    fn acid_accent_reserves_a_lock_slot_without_invalidating_old_projects() {
        let mut project = Project::factory();
        let (track, block) = (project.tracks[5].seq, project.tracks[5].target);
        Command::Topology(TopologyEdit::ReplaceInstrument {
            block,
            module: "confu.acid",
        })
        .apply(&mut project)
        .unwrap();
        let edit = |edit| Command::EditStep {
            track,
            pattern: P0,
            step: 0,
            edit,
        };
        for param in ["cutoff", "resonance", "decay", "tuning"] {
            edit(StepEdit::Lock(param.to_owned(), Some(1.0)))
                .apply(&mut project)
                .unwrap();
        }
        let unaccented = project.clone();
        assert!(edit(StepEdit::Accent(true)).apply(&mut project).is_err());
        assert_eq!(project, unaccented);

        edit(StepEdit::Lock("tuning".to_owned(), None))
            .apply(&mut project)
            .unwrap();
        edit(StepEdit::Accent(true)).apply(&mut project).unwrap();
        assert!(
            edit(StepEdit::Lock("tuning".to_owned(), Some(1.0)))
                .apply(&mut project)
                .is_err()
        );

        // Older files could store all four locks alongside their accent.
        let mut legacy = steps(&unaccented, track)[0].clone().unwrap();
        legacy.accent = true;
        Command::SetStep {
            track,
            pattern: P0,
            step: 0,
            value: Some(legacy),
        }
        .apply(&mut project)
        .unwrap();
        let before = project.clone();
        let inverse = edit(StepEdit::Lock("tuning".to_owned(), None))
            .apply(&mut project)
            .unwrap();
        inverse.apply(&mut project).unwrap();
        assert_eq!(project, before);
    }

    #[test]
    fn step_gestures_edit_one_property_and_undo_exactly() {
        let mut project = Project::factory();
        let (kick, bass) = (project.tracks[0].seq, project.tracks[5].seq);
        let before = project.clone();
        // An empty step starts from the default and takes the edit.
        let undo = Command::EditStep {
            track: kick,
            pattern: P0,
            step: 1,
            edit: StepEdit::Velocity(0.3),
        }
        .apply(&mut project)
        .unwrap();
        assert_eq!(steps(&project, kick)[1].as_ref().unwrap().velocity, 0.3);
        undo.apply(&mut project).unwrap();
        assert_eq!(project, before);
        // A drum pitch drag locks the voice's tune an octave up.
        Command::EditStep {
            track: kick,
            pattern: P0,
            step: 0,
            edit: StepEdit::Pitch(12.0),
        }
        .apply(&mut project)
        .unwrap();
        let step = steps(&project, kick)[0].clone().unwrap();
        assert_eq!(step.locks, alloc::vec![("kick_tune".into(), 96.0)]);
        Command::EditStep {
            track: kick,
            pattern: P0,
            step: 0,
            edit: StepEdit::Pitch(0.0),
        }
        .apply(&mut project)
        .unwrap();
        assert!(steps(&project, kick)[0].as_ref().unwrap().locks.is_empty());
        // Reset goes back to the root note at normal velocity.
        Command::EditStep {
            track: bass,
            pattern: P0,
            step: 6,
            edit: StepEdit::Reset,
        }
        .apply(&mut project)
        .unwrap();
        let reset = steps(&project, bass)[6].clone().unwrap();
        assert_eq!(
            (reset.note, reset.velocity),
            (Some(0), crate::project::DEFAULT_VELOCITY)
        );
        // Out-of-range values are refused like any step.
        assert!(
            Command::EditStep {
                track: kick,
                pattern: P0,
                step: 0,
                edit: StepEdit::Micro(0.7)
            }
            .apply(&mut project)
            .is_err()
        );
        // The clap has no pitch to lock.
        let clap = project.tracks[2].seq;
        assert!(
            Command::EditStep {
                track: clap,
                pattern: P0,
                step: 0,
                edit: StepEdit::Pitch(3.0)
            }
            .apply(&mut project)
            .is_err()
        );
    }

    #[test]
    fn invalid_commands_are_refused() {
        let mut project = Project::factory();
        let drum_with_row = Command::SetStep {
            track: 0,
            pattern: P0,
            step: 0,
            value: Some(Step::on_note(1.0, 2)),
        };
        let bad = [
            Command::SetTempo {
                song: S0,
                tempo: 1000.0,
            },
            Command::SetSwing {
                song: S0,
                swing: -0.1,
            },
            Command::SetTempo {
                song: SongId(9),
                tempo: 100.0,
            },
            Command::SetParam {
                block: Slot::DRUMS,
                id: "nope".to_owned(),
                value: Some(1.0),
            },
            Command::SetParam {
                block: 0,
                id: "swing".to_owned(),
                value: Some(1.0),
            },
            Command::SetStep {
                track: 99,
                pattern: P0,
                step: 0,
                value: None,
            },
            Command::SetStep {
                track: 0,
                pattern: P0,
                step: STEPS,
                value: None,
            },
            Command::SetStep {
                track: 0,
                pattern: PatternId(9),
                step: 0,
                value: None,
            },
            drum_with_row,
            Command::SetRows {
                song: S0,
                rows: vec![Row {
                    pattern: P0,
                    bars: 0,
                }],
            },
            Command::SetRows {
                song: S0,
                rows: vec![Row {
                    pattern: PatternId(9),
                    bars: 1,
                }],
            },
        ];
        for c in bad {
            assert!(c.clone().apply(&mut project).is_err(), "{c:?} should fail");
        }
        assert_eq!(project, Project::factory());
    }

    /// C11: a copied pattern is a separate copy. It shares its steps with
    /// the source until either is written, then they differ apart.
    #[test]
    fn pattern_c11_a_copied_pattern_changes_apart() {
        let mut project = Project::factory();
        let kick = project.tracks[0].seq;
        let copy = project.fresh_pattern_id().unwrap();
        Command::AddPattern {
            pattern: copy,
            name: "Copy".into(),
            copy: Some(P0),
            at: 1,
        }
        .apply(&mut project)
        .unwrap();
        let (a, b) = (&project.patterns[0], &project.patterns[1]);
        assert!(
            a.tracks
                .values()
                .zip(b.tracks.values())
                .all(|(a, b)| a == b)
        );
        assert!(
            a.tracks
                .values()
                .zip(b.tracks.values())
                .all(|(a, b)| a.steps.shares(&b.steps)),
            "a copy allocates no steps of its own"
        );
        Command::SetStep {
            track: kick,
            pattern: copy,
            step: 3,
            value: Some(Step::new(0.4)),
        }
        .apply(&mut project)
        .unwrap();
        assert_eq!(steps(&project, kick), steps(&Project::factory(), kick));
        assert_eq!(
            project.sequence(kick, copy).unwrap().steps[3],
            Some(Step::new(0.4))
        );
    }

    /// C11: every bank and song edit undoes exactly, removing a pattern
    /// takes its rows with it, and undo brings them back.
    #[test]
    fn pattern_c11_bank_and_song_edits_undo_exactly() {
        let base = Project::factory();
        let mut project = base.clone();
        let p1 = PatternId(1);
        let s1 = SongId(1);
        let row = |pattern, bars| Row { pattern, bars };
        let setup = [
            Command::AddPattern {
                pattern: p1,
                name: "B".into(),
                copy: None,
                at: 1,
            },
            Command::SetRows {
                song: S0,
                rows: vec![row(P0, 4), row(p1, 2), row(P0, 1)],
            },
            Command::AddSong {
                song: s1,
                name: "Second".into(),
                copy: Some(S0),
                at: 1,
            },
        ];
        for c in setup {
            c.apply(&mut project).unwrap();
        }
        assert_eq!(
            project.song(s1).unwrap().rows,
            project.song(S0).unwrap().rows
        );

        let edits = [
            Command::RemovePattern(p1),
            Command::RemovePattern(P0),
            Command::RenamePattern {
                pattern: p1,
                name: "Chorus".into(),
            },
            Command::MovePattern { pattern: p1, at: 0 },
            Command::AddPattern {
                pattern: PatternId(15),
                name: "Last".into(),
                copy: Some(p1),
                at: 0,
            },
            Command::RemoveSong(S0),
            Command::RemoveSong(s1),
            Command::RenameSong {
                song: s1,
                name: "Encore".into(),
            },
            Command::MoveSong { song: s1, at: 0 },
            Command::SetLanes {
                track: project.tracks[5].seq,
                pattern: p1,
                lanes: vec![crate::automation::Lane {
                    param: "cutoff".into(),
                    points: vec![crate::automation::Breakpoint {
                        at: 0.0,
                        value: 0.5,
                        tension: 0.0,
                    }],
                }],
            },
        ];
        for c in edits {
            let before = project.clone();
            let inverse = c.clone().apply(&mut project).unwrap();
            assert_ne!(project, before, "{c:?} changed nothing");
            if let Command::RemovePattern(gone) = c {
                assert!(project.pattern(gone).is_none());
                for song in project.songs() {
                    assert!(song.rows.iter().all(|r| r.pattern != gone), "{c:?}");
                }
            }
            inverse.apply(&mut project).unwrap();
            assert_eq!(project, before, "{c:?} was not undone exactly");
            assert_eq!(project.to_json(), before.to_json(), "{c:?}");
        }
    }

    /// C11: a project keeps at least one pattern and one song; IDs are
    /// unique and below their bound, names are bounded and places exist.
    #[test]
    fn pattern_c11_the_bank_refuses_what_breaks_it() {
        let mut project = Project::factory();
        let bad = [
            Command::RemovePattern(P0),
            Command::RemoveSong(S0),
            Command::AddPattern {
                pattern: P0,
                name: "Twin".into(),
                copy: None,
                at: 0,
            },
            Command::AddPattern {
                pattern: PatternId(MAX_PATTERNS as u32),
                name: "Far".into(),
                copy: None,
                at: 0,
            },
            Command::AddPattern {
                pattern: PatternId(1),
                name: "Too long a name".into(),
                copy: None,
                at: 0,
            },
            Command::AddPattern {
                pattern: PatternId(1),
                name: String::new(),
                copy: None,
                at: 0,
            },
            Command::AddPattern {
                pattern: PatternId(1),
                name: "Gap".into(),
                copy: None,
                at: 2,
            },
            Command::AddPattern {
                pattern: PatternId(1),
                name: "Ghost".into(),
                copy: Some(PatternId(7)),
                at: 0,
            },
            Command::MovePattern { pattern: P0, at: 1 },
            Command::RenamePattern {
                pattern: PatternId(3),
                name: "Who".into(),
            },
            Command::AddSong {
                song: S0,
                name: "Twin".into(),
                copy: None,
                at: 0,
            },
            Command::AddSong {
                song: SongId(MAX_SONGS as u32),
                name: "Far".into(),
                copy: None,
                at: 0,
            },
            Command::RenameSong {
                song: S0,
                name: "\n".into(),
            },
        ];
        for c in bad {
            assert!(c.clone().apply(&mut project).is_err(), "{c:?} should fail");
        }
        assert_eq!(project, Project::factory());
    }

    /// C11: every pattern holds a sequence for every track, through any
    /// track edit and its undo.
    #[test]
    fn pattern_c11_every_pattern_holds_every_track() {
        use crate::{Block, Track, TrackKind, Voice};
        let dense = |p: &Project| {
            p.patterns.iter().all(|pattern| {
                pattern.tracks.len() == p.tracks.len()
                    && p.tracks.iter().all(|t| pattern.tracks.contains_key(&t.seq))
            })
        };
        let mut project = Project::factory();
        Command::AddPattern {
            pattern: PatternId(4),
            name: "Four".into(),
            copy: Some(P0),
            at: 0,
        }
        .apply(&mut project)
        .unwrap();
        let mut fresh = project.fresh_ids();
        let (id, lane) = (fresh.next().unwrap(), fresh.next().unwrap());
        let channel = (0..)
            .find(|c| project.topology.voices.iter().all(|v| v.channel != *c))
            .unwrap();
        let before = project.clone();
        let undo = Command::Topology(TopologyEdit::InsertTrack {
            index: 2,
            track: Box::new(Track::empty(
                lane,
                "Lane".into(),
                id,
                TrackKind::Drum { note: 0 },
            )),
            voice: Some(Voice {
                channel,
                instrument: Block::new(id, "confu.synth"),
                effects: Vec::new(),
                group: None,
            }),
        })
        .apply(&mut project)
        .unwrap();
        assert!(dense(&project));
        let removed = project.tracks[0].seq;
        let undo_removal = Command::Topology(TopologyEdit::RemoveTrack(removed))
            .apply(&mut project)
            .unwrap();
        assert!(dense(&project));
        assert!(
            project
                .patterns
                .iter()
                .all(|p| p.sequence(removed).is_none())
        );
        undo_removal.apply(&mut project).unwrap();
        undo.apply(&mut project).unwrap();
        assert!(dense(&project));
        assert_eq!(project, before);
    }

    fn refused(result: Result<Command, ProjectError>) -> bool {
        matches!(result, Err(ProjectError::OutOfRange { message, .. }) if message.contains("outside"))
    }

    /// D1: a client brings param values in their range; a value already in
    /// its place may lie outside it (the range narrowed since the project
    /// was saved), and undo puts such a value back.
    #[test]
    fn pattern_d1_a_client_brings_values_in_range() {
        let mut project = Project::factory();
        let set = |v: f64| Command::SetParam {
            block: Slot::DRUMS,
            id: "kick_tune".to_owned(),
            value: Some(v),
        };
        set(120.0).admit(&mut project).unwrap();
        let before = project.clone();
        assert!(refused(set(120.5).admit(&mut project)));
        assert!(refused(set(29.5).admit(&mut project)));
        assert_eq!(project, before);

        set(500.0).apply(&mut project).unwrap();
        set(500.0).admit(&mut project).unwrap();
        let undo = set(60.0).admit(&mut project).unwrap();
        assert_eq!(undo, set(500.0));
        undo.apply(&mut project).unwrap();
        assert_eq!(project.param(Slot::DRUMS, "kick_tune"), Some(500.0));
    }

    /// D1: the same holds for step locks, by step: a lock may keep a value
    /// outside its range in place, never carry one to another step.
    #[test]
    fn pattern_d1_locks_keep_but_never_bring_values_outside_their_range() {
        let mut project = Project::factory();
        let track = project.tracks[0].seq;
        assert_eq!(project.tracks[0].target, Slot::DRUMS);
        let locked = |v: f64| {
            let mut step = Step::new(1.0);
            step.locks = vec![("kick_tune".to_owned(), v)];
            Some(step)
        };
        let at = |step: usize, v: f64| Command::SetStep {
            track,
            pattern: P0,
            step,
            value: locked(v),
        };
        at(0, 120.0).admit(&mut project).unwrap();
        assert!(refused(at(0, 200.0).admit(&mut project)));
        let lock = |v: Option<f64>| Command::EditStep {
            track,
            pattern: P0,
            step: 0,
            edit: StepEdit::Lock("kick_tune".to_owned(), v),
        };
        assert!(refused(lock(Some(200.0)).admit(&mut project)));
        lock(None).admit(&mut project).unwrap();

        at(0, 200.0).apply(&mut project).unwrap();
        at(0, 200.0).admit(&mut project).unwrap();
        let mut kept = steps(&project, track).clone();
        Command::EditStep {
            track,
            pattern: P0,
            step: 0,
            edit: StepEdit::Velocity(0.5),
        }
        .admit(&mut project)
        .unwrap();
        kept[0] = locked(200.0);
        Command::SetSteps {
            track,
            pattern: P0,
            steps: kept.clone(),
        }
        .admit(&mut project)
        .unwrap();
        kept.swap(0, 1);
        let moved = Command::SetSteps {
            track,
            pattern: P0,
            steps: kept,
        };
        assert!(refused(moved.admit(&mut project)));
    }

    /// D1: a scene captures live values, whatever their range, and keeps
    /// its own; a client brings no other value outside its range.
    #[test]
    fn pattern_d1_a_scene_takes_live_and_stored_values() {
        let mut project = Project::factory();
        Command::SetParam {
            block: Slot::DRUMS,
            id: "kick_tune".to_owned(),
            value: Some(500.0),
        }
        .apply(&mut project)
        .unwrap();
        let scene = |v: f64| {
            let mut scene = Scene::default();
            let params = BTreeMap::from([("kick_tune".to_owned(), v)]);
            scene.params.insert(Slot::DRUMS, params);
            Command::SetScene {
                index: 0,
                scene: Box::new(scene),
            }
        };
        scene(500.0).admit(&mut project).unwrap();
        scene(60.0).admit(&mut project).unwrap();
        assert!(refused(scene(400.0).admit(&mut project)));
        scene(400.0).apply(&mut project).unwrap();
        scene(400.0).admit(&mut project).unwrap();
    }

    /// D1: an edit is checked against the registry, so a client cannot
    /// replace the project, and a batch with one bad value changes nothing.
    #[test]
    fn pattern_d1_a_client_edit_meets_the_registry() {
        let mut project = Project::factory();
        let before = project.clone();
        let restore = Command::RestoreProject(Box::new(Project::factory()));
        assert!(matches!(
            restore.admit(&mut project),
            Err(ProjectError::Schema { message, .. }) if message == "unknown command type"
        ));
        let batch = Command::Batch(vec![
            Command::SetTempo {
                song: S0,
                tempo: 100.0,
            },
            Command::SetTrackName {
                track: project.tracks[0].seq,
                name: "Nine char".to_owned(),
            },
        ]);
        assert!(matches!(
            batch.admit(&mut project),
            Err(ProjectError::Schema { .. })
        ));
        assert_eq!(project, before);
    }
}
