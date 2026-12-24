use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;

use crate::project::{Project, Sequence, Track, TrackKind, registered};
use alloc::vec;
use alloc::vec::Vec;

use crate::modulators::Modulator;
use crate::topology::Return;
use crate::{Block, BlockId, Chain, Group, KeySource, ProjectError, Topology, Voice};

/// Structural edits. Each is validated against the resulting routing before
/// the document changes. Move destinations are indices after removal.
#[derive(Clone, Debug, PartialEq)]
pub enum TopologyEdit {
    /// Add an insert at a position in a voice or master chain.
    InsertBlock {
        /// Destination chain.
        chain: Chain,
        /// Index, including the end of the chain.
        index: usize,
        /// New block.
        block: Block,
    },
    /// Remove an insert or a modulator with its parameters, scene values and
    /// routes.
    RemoveBlock(BlockId),
    /// Add a modulator; nothing moves until it has a route.
    AddModulator(Modulator),
    /// Switch an insert off or on. Off, the signal goes around it and its
    /// settings stay; the engine keeps running it, so switching back on is a
    /// rewire and its state (a delay's tail) carries over.
    SetBypass {
        /// Existing insert.
        block: BlockId,
        /// Off (`true`) or on.
        bypass: bool,
    },
    /// Whether bypassing an insert lets its tail ring out (time effects
    /// only) or cuts it.
    SetTrails {
        /// Existing insert.
        block: BlockId,
        /// Ring out (`true`) or cut.
        trails: bool,
    },
    /// Give a ducker or a compressor a key to follow, or none.
    SetKey {
        /// Existing insert.
        block: BlockId,
        /// What it follows, or none for its own input.
        key: Option<KeySource>,
    },
    /// Reorder an insert or move it to another chain.
    MoveBlock {
        /// Existing effect block.
        block: BlockId,
        /// Destination chain.
        chain: Chain,
        /// Index after removing the block from its source chain.
        index: usize,
    },
    /// Change the instrument on a voice. Its notes are retained.
    /// Overrides, scene values and locks belonging to the old type are cleared.
    ReplaceInstrument {
        /// The instrument block to replace.
        block: BlockId,
        /// Registry module identifier.
        module: &'static str,
    },
    /// Change the machine of a lane with its own voice, adapting its trigs
    /// while preserving the voice's channel and effect chain.
    ReplaceTrackMachine {
        /// Stable track ID.
        track: BlockId,
        /// The sequencer settings for the replacement machine.
        kind: TrackKind,
    },
    /// Add a sequencer lane, optionally creating a voice on a free mix channel.
    InsertTrack {
        /// Display position.
        index: usize,
        /// Sequencer settings, boxed to keep the enum small. Every pattern
        /// gains a default sequence for it.
        track: Box<Track>,
        /// New voice, or none to use a shared instrument.
        voice: Option<Voice>,
    },
    /// Remove a sequencer lane. Its shared voice is retained.
    RemoveTrack(BlockId),
    /// Reorder a sequencer lane.
    MoveTrack {
        /// Stable track ID.
        track: BlockId,
        /// Display position after removal.
        index: usize,
    },
    /// Remove an instrument and its inserts. Its tracks must first be removed.
    RemoveVoice(BlockId),
    /// Give a lane that shares its instrument (a drum kit lane) a voice of its
    /// own: a copy of the instrument with its params and scene values, on a
    /// free mixer channel that starts from the shared channel's settings. The
    /// shared voice keeps its inserts.
    SplitTrack {
        /// Stable track ID.
        track: BlockId,
        /// ID for the new instrument block.
        instrument: BlockId,
        /// Free mixer channel, zero based.
        channel: usize,
    },
    /// Group tracks: their voices feed a new group
    /// (a mixer bus, its inserts and a strip) and the tracks move together,
    /// in their current order, to where the first of them was. A voice
    /// already in a group moves to the new one.
    GroupTracks {
        /// Stable track IDs; their voices join the group.
        tracks: Vec<BlockId>,
        /// ID for the new group strip block.
        strip: BlockId,
        /// Display name.
        name: String,
    },
    /// Dissolve a group: its members feed the master again; its inserts and
    /// strip settings are removed.
    Ungroup(BlockId),
    /// Move a track's voice into a group, or out of any (`None`).
    SetTrackGroup {
        /// Stable track ID.
        track: BlockId,
        /// Group strip ID.
        group: Option<BlockId>,
    },
    /// Move a group's run of tracks one place left (`-1`) or right (`1`),
    /// past the neighbouring track or the whole neighbouring group.
    MoveGroup {
        /// Group strip ID.
        group: BlockId,
        /// `-1` for left, `1` for right.
        step: i32,
    },
    /// Grow a group by the next track on its right, or shrink it by its
    /// right-most track, which then feeds the master and stays beside it.
    ResizeGroup {
        /// Group strip ID.
        group: BlockId,
        /// `true` to grow, `false` to shrink.
        grow: bool,
    },
    /// Open a return channel on a free send, holding one pedal.
    AddReturn {
        /// The send that feeds it, zero based (A = 0).
        send: usize,
        /// Its pedal.
        block: Block,
    },
    /// Close a return channel: its pedal and params go, and so do every
    /// send level to it and its level on the master.
    RemoveReturn(usize),
    /// Rename a group.
    RenameGroup {
        /// Group strip ID.
        group: BlockId,
        /// New name.
        name: String,
    },
}

