//! Writes the notes a player was heard to play into the song (A3).

use alloc::vec::Vec;

use confu_song::{
    BlockId, CHORD_SPAN, Command, HIT_LENGTH, HIT_TIME, Hit, MAX_CHORD, MAX_HITS, NOTE_LENGTH,
    PatternId, Project, Step, Track, TrackKind,
};

/// Steps a take remembers: a note held that long still finds the notes
/// struck with it.
const STEPS: usize = 64;

/// One note as it was heard, on the step it belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    /// The pattern the track played.
    pub pattern: PatternId,
    /// Its step.
    pub step: usize,
    /// The step counted from the song's start, which tells laps apart.
    pub count: u32,
    /// REPEAT or ARP made it: it keeps its own time. A press goes on the
    /// step.
    pub made: bool,
    /// When it started, in steps from where the step plays.
    pub time: f64,
    /// Semitones from the track's root; a drum's are 0.
    pub note: i32,
    /// `0..=1`.
    pub velocity: f64,
    /// How long it sounded, in steps.
    pub length: f64,
}

/// The newest take, and the steps it wrote last.
#[derive(Clone, Debug, Default)]
pub(crate) struct Recorder {
    take: Option<u64>,
    /// The notes heard on each step, the newest step last.
    steps: Vec<(BlockId, Vec<Heard>)>,
}

impl Recorder {
    /// Nothing heard yet in `take`.
    pub(crate) fn open(take: u64) -> Self {
        Self {
            take: Some(take),
            steps: Vec::new(),
        }
    }

    /// The take the notes belong to.
    pub(crate) fn take(&self) -> Option<u64> {
        self.take
    }

    /// The song went back or forward in its history: what comes next goes
    /// to the take still open, if any, and joins no note heard before.
    pub(crate) fn turn(&mut self, open: Option<u64>) {
        self.take = open;
        self.steps.clear();
    }

    /// The edit that writes `heard` on `track`, with the notes heard on the
    /// same step in the same lap. What the step played before goes; the
    /// locks of its sound stay. None for a step the song no longer has, or
    /// one a later lap wrote.
    pub(crate) fn write(
        &mut self,
        project: &Project,
        track: BlockId,
        heard: Heard,
    ) -> Option<Command> {
        let Heard { pattern, step, .. } = heard;
        let lane = project.tracks().iter().find(|t| t.seq == track)?;
        let sequence = project.sequence(track, pattern)?;
        if step >= sequence.length as usize {
            return None;
        }
        let same = |(t, notes): &(BlockId, Vec<Heard>)| {
            *t == track && (notes[0].pattern, notes[0].step) == (pattern, step)
        };
        let at = match self.steps.iter().position(same) {
            Some(at) if self.steps[at].1[0].count > heard.count => return None,
            Some(at) if self.steps[at].1[0].count == heard.count => at,
            older => {
                if let Some(old) = older.or((self.steps.len() == STEPS).then_some(0)) {
                    self.steps.remove(old);
                }
                self.steps.push((track, Vec::new()));
                self.steps.len() - 1
            }
        };
        let notes = &mut self.steps[at].1;
        notes.push(heard);
        let before = sequence.steps[step].as_ref();
        let written = Step {
            accent: before.is_some_and(|s| s.accent),
            locks: before.map(|s| s.locks.clone()).unwrap_or_default(),
            ..played(lane, notes)
        };
        Some(Command::SetStep {
            track,
            pattern,
            step,
            value: Some(written),
        })
    }
}

/// The plain step of `track` that plays `notes`, of which there is one or
/// more: a note or a chord on the step, or its hits when the engine made
/// any or a chord cannot hold them.
fn played(track: &Track, notes: &[Heard]) -> Step {
    let melodic = matches!(track.kind, TrackKind::Melodic { .. });
    let most = |of: fn(&Heard) -> f64| notes.iter().map(of).fold(0.0, f64::max);
    let velocity = most(|n| n.velocity).clamp(0.0, 1.0);
    let lowest = notes.iter().map(|n| n.note).min().unwrap_or_default();
    let mut step = track.default_step();
    step.velocity = velocity;
    if melodic {
        step.note = Some(lowest);
    }
    let above = |n: &Heard| if melodic { n.note - lowest } else { 0 };
    let mut chord: Vec<i32> = notes.iter().map(above).filter(|&n| n != 0).collect();
    chord.sort_unstable();
    chord.dedup();
    if !notes.iter().any(|n| n.made)
        && chord.len() <= MAX_CHORD
        && chord.last().is_none_or(|&n| n <= CHORD_SPAN)
    {
        step.chord = chord;
        // A drum's pad says when, and its sound how long.
        step.length = melodic.then(|| most(|n| n.length).clamp(NOTE_LENGTH.0, NOTE_LENGTH.1));
        return step;
    }
    // In the order they play, few enough to insert one by one.
    for n in notes {
        let hit = Hit {
            time: if n.made { n.time } else { 0.0 }.clamp(HIT_TIME.0, HIT_TIME.1),
            note: above(n),
            velocity: if velocity > 0.0 {
                (n.velocity / velocity).clamp(0.0, 1.0)
            } else {
                1.0
            },
            length: n.length.clamp(HIT_LENGTH.0, HIT_LENGTH.1),
        };
        let key = |h: &Hit| (h.time, h.note);
        let at = step.hits.iter().take_while(|h| key(h) < key(&hit)).count();
        // A press moved onto a line that played the same note is that note.
        if step.hits.get(at).is_none_or(|h| key(h) != key(&hit)) {
            step.hits.insert(at, hit);
        }
    }
    step.hits.truncate(MAX_HITS);
    step
}
