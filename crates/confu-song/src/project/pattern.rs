//! A pattern: what every track plays in it, and what it automates.

use super::*;

/// What one track plays in one pattern.
#[derive(Clone, Debug, PartialEq)]
pub struct Sequence {
    /// Steps played before the sequence loops, `1..=STEPS`. Sequences of
    /// different lengths run as polymeters.
    pub length: u32,
    /// The steps, [`STEPS`] of them.
    pub steps: Steps,
}

impl Default for Sequence {
    fn default() -> Self {
        Self {
            length: DEFAULT_LENGTH,
            steps: Steps::default(),
        }
    }
}

impl Sequence {
    /// Whether this is what a new track or pattern starts with (and what
    /// a save leaves out).
    pub fn is_default(&self) -> bool {
        self.length == DEFAULT_LENGTH && self.steps.is_empty()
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
    /// What it draws: block → param → curve. An instrument's loop with its
    /// longest track, the others' with [`Self::clock`]; the mixer's is
    /// [`FILL`], for every track. Nothing empty is kept.
    pub curves: Curves,
}

/// The one param the mixer's curve sets: whether FILL is held.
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

    /// Puts `knots` in the place of the curve of `block`'s `param`, and
    /// returns what was there.
    pub(crate) fn draw(
        &mut self,
        block: BlockId,
        param: &str,
        knots: Option<Vec<Knot>>,
    ) -> Option<Vec<Knot>> {
        let Some(knots) = knots else {
            let of = self.curves.get_mut(&block)?;
            let old = of.remove(param);
            if of.is_empty() {
                self.curves.remove(&block);
            }
            return old;
        };
        let of = self.curves.entry(block).or_default();
        of.insert(param.to_owned(), knots)
    }
}

/// The control `param` of `block`, if a pattern can draw a curve for it: an
/// instrument's, a Punch FX's, and the mixer's [`FILL`].
pub(crate) fn drawable(
    topology: &Topology,
    block: BlockId,
    param: &str,
) -> Option<&'static ParamDescriptor> {
    let module = if block == topology.mixer {
        (param == FILL).then_some(&seq::DESCRIPTOR)?
    } else {
        let mut voices = topology.voices.iter().map(|v| &v.instrument);
        let mut punches = topology.inserts().filter(|b| b.module == "confu.punch");
        let on = voices.find(|b| b.id == block);
        descriptor(on.or_else(|| punches.find(|b| b.id == block))?.module)?
    };
    module.params.get(module.param_index(param)?)
}
