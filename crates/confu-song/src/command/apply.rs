//! Command execution, range checks and exact inverses.

use super::*;
use alloc::collections::BTreeMap;

use crate::project::{draw, hits_in, no_curve};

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
                let sizes = [&sequence.steps, &steps].map(|s| hits_in(s.iter()));
                project
                    .check_track_hits(track, sizes[0], sizes[1])
                    .map_err(invalid)?;
                let (_, sequence) = sequence_mut(project, track, pattern)?;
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
                step: start,
                mut steps,
            } => {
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
                Ok(Self::SetBar {
                    track,
                    pattern,
                    step: start,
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
                // These say what plays, in place of the hits kept.
                if matches!(
                    edit,
                    StepEdit::Played { .. }
                        | StepEdit::Ratchet(_)
                        | StepEdit::Length(_)
                        | StepEdit::Chord(_)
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
            Self::SetCurve {
                block,
                param,
                over,
                points,
            } => {
                let p = (project.drawable(block, &param))
                    .ok_or_else(|| not_found(no_curve(block, &param)))?;
                let points = points.map(|points| fitted(p, points));
                if let Some(points) = &points {
                    check_curve(p, points, over.steps()).map_err(invalid)?;
                    check_fills(project, block, &param, over, points.len())?;
                }
                let curves = project.curves_mut(over).ok_or_else(|| match over {
                    Span::Pattern(id) => not_found(format!("no pattern {id}")),
                    Span::Section { song, row } => {
                        not_found(format!("no row {row} in song {song}"))
                    }
                })?;
                let points = draw(curves, block, &param, points);
                Ok(Self::SetCurve {
                    block,
                    param,
                    over,
                    points,
                })
            }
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
            } => {
                let route = |amount| Route {
                    from,
                    output,
                    to,
                    param: param.clone(),
                    amount,
                };
                let routes = &mut project.topology.routes;
                let at = routes.binary_search_by(|r| r.ends().cmp(&route(0.0).ends()));
                let was = at.ok().map(|at| routes.remove(at).amount);
                if let Some(amount) = amount {
                    let at = at.unwrap_or_else(|at| at);
                    routes.insert(at, route(amount));
                    if let Err(why) = project.topology.check_modulators() {
                        let routes = &mut project.topology.routes;
                        match was {
                            Some(was) => routes[at].amount = was,
                            None => drop(routes.remove(at)),
                        }
                        return Err(invalid(why));
                    }
                }
                Ok(Self::SetRoute {
                    from,
                    output,
                    to,
                    param,
                    amount: was,
                })
            }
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
                let added = match copy {
                    // The copy shares its steps until either side writes.
                    Some(source) => Pattern {
                        id: pattern,
                        name,
                        ..(project.pattern(source))
                            .ok_or_else(|| not_found(format!("no pattern {source}")))?
                            .clone()
                    },
                    None => Pattern {
                        id: pattern,
                        name,
                        tracks: (project.tracks.iter())
                            .map(|t| (t.seq, Sequence::default()))
                            .collect(),
                        curves: BTreeMap::new(),
                    },
                };
                for (&track, sequence) in &added.tracks {
                    let new = hits_in(sequence.steps.iter());
                    project.check_track_hits(track, 0, new).map_err(invalid)?;
                }
                project.patterns.insert(at, added);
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
                    for row in &mut song.rows {
                        row.tracks.retain(|_, own| *own != pattern);
                    }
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
                let new = match copy {
                    Some(source) => {
                        let source = project
                            .song(source)
                            .ok_or_else(|| not_found(format!("no song {source}")))?;
                        Song {
                            id: song,
                            name,
                            ..source.clone()
                        }
                    }
                    None => Song {
                        id: song,
                        name,
                        tempo: DEFAULT_TEMPO,
                        swing: 0.0,
                        grid: SwingGrid::default(),
                        signature: Signature::COMMON,
                        scale: None,
                        rows: Vec::new(),
                    },
                };
                project.songs.insert(at, new);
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
                    grid,
                    signature,
                    scale,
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
                    Self::SetSwingGrid { song, grid },
                    Self::SetSignature { song, signature },
                    Self::SetScale { song, scale },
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
            Self::LockScene {
                index,
                block,
                id,
                value,
            } => {
                let Some(scene) = project.scenes.get(index) else {
                    return Err(not_found(format!("no scene {index}")));
                };
                let was = scene.clone();
                project
                    .check_param(block, &id, value.unwrap_or(0.0))
                    .map_err(invalid)?;
                if client
                    && let Some(v) = value
                    && was.lock(block, &id) != Some(v)
                    && let Some(d) = project.block_descriptor(block)
                {
                    check_range(d, &id, v).map_err(out_of_range)?;
                }
                project.scenes[index].set(block, id, value);
                // The whole scene, as a step's edits put back the whole
                // step: a gesture may lock one param after another.
                Ok(Self::SetScene {
                    index,
                    scene: Box::new(was),
                })
            }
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

/// Whether the song of `over` has room for `new` points of FILL there.
fn check_fills(
    project: &Project,
    block: BlockId,
    param: &str,
    over: Span,
    new: usize,
) -> Result<(), ProjectError> {
    let (Span::Section { song, row }, true) = (
        over,
        block == project.topology.mixer && param == crate::FILL,
    ) else {
        return Ok(());
    };
    let rows = project.song(song).map_or(&[][..], |s| &s.rows);
    let others = (rows.iter().enumerate())
        .filter(|&(at, _)| at != row)
        .filter_map(|(_, r)| Some(r.curves.get(&block)?.get(param)?.len()));
    if others.sum::<usize>() + new > SONG_FILLS {
        return Err(invalid(format!(
            "a song's sections draw at most {SONG_FILLS} points of `{param}`"
        )));
    }
    Ok(())
}
