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
    /// Drawn automation of the track instrument's params over the loop.
    pub lanes: Vec<Lane>,
}

impl Default for Sequence {
    fn default() -> Self {
        Self {
            length: DEFAULT_LENGTH,
            steps: Steps::default(),
            lanes: Vec::new(),
        }
    }
}

impl Sequence {
    /// Whether this is what a new track or pattern starts with (and what
    /// a save leaves out).
    pub fn is_default(&self) -> bool {
        self.length == DEFAULT_LENGTH && self.lanes.is_empty() && self.steps.is_empty()
    }
}

/// A pattern: one sequence for every track of the project. The tracks'
/// sound (instrument, routing, params) is the project's; a pattern varies
/// it only through step locks and lanes.
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    /// Identity.
    pub id: PatternId,
    /// Display name, 1 to [`PATTERN_NAME`] characters.
    pub name: String,
    /// Track ID → its sequence; every track of the project has one.
    pub tracks: BTreeMap<BlockId, Sequence>,
    /// What a mix does over the loop of [`Self::clock`]: Punch FX → lanes
    /// on its params, and the mixer → a lane of [`FILL`] for every track.
    /// Those without lanes are left out.
    pub mixes: BTreeMap<BlockId, Vec<Lane>>,
}

/// The one param the mixer's lanes set: whether FILL is held.
pub const FILL: &str = "fill";

impl Pattern {
    /// `track`'s sequence.
    pub fn sequence(&self, track: BlockId) -> Option<&Sequence> {
        self.tracks.get(&track)
    }

    /// The track whose loop the mixes' lanes run over: the longest, and of
    /// equals the one with the lowest ID.
    pub fn clock(&self) -> Option<BlockId> {
        let tracks = self.tracks.iter().rev();
        tracks.max_by_key(|(_, s)| s.length).map(|(&id, _)| id)
    }
}

/// The params a pattern's lanes may set on `owner`, a mix; `None` when it
/// has no lanes to set.
pub(crate) fn mixes(topology: &Topology, owner: BlockId) -> Option<fn(&str) -> bool> {
    if owner == topology.mixer {
        return Some(|id| id == FILL);
    }
    let punch = (topology.inserts()).any(|b| b.id == owner && b.module == "confu.punch");
    punch.then_some(|id| descriptor("confu.punch").is_some_and(|d| d.param_index(id).is_some()))
}

/// Checks a mix's lanes, as [`automation::check_lanes`] does a track's.
pub(crate) fn check_mix(topology: &Topology, owner: BlockId, lanes: &[Lane]) -> Result<(), String> {
    let has = mixes(topology, owner).ok_or_else(|| format!("block {owner} takes no lanes"))?;
    automation::check(lanes, |id| {
        let missing = || format!("block {owner} has no param `{id}` to automate");
        has(id).then_some(()).ok_or_else(missing)
    })
}
