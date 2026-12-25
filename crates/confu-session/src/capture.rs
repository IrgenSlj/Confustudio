//! The notes played while nothing records, kept so CAPTURE can still write
//! the last phrase into the song. Never saved.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use confu_song::{BlockId, PatternId, Project};

use crate::recorder::Heard;

/// Notes, and steps passed over, that are kept; the oldest go first.
pub const KEPT: usize = 4_096;
/// This many steps with nothing played end a phrase: a bar of 4/4.
const REST: f64 = 16.0;

/// A note as it was heard.
#[derive(Clone, Copy, Debug)]
struct Played {
    track: BlockId,
    /// Which run of the transport it was played in, or which stand.
    run: u64,
    heard: Heard,
}

impl Played {
    /// When it began and ended, in steps.
    fn span(&self) -> (f64, f64) {
        let from = f64::from(self.heard.count) + self.heard.time;
        (from, from + self.heard.length)
    }
}

/// The ring.
#[derive(Clone, Debug, Default)]
pub(crate) struct Capture {
    notes: VecDeque<Played>,
    run: u64,
}

impl Capture {
    /// Playback started or stopped: steps count anew.
    pub(crate) fn turn(&mut self) {
        self.run += 1;
    }

    /// Forgets every note.
    pub(crate) fn clear(&mut self) {
        self.notes.clear();
    }

    /// Keeps `heard`, played on `track`.
    pub(crate) fn keep(&mut self, track: BlockId, heard: Heard) {
        if self.notes.len() == KEPT {
            self.notes.pop_front();
        }
        self.notes.push_back(Played {
            track,
            run: self.run,
            heard,
        });
    }

    /// The track of the newest phrase.
    pub(crate) fn track(&self) -> Option<BlockId> {
        Some(self.notes.iter().rfind(|n| !n.heard.passed)?.track)
    }

    /// The newest phrase, its notes in the order they began and no longer
    /// than its pattern, each on its step. What was played while the song
    /// stood goes to pattern `at`, its first note on the first step.
    pub(crate) fn phrase(&self, project: &Project, at: PatternId) -> Vec<Heard> {
        let Some(newest) = self.notes.iter().rfind(|n| !n.heard.passed) else {
            return Vec::new();
        };
        let free = newest.heard.free;
        let pattern = if free { at } else { newest.heard.pattern };
        let Some(sequence) = project.sequence(newest.track, pattern) else {
            return Vec::new();
        };
        let length = f64::from(sequence.length);
        let (mut first, _) = newest.span();
        let mut last = first;
        let mut notes = Vec::new();
        // A key still held has passed steps, and no note yet.
        let ended = self.notes.iter().rev().skip_while(|n| n.heard.passed);
        for note in ended {
            let (from, to) = note.span();
            let same = (note.track, note.run, note.heard.free) == (newest.track, newest.run, free);
            if !same || to + REST <= first {
                break;
            }
            if !note.heard.passed {
                (first, last) = (first.min(from), last.max(from));
            }
            notes.push(note.heard);
        }
        let start = |h: &Heard| f64::from(h.count) + h.time;
        // Where the song stood nothing says which step a note is on, so
        // half a step makes no round trip of it.
        let room = if free { length - 0.5 } else { length };
        notes.retain(|h| start(h) > last - room);
        confu_json::few::sort_few_by(&mut notes, |a, b| start(a) > start(b));
        if free {
            let first = notes.first().map_or(0.0, start);
            notes = notes
                .iter()
                .flat_map(|h| placed(h, start(h) - first, pattern))
                .collect();
        }
        notes
    }
}

/// A note played `from` steps into a phrase, on the nearest step of
/// `pattern`, after the steps it was held at least half through.
fn placed(heard: &Heard, from: f64, pattern: PatternId) -> impl Iterator<Item = Heard> {
    // Never negative: the first note is where the phrase begins.
    let step = (from + 0.5) as u32;
    let note = Heard {
        pattern,
        step: step as usize,
        count: step,
        free: false,
        time: from - f64::from(step),
        ..*heard
    };
    let over = (from + note.length + 0.5) as u32;
    let passed = (step + 1..over).map(move |count| Heard {
        step: count as usize,
        count,
        passed: true,
        ..note
    });
    passed.chain([note])
}
