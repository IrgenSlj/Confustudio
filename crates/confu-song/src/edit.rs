use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;

use crate::song::{Song, Track, TrackKind, registered};
use alloc::vec;
use alloc::vec::Vec;

use crate::topology::Return;
use crate::{Block, BlockId, Chain, Group, SongError, Voice};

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
    /// Remove an insert and its parameters and scene values.
    RemoveBlock(BlockId),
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
    /// Give a ducker a key track (its notes restart the duck), or none.
    SetKey {
        /// Existing insert.
        block: BlockId,
        /// A track's ID, or none.
        key: Option<BlockId>,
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
    /// Change the instrument on a voice. Its lanes and notes are retained.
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
        /// Sequencer settings and patterns, boxed to keep the enum small.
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
    /// Remove an instrument and its inserts. Its sequencer lanes must first be removed.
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
    pub(crate) fn apply(&self, song: &mut Song) -> Result<(), SongError> {
        match self {
            Self::InsertBlock {
                chain,
                index,
                block,
            } => insert(song, *chain, *index, *block)?,
            Self::RemoveBlock(id) => {
                take(song, *id)?;
                forget_params(song, *id);
                song.topology.missing.remove(id);
            }
            Self::SetBypass { block, bypass } => {
                let effect = song
                    .topology
                    .chains_mut()
                    .flat_map(|chain| chain.iter_mut())
                    .find(|effect| effect.id == *block)
                    .ok_or_else(|| invalid(format!("no insert {block}")))?;
                effect.bypass = *bypass;
            }
            Self::SetTrails { block, trails } => {
                let effect = song
                    .topology
                    .chains_mut()
                    .flat_map(|chain| chain.iter_mut())
                    .find(|effect| effect.id == *block)
                    .ok_or_else(|| invalid(format!("no insert {block}")))?;
                if *trails && !crate::compile::has_trails(effect.module) {
                    return Err(invalid(format!("{} has no tail", effect.module)));
                }
                effect.trails = *trails;
            }
            Self::SetKey { block, key } => {
                if key.is_some_and(|key| !song.tracks.iter().any(|track| track.seq == key)) {
                    return Err(invalid(format!("no track {}", key.unwrap_or_default())));
                }
                let effect = song
                    .topology
                    .chains_mut()
                    .flat_map(|chain| chain.iter_mut())
                    .find(|effect| effect.id == *block)
                    .ok_or_else(|| invalid(format!("no insert {block}")))?;
                if key.is_some() && effect.module != confu_modules::ducker::DESCRIPTOR.id {
                    return Err(invalid(format!("{} takes no key track", effect.module)));
                }
                effect.key = *key;
            }
            Self::MoveBlock {
                block,
                chain,
                index,
            } => {
                let effect = take(song, *block)?;
                insert(song, *chain, *index, effect)?;
            }
            Self::ReplaceInstrument { block, module } => {
                let voice = song
                    .topology
                    .voices
                    .iter_mut()
                    .find(|v| v.instrument.id == *block)
                    .ok_or_else(|| invalid(format!("no instrument block {block}")))?;
                if voice.instrument.module != *module {
                    if registered(module).is_none() {
                        return Err(invalid(format!("unknown module {module}")));
                    }
                    voice.instrument.module = module;
                    forget_params(song, *block);
                    for track in song
                        .tracks
                        .iter_mut()
                        .filter(|track| track.target == *block)
                    {
                        track.target_type = module;
                        // Only patterns with locks are written (and so copied).
                        for pattern in track
                            .patterns
                            .iter_mut()
                            .filter(|p| p.iter().flatten().any(|step| !step.locks.is_empty()))
                        {
                            for step in pattern.iter_mut().flatten() {
                                step.locks.clear();
                            }
                        }
                        // Automation addresses the old instrument's params.
                        track.automation = Default::default();
                    }
                }
            }
            Self::ReplaceTrackMachine { track, kind } => {
                let i = song
                    .tracks
                    .iter()
                    .position(|lane| lane.seq == *track)
                    .ok_or_else(|| invalid(format!("no track {track}")))?;
                let block = song.tracks[i].target;
                let (module, note, drum) = match kind {
                    TrackKind::Drum { .. } => ("confu.drums", None, true),
                    TrackKind::Melodic { .. } => ("confu.synth", Some(0), false),
                };
                let lane = &song.tracks[i];
                let was_drum = matches!(lane.kind, TrackKind::Drum { .. });
                if lane.target_type != module {
                    if song
                        .tracks
                        .iter()
                        .filter(|lane| lane.target == block)
                        .count()
                        > 1
                    {
                        return Err(invalid("the track shares its instrument".into()));
                    }
                    Self::ReplaceInstrument { block, module }.apply(song)?;
                }
                if was_drum != drum {
                    // Only patterns with steps are written (and so copied).
                    for pattern in song.tracks[i]
                        .patterns
                        .iter_mut()
                        .filter(|p| p.iter().any(Option::is_some))
                    {
                        for step in pattern.iter_mut().flatten() {
                            step.note = note;
                        }
                    }
                }
                song.tracks[i].kind = kind.clone();
                song.tracks[i].validate().map_err(invalid)?;
            }
            Self::InsertTrack {
                index,
                track,
                voice,
            } => {
                if let Some(voice) = voice {
                    song.topology.voices.push(voice.clone());
                }
                let mut track = (**track).clone();
                track.target_type = song
                    .topology
                    .voice(track.target)
                    .ok_or_else(|| invalid(format!("no instrument block {}", track.target)))?
                    .instrument
                    .module;
                if registered(track.target_type).is_none() {
                    return Err(invalid(format!("unknown module {}", track.target_type)));
                }
                track.validate().map_err(invalid)?;
                insert_track(song, *index, track)?;
            }
            Self::RemoveTrack(id) => {
                take_track(song, *id)?;
                // A ducker keyed to the track goes back to the beat.
                for effect in song
                    .topology
                    .chains_mut()
                    .flat_map(|chain| chain.iter_mut())
                {
                    if effect.key == Some(*id) {
                        effect.key = None;
                    }
                }
                for row in &mut song.arrangement {
                    row.lanes.remove(id);
                }
            }
            Self::MoveTrack { track, index } => {
                let track = take_track(song, *track)?;
                insert_track(song, *index, track)?;
            }
            Self::RemoveVoice(id) => {
                if song.tracks.iter().any(|track| track.target == *id) {
                    return Err(invalid(format!(
                        "instrument {id} still has sequencer lanes"
                    )));
                }
                let index = song
                    .topology
                    .voices
                    .iter()
                    .position(|v| v.instrument.id == *id)
                    .ok_or_else(|| invalid(format!("no instrument block {id}")))?;
                let voice = song.topology.voices.remove(index);
                forget_channel(song, voice.channel);
                forget_params(song, *id);
                for effect in voice.effects {
                    forget_params(song, effect.id);
                }
            }
            Self::SplitTrack {
                track,
                instrument,
                channel,
            } => {
                let i = song
                    .tracks
                    .iter()
                    .position(|lane| lane.seq == *track)
                    .ok_or_else(|| invalid(format!("no track {track}")))?;
                let shared = song.tracks[i].target;
                if song
                    .tracks
                    .iter()
                    .filter(|lane| lane.target == shared)
                    .count()
                    < 2
                {
                    return Err(invalid(format!("track {track} has its own instrument")));
                }
                let from = song
                    .topology
                    .voice(shared)
                    .ok_or_else(|| invalid(format!("no instrument block {shared}")))?;
                let (module, from_channel, group) =
                    (from.instrument.module, from.channel, from.group);
                song.topology.voices.push(Voice {
                    channel: *channel,
                    instrument: Block::new(*instrument, module),
                    effects: alloc::vec::Vec::new(),
                    group,
                });
                song.topology.check(&song.tracks).map_err(invalid)?;
                copy_params(song, shared, *instrument);
                copy_channel(song, from_channel, *channel);
                song.tracks[i].target = *instrument;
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
                    let track = song
                        .tracks
                        .iter()
                        .find(|track| track.seq == id)
                        .ok_or_else(|| invalid(format!("no track {id}")))?;
                    voices.push(track.target);
                }
                song.topology.groups.push(Group {
                    strip: Block::new(*strip, confu_modules::group::DESCRIPTOR.id),
                    name: name.clone(),
                    effects: Vec::new(),
                });
                for voice in &mut song.topology.voices {
                    if voices.contains(&voice.instrument.id) {
                        voice.group = Some(*strip);
                    }
                }
                gather(song, *strip);
            }
            Self::Ungroup(strip) => {
                let index = song
                    .topology
                    .bus_of(*strip)
                    .ok_or_else(|| invalid(format!("no group {strip}")))?;
                let group = song.topology.groups.remove(index);
                for voice in &mut song.topology.voices {
                    if voice.group == Some(*strip) {
                        voice.group = None;
                    }
                }
                forget_params(song, *strip);
                for effect in group.effects {
                    forget_params(song, effect.id);
                }
            }
            Self::SetTrackGroup { track, group } => {
                let target = song
                    .tracks
                    .iter()
                    .find(|lane| lane.seq == *track)
                    .ok_or_else(|| invalid(format!("no track {track}")))?
                    .target;
                if let Some(group) = group
                    && song.topology.group(*group).is_none()
                {
                    return Err(invalid(format!("no group {group}")));
                }
                let voice = song
                    .topology
                    .voices
                    .iter_mut()
                    .find(|voice| voice.instrument.id == target)
                    .ok_or_else(|| invalid(format!("no instrument block {target}")))?;
                voice.group = *group;
            }
            Self::MoveGroup { group, step } => {
                let (start, end) = run(song, *group)?;
                // The neighbour on that side: one track, or a whole group.
                let unit = |at: usize| match group_of(song, at) {
                    Some(g) => run(song, g),
                    None => Ok((at, at + 1)),
                };
                let at = match *step {
                    -1 if start > 0 => unit(start - 1)?.0,
                    1 if end < song.tracks.len() => unit(end)?.1 - (end - start),
                    -1 | 1 => return Err(invalid(format!("group {group} is at the edge"))),
                    _ => return Err(invalid(format!("group step {step} is not -1 or 1"))),
                };
                let members: Vec<Track> = song.tracks.drain(start..end).collect();
                song.tracks.splice(at..at, members);
            }
            Self::ResizeGroup { group, grow } => {
                let (start, end) = run(song, *group)?;
                if *grow {
                    let next = song
                        .tracks
                        .get(end)
                        .ok_or_else(|| invalid(format!("no track right of group {group}")))?;
                    if group_of(song, end).is_some() {
                        return Err(invalid(format!("track {} is in another group", next.seq)));
                    }
                    set_voice_group(song, next.target, Some(*group))?;
                } else {
                    if end - start < 2 {
                        return Err(invalid(format!("group {group} has one track left")));
                    }
                    set_voice_group(song, song.tracks[end - 1].target, None)?;
                }
                gather(song, *group);
            }
            Self::AddReturn { send, block } => {
                if song.topology.return_on(*send).is_some() {
                    return Err(invalid(format!("send {send} already has a return")));
                }
                let at = song.topology.returns.partition_point(|r| r.send < *send);
                song.topology.returns.insert(
                    at,
                    Return {
                        send: *send,
                        effects: vec![*block],
                    },
                );
            }
            Self::RemoveReturn(send) => {
                let at = song
                    .topology
                    .returns
                    .iter()
                    .position(|r| r.send == *send)
                    .ok_or_else(|| invalid(format!("no return on send {send}")))?;
                for pedal in song.topology.returns.remove(at).effects {
                    forget_params(song, pedal.id);
                    song.topology.missing.remove(&pedal.id);
                }
                forget_send(song, *send);
            }
            Self::RenameGroup { group, name } => {
                song.topology
                    .groups
                    .iter_mut()
                    .find(|g| g.strip.id == *group)
                    .ok_or_else(|| invalid(format!("no group {group}")))?
                    .name
                    .clone_from(name);
            }
        }
        song.topology.check(&song.tracks).map_err(invalid)
    }
}

