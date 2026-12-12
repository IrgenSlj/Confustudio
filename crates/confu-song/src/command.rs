//! Commands: the only way to change a [`Project`].
//!
//! Every command is an assignment ("this place now holds this value"), so
//! applying one returns its exact inverse, the assignment of the old value,
//! taken from the song at apply time. No inverse is ever written by hand,
//! which is what makes undo exact by construction.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::automation::Automation;
use crate::compile::{ACCENT_PARAM, accent_lock_index};
use crate::error::ProjectError;
use crate::project::{
    ArrangementRow, BAR_STEPS, BARS, MAX_LOCKS, PATTERNS, Pattern, Project, SCENES, SONG_ROWS,
    STEPS, Scene, Step, TEMPO_RANGE, Track, check_range,
};
use crate::{BlockId, TopologyEdit};

/// A change to a song.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Bind one immutable PCM asset to a sampler.
    SetSample {
        /// Stable instrument ID.
        block: BlockId,
        /// New sample or none.
        sample: Option<crate::project::SampleRef>,
    },
    /// Tempo in BPM, within [`TEMPO_RANGE`].
    SetTempo(f64),
    /// Swing, `0..=1`.
    SetSwing(f64),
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
        /// Pattern index.
        pattern: usize,
        /// Step index.
        step: usize,
        /// New step, or none.
        value: Option<Step>,
    },
    /// Move a melodic note to an empty step, or change its pitch in place.
    MoveNote {
        /// Stable track ID.
        track: BlockId,
        /// Pattern index.
        pattern: usize,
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
        /// Pattern index.
        pattern: usize,
        /// Step index.
        step: usize,
        /// The change.
        edit: StepEdit,
    },
    /// A whole pattern of one track (paste, clear).
    SetPattern {
        /// Stable track ID.
        track: BlockId,
        /// Pattern index.
        pattern: usize,
        /// The steps.
        steps: Box<Pattern>,
    },
    /// One bar of one track's pattern (bar paste). Only those
    /// [`BAR_STEPS`] steps change; the rest of the pattern is kept.
    SetBar {
        /// Stable track ID.
        track: BlockId,
        /// Pattern index.
        pattern: usize,
        /// Bar index, `< BARS`.
        bar: usize,
        /// The bar's steps.
        steps: Box<[Option<Step>; BAR_STEPS]>,
    },
    /// How many steps a track plays, `1..=STEPS`. Steps past the length
    /// are kept.
    SetLength {
        /// Stable track ID.
        track: BlockId,
        /// Steps.
        length: u32,
    },
    /// A track's automation, whole (lanes and LFOs are small; drawing a
    /// curve replaces it, and drags coalesce).
    SetAutomation {
        /// Stable track ID.
        track: BlockId,
        /// The new automation.
        automation: Box<Automation>,
    },
    /// The whole arrangement (it is a short list; edits replace it).
    SetArrangement(Vec<ArrangementRow>),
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

/// The target of a batch that only edits steps of one pattern.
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
/// each other, which is what lets [`crate::History`] coalesce a drag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// The tempo.
    Tempo,
    /// The swing.
    Swing,
    /// The display name of a track.
    TrackName(BlockId),
    /// The colour of a track.
    TrackColour(BlockId),
    /// One param override.
    Param(u32, String),
    /// One step.
    Step(BlockId, usize, usize),
    /// Several steps of one pattern, edited together (sorted).
    Steps(BlockId, usize, Vec<usize>),
    /// One pattern of one track.
    Pattern(BlockId, usize),
    /// A track's length.
    Length(BlockId),
    /// A track's automation.
    Automation(BlockId),
    /// The arrangement.
    Arrangement,
    /// One scene.
    Scene(usize),
}

impl Command {
    /// What this command assigns to; `None` for a batch.
    pub fn target(&self) -> Option<Target> {
        Some(match self {
            Self::SetTempo(_) => Target::Tempo,
            Self::SetSwing(_) => Target::Swing,
            Self::SetTrackName { track, .. } => Target::TrackName(*track),
            Self::SetTrackColour { track, .. } => Target::TrackColour(*track),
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
            Self::SetPattern { track, pattern, .. } => Target::Pattern(*track, *pattern),
            Self::SetLength { track, .. } => Target::Length(*track),
            Self::SetAutomation { track, .. } => Target::Automation(*track),
            Self::SetArrangement(_) => Target::Arrangement,
            Self::SetScene { index, .. } => Target::Scene(*index),
            // A lock dragged across picked steps: one batch per move, and the
            // moves coalesce while they touch the same steps.
            Self::Batch(commands) => return steps_target(commands),
            Self::SetSample { .. }
            | Self::SetBar { .. }
            | Self::MoveNote { .. }
            | Self::Topology(_)
            | Self::RestoreProject(_) => {
                return None;
            }
        })
    }

