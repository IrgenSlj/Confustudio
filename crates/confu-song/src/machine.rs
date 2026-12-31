//! What a new track plays and what a new pedal starts with: the edits that
//! add either, one for the device's pickers and for every tool.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use crate::{
    Block, BlockId, Chain, Command, MIDI_CHANNELS, Project, TopologyEdit, Track, TrackKind, Voice,
};

/// The module of an external instrument.
pub(crate) const MIDI_OUT: &str = "confu.midi_out";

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

/// The params a new `block` starts with past its defaults: the acid line
/// has its own voicing, the EQ its low and high cuts and two bells on, and
/// a pedal that distorts plays about as loud as the sound without it. A
/// default cannot move: a saved song keeps only what differs from it.
pub fn starting(block: &Block) -> Vec<Command> {
    let on: &[(&str, f64)] = match block.module {
        "confu.acid" => &[("voicing", 1.0)],
        "confu.eq" => &[
            ("b1_on", 1.0),
            ("b3_on", 1.0),
            ("b6_on", 1.0),
            ("b8_on", 1.0),
        ],
        "confu.overdrive" => &[("level", -12.0)],
        "confu.distortion" => &[("level", -14.0)],
        _ => &[],
    };
    on.iter()
        .map(|&(id, value)| set(block, id, value))
        .collect()
}

/// [`starting`] for the instrument of a track of `project`: a MIDI out has
/// a channel to itself.
pub fn starting_track(project: &Project, block: &Block) -> Vec<Command> {
    let mut all = starting(block);
    if block.module == MIDI_OUT {
        let channel = free_midi_channel(project);
        all.push(set(block, "channel", f64::from(channel)));
    }
    all
}

fn set(block: &Block, id: &str, value: f64) -> Command {
    Command::SetParam {
        block: block.id,
        id: id.to_owned(),
        value: Some(value),
    }
}

/// The lowest MIDI channel no MIDI out of the song sends on, whatever its
/// port, so gear on one cable stays apart too; with all taken, the first.
fn free_midi_channel(project: &Project) -> u8 {
    let taken: Vec<f64> = (project.tracks().iter())
        .filter(|t| t.target_descriptor().id == MIDI_OUT)
        .map(|t| project.param(t.target, "channel").unwrap_or(1.0))
        .collect();
    let free = (1..=MIDI_CHANNELS).find(|&c| !taken.contains(&f64::from(c)));
    free.unwrap_or(1)
}

/// `edit` and what the block it adds starts with, `set`: one undo step.
fn begun(edit: TopologyEdit, mut set: Vec<Command>) -> Command {
    let edit = Command::Topology(edit);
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
    Some((begun(insert, starting_track(project, &instrument)), seq))
}

/// The edit that puts the pedal `block` on `chain` at `index`.
pub fn add_pedal(chain: Chain, index: usize, block: Block) -> Command {
    begun(
        TopologyEdit::InsertBlock {
            chain,
            index,
            block,
        },
        starting(&block),
    )
}