/// Moves every track of a group next to the first of them, keeping order.
fn gather(song: &mut Song, strip: BlockId) {
    let member = |song: &Song, track: &Track| {
        song.topology
            .voice(track.target)
            .is_some_and(|voice| voice.group == Some(strip))
    };
    let Some(first) = song.tracks.iter().position(|t| member(song, t)) else {
        return;
    };
    let (members, rest): (Vec<_>, Vec<_>) = core::mem::take(&mut song.tracks)
        .into_iter()
        .enumerate()
        .partition(|(_, t)| member(song, t));
    let before = rest.iter().filter(|(i, _)| *i < first).count();
    let mut rest: Vec<Track> = rest.into_iter().map(|(_, t)| t).collect();
    rest.splice(before..before, members.into_iter().map(|(_, t)| t));
    song.tracks = rest;
}

/// The group a track (by position) belongs to.
fn group_of(song: &Song, at: usize) -> Option<BlockId> {
    song.topology.voice(song.tracks.get(at)?.target)?.group
}

/// A group's tracks as a range of positions; they are kept together.
fn run(song: &Song, group: BlockId) -> Result<(usize, usize), SongError> {
    if song.topology.group(group).is_none() {
        return Err(invalid(format!("no group {group}")));
    }
    let start = (0..song.tracks.len())
        .find(|&at| group_of(song, at) == Some(group))
        .ok_or_else(|| invalid(format!("group {group} has no tracks")))?;
    let end = (start..song.tracks.len())
        .find(|&at| group_of(song, at) != Some(group))
        .unwrap_or(song.tracks.len());
    Ok((start, end))
}

