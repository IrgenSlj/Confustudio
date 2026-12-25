//! The hits a step keeps as they were played.

use super::*;

/// Most hits a step keeps.
pub const MAX_HITS: usize = seq::STEP_HITS;
/// Most hits one track keeps over all its patterns.
pub const TRACK_HITS: usize = seq::TRACK_HITS;
/// How far from its step a hit may play, in steps. The furthest a moment
/// can be from the nearest step, once swing has moved every second one.
pub const HIT_TIME: (f64, f64) = (-0.75, 0.75);
/// Range of a hit's gate, in steps: a quick tap to a whole pattern.
pub const HIT_LENGTH: (f64, f64) = (0.001, 64.0);

/// One hit as it was played, against its step's own values: moving the
/// step's note, velocity or timing carries its hits along. Saved as
/// `[time, note, velocity, length]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// When it plays, in steps from where the step does ([`HIT_TIME`]).
    pub time: f64,
    /// Semitones from the step's note; a drum's hits have 0.
    pub note: i32,
    /// Its share of the step's velocity, `0..=1`.
    pub velocity: f64,
    /// Its gate in steps ([`HIT_LENGTH`]).
    pub length: f64,
}

impl Hit {
    /// Whether it is saved after `other`: later, or as late and higher.
    pub(super) fn after(&self, other: &Self) -> bool {
        (self.time.total_cmp(&other.time))
            .then(self.note.cmp(&other.note))
            .is_gt()
    }
}

impl Step {
    /// Checks the hits: in their ranges, ascending by time and then note,
    /// and alone, for they play in place of a chord, a ratchet and the
    /// step's own gate.
    pub(super) fn check_hits(&self, track: &Track) -> Result<(), String> {
        if self.hits.is_empty() {
            return Ok(());
        }
        if self.hits.len() > MAX_HITS {
            return Err(format!("a step keeps at most {MAX_HITS} hits"));
        }
        if !self.chord.is_empty() || self.ratchet != 1 || self.length.is_some() {
            return Err("a step with hits has no chord, ratchet or length".to_owned());
        }
        let order = |a: &Hit, b: &Hit| a.time.total_cmp(&b.time).then(a.note.cmp(&b.note));
        if self.hits.windows(2).any(|w| order(&w[0], &w[1]).is_ge()) {
            return Err("hits must be distinct, ascending by time and then note".to_owned());
        }
        for hit in &self.hits {
            let within = |v: f64, (low, high): (f64, f64)| (low..=high).contains(&v);
            if !within(hit.time, HIT_TIME) {
                return Err(format!("hit time {} outside {HIT_TIME:?}", hit.time));
            }
            if !within(hit.velocity, (0.0, 1.0)) {
                return Err(format!("hit velocity {} outside 0..=1", hit.velocity));
            }
            if !within(hit.length, HIT_LENGTH) {
                return Err(format!("hit length {} outside {HIT_LENGTH:?}", hit.length));
            }
            match track.kind.notes() {
                None if hit.note != 0 => return Err("a drum's hits have no note".to_owned()),
                None => {}
                Some((_, notes)) => {
                    let note = f64::from(self.note.unwrap_or(0)) + f64::from(hit.note);
                    if !within(note, notes) {
                        let hit = hit.note;
                        return Err(format!("hit note {hit} leaves the range of this track"));
                    }
                }
            }
        }
        Ok(())
    }
}

impl Project {
    /// The hits `track`'s steps keep, over all patterns.
    pub fn hits_of(&self, track: BlockId) -> usize {
        let sequences = self.patterns.iter().filter_map(|p| p.tracks.get(&track));
        sequences.map(|s| hits_in(s.steps.iter())).sum()
    }

    /// Checks that `track` still fits its hits once steps with `old` of
    /// them have `new` instead.
    pub(crate) fn check_track_hits(
        &self,
        track: BlockId,
        old: usize,
        new: usize,
    ) -> Result<(), String> {
        if new > old {
            fits(self.hits_of(track) - old + new)
        } else {
            Ok(())
        }
    }
}

/// Checks a track's hits over all its patterns.
pub(super) fn fits(hits: usize) -> Result<(), String> {
    if hits > TRACK_HITS {
        return Err(format!("a track keeps at most {TRACK_HITS} played hits"));
    }
    Ok(())
}

/// The hits `steps` keep.
pub(crate) fn hits_in<'a>(steps: impl IntoIterator<Item = &'a Option<Step>>) -> usize {
    let steps = steps.into_iter().flatten();
    steps.map(|step| step.hits.len()).sum()
}