impl TopologyEdit {
    pub(crate) fn apply(&self, project: &mut Project) -> Result<(), ProjectError> {
        match self {
            Self::InsertBlock {
                chain,
                index,
                block,
            } => insert(project, *chain, *index, *block)?,
            Self::RemoveBlock(id) => {
                let modulators = &mut project.topology.modulators;
                match modulators.iter().position(|m| m.block.id == *id) {
                    Some(at) => drop(modulators.remove(at)),
                    None => drop(take(project, *id)?),
                }
                forget_params(project, *id);
                project.topology.missing.remove(id);
            }
            Self::AddModulator(modulator) => {
                project.topology.modulators.push(modulator.clone());
            }
            Self::SetBypass { block, bypass } => {
                let effect = project
                    .topology
                    .chains_mut()
                    .flat_map(|chain| chain.iter_mut())
                    .find(|effect| effect.id == *block)
                    .ok_or_else(|| not_found(format!("no insert {block}")))?;
                effect.bypass = *bypass;
            }
            Self::SetTrails { block, trails } => {
                let effect = project
                    .topology
                    .chains_mut()
                    .flat_map(|chain| chain.iter_mut())
                    .find(|effect| effect.id == *block)
                    .ok_or_else(|| not_found(format!("no insert {block}")))?;
                if *trails && !crate::compile::has_trails(effect.module) {
                    return Err(invalid(format!("{} has no tail", effect.module)));
                }
                effect.trails = *trails;
            }
            Self::SetKey { block, key } => {
                let effect = project
                    .topology
                    .chains_mut()
                    .flat_map(|chain| chain.iter_mut())
                    .find(|effect| effect.id == *block)
                    .ok_or_else(|| not_found(format!("no insert {block}")))?;
                effect.key = *key;
            }
            Self::MoveBlock {
                block,
                chain,
                index,
            } => {
                let effect = take(project, *block)?;
                insert(project, *chain, *index, effect)?;
            }
            Self::ReplaceInstrument { block, module } => {
                let voice = project
                    .topology
                    .voices
                    .iter_mut()
                    .find(|v| v.instrument.id == *block)
                    .ok_or_else(|| not_found(format!("no instrument block {block}")))?;
                if voice.instrument.module != *module {
                    if registered(module).is_none() {
                        return Err(not_found(format!("unknown module {module}")));
                    }
                    voice.instrument.module = module;
                    forget_params(project, *block);
                    // Locks address the old instrument's params.
                    let mut played = Vec::new();
                    for track in project
                        .tracks
                        .iter_mut()
                        .filter(|track| track.target == *block)
                    {
                        track.target_type = module;
                        track.stick = None;
                        played.push(track.seq);
                    }
                    for sequence in project
                        .patterns
                        .iter_mut()
                        .flat_map(|p| p.tracks.iter_mut())
                        .filter(|(track, _)| played.contains(track))
                        .map(|(_, sequence)| sequence)
                    {
                        // Only steps with locks are rewritten (and so copied).
                        if sequence.steps.iter().flatten().any(|s| !s.locks.is_empty()) {
                            for step in sequence.steps.iter_mut().flatten() {
                                step.locks.clear();
                            }
                        }
                    }
                }
            }
            Self::ReplaceTrackMachine { track, kind } => {
                let i = project
                    .tracks
                    .iter()
                    .position(|lane| lane.seq == *track)
                    .ok_or_else(|| not_found(format!("no track {track}")))?;
                let block = project.tracks[i].target;
                let lane = &project.tracks[i];
                // A drum's steps find their own pad on a kit of its sounds.
                let pad = match &lane.kind {
                    TrackKind::Drum { note } => *note as i32,
                    _ => 0,
                };
                let (module, note, drum) = match kind {
                    TrackKind::Drum { .. } => ("confu.drums", None, true),
                    TrackKind::Melodic { .. } => ("confu.synth", Some(0), false),
                    TrackKind::Kit if lane.target_type == "confu.sampler" => {
                        ("confu.sampler", Some(pad), false)
                    }
                    TrackKind::Kit if lane.target_type == "confu.drums" => {
                        ("confu.drums", Some(pad), false)
                    }
                    TrackKind::Kit => ("confu.kit", Some(pad), false),
                };
                let was_drum = matches!(lane.kind, TrackKind::Drum { .. });
                if lane.target_type != module {
                    if project
                        .tracks
                        .iter()
                        .filter(|lane| lane.target == block)
                        .count()
                        > 1
                    {
                        return Err(invalid("the track shares its instrument".into()));
                    }
                    Self::ReplaceInstrument { block, module }.apply(project)?;
                }
                if was_drum != drum {
                    for sequence in project
                        .patterns
                        .iter_mut()
                        .filter_map(|p| p.tracks.get_mut(track))
                    {
                        // Only steps that are set are rewritten (and so copied).
                        if !sequence.steps.is_empty() {
                            for step in sequence.steps.iter_mut().flatten() {
                                step.note = note;
                                // A drum has one pitch: no chord, and of hits
                                // that fall together the hardest.
                                step.chord.clear();
                                if drum {
                                    step.hits.sort_by(|a, b| {
                                        let harder = b.velocity.total_cmp(&a.velocity);
                                        a.time.total_cmp(&b.time).then(harder)
                                    });
                                    step.hits.dedup_by(|a, b| a.time.total_cmp(&b.time).is_eq());
                                    step.hits.iter_mut().for_each(|hit| hit.note = 0);
                                }
                            }
                        }
                    }
                }
                let was_kit = project.tracks[i].kind == TrackKind::Kit;
                let kit = *kind == TrackKind::Kit;
                if was_drum != drum || was_kit != kit {
                    project.tracks[i].stick = None;
                }
                project.tracks[i].kind = kind.clone();
                if was_kit != kit && !was_drum && !drum {
                    let lane = &project.tracks[i];
                    for sequence in
                        (project.patterns.iter_mut()).filter_map(|p| p.tracks.get_mut(track))
                    {
                        if !sequence.steps.is_empty() {
                            for step in sequence.steps.iter_mut().flatten() {
                                *step = lane.fit(step.clone());
                            }
                        }
                    }
                }
                project.tracks[i].validate().map_err(invalid)?;
                // A new root moves every note: none may leave the MIDI range.
                let lane = &project.tracks[i];
                for step in (project.patterns.iter())
                    .filter_map(|p| p.tracks.get(track))
                    .flat_map(|s| s.steps.iter().flatten())
                {
                    Project::check_step(lane, step).map_err(invalid)?;
                }
            }
            Self::InsertTrack {
                index,
                track,
                voice,
            } => {
                if let Some(voice) = voice {
                    project.topology.voices.push(voice.clone());
                }
                let mut track = (**track).clone();
                track.target_type = project
                    .topology
                    .voice(track.target)
                    .ok_or_else(|| not_found(format!("no instrument block {}", track.target)))?
                    .instrument
                    .module;
                if registered(track.target_type).is_none() {
                    return Err(not_found(format!("unknown module {}", track.target_type)));
                }
                track.validate().map_err(invalid)?;
                let id = track.seq;
                insert_track(project, *index, track)?;
                // Every pattern holds a sequence for every track.
                for pattern in &mut project.patterns {
                    pattern.tracks.insert(id, Sequence::default());
                }
            }
            Self::RemoveTrack(id) => {
                take_track(project, *id)?;
                for pattern in &mut project.patterns {
                    pattern.tracks.remove(id);
                }
                for row in project.songs.iter_mut().flat_map(|s| &mut s.rows) {
                    row.tracks.remove(id);
                }
                let heard = |m: &mut Modulator| m.track == *id;
                let gone: Vec<Modulator> =
                    (project.topology.modulators.extract_if(.., heard)).collect();
                for modulator in gone {
                    forget_params(project, modulator.block.id);
                }
            }
            Self::MoveTrack { track, index } => {
                let track = take_track(project, *track)?;
                insert_track(project, *index, track)?;
            }
            Self::RemoveVoice(id) => {
                if project.tracks.iter().any(|track| track.target == *id) {
                    return Err(invalid(format!("instrument {id} still has tracks")));
                }
                let index = project
                    .topology
                    .voices
                    .iter()
                    .position(|v| v.instrument.id == *id)
                    .ok_or_else(|| not_found(format!("no instrument block {id}")))?;
                let voice = project.topology.voices.remove(index);
                forget_channel(project, voice.channel);
                forget_params(project, *id);
                for effect in voice.effects {
                    forget_params(project, effect.id);
                }
            }
            Self::SplitTrack {
                track,
                instrument,
                channel,
            } => {
                let i = project
                    .tracks
                    .iter()
                    .position(|lane| lane.seq == *track)
                    .ok_or_else(|| not_found(format!("no track {track}")))?;
                let shared = project.tracks[i].target;
                if project
                    .tracks
                    .iter()
                    .filter(|lane| lane.target == shared)
                    .count()
                    < 2
                {
                    return Err(invalid(format!("track {track} has its own instrument")));
                }
                let from = project
                    .topology
                    .voice(shared)
                    .ok_or_else(|| not_found(format!("no instrument block {shared}")))?;
                let (module, from_channel, group) =
                    (from.instrument.module, from.channel, from.group);
                project.topology.voices.push(Voice {
                    channel: *channel,
                    instrument: Block::new(*instrument, module),
                    effects: alloc::vec::Vec::new(),
                    group,
                });
                project.topology.check(&project.tracks).map_err(invalid)?;
                copy_params(project, shared, *instrument);
                copy_channel(project, from_channel, *channel);
                project.tracks[i].target = *instrument;
                // What this track's own modulators moved, they still move.
                let Topology {
                    modulators, routes, ..
                } = &mut project.topology;
                let own = |id| (modulators.iter()).any(|m| m.block.id == id && m.track == *track);
                for route in routes.iter_mut() {
                    if route.to == shared && own(route.from) {
                        route.to = *instrument;
                    }
                }
                project.topology.sort_routes();
            }
            Self::GroupTracks {
                tracks,
                strip,
                name,
            } => {
                if tracks.is_empty() {
                    return Err(invalid("a group needs at least one track".into()));
                }
                let mut voices = Vec::new();
                for &id in tracks {
                    let track = project
                        .tracks
                        .iter()
                        .find(|track| track.seq == id)
                        .ok_or_else(|| not_found(format!("no track {id}")))?;
                    voices.push(track.target);
                }
                project.topology.groups.push(Group {
                    strip: Block::new(*strip, confu_modules::group::DESCRIPTOR.id),
                    name: name.clone(),
                    effects: Vec::new(),
                    swing: 0.0,
                });
                for voice in &mut project.topology.voices {
                    if voices.contains(&voice.instrument.id) {
                        voice.group = Some(*strip);
                    }
                }
                gather(project, *strip);
            }
            Self::Ungroup(strip) => {
                let index = project
                    .topology
                    .bus_of(*strip)
                    .ok_or_else(|| not_found(format!("no group {strip}")))?;
                let group = project.topology.groups.remove(index);
                for voice in &mut project.topology.voices {
                    if voice.group == Some(*strip) {
                        voice.group = None;
                    }
                }
                forget_params(project, *strip);
                for effect in group.effects {
                    forget_params(project, effect.id);
                }
            }
            Self::SetTrackGroup { track, group } => {
                let target = project
                    .tracks
                    .iter()
                    .find(|lane| lane.seq == *track)
                    .ok_or_else(|| not_found(format!("no track {track}")))?
                    .target;
                if let Some(group) = group
                    && project.topology.group(*group).is_none()
                {
                    return Err(not_found(format!("no group {group}")));
                }
                let voice = project
                    .topology
                    .voices
                    .iter_mut()
                    .find(|voice| voice.instrument.id == target)
                    .ok_or_else(|| not_found(format!("no instrument block {target}")))?;
                voice.group = *group;
            }
            Self::MoveGroup { group, step } => {
                let (start, end) = run(project, *group)?;
                // The neighbour on that side: one track, or a whole group.
                let unit = |at: usize| match group_of(project, at) {
                    Some(g) => run(project, g),
                    None => Ok((at, at + 1)),
                };
                let at = match *step {
                    -1 if start > 0 => unit(start - 1)?.0,
                    1 if end < project.tracks.len() => unit(end)?.1 - (end - start),
                    -1 | 1 => return Err(invalid(format!("group {group} is at the edge"))),
                    _ => return Err(invalid(format!("group step {step} is not -1 or 1"))),
                };
                let members: Vec<Track> = project.tracks.drain(start..end).collect();
                project.tracks.splice(at..at, members);
            }
            Self::ResizeGroup { group, grow } => {
                let (start, end) = run(project, *group)?;
                if *grow {
                    let next = project
                        .tracks
                        .get(end)
                        .ok_or_else(|| not_found(format!("no track right of group {group}")))?;
                    if group_of(project, end).is_some() {
                        return Err(invalid(format!("track {} is in another group", next.seq)));
                    }
                    set_voice_group(project, next.target, Some(*group))?;
                } else {
                    if end - start < 2 {
                        return Err(invalid(format!("group {group} has one track left")));
                    }
                    set_voice_group(project, project.tracks[end - 1].target, None)?;
                }
                gather(project, *group);
            }
            Self::AddReturn { send, block } => {
                if project.topology.return_on(*send).is_some() {
                    return Err(invalid(format!("send {send} already has a return")));
                }
                let at = project.topology.returns.partition_point(|r| r.send < *send);
                project.topology.returns.insert(
                    at,
                    Return {
                        send: *send,
                        effects: vec![*block],
                    },
                );
            }
            Self::RemoveReturn(send) => {
                let at = project
                    .topology
                    .returns
                    .iter()
                    .position(|r| r.send == *send)
                    .ok_or_else(|| not_found(format!("no return on send {send}")))?;
                for pedal in project.topology.returns.remove(at).effects {
                    forget_params(project, pedal.id);
                    project.topology.missing.remove(&pedal.id);
                }
                forget_send(project, *send);
            }
            Self::RenameGroup { group, name } => {
                project
                    .topology
                    .groups
                    .iter_mut()
                    .find(|g| g.strip.id == *group)
                    .ok_or_else(|| not_found(format!("no group {group}")))?
                    .name
                    .clone_from(name);
            }
        }
        // An edit that says what a key is has to be right; any other drops
        // the keys it breaks.
        if !matches!(
            self,
            Self::SetKey { .. } | Self::InsertBlock { .. } | Self::AddReturn { .. }
        ) {
            project.topology.settle_keys(&project.tracks);
        }
        project.topology.check(&project.tracks).map_err(invalid)
    }
}

