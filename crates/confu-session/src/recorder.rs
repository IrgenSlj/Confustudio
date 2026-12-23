//! Writes the notes a player was heard to play into the song (A3).

use alloc::string::String;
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
    /// No note: a key still held passed over this step, which gives up
    /// what it played before.
    pub passed: bool,
    /// Played while the song stood: `count` and `time` say when, from an
    /// origin all such notes share, and it is on no step yet.
    pub free: bool,
    /// When it started, in steps from where the step plays.
    pub time: f64,
    /// Semitones from the track's root; a drum's are 0.
    pub note: i32,
    /// `0..=1`.
    pub velocity: f64,
    /// How long it sounded, in steps.
    pub length: f64,
}

/// A step a take wrote or passed over.
#[derive(Clone, Debug)]
struct Lap {
    track: BlockId,
    pattern: PatternId,
    step: usize,
    /// Which time round.
    count: u32,
    /// The notes heard on it, none when it was only passed over.
    notes: Vec<Heard>,
    /// The accent and the locks of the step before.
    kept: (bool, Vec<(String, f64)>),
}

/// The newest take, and the steps it wrote last.
#[derive(Clone, Debug, Default)]
pub(crate) struct Recorder {
    take: Option<u64>,
    /// The newest step last.
    steps: Vec<Lap>,
    /// The pattern of the newest step, and its count.
    newest: Option<(PatternId, u32)>,
}

impl Recorder {
    /// Nothing heard yet in `take`.
    pub(crate) fn open(take: u64) -> Self {
        Self {
            take: Some(take),
            ..Self::default()
        }
    }

    /// Whether `heard` is on another pattern than all before it. A note
    /// held over the change belongs to what it began in.
    pub(crate) fn moves(&self, heard: &Heard) -> bool {
        (self.newest).is_some_and(|(p, count)| heard.pattern != p && heard.count > count)
    }

    /// The take the notes belong to.
    pub(crate) fn take(&self) -> Option<u64> {
        self.take
    }

    /// The song went back or forward in its history: what comes next goes
    /// to the take still open, if any, and joins no note heard before.
    pub(crate) fn turn(&mut self, open: Option<u64>) {
        *self = Self {
            take: open,
            ..Self::default()
        };
    }

    /// The edit that writes `heard` on `track`, with the notes heard on the
    /// same step in the same lap. What the step played before goes; the
    /// accent and the locks of its sound stay. A step a held key passed over
    /// goes whole, unless this lap wrote it. None for a step the song no
    /// longer has, or one a later lap wrote.
    pub(crate) fn write(
        &mut self,
        project: &Project,
        track: BlockId,
        heard: Heard,
    ) -> Option<Command> {
        let Heard {
            pattern,
            step,
            count,
            made,
            passed,
            ..
        } = heard;
        let lane = project.tracks().iter().find(|t| t.seq == track)?;
        let sequence = project.sequence(track, pattern)?;
        // A pad held on a drum plays one hit, however long.
        let holds = made || matches!(lane.kind, TrackKind::Melodic { .. });
        if step >= sequence.length as usize || (passed && !holds) {
            return None;
        }
        if self.newest.is_none_or(|(_, newest)| count > newest) {
            self.newest = Some((pattern, count));
        }
        let same = |l: &Lap| (l.track, l.pattern, l.step) == (track, pattern, step);
        let at = self.steps.iter().position(same);
        let last = at.map(|at| &self.steps[at]);
        if last.is_some_and(|l| !l.notes.is_empty() && l.count + u32::from(passed) > count) {
            return None;
        }
        let before = sequence.steps[step].as_ref();
        if passed && before.is_none() {
            return None;
        }
        let at = match at {
            Some(at) if self.steps[at].count >= count => at,
            older => {
                // A step passed over earlier in the take keeps its locks for
                // a note that comes to it.
                let last = older.map(|at| self.steps.remove(at).kept);
                if self.steps.len() == STEPS {
                    self.steps.remove(0);
                }
                let now = before.map(|s| (s.accent, s.locks.clone()));
                self.steps.push(Lap {
                    track,
                    pattern,
                    step,
                    count,
                    notes: Vec::new(),
                    kept: now.or(last).unwrap_or_default(),
                });
                self.steps.len() - 1
            }
        };
        let lap = &mut self.steps[at];
        let value = (!passed).then(|| {
            lap.count = count;
            lap.notes.push(heard);
            let (accent, locks) = lap.kept.clone();
            Step {
                accent,
                locks,
                ..played(lane, &lap.notes)
            }
        });
        Some(Command::SetStep {
            track,
            pattern,
            step,
            value,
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
