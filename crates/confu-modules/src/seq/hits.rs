//! The hits steps keep as they were played, in one fixed pool.
//!
//! A step's hits are a chain through the pool, in the order written, so a
//! step holds none or many and the sequencer never allocates. The pool
//! holds twice what a track may keep ([`TRACK_HITS`]): while a song's
//! change is written step by step, each step holds its old hits or its new
//! ones, which together always fit.

use super::{HIT_FIELDS, PATTERNS, STEP_HITS, STEPS, TRACK_HITS};

const POOL: usize = 2 * TRACK_HITS;
/// The end of a chain.
const NONE: u16 = u16::MAX;
const _: () = assert!(POOL < NONE as usize);

/// One hit of a step, against the step's own values.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hit {
    /// When it plays, in steps from where the step does.
    pub time: f32,
    /// Octaves from the step's pitch.
    pub pitch: f32,
    /// Its share of the step's velocity.
    pub velocity: f32,
    /// Gate length in steps.
    pub length: f32,
}

impl Hit {
    fn decode(f: &[f32]) -> Self {
        let get = |i: usize, (low, high): (f32, f32)| {
            let v = f[i];
            if v.is_finite() {
                v.clamp(low, high)
            } else {
                low.max(0.0)
            }
        };
        Self {
            time: get(0, (-1.0, 1.0)),
            pitch: get(1, (-11.0, 11.0)),
            velocity: get(2, (0.0, 1.0)),
            length: get(3, (0.001, STEPS as f32)),
        }
    }
}

/// Every step's hits.
#[derive(Debug)]
pub(super) struct Hits {
    pool: Box<[(Hit, u16)]>,
    /// Each step's first hit in the pool.
    first: Box<[u16]>,
    /// The first unused place in the pool.
    free: u16,
}

impl Hits {
    pub fn new() -> Self {
        let next = |i: usize| if i + 1 < POOL { i as u16 + 1 } else { NONE };
        Self {
            pool: (0..POOL).map(|i| (Hit::default(), next(i))).collect(),
            first: vec![NONE; PATTERNS * STEPS].into_boxed_slice(),
            free: 0,
        }
    }

    /// Where the hits of the step at `offset` begin, for [`Self::at`].
    pub fn first(&self, offset: usize) -> u16 {
        self.first[offset]
    }

    /// The hit at `place`, and the place of the one written after it;
    /// `None` past the last.
    pub fn at(&self, place: u16) -> Option<(Hit, u16)> {
        self.pool.get(usize::from(place)).copied()
    }

    /// When the last hit of the chain from `place` plays, in steps.
    pub fn last(&self, mut place: u16) -> f32 {
        let mut time = f32::NEG_INFINITY;
        while let Some((hit, next)) = self.at(place) {
            (time, place) = (hit.time, next);
        }
        time
    }

    /// Gives the step at `offset` the hits in `data`, [`HIT_FIELDS`] values
    /// each; anything else leaves it none. False when they do not fit.
    pub fn write(&mut self, offset: usize, data: &[f32]) -> bool {
        let Some(first) = self.first.get_mut(offset) else {
            return false;
        };
        // The old chain goes back whole.
        let mut at = core::mem::replace(first, NONE);
        while at != NONE {
            let next = core::mem::replace(&mut self.pool[usize::from(at)].1, self.free);
            self.free = at;
            at = next;
        }
        if !data.len().is_multiple_of(HIT_FIELDS) {
            return true;
        }
        if data.len() > STEP_HITS * HIT_FIELDS {
            return false;
        }
        // Last first, so each hit links to the one after it.
        for hit in data.chunks_exact(HIT_FIELDS).rev() {
            let at = self.free;
            let Some(place) = self.pool.get_mut(usize::from(at)) else {
                return false;
            };
            self.free = place.1;
            *place = (Hit::decode(hit), *first);
            *first = at;
        }
        true
    }
}
