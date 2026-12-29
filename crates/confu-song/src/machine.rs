//! What a new track plays and what a new pedal starts with: the edits that
//! add either, one for the device's pickers and for every tool.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use crate::{Block, BlockId, Chain, Command, Project, TopologyEdit, Track, TrackKind, Voice};

/// A melodic lane's rows: two octaves and the top note.
const ROWS: usize = 25;

/// The lane a new melodic track that plays `module` has: a synth's from C3
/// with three-quarter gates, the acid line's an octave lower with half
/// gates, the sampler's from C4.
pub fn lane(module: &str) -> TrackKind {
    let (root, gate) = match module {
        "confu.acid" => (-2.0, 0.5),
        "confu.sampler" => (0.0, 0.75),
        _ => (-1.0, 0.75),
    };
    TrackKind::Melodic {
        root,
        rows: (0..ROWS).map(|i| i as f64).collect(),
        gate,
    }
}

/// The params a new `block` starts with past its defaults, as the first
/// version's did: the acid line has its own voicing, the EQ its low and
/// high cuts and two bells on.
pub fn starting(block: &Block) -> Vec<Command> {
    let on: &[&str] = match block.module {
        "confu.acid" => &["voicing"],
        "confu.eq" => &["b1_on", "b3_on", "b6_on", "b8_on"],
        _ => &[],
    };
    (on.iter())
        .map(|id| Command::SetParam {
            block: block.id,
            id: (*id).to_owned(),
            value: Some(1.0),
        })
        .collect()
}

/// `edit` and what `block`, which it adds, starts with: one undo step.
fn begun(edit: TopologyEdit, block: &Block) -> Command {
    let edit = Command::Topology(edit);
    let mut set = starting(block);
    if set.is_empty() {
        return edit;
    }
    set.insert(0, edit);
    Command::Batch(set)
}

/// The edit that adds a track playing `module` on a voice of its own,
/// last, on the first free mixer channel, named `name` or, when a track
/// has that, numbered after it; and the new track's ID. None when every
/// channel is taken.
pub fn add_track(
    project: &Project,
    module: &'static str,
    name: &str,
    kind: TrackKind,
) -> Option<(Command, BlockId)> {
    let channel = project.free_channel()?;
    let mut ids = project.fresh_ids();
    let (seq, id) = (ids.next()?, ids.next()?);
    let instrument = Block::new(id, module);
    let track = Track::empty(seq, project.free_track_name(name), id, kind);
    let insert = TopologyEdit::InsertTrack {
        index: project.tracks().len(),
        track: Box::new(track),
        voice: Some(Voice {
            channel,
            instrument,
            effects: vec![],
            group: None,
        }),
    };
    Some((begun(insert, &instrument), seq))
}

/// The edit that puts the pedal `block` on `chain` at `index`.
pub fn add_pedal(chain: Chain, index: usize, block: Block) -> Command {
    begun(
        TopologyEdit::InsertBlock {
            chain,
            index,
            block,
        },
        &block,
    )
}
