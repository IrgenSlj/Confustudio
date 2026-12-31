//! Command execution, range checks and exact inverses.

use super::*;
mod bank;
mod steps;
mod values;

use bank::{add_pattern, add_song, remove_pattern, remove_song};
use steps::{edit_step, move_note, set_bar, set_step, set_steps};
use values::{lock_scene, set_curve, set_param, set_route, set_scene};

fn check_swing(swing: f64) -> Result<(), ProjectError> {
    if (0.0..=1.0).contains(&swing) {
        Ok(())
    } else {
        Err(out_of_range(format!("swing {swing} outside 0..=1")))
    }
}

impl Command {
    /// Applies a command a client sent and returns its inverse. It must
    /// match its [`crate::registry`] entry, and each param value or lock it
    /// brings must lie in the param's range, unless that value is already
    /// in its place: a project may hold values outside a range (narrowed
    /// since it was saved), and keeping one is not bringing it in.
    pub fn admit(self, project: &mut Project) -> Result<Command, ProjectError> {
        crate::registry::check(&self.to_value())?;
        let rebuilds = self.rebuilds();
        let inverse = self.run(project, true)?;
        // A song its own reader refuses would be lost with the tab. Edits of
        // the song's shape are rare enough to read each one back.
        if rebuilds && let Err(why) = project.validate() {
            inverse.apply(project)?;
            return Err(why);
        }
        Ok(inverse)
    }

    /// Whether it changes which tracks, machines and pedals there are.
    fn rebuilds(&self) -> bool {
        match self {
            Self::Topology(_) => true,
            Self::Batch(all) => all.iter().any(Self::rebuilds),
            _ => false,
        }
    }

    /// Applies the command and returns its inverse. On error the project is
    /// unchanged (a batch rolls back the commands it already applied).
    pub fn apply(self, project: &mut Project) -> Result<Command, ProjectError> {
        self.run(project, false)
    }