/// Moves every track of a group next to the first of them, keeping order.
fn gather(project: &mut Project, strip: BlockId) {
    let member = |project: &Project, track: &Track| {
        project
            .topology
            .voice(track.target)
            .is_some_and(|voice| voice.group == Some(strip))
    };
    let Some(first) = project.tracks.iter().position(|t| member(project, t)) else {
        return;
    };
    let (members, rest): (Vec<_>, Vec<_>) = core::mem::take(&mut project.tracks)
        .into_iter()
        .enumerate()
        .partition(|(_, t)| member(project, t));
    let before = rest.iter().filter(|(i, _)| *i < first).count();
    let mut rest: Vec<Track> = rest.into_iter().map(|(_, t)| t).collect();
    rest.splice(before..before, members.into_iter().map(|(_, t)| t));
    project.tracks = rest;
}

/// The group a track (by position) belongs to.
fn group_of(project: &Project, at: usize) -> Option<BlockId> {
    project
        .topology
        .voice(project.tracks.get(at)?.target)?
        .group
}

/// A group's tracks as a range of positions; they are kept together.
fn run(project: &Project, group: BlockId) -> Result<(usize, usize), ProjectError> {
    if project.topology.group(group).is_none() {
        return Err(not_found(format!("no group {group}")));
    }
    let start = (0..project.tracks.len())
        .find(|&at| group_of(project, at) == Some(group))
        .ok_or_else(|| invalid(format!("group {group} has no tracks")))?;
    let end = (start..project.tracks.len())
        .find(|&at| group_of(project, at) != Some(group))
        .unwrap_or(project.tracks.len());
    Ok((start, end))
}

