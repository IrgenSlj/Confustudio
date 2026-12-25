//! Pedals of no song's: MX-1's, on its SEND / RETURN. They stand on the
//! master of a document with nothing else in it, so that the rack, its undo
//! and the compiler serve them as they serve a song's.

use alloc::vec::Vec;

use confu_json::Value;

use crate::command::Command;
use crate::edit::TopologyEdit;
use crate::project::Project;
use crate::topology::{Block, BlockId, Chain};

/// The first number of a pedal's block. No song's go so far, so that an edit
/// says by its number whose it is, and one that went astray is refused.
pub const FIRST: BlockId = 1 << 31;

/// A board without a pedal: a document without a track, so that no pedal
/// finds one to follow.
pub fn empty() -> Project {
    let mut project = Project::factory();
    let mut gone = Vec::new();
    for block in on(&project) {
        gone.push(Command::Topology(TopologyEdit::RemoveBlock(block.id)));
    }
    for track in project.tracks() {
        gone.push(Command::Topology(TopologyEdit::RemoveTrack(track.seq)));
    }
    // The factory's own can always go.
    Command::Batch(gone).apply(&mut project).ok();
    project
}

/// The pedals, in the order the sound goes through them.
pub fn on(board: &Project) -> &[Block] {
    board.topology().chain(Chain::Master).unwrap_or_default()
}

/// The edits that build the board from an empty one, as a song's journal has
/// them: they outlive a song's format.
pub fn kept(board: &Project) -> Value {
    let mut edits = Vec::new();
    // Each goes in front of those before it, so that one nobody knows leaves
    // no gap.
    for &block in on(board).iter().rev() {
        let insert = Command::Topology(TopologyEdit::InsertBlock {
            chain: Chain::Master,
            index: 0,
            block,
        });
        edits.push(insert.to_value());
        for (id, &value) in board.params().get(&block.id).into_iter().flatten() {
            let set = Command::SetParam {
                block: block.id,
                id: id.clone(),
                value: Some(value),
            };
            edits.push(set.to_value());
        }
    }
    Value::Array(edits)
}

/// The board that [`kept`]'s edits build. One this build does not know, or
/// that is on no pedal, is left out.
pub fn read(kept: &Value) -> Project {
    let mut board = empty();
    for edit in kept.as_array().unwrap_or_default() {
        if let Some(edit) = Command::from_log(edit).ok().filter(owns) {
            edit.apply(&mut board).ok();
        }
    }
    board
}

/// Whether `command` is about a pedal of a board's.
pub fn owns(command: &Command) -> bool {
    let block = match command {
        Command::Batch(all) => return all.first().is_some_and(owns),
        Command::SetParam { block, .. } => *block,
        Command::Topology(edit) => match edit {
            TopologyEdit::InsertBlock { block, .. } => block.id,
            TopologyEdit::RemoveBlock(block)
            | TopologyEdit::MoveBlock { block, .. }
            | TopologyEdit::SetBypass { block, .. }
            | TopologyEdit::SetKey { block, .. }
            | TopologyEdit::SetTrails { block, .. } => *block,
            _ => return false,
        },
        _ => return false,
    };
    block >= FIRST
}