fn set_voice_group(
    song: &mut Song,
    target: BlockId,
    group: Option<BlockId>,
) -> Result<(), SongError> {
    song.topology
        .voices
        .iter_mut()
        .find(|voice| voice.instrument.id == target)
        .ok_or_else(|| invalid(format!("no instrument block {target}")))?
        .group = group;
    Ok(())
}

fn invalid(message: String) -> SongError {
    SongError::Invalid(message)
}

fn insert(song: &mut Song, chain: Chain, index: usize, effect: Block) -> Result<(), SongError> {
    let list = song
        .topology
        .chain_mut(chain)
        .ok_or_else(|| invalid(format!("no chain {chain:?}")))?;
    if index > list.len() {
        return Err(invalid(format!("no position {index} in {chain:?}")));
    }
    list.insert(index, effect);
    Ok(())
}

fn take(song: &mut Song, id: BlockId) -> Result<Block, SongError> {
    for list in song.topology.chains_mut() {
        if let Some(index) = list.iter().position(|effect| effect.id == id) {
            return Ok(list.remove(index));
        }
    }
    Err(invalid(format!("block {id} is not an insert")))
}

fn forget_params(song: &mut Song, id: BlockId) {
    song.samples.remove(&id);
    song.params.remove(&id);
    for scene in &mut song.scenes {
        scene.params.remove(&id);
    }
}