fn set_voice_group(
    project: &mut Project,
    target: BlockId,
    group: Option<BlockId>,
) -> Result<(), ProjectError> {
    project
        .topology
        .voices
        .iter_mut()
        .find(|voice| voice.instrument.id == target)
        .ok_or_else(|| not_found(format!("no instrument block {target}")))?
        .group = group;
    Ok(())
}

fn invalid(message: String) -> ProjectError {
    ProjectError::Invalid(message)
}

fn not_found(message: String) -> ProjectError {
    ProjectError::NotFound(message)
}

fn insert(
    project: &mut Project,
    chain: Chain,
    index: usize,
    effect: Block,
) -> Result<(), ProjectError> {
    let list = project
        .topology
        .chain_mut(chain)
        .ok_or_else(|| not_found(format!("no chain {chain:?}")))?;
    if index > list.len() {
        return Err(not_found(format!("no position {index} in {chain:?}")));
    }
    list.insert(index, effect);
    Ok(())
}

fn take(project: &mut Project, id: BlockId) -> Result<Block, ProjectError> {
    for list in project.topology.chains_mut() {
        if let Some(index) = list.iter().position(|effect| effect.id == id) {
            return Ok(list.remove(index));
        }
    }
    Err(invalid(format!("block {id} is not an insert")))
}

