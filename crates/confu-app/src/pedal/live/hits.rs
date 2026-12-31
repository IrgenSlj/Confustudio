//! The notes that go into a pedal, from the hits the engine counts for each
//! track: when each came and how loud it was. A pedal's own repeats are not
//! among them, which a meter could not tell apart.

use confu_engine::status::Status;
use confu_modules::mixer::SEND_LETTERS;
use confu_song::{BlockId, Chain, PatternId, Project, Slot, slot_of};

/// The most hits between two frames: a count that jumps further is a
/// sequencer rebuilt from nothing.
const MOST: u16 = 255;
/// Counts older than this, in seconds, say nothing of what plays now.
const STALE: f64 = 0.3;
/// How long a note is kept, in seconds, and how many are.
const KEPT: f64 = 9.0;
const COUNT: usize = 96;

/// A note of the track with the sequencer `track`, `loud` of full.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hit {
    track: BlockId,
    at: f64,
    loud: f32,
}

/// The notes of late.
#[derive(Default)]
pub struct Hits {
    /// Each track's count, as of `at`.
    counts: Vec<(BlockId, u16)>,
    at: f64,
    hits: Vec<Hit>,
}

impl Hits {
    /// Takes in what `status` says at `now`; the same frame's again changes
    /// nothing.
    pub fn hear(&mut self, project: &Project, status: &Status, now: f64) {
        if now == self.at {
            return;
        }
        let fresh = now - self.at < STALE;
        self.at = now;
        let mut counts = Vec::with_capacity(project.tracks().len());
        for track in project.tracks() {
            let slot = slot_of(project, track.seq).and_then(|s| u16::try_from(s).ok());
            let Some(head) = slot.and_then(|s| status.playheads.of(s)) else {
                continue;
            };
            let before = self.counts.iter().find(|c| c.0 == track.seq);
            let new = before.is_some_and(|c| (1..=MOST).contains(&head.hits.wrapping_sub(c.1)));
            if fresh && new {
                let step = (project.sequence(track.seq, PatternId(u32::from(head.pattern))))
                    .and_then(|s| s.steps.get(usize::from(head.step))?.as_ref());
                let loud = step.map_or(1.0, |s| if s.accent { 1.0 } else { s.velocity as f32 });
                self.hits.push(Hit {
                    track: track.seq,
                    at: now,
                    loud,
                });
            }
            counts.push((track.seq, head.hits));
        }
        self.counts = counts;
        let many = self.hits.len().saturating_sub(COUNT);
        self.hits.drain(..many);
        self.hits.retain(|hit| now - hit.at < KEPT);
    }

    /// The song stopped: nothing is on its way.
    pub fn stop(&mut self) {
        self.hits.clear();
    }

    /// The notes that went into `chain`, the newest first: seconds ago and
    /// how loud. Those of one moment are one.
    pub fn heard(&self, project: &Project, chain: Chain) -> Vec<(f64, f32)> {
        let mut heard: Vec<(f64, f32)> = Vec::new();
        for hit in self.hits.iter().rev() {
            let loud = hit.loud * feeds(project, hit.track, chain);
            let ago = self.at - hit.at;
            match heard.last_mut() {
                Some(last) if last.0 == ago => last.1 = last.1.max(loud),
                _ if loud > 0.0 => heard.push((ago, loud)),
                _ => {}
            }
        }
        heard
    }
}

/// How much of the track with the sequencer `track` goes into `chain`.
fn feeds(project: &Project, track: BlockId, chain: Chain) -> f32 {
    let topology = project.topology();
    let voice = (project.tracks().iter().find(|t| t.seq == track))
        .and_then(|track| topology.voice(track.target));
    let Some(voice) = voice else {
        return 0.0;
    };
    let whole = |goes: bool| f32::from(u8::from(goes));
    match chain {
        Chain::Voice(instrument) => whole(voice.instrument.id == instrument),
        Chain::Group(strip) => whole(voice.group == Some(strip)),
        Chain::Master => 1.0,
        Chain::Return(send) => {
            let letter = SEND_LETTERS[send.min(SEND_LETTERS.len() - 1)];
            let level = |block, id: String| project.param(block, &id).unwrap_or(0.0) as f32;
            let own = level(
                Slot::MIXER,
                format!("ch{}_send_{letter}", voice.channel + 1),
            );
            let group = voice.group.map(|g| level(g, format!("send_{letter}")));
            own.max(group.unwrap_or(0.0))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_engine::status::Playhead;

    /// A frame, in seconds.
    const FRAME: f64 = 1.0 / 60.0;

    /// The song, its first track's sequencer and the chain it plays into.
    fn song() -> (Project, BlockId, Chain) {
        let project = Project::legacy_factory();
        let track = &project.tracks()[0];
        let (seq, chain) = (track.seq, Chain::Voice(track.target));
        (project, seq, chain)
    }

    /// The report that `track` has played `hits` and is on `step`.
    fn report(project: &Project, track: BlockId, (hits, step): (u16, u8)) -> Status {
        let slot = slot_of(project, track).expect("a slot");
        let mut status = Status::default();
        status.playheads.push(Playhead {
            slot: u16::try_from(slot).expect("a small slot"),
            hits,
            step,
            ..Playhead::default()
        });
        status
    }

    #[test]
    fn a_new_hit_is_heard_once_as_loud_as_its_step() {
        let (project, seq, chain) = song();
        let steps = &project.sequence(seq, PatternId(0)).expect("steps").steps;
        let step = steps.iter().position(Option::is_some).expect("a note");
        let on = steps[step].as_ref().expect("a note");
        let loud = if on.accent { 1.0 } else { on.velocity as f32 };
        let step = u8::try_from(step).expect("a small step");
        let mut hits = Hits::default();
        let hear = |hits: &mut Hits, count, frame: u32| {
            let status = report(&project, seq, (count, step));
            hits.hear(&project, &status, 1.0 + f64::from(frame) * FRAME);
        };
        hear(&mut hits, 7, 0);
        assert!(hits.heard(&project, chain).is_empty(), "it was so before");
        hear(&mut hits, 8, 1);
        hear(&mut hits, 8, 2);
        let heard = hits.heard(&project, chain);
        assert_eq!(heard.len(), 1);
        assert!((heard[0].0 - FRAME).abs() < 1e-9 && heard[0].1 == loud);
        assert_eq!(hits.heard(&project, Chain::Master).len(), 1);
        let mut others = (project.tracks().iter()).map(|track| Chain::Voice(track.target));
        let other = others.find(|&other| other != chain).expect("another");
        assert!(hits.heard(&project, other).is_empty(), "not into another");
        hits.stop();
        assert!(hits.heard(&project, chain).is_empty(), "the song stopped");
    }

    #[test]
    fn a_count_that_is_old_or_begins_again_is_no_hit() {
        let (project, seq, chain) = song();
        let mut hits = Hits::default();
        for (count, now) in [(7, 1.0), (9, 1.0 + 2.0 * STALE), (0, 1.0 + 2.1 * STALE)] {
            hits.hear(&project, &report(&project, seq, (count, 0)), now);
            assert!(hits.heard(&project, chain).is_empty(), "{count}");
        }
    }
}
