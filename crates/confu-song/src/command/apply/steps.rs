//! Edits of a sequence's steps.

use super::*;
use crate::project::hits_in;

/// A step: its track, its pattern and where in it.
type Place = (BlockId, PatternId, usize);

/// Sets or clears one step.
pub(super) fn set_step(
    project: &mut Project,
    client: bool,
    (track, pattern, step): Place,
    value: Option<Step>,
) -> Result<Command, ProjectError> {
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
    let sizes = [&sequence.steps[step], &value].map(|s| hits_in([s]));
    project
        .check_track_hits(track, sizes[0], sizes[1])
        .map_err(invalid)?;
    let (_, sequence) = sequence_mut(project, track, pattern)?;
    // Writing what is there keeps shared or empty steps as they are.
    let old = if sequence.steps[step] == value {
        value
    } else {
        core::mem::replace(&mut sequence.steps[step], value)
    };
    Ok(Command::SetStep {
        track,
        pattern,
        step,
        value: old,
    })
}

/// Sets all of a sequence's steps.
pub(super) fn set_steps(
    project: &mut Project,
    client: bool,
    (track, pattern): (BlockId, PatternId),
    mut steps: Steps,
) -> Result<Command, ProjectError> {
    let (t, sequence) = sequence_mut(project, track, pattern)?;
    for (i, s) in steps.iter().enumerate() {
        if let Some(s) = s {
            Project::check_step(t, s).map_err(invalid)?;
            if client {
                check_locks(t, s, sequence.steps[i].as_ref())?;
            }
        }
    }
    let sizes = [&sequence.steps, &steps].map(|s| hits_in(s.iter()));
    project
        .check_track_hits(track, sizes[0], sizes[1])
        .map_err(invalid)?;
    let (_, sequence) = sequence_mut(project, track, pattern)?;
    core::mem::swap(&mut sequence.steps, &mut steps);
    Ok(Command::SetSteps {
        track,
        pattern,
        steps,
    })
}

/// Sets a bar of steps, or a part of one.
pub(super) fn set_bar(
    project: &mut Project,
    client: bool,
    (track, pattern, start): Place,
    mut steps: Box<[Option<Step>]>,
) -> Result<Command, ProjectError> {
    let end = start.saturating_add(steps.len());
    if !(1..=PAGE_STEPS).contains(&steps.len()) || end > STEPS {
        return Err(not_found(format!("no steps {start} to {end}")));
    }
    let (t, sequence) = sequence_mut(project, track, pattern)?;
    for (i, s) in steps.iter().enumerate() {
        if let Some(s) = s {
            Project::check_step(t, s).map_err(invalid)?;
            if client {
                check_locks(t, s, sequence.steps[start + i].as_ref())?;
            }
        }
    }
    let sizes = [&sequence.steps[start..end], &steps].map(hits_in);
    project
        .check_track_hits(track, sizes[0], sizes[1])
        .map_err(invalid)?;
    let (_, sequence) = sequence_mut(project, track, pattern)?;
    sequence.steps[start..end].swap_with_slice(&mut steps);
    Ok(Command::SetBar {
        track,
        pattern,
        step: start,
        steps,
    })
}

/// Moves a melodic note to an empty step, or changes its pitch in place.
pub(super) fn move_note(
    project: &mut Project,
    (track, pattern, from): Place,
    to: usize,
    note: i32,
) -> Result<Command, ProjectError> {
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
    let restore = Command::SetStep {
        track,
        pattern,
        step: from,
        value: Some(original),
    };
    Ok(if from == to {
        restore
    } else {
        Command::Batch(alloc::vec![
            Command::SetStep {
                track,
                pattern,
                step: to,
                value: None
            },
            restore
        ])
    })
}

/// Changes one property of a step.
pub(super) fn edit_step(
    project: &mut Project,
    client: bool,
    (track, pattern, step): Place,
    edit: StepEdit,
) -> Result<Command, ProjectError> {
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
    // These say what plays, in place of the hits kept.
    if matches!(
        edit,
        StepEdit::Played { .. } | StepEdit::Ratchet(_) | StepEdit::Length(_) | StepEdit::Chord(_)
    ) {
        next.hits.clear();
    }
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
                return Ok(Command::EditStep {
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
            let value =
                (semitones != 0.0).then(|| (base * libm::exp2(semitones / 12.0)).clamp(min, max));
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
    set_step(project, client, (track, pattern, step), Some(next))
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