fn copy_params(song: &mut Song, from: BlockId, to: BlockId) {
    for params in core::iter::once(&mut song.params)
        .chain(song.scenes.iter_mut().map(|scene| &mut scene.params))
    {
        if let Some(values) = params.get(&from).cloned() {
            params.insert(to, values);
        }
    }
}

fn copy_channel(song: &mut Song, from: usize, to: usize) {
    forget_channel(song, to);
    let mixer = song.topology.mixer;
    let (source, target) = (format!("ch{}_", from + 1), format!("ch{}_", to + 1));
    for params in core::iter::once(&mut song.params)
        .chain(song.scenes.iter_mut().map(|scene| &mut scene.params))
    {
        if let Some(overrides) = params.get_mut(&mixer) {
            let copies: alloc::vec::Vec<_> = overrides
                .iter()
                .filter_map(|(id, v)| Some((format!("{target}{}", id.strip_prefix(&source)?), *v)))
                .collect();
            overrides.extend(copies);
        }
    }
}

/// Clears every level on a send: each channel's and group's send and the
/// return's level on the master, in the song and its scenes.
fn forget_send(song: &mut Song, send: usize) {
    let letter = confu_modules::mixer::SEND_LETTERS[send];
    let (channel, group, level) = (
        format!("_send_{letter}"),
        format!("send_{letter}"),
        format!("return_{letter}"),
    );
    let (mixer, bus) = (song.topology.mixer, song.topology.bus);
    let strips: Vec<BlockId> = song.topology.groups.iter().map(|g| g.strip.id).collect();
    for params in core::iter::once(&mut song.params)
        .chain(song.scenes.iter_mut().map(|scene| &mut scene.params))
    {
        params.retain(|block, overrides| {
            if *block == mixer {
                overrides.retain(|id, _| !id.ends_with(&channel));
            } else if strips.contains(block) {
                overrides.remove(&group);
            } else if *block == bus {
                overrides.remove(&level);
            }
            !overrides.is_empty()
        });
    }
}

fn forget_channel(song: &mut Song, channel: usize) {
    let mixer = song.topology.mixer;
    let prefix = format!("ch{}_", channel + 1);
    for params in core::iter::once(&mut song.params)
        .chain(song.scenes.iter_mut().map(|scene| &mut scene.params))
    {
        if let Some(overrides) = params.get_mut(&mixer) {
            overrides.retain(|id, _| !id.starts_with(&prefix));
            if overrides.is_empty() {
                params.remove(&mixer);
            }
        }
    }
}

fn insert_track(song: &mut Song, index: usize, track: Track) -> Result<(), SongError> {
    if index > song.tracks.len() {
        return Err(invalid(format!("no track position {index}")));
    }
    song.tracks.insert(index, track);
    Ok(())
}

fn take_track(song: &mut Song, id: BlockId) -> Result<Track, SongError> {
    let index = song
        .tracks
        .iter()
        .position(|track| track.seq == id)
        .ok_or_else(|| invalid(format!("no track {id}")))?;
    Ok(song.tracks.remove(index))
}