    /// Applies a command a client sent and returns its inverse. It must
    /// match its [`crate::registry`] entry, and each param value or lock it
    /// brings must lie in the param's range, unless that value is already
    /// in its place: a song may hold values outside a range (narrowed since
    /// it was saved), and keeping one is not bringing it in.
    pub fn admit(self, project: &mut Project) -> Result<Command, ProjectError> {
        crate::registry::check(&self.to_value())?;
        self.run(project, true)
    }

    /// Applies the command and returns its inverse. On error the song is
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
            Self::SetTempo(bpm) => {
                if !(TEMPO_RANGE.0..=TEMPO_RANGE.1).contains(&bpm) {
                    return Err(invalid(format!("tempo {bpm} outside {TEMPO_RANGE:?}")));
                }
                Ok(Self::SetTempo(core::mem::replace(&mut project.tempo, bpm)))
            }
            Self::SetSwing(swing) => {
                if !(0.0..=1.0).contains(&swing) {
                    return Err(invalid(format!("swing {swing} outside 0..=1")));
                }
                Ok(Self::SetSwing(core::mem::replace(
                    &mut project.swing,
                    swing,
                )))
            }
            Self::SetTrackName { track, name } => {
                let lane = project
                    .tracks
                    .iter_mut()
                    .find(|lane| lane.seq == track)
                    .ok_or_else(|| invalid(format!("no track {track}")))?;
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
                    .ok_or_else(|| invalid(format!("no track {track}")))?;
                Ok(Self::SetTrackColour {
                    track,
                    colour: core::mem::replace(&mut lane.colour, colour),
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
                    check_range(d, &id, v).map_err(invalid)?;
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
                let t = project
                    .tracks
                    .iter_mut()
                    .find(|t| t.seq == track)
                    .ok_or_else(|| invalid(format!("no track {track}")))?;
                if pattern >= PATTERNS || step >= STEPS {
                    return Err(invalid(format!("no step {pattern}.{step}")));
                }
                if let Some(s) = &value {
                    Project::check_step(t, s).map_err(invalid)?;
                    if client {
                        check_locks(t, s, t.patterns[pattern][step].as_ref())?;
                    }
                }
                let slot = &mut t.patterns[pattern][step];
                let old = core::mem::replace(slot, value);
                Ok(Self::SetStep {
                    track,
                    pattern,
                    step,
                    value: old,
                })
            }
            Self::SetPattern {
                track,
                pattern,
                mut steps,
            } => {
                let t = project
                    .tracks
                    .iter_mut()
                    .find(|t| t.seq == track)
                    .ok_or_else(|| invalid(format!("no track {track}")))?;
                if pattern >= PATTERNS {
                    return Err(invalid(format!("no pattern {pattern}")));
                }
                for (i, s) in steps.iter().enumerate() {
                    if let Some(s) = s {
                        Project::check_step(t, s).map_err(invalid)?;
                        if client {
                            check_locks(t, s, t.patterns[pattern][i].as_ref())?;
                        }
                    }
                }
                core::mem::swap(&mut t.patterns[pattern], &mut *steps);
                Ok(Self::SetPattern {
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
                let t = project
                    .tracks
                    .iter_mut()
                    .find(|t| t.seq == track)
                    .ok_or_else(|| invalid(format!("no track {track}")))?;
                if pattern >= PATTERNS {
                    return Err(invalid(format!("no pattern {pattern}")));
                }
                if bar >= BARS {
                    return Err(invalid(format!("no bar {bar}")));
                }
                let start = bar * BAR_STEPS;
                for (i, s) in steps.iter().enumerate() {
                    if let Some(s) = s {
                        Project::check_step(t, s).map_err(invalid)?;
                        if client {
                            check_locks(t, s, t.patterns[pattern][start + i].as_ref())?;
                        }
                    }
                }
                t.patterns[pattern][start..start + BAR_STEPS].swap_with_slice(&mut steps[..]);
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
                let lane = project
                    .tracks
                    .iter_mut()
                    .find(|lane| lane.seq == track)
                    .ok_or_else(|| invalid(format!("no track {track}")))?;
                if pattern >= PATTERNS || from >= STEPS || to >= STEPS {
                    return Err(invalid("note move is outside the pattern".into()));
                }
                if !matches!(lane.kind, crate::TrackKind::Melodic { .. }) {
                    return Err(invalid("only melodic tracks have notes".into()));
                }
                let steps = &lane.patterns[pattern];
                if from != to && steps[to].is_some() {
                    return Err(invalid("that step already has a note".into()));
                }
                let original = steps[from]
                    .clone()
                    .ok_or_else(|| invalid("no note at the original step".into()))?;
                let next = Step {
                    note: Some(note),
                    ..original.clone()
                };
                Project::check_step(lane, &next).map_err(invalid)?;
                let steps = &mut lane.patterns[pattern];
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
                let lane = project
                    .tracks
                    .iter()
                    .find(|t| t.seq == track)
                    .ok_or_else(|| invalid(format!("no track {track}")))?;
                if pattern >= PATTERNS || step >= STEPS {
                    return Err(invalid(format!("no step {pattern}.{step}")));
                }
                let current = &lane.patterns[pattern][step];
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
                        if step >= lane.length as usize {
                            return Err(invalid("recording is outside the track length".into()));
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
            Self::SetLength { track, length } => {
                if !(1..=STEPS as u32).contains(&length) {
                    return Err(invalid(format!("length {length} outside 1..={STEPS}")));
                }
                let lane = project
                    .tracks
                    .iter_mut()
                    .find(|lane| lane.seq == track)
                    .ok_or_else(|| invalid(format!("no track {track}")))?;
                Ok(Self::SetLength {
                    track,
                    length: core::mem::replace(&mut lane.length, length),
                })
            }
            Self::SetAutomation { track, automation } => {
                let lane = project
                    .tracks
                    .iter_mut()
                    .find(|lane| lane.seq == track)
                    .ok_or_else(|| invalid(format!("no track {track}")))?;
                automation
                    .check(lane.target_descriptor())
                    .map_err(invalid)?;
                Ok(Self::SetAutomation {
                    track,
                    automation: Box::new(core::mem::replace(&mut lane.automation, *automation)),
                })
            }
            Self::SetArrangement(rows) => {
                if rows.len() > SONG_ROWS {
                    return Err(invalid(format!("more than {SONG_ROWS} arrangement rows")));
                }
                for r in &rows {
                    r.check(&project.tracks).map_err(invalid)?;
                }
                Ok(Self::SetArrangement(core::mem::replace(
                    &mut project.arrangement,
                    rows,
                )))
            }
            Self::SetScene { index, mut scene } => {
                if index >= SCENES {
                    return Err(invalid(format!("no scene {index}")));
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
                            check_range(d, id, *v).map_err(invalid)?;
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

/// A client's step: each lock in its param's range, unless the step it
/// replaces holds the same value for that param.
fn check_locks(track: &Track, step: &Step, old: Option<&Step>) -> Result<(), ProjectError> {
    let d = track.target_descriptor();
    for (id, v) in &step.locks {
        let kept = old.is_some_and(|old| old.locks.iter().any(|(k, w)| k == id && w == v));
        if !kept {
            check_range(d, id, *v).map_err(invalid)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::borrow::ToOwned;
    use alloc::collections::BTreeMap;
    use alloc::vec;

    use crate::Slot;

    #[test]
    fn inverse_restores_the_song() {
        let original = Project::factory();
        let mut project = original.clone();
        let commands = [
            Command::SetTempo(90.0),
            Command::SetSwing(0.0),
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
                pattern: 3,
                step: 2,
                value: Some(Step::new(0.5)),
            },
            Command::SetPattern {
                track: 1,
                pattern: 0,
                steps: Box::default(),
            },
            Command::SetArrangement(vec![ArrangementRow::new(1, 8)]),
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
            pattern: 0,
            bar: 2,
            steps: bar.clone(),
        }
        .apply(&mut project)
        .unwrap();
        let pattern = &project.tracks[0].patterns[0];
        assert_eq!(pattern[2 * BAR_STEPS + 3], Some(Step::new(0.6)));
        for (i, (now, was)) in pattern
            .iter()
            .zip(before.tracks[0].patterns[0].iter())
            .enumerate()
        {
            if !(2 * BAR_STEPS..3 * BAR_STEPS).contains(&i) {
                assert_eq!(now, was, "step {i} outside the bar changed");
            }
        }
        inverse.apply(&mut project).unwrap();
        assert_eq!(project, before);
        let past_end = Command::SetBar {
            track,
            pattern: 0,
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
            Command::SetTempo(100.0),
            Command::SetStep {
                track: 0,
                pattern: 0,
                step: 1,
                value: Some(Step::new(0.3)),
            },
            Command::SetStep {
                track: 0,
                pattern: 0,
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
    /// and removing it again
    /// gives back the song exactly, so an ID freed by a removal can be
    /// offered again without the new block inheriting anything.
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

    #[test]
    fn pattern_c2_a_structural_undo_shares_every_pattern_and_an_edit_copies_one() {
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
        let shared = |a: &Project, b: &Project| {
            a.tracks
                .iter()
                .zip(&b.tracks)
                .flat_map(|(a, b)| a.patterns.iter().zip(&b.patterns))
                .filter(|(a, b)| a.shares(b))
                .count()
        };
        let all = project.tracks.len() * PATTERNS;
        assert_eq!(shared(&project, before), all);

        Command::EditStep {
            track: project.tracks[0].seq,
            pattern: 0,
            step: 0,
            edit: StepEdit::Velocity(0.5),
        }
        .apply(&mut project)
        .unwrap();
        assert_eq!(shared(&project, before), all - 1);
        assert_eq!(
            before.tracks[0].patterns[0],
            Project::factory().tracks[0].patterns[0]
        );
    }

    #[test]
    fn acid_accent_reserves_a_lock_slot_without_invalidating_old_songs() {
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
            pattern: 0,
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
        let mut legacy = unaccented.tracks[5].patterns[0][0].clone().unwrap();
        legacy.accent = true;
        Command::SetStep {
            track,
            pattern: 0,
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
            pattern: 0,
            step: 1,
            edit: StepEdit::Velocity(0.3),
        }
        .apply(&mut project)
        .unwrap();
        assert_eq!(
            project.tracks[0].patterns[0][1].as_ref().unwrap().velocity,
            0.3
        );
        undo.apply(&mut project).unwrap();
        assert_eq!(project, before);
        // A drum pitch drag locks the voice's tune an octave up.
        Command::EditStep {
            track: kick,
            pattern: 0,
            step: 0,
            edit: StepEdit::Pitch(12.0),
        }
        .apply(&mut project)
        .unwrap();
        let step = project.tracks[0].patterns[0][0].clone().unwrap();
        assert_eq!(step.locks, alloc::vec![("kick_tune".into(), 96.0)]);
        Command::EditStep {
            track: kick,
            pattern: 0,
            step: 0,
            edit: StepEdit::Pitch(0.0),
        }
        .apply(&mut project)
        .unwrap();
        assert!(
            project.tracks[0].patterns[0][0]
                .as_ref()
                .unwrap()
                .locks
                .is_empty()
        );
        // Reset goes back to the root note at normal velocity.
        Command::EditStep {
            track: bass,
            pattern: 0,
            step: 6,
            edit: StepEdit::Reset,
        }
        .apply(&mut project)
        .unwrap();
        let reset = project.tracks[5].patterns[0][6].clone().unwrap();
        assert_eq!(
            (reset.note, reset.velocity),
            (Some(0), crate::project::DEFAULT_VELOCITY)
        );
        // Out-of-range values are refused like any step.
        assert!(
            Command::EditStep {
                track: kick,
                pattern: 0,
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
                pattern: 0,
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
            pattern: 0,
            step: 0,
            value: Some(Step::on_note(1.0, 2)),
        };
        let bad = [
            Command::SetTempo(1000.0),
            Command::SetSwing(-0.1),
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
                pattern: 0,
                step: 0,
                value: None,
            },
            Command::SetStep {
                track: 0,
                pattern: 0,
                step: STEPS,
                value: None,
            },
            drum_with_row,
            Command::SetArrangement(vec![ArrangementRow::new(0, 0)]),
        ];
        for c in bad {
            assert!(c.clone().apply(&mut project).is_err(), "{c:?} should fail");
        }
        assert_eq!(project, Project::factory());
    }

    fn refused(result: Result<Command, ProjectError>) -> bool {
        matches!(result, Err(ProjectError::Invalid(why)) if why.contains("outside"))
    }

    /// D1: a client brings param values in their range; a value already in
    /// its place may lie outside it (the range narrowed since the song was
    /// saved), and undo puts such a value back.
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
            pattern: 0,
            step,
            value: locked(v),
        };
        at(0, 120.0).admit(&mut project).unwrap();
        assert!(refused(at(0, 200.0).admit(&mut project)));
        let lock = |v: Option<f64>| Command::EditStep {
            track,
            pattern: 0,
            step: 0,
            edit: StepEdit::Lock("kick_tune".to_owned(), v),
        };
        assert!(refused(lock(Some(200.0)).admit(&mut project)));
        lock(None).admit(&mut project).unwrap();

        at(0, 200.0).apply(&mut project).unwrap();
        at(0, 200.0).admit(&mut project).unwrap();
        let mut steps: Box<Pattern> = Box::new(project.tracks[0].patterns[0].clone());
        Command::EditStep {
            track,
            pattern: 0,
            step: 0,
            edit: StepEdit::Velocity(0.5),
        }
        .admit(&mut project)
        .unwrap();
        steps[0] = locked(200.0);
        Command::SetPattern {
            track,
            pattern: 0,
            steps: steps.clone(),
        }
        .admit(&mut project)
        .unwrap();
        steps.swap(0, 1);
        let moved = Command::SetPattern {
            track,
            pattern: 0,
            steps,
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
    /// replace the song, and a batch with one bad value changes nothing.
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
            Command::SetTempo(100.0),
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