    /// [`Self::apply`]; for a `client`, with [`Self::admit`]'s ranges.
    fn run(self, project: &mut Project, client: bool) -> Result<Command, ProjectError> {
        match self {
            Self::SetRecording { recording, value } => Ok(Self::SetRecording {
                recording,
                value: project.set_recording(recording, value).map_err(invalid)?,
            }),
            Self::SetSound { sound, value } => Ok(Self::SetSound {
                sound,
                value: project.set_sound(sound, value).map_err(invalid)?,
            }),
            Self::PlaySound { block, sound } => Ok(Self::PlaySound {
                block,
                sound: project.play_sound(block, sound).map_err(invalid)?,
            }),
            Self::MapKnob { knob, to } => Ok(Self::MapKnob {
                knob,
                to: project.map_knob(knob, to).map_err(invalid)?,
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
                check_swing(swing)?;
                let s = song_mut(project, song)?;
                Ok(Self::SetSwing {
                    song,
                    swing: core::mem::replace(&mut s.swing, swing),
                })
            }
            Self::SetSwingGrid { song, grid } => {
                let s = song_mut(project, song)?;
                Ok(Self::SetSwingGrid {
                    song,
                    grid: core::mem::replace(&mut s.grid, grid),
                })
            }
            Self::SetSignature { song, signature } => {
                let s = song_mut(project, song)?;
                Ok(Self::SetSignature {
                    song,
                    signature: core::mem::replace(&mut s.signature, signature),
                })
            }
            Self::SetScale { song, scale } => {
                if scale.is_some_and(|s| s.key > 11) {
                    return Err(invalid("a key is 0 to 11".into()));
                }
                let s = song_mut(project, song)?;
                Ok(Self::SetScale {
                    song,
                    scale: core::mem::replace(&mut s.scale, scale),
                })
            }
            Self::SetGroupSwing { group, swing } => {
                check_swing(swing)?;
                let mut groups = project.topology.groups.iter_mut();
                let g = groups
                    .find(|g| g.strip.id == group)
                    .ok_or_else(|| not_found(format!("no group {group}")))?;
                Ok(Self::SetGroupSwing {
                    group,
                    swing: core::mem::replace(&mut g.swing, swing),
                })
            }
            Self::SetTrackSwing { track, swing } => {
                check_swing(swing)?;
                let lane = track_mut(project, track)?;
                Ok(Self::SetTrackSwing {
                    track,
                    swing: core::mem::replace(&mut lane.swing, swing),
                })
            }
            Self::SetTrackFine { track, cents } => {
                crate::project::check_fine(cents).map_err(out_of_range)?;
                let lane = track_mut(project, track)?;
                if !lane.melodic() {
                    return Err(invalid(format!("track {track} has no notes to tune")));
                }
                Ok(Self::SetTrackFine {
                    track,
                    cents: core::mem::replace(&mut lane.fine, cents),
                })
            }
            Self::SetTuning { song, tuning } => {
                crate::tuning::check(tuning.as_deref()).map_err(invalid)?;
                let s = song_mut(project, song)?;
                Ok(Self::SetTuning {
                    song,
                    tuning: core::mem::replace(&mut s.tuning, tuning),
                })
            }
            Self::SetTrackTuning { track, tuning } => {
                crate::tuning::check(tuning.as_deref()).map_err(invalid)?;
                let lane = track_mut(project, track)?;
                if !lane.melodic() {
                    return Err(invalid(format!("track {track} has no notes to tune")));
                }
                Ok(Self::SetTrackTuning {
                    track,
                    tuning: core::mem::replace(&mut lane.tuning, tuning),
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
            Self::SetStick { track, stick } => {
                let lane = track_mut(project, track)?;
                if let Some(stick) = &stick {
                    lane.check_stick(stick).map_err(invalid)?;
                }
                Ok(Self::SetStick {
                    track,
                    stick: core::mem::replace(&mut lane.stick, stick),
                })
            }
            Self::SetParam { block, id, value } => set_param(project, client, block, id, value),
            Self::SetStep {
                track,
                pattern,
                step,
                value,
            } => set_step(project, client, (track, pattern, step), value),
            Self::SetSteps {
                track,
                pattern,
                steps,
            } => set_steps(project, client, (track, pattern), steps),
            Self::SetBar {
                track,
                pattern,
                step,
                steps,
            } => set_bar(project, client, (track, pattern, step), steps),
            Self::MoveNote {
                track,
                pattern,
                from,
                to,
                note,
            } => move_note(project, (track, pattern, from), to, note),
            Self::EditStep {
                track,
                pattern,
                step,
                edit,
            } => edit_step(project, client, (track, pattern, step), edit),
            Self::SetDice {
                track,
                pattern,
                dice,
            } => {
                dice.check().map_err(invalid)?;
                let (_, sequence) = sequence_mut(project, track, pattern)?;
                Ok(Self::SetDice {
                    track,
                    pattern,
                    dice: core::mem::replace(&mut sequence.dice, dice),
                })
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
            Self::SetCurve {
                block,
                param,
                over,
                points,
            } => set_curve(project, block, param, over, points),
            Self::SetShape { block, shape } => {
                check_shape(&shape).map_err(invalid)?;
                let modulator = (project.topology.modulators.iter_mut())
                    .find(|m| m.block.id == block)
                    .ok_or_else(|| not_found(format!("no modulator {block}")))?;
                Ok(Self::SetShape {
                    block,
                    shape: core::mem::replace(&mut modulator.shape, shape),
                })
            }
            Self::SetRoute {
                from,
                output,
                to,
                param,
                amount,
            } => set_route(project, (from, output), (to, param), amount),
            Self::SetRows { song, mut rows } => {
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
                project.check_sections(&mut rows).map_err(invalid)?;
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
            } => add_pattern(project, pattern, name, copy, at),
            Self::RemovePattern(pattern) => remove_pattern(project, pattern),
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
            } => add_song(project, song, name, copy, at),
            Self::RemoveSong(song) => remove_song(project, song),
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
            Self::SetScene { index, scene } => set_scene(project, client, index, scene),
            Self::LockScene {
                index,
                block,
                id,
                value,
            } => lock_scene(project, client, index, (block, id), value),
            Self::AssignScene { end, index } => {
                if index >= SCENES {
                    return Err(not_found(format!("no scene {index}")));
                }
                let was = core::mem::replace(&mut project.ends[end.index()], index);
                Ok(Self::AssignScene { end, index: was })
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