/// Forgets everything stored under a block that has gone or changed.
fn forget_params(project: &mut Project, id: BlockId) {
    project.topology.unroute(id);
    project.samplers.remove(&id);
    forget(project, id, &|_| true);
}

/// Forgets the params of `block` that `gone` names wherever the song keeps
/// something of them: their values, the scenes' and the routes that move
/// them. What has the block's channel or send next starts clean.
fn forget(project: &mut Project, block: BlockId, gone: &dyn Fn(&str) -> bool) {
    let routes = &mut project.topology.routes;
    routes.retain(|r| r.to != block || !gone(&r.param));
    for drawn in project.drawn_mut() {
        if let Some(curves) = drawn.get_mut(&block) {
            curves.retain(|id, _| !gone(id));
            if curves.is_empty() {
                drawn.remove(&block);
            }
        }
    }
    for params in core::iter::once(&mut project.params)
        .chain(project.scenes.iter_mut().map(|scene| &mut scene.params))
    {
        if let Some(overrides) = params.get_mut(&block) {
            overrides.retain(|id, _| !gone(id));
            if overrides.is_empty() {
                params.remove(&block);
            }
        }
    }
}

/// Gives `to` the values, the scenes' and the curves of `from`.
fn copy_params(project: &mut Project, from: BlockId, to: BlockId) {
    if let Some(sound) = project.sound_of(from) {
        project.samplers.insert(to, sound);
    }
    for drawn in project.drawn_mut() {
        if let Some(curves) = drawn.get(&from).cloned() {
            drawn.insert(to, curves);
        }
    }
    for params in core::iter::once(&mut project.params)
        .chain(project.scenes.iter_mut().map(|scene| &mut scene.params))
    {
        if let Some(values) = params.get(&from).cloned() {
            params.insert(to, values);
        }
    }
}

