//! A pattern: what every track plays in it, and what it automates.

use super::*;
use crate::dice::Dice;

/// What one track plays in one pattern.
#[derive(Clone, Debug, PartialEq)]
pub struct Sequence {
    /// Steps played before the sequence loops, `1..=STEPS`. Sequences of
    /// different lengths run as polymeters.
    pub length: u32,
    /// The steps, [`STEPS`] of them.
    pub steps: Steps,
    /// What the track rolls here.
    pub dice: Dice,
}

impl Default for Sequence {
    fn default() -> Self {
        Self {
            length: DEFAULT_LENGTH,
            steps: Steps::default(),
            dice: Dice::default(),
        }
    }
}

impl Sequence {
    /// Whether this is what a new track or pattern starts with (and what
    /// a save leaves out).
    pub fn is_default(&self) -> bool {
        self.length == DEFAULT_LENGTH && self.steps.is_empty() && self.dice.is_empty()
    }
}

/// A pattern: one sequence for every track of the project. The tracks'
/// sound (instrument, routing, params) is the project's; a pattern varies
/// it only through step locks and curves.
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    /// Identity.
    pub id: PatternId,
    /// Display name, 1 to [`PATTERN_NAME`] characters.
    pub name: String,
    /// Track ID → its sequence; every track of the project has one.
    pub tracks: BTreeMap<BlockId, Sequence>,
    /// What it draws: block → param → curve, each over the loop of
    /// [`Project::clock`]. Nothing empty is kept.
    pub curves: Curves,
}

/// What a curve on the mixer names to hold FILL, for every track; the rest
/// of the mixer's are its own params.
pub const FILL: &str = "fill";

impl Pattern {
    /// `track`'s sequence.
    pub fn sequence(&self, track: BlockId) -> Option<&Sequence> {
        self.tracks.get(&track)
    }

    /// The track whose loop the mixes' curves run over: the longest, and of
    /// equals the one with the lowest ID.
    pub fn clock(&self) -> Option<BlockId> {
        self.longest(|_| true)
    }

    /// The longest of the tracks `of` lets pass, and of equals the one with
    /// the lowest ID.
    pub(crate) fn longest(&self, of: impl Fn(BlockId) -> bool) -> Option<BlockId> {
        let tracks = self.tracks.iter().rev().filter(|&(&id, _)| of(id));
        tracks.max_by_key(|(_, s)| s.length).map(|(&id, _)| id)
    }

    /// The curve of `block`'s `param`, if one is drawn.
    pub fn curve(&self, block: BlockId, param: &str) -> Option<&[Knot]> {
        Some(self.curves.get(&block)?.get(param)?)
    }
}

/// Puts `knots` in the place of the curve of `block`'s `param` in `curves`,
/// and returns what was there.
pub(crate) fn draw(
    curves: &mut Curves,
    block: BlockId,
    param: &str,
    knots: Option<Vec<Knot>>,
) -> Option<Vec<Knot>> {
    let Some(knots) = knots else {
        let of = curves.get_mut(&block)?;
        let old = of.remove(param);
        if of.is_empty() {
            curves.remove(&block);
        }
        return old;
    };
    let of = curves.entry(block).or_default();
    of.insert(param.to_owned(), knots)
}

/// The control `param` of `block`: a curve can be drawn for any, and
/// for [`FILL`] on the mixer.
pub(crate) fn drawable(
    topology: &Topology,
    block: BlockId,
    param: &str,
) -> Option<&'static ParamDescriptor> {
    let module = if block == topology.mixer && param == FILL {
        &seq::DESCRIPTOR
    } else {
        descriptor(topology.blocks().find(|b| b.id == block)?.module)?
    };
    module.params.get(module.param_index(param)?)
}
