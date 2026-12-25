//! Structural edits of a song: what each one is, and the one place that applies
//! them. The work is in `edit/`.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use crate::modulators::Modulator;
use crate::project::{Project, Track, TrackKind};
use crate::{Block, BlockId, Chain, KeySource, ProjectError, Voice};

mod blocks;
mod groups;
mod params;
mod tracks;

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
            } => blocks::insert(project, *chain, *index, *block),
            Self::RemoveBlock(id) => blocks::remove(project, *id),
            Self::AddModulator(modulator) => {
                project.topology.modulators.push(modulator.clone());
                Ok(())
            }
            Self::SetBypass { block, bypass } => blocks::set_bypass(project, *block, *bypass),
            Self::SetTrails { block, trails } => blocks::set_trails(project, *block, *trails),
            Self::SetKey { block, key } => blocks::set_key(project, *block, *key),
            Self::MoveBlock {
                block,
                chain,
                index,
            } => blocks::move_to(project, *block, *chain, *index),
            Self::ReplaceInstrument { block, module } => {
                tracks::replace_instrument(project, *block, module)
            }
            Self::ReplaceTrackMachine { track, kind } => {
                tracks::replace_machine(project, *track, kind)
            }
            Self::InsertTrack {
                index,
                track,
                voice,
            } => tracks::add(project, *index, track, voice.as_ref()),
            Self::RemoveTrack(id) => tracks::remove(project, *id),
            Self::MoveTrack { track, index } => tracks::move_to(project, *track, *index),
            Self::RemoveVoice(id) => tracks::remove_voice(project, *id),
            Self::SplitTrack {
                track,
                instrument,
                channel,
            } => tracks::split(project, *track, *instrument, *channel),
            Self::GroupTracks {
                tracks,
                strip,
                name,
            } => groups::group(project, tracks, *strip, name),
            Self::Ungroup(strip) => groups::ungroup(project, *strip),
            Self::SetTrackGroup { track, group } => groups::set_of(project, *track, *group),
            Self::MoveGroup { group, step } => groups::shift(project, *group, *step),
            Self::ResizeGroup { group, grow } => groups::resize(project, *group, *grow),
            Self::AddReturn { send, block } => blocks::add_return(project, *send, *block),
            Self::RemoveReturn(send) => blocks::remove_return(project, *send),
            Self::RenameGroup { group, name } => groups::rename(project, *group, name),
        }?;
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

fn invalid(message: String) -> ProjectError {
    ProjectError::Invalid(message)
}

fn not_found(message: String) -> ProjectError {
    ProjectError::NotFound(message)
}