fn copy_channel(project: &mut Project, from: usize, to: usize) {
    forget_channel(project, to);
    let mixer = project.topology.mixer;
    let (source, target) = (format!("ch{}_", from + 1), format!("ch{}_", to + 1));
    let renamed = |id: &str| Some(format!("{target}{}", id.strip_prefix(&source)?));
    for drawn in project.drawn_mut() {
        if let Some(curves) = drawn.get_mut(&mixer) {
            let copies: Vec<_> = (curves.iter())
                .filter_map(|(id, knots)| Some((renamed(id)?, knots.clone())))
                .collect();
            curves.extend(copies);
        }
    }
    for params in core::iter::once(&mut project.params)
        .chain(project.scenes.iter_mut().map(|scene| &mut scene.params))
    {
        if let Some(overrides) = params.get_mut(&mixer) {
            let copies: alloc::vec::Vec<_> = overrides
                .iter()
                .filter_map(|(id, v)| Some((renamed(id)?, *v)))
                .collect();
            overrides.extend(copies);
        }
    }
}

/// Clears every level on a send: each channel's and group's send and the
/// return's level on the master.
fn forget_send(project: &mut Project, send: usize) {
    let letter = confu_modules::mixer::SEND_LETTERS[send];
    let (channel, group, level) = (
        format!("_send_{letter}"),
        format!("send_{letter}"),
        format!("return_{letter}"),
    );
    let (mixer, bus) = (project.topology.mixer, project.topology.bus);
    let strips: Vec<BlockId> = project.topology.groups.iter().map(|g| g.strip.id).collect();
    forget(project, mixer, &|id| id.ends_with(&channel));
    for strip in strips {
        forget(project, strip, &|id| id == group);
    }
    forget(project, bus, &|id| id == level);
}

fn forget_channel(project: &mut Project, channel: usize) {
    let prefix = format!("ch{}_", channel + 1);
    forget(project, project.topology.mixer, &|id| {
        id.starts_with(&prefix)
    });
}

fn insert_track(project: &mut Project, index: usize, track: Track) -> Result<(), ProjectError> {
    if index > project.tracks.len() {
        return Err(not_found(format!("no track position {index}")));
    }
    project.tracks.insert(index, track);
    Ok(())
}

fn take_track(project: &mut Project, id: BlockId) -> Result<Track, ProjectError> {
    let index = project
        .tracks
        .iter()
        .position(|track| track.seq == id)
        .ok_or_else(|| not_found(format!("no track {id}")))?;
    Ok(project.tracks.remove(index))
}
