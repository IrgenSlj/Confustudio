use alloc::format;
use alloc::string::String;

use crate::song::{Song, Track, TrackKind, descriptor};
use crate::{Block, BlockId, Chain, DocError, Voice};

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
        /// Sequencer settings and patterns.
        track: Track,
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
}

impl TopologyEdit {
    pub(crate) fn apply(&self, song: &mut Song) -> Result<(), DocError> {
        match self {
            Self::InsertBlock {
                chain,
                index,
                block,
            } => insert(song, *chain, *index, *block)?,
            Self::RemoveBlock(id) => {
                take(song, *id)?;
                forget_params(song, *id);
            }
            Self::SetBypass { block, bypass } => {
                let topology = &mut song.topology;
                let effect = topology
                    .voices
                    .iter_mut()
                    .flat_map(|voice| voice.effects.iter_mut())
                    .chain(topology.master.iter_mut())
                    .find(|effect| effect.id == *block)
                    .ok_or_else(|| invalid(format!("no insert {block}")))?;
                effect.bypass = *bypass;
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
                    if descriptor(module).is_none() {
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
                        for step in track.patterns.iter_mut().flatten().flatten() {
                            step.locks.clear();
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
                let (module, row, drum) = match kind {
                    TrackKind::Drum { .. } => ("confu.drums", None, true),
                    TrackKind::Melodic { rows, .. } => (
                        "confu.synth",
                        Some(rows.iter().position(|row| *row == 0.0).unwrap_or(0) as u32),
                        false,
                    ),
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
                    for step in song.tracks[i].patterns.iter_mut().flatten().flatten() {
                        step.row = row;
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
                let mut track = track.clone();
                track.target_type = song
                    .topology
                    .voice(track.target)
                    .ok_or_else(|| invalid(format!("no instrument block {}", track.target)))?
                    .instrument
                    .module;
                if descriptor(track.target_type).is_none() {
                    return Err(invalid(format!("unknown module {}", track.target_type)));
                }
                track.validate().map_err(invalid)?;
                insert_track(song, *index, track)?;
            }
            Self::RemoveTrack(id) => {
                take_track(song, *id)?;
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
                let (module, from_channel) = (from.instrument.module, from.channel);
                song.topology.voices.push(Voice {
                    channel: *channel,
                    instrument: Block::new(*instrument, module),
                    effects: alloc::vec::Vec::new(),
                });
                song.topology.check(&song.tracks).map_err(invalid)?;
                copy_params(song, shared, *instrument);
                copy_channel(song, from_channel, *channel);
                song.tracks[i].target = *instrument;
            }
        }
        song.topology.check(&song.tracks).map_err(invalid)
    }
}

fn invalid(message: String) -> DocError {
    DocError::Invalid(message)
}

fn insert(song: &mut Song, chain: Chain, index: usize, effect: Block) -> Result<(), DocError> {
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

fn take(song: &mut Song, id: BlockId) -> Result<Block, DocError> {
    let lists = song
        .topology
        .voices
        .iter_mut()
        .map(|voice| &mut voice.effects)
        .chain(core::iter::once(&mut song.topology.master));
    for list in lists {
        if let Some(index) = list.iter().position(|effect| effect.id == id) {
            return Ok(list.remove(index));
        }
    }
    Err(invalid(format!("block {id} is not an insert")))
}

fn forget_params(song: &mut Song, id: BlockId) {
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

fn insert_track(song: &mut Song, index: usize, track: Track) -> Result<(), DocError> {
    if index > song.tracks.len() {
        return Err(invalid(format!("no track position {index}")));
    }
    song.tracks.insert(index, track);
    Ok(())
}

fn take_track(song: &mut Song, id: BlockId) -> Result<Track, DocError> {
    let index = song
        .tracks
        .iter()
        .position(|track| track.seq == id)
        .ok_or_else(|| invalid(format!("no track {id}")))?;
    Ok(song.tracks.remove(index))
}
