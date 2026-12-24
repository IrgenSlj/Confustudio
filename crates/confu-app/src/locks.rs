//! A step's locks (S1): what the boxes on the bar over the pads show and
//! turn while steps are picked, and what a held pad's drag edits. Each is
//! a whole number in a range: a note in semitones from the track's root,
//! a pitch in semitones from the voice's tuning, a velocity and a timing
//! in hundredths, a condition by its place in [`TURN`]. The held step's
//! slider banks turn these and a chance, a ratchet and a note length.

use confu_song::{
    BlockId, CONDITIONS, Command, MAX_RATCHET, PatternId, Project, Scale, Step, StepEdit, Track,
    TrackKind,
};
use confu_widgets::strings::Text;
use core::ops::RangeInclusive;

use crate::play;

/// A lock a box turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lock {
    /// A melodic step's note.
    Note,
    /// A drum step's pitch.
    Pitch,
    /// How hard the step plays.
    Velocity,
    /// How early or late it plays.
    Micro,
    /// On which loops it plays.
    Condition,
    /// How likely it plays.
    Chance,
    /// How many hits it plays.
    Ratchet,
    /// A melodic note's own gate, by its place in [`LENGTHS`].
    Length,
    /// A melodic step's chord, by its place in [`CHORDS`] after none.
    Chord,
}

/// The chord qualities a step turns through after none: the short name for
/// the slider, the name read out, and the notes it stacks on the step's own,
/// in semitones. A chord no quality names reads as
/// none until it is turned.
pub const CHORDS: [(&str, &str, &[i32]); 27] = [
    ("MAJ", "Major", &[4, 7]),
    ("MIN", "Minor", &[3, 7]),
    ("SUS2", "Sus 2", &[2, 7]),
    ("SUS4", "Sus 4", &[5, 7]),
    ("DIM", "Dim", &[3, 6]),
    ("AUG", "Aug", &[4, 8]),
    ("5TH", "Power", &[7, 12]),
    ("4+4", "Stacked fourths", &[5, 10]),
    ("5+5", "Stacked fifths", &[7, 14]),
    ("6", "6", &[4, 7, 9]),
    ("MIN6", "Minor 6", &[3, 7, 9]),
    ("7", "7", &[4, 7, 10]),
    ("MAJ7", "Major 7", &[4, 7, 11]),
    ("MIN7", "Minor 7", &[3, 7, 10]),
    ("MIN7B5", "Half-dim", &[3, 6, 10]),
    ("DIM7", "Dim 7", &[3, 6, 9]),
    ("MINMA7", "Minor major 7", &[3, 7, 11]),
    ("AUG7", "Aug 7", &[4, 8, 10]),
    ("7SUS4", "7 sus 4", &[5, 7, 10]),
    ("MAJ7B5", "Major 7 flat 5", &[4, 6, 11]),
    ("ADD9", "Add 9", &[4, 7, 14]),
    ("MADD9", "Minor add 9", &[3, 7, 14]),
    ("6/9", "6 9", &[4, 7, 9, 14]),
    ("9", "9", &[4, 7, 10, 14]),
    ("MAJ9", "Major 9", &[4, 7, 11, 14]),
    ("MIN9", "Minor 9", &[3, 7, 10, 14]),
    ("MIN11", "Minor 11", &[3, 7, 10, 14, 17]),
];

/// The note lengths a step turns through, in steps; the first plays the
/// track's gate.
pub const LENGTHS: [f64; 15] = [
    0.0, 0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 32.0, 64.0,
];

/// Which way a held pad's drag edits its step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// Up and down: the note or the pitch, or else the velocity.
    Up,
    /// Sideways: the velocity, or with no tune the timing.
    Across,
}

/// The conditions in the order the box turns through them: always, the
/// first loop and not, the fill and not, then each loop of two to eight.
pub const TURN: [u32; CONDITIONS.len()] = {
    let mut turn = CONDITIONS;
    let first = [0, 3, 4, 1, 2];
    let mut i = 0;
    while i < first.len() {
        turn[i] = first[i];
        i += 1;
    }
    turn
};

/// A pitch lock reaches this far, in semitones, either way.
const PITCH: i32 = 24;
/// Points of drag on a held pad for a velocity point, a scale note, a
/// semitone of pitch and a point of timing.
const VELOCITY_DRAG: f32 = 1.6;
const NOTE_DRAG: f32 = 26.0;
const PITCH_DRAG: f32 = 18.0;
const MICRO_DRAG: f32 = 4.0;
/// Points of drag at which a held pad's drag goes twice as far: short
/// moves stay fine, a long one sweeps the whole range.
const QUICKEN: f32 = 120.0;

/// A drag of `by` points, quickened the further it has gone: a held pad's
/// and a lock box's.
pub fn quickened(by: f32) -> f32 {
    by * (1.0 + by.abs() / QUICKEN)
}

impl Lock {
    /// The locks `track`'s steps take, in the order the boxes show them.
    pub fn of(project: &Project, track: &Track) -> &'static [Lock] {
        if play::reach(track).is_some() {
            &[Lock::Note, Lock::Velocity, Lock::Micro, Lock::Condition]
        } else if project.pitch_base(track).is_some() {
            &[Lock::Pitch, Lock::Velocity, Lock::Micro, Lock::Condition]
        } else {
            &[Lock::Velocity, Lock::Micro, Lock::Condition]
        }
    }

    /// Where `step` stands.
    pub fn value(self, project: &Project, track: &Track, step: &Step) -> i32 {
        match self {
            Lock::Note => step.note.unwrap_or(0),
            Lock::Pitch => project.pitch_lock(track, step).unwrap_or(0),
            Lock::Velocity => hundredths(step.velocity),
            Lock::Micro => hundredths(step.micro),
            Lock::Condition => TURN.iter().position(|&c| c == step.condition).unwrap_or(0) as i32,
            Lock::Chance => hundredths(step.chance),
            Lock::Ratchet => step.ratchet as i32,
            Lock::Length => step.length.map_or(0, |l| {
                let off = |i: &usize| (LENGTHS[*i] - l).abs();
                (1..LENGTHS.len())
                    .min_by(|a, b| off(a).total_cmp(&off(b)))
                    .unwrap_or(1) as i32
            }),
            Lock::Chord => CHORDS
                .iter()
                .position(|(.., notes)| *notes == step.chord.as_slice())
                .map_or(0, |at| at as i32 + 1),
        }
    }

    /// Where a new step stands.
    pub fn rest(self) -> i32 {
        match self {
            Lock::Velocity => 80,
            Lock::Chance => 100,
            Lock::Ratchet => 1,
            _ => 0,
        }
    }

    /// The values it takes on `track`.
    pub fn range(self, track: &Track) -> RangeInclusive<i32> {
        match self {
            Lock::Note => play::reach(track).unwrap_or(0..=0),
            Lock::Pitch => -PITCH..=PITCH,
            Lock::Velocity => 5..=100,
            Lock::Micro => -50..=50,
            Lock::Condition => 0..=TURN.len() as i32 - 1,
            Lock::Chance => 0..=100,
            Lock::Ratchet => 1..=MAX_RATCHET as i32,
            Lock::Length => 0..=LENGTHS.len() as i32 - 1,
            Lock::Chord => 0..=CHORDS.len() as i32,
        }
    }

    /// How far Shift with an arrow key turns it: an octave, ten points.
    pub fn stride(self) -> i32 {
        match self {
            Lock::Note | Lock::Pitch => 12,
            Lock::Velocity | Lock::Micro | Lock::Chance => 10,
            Lock::Condition | Lock::Ratchet | Lock::Length | Lock::Chord => 1,
        }
    }

    /// The edit that sets a step to `value`.
    pub fn edit(self, value: i32) -> StepEdit {
        match self {
            Lock::Note => StepEdit::Note(value),
            Lock::Pitch => StepEdit::Pitch(f64::from(value)),
            Lock::Velocity => StepEdit::Velocity(f64::from(value) / 100.0),
            Lock::Micro => StepEdit::Micro(f64::from(value) / 100.0),
            Lock::Condition => StepEdit::Condition(TURN[value as usize]),
            Lock::Chance => StepEdit::Chance(f64::from(value) / 100.0),
            Lock::Ratchet => StepEdit::Ratchet(value as u32),
            Lock::Length => {
                StepEdit::Length(LENGTHS.get(value as usize).filter(|&&l| l > 0.0).copied())
            }
            Lock::Chord => StepEdit::Chord(
                (value as usize)
                    .checked_sub(1)
                    .and_then(|at| CHORDS.get(at))
                    .map_or_else(Vec::new, |(.., notes)| notes.to_vec()),
            ),
        }
    }

    /// What its slider on the held step's banks is called.
    pub fn held(self) -> Text {
        match self {
            Lock::Note => Text::HeldNote,
            Lock::Pitch => Text::HeldPitch,
            Lock::Velocity => Text::HeldVelocity,
            Lock::Micro => Text::HeldTiming,
            Lock::Condition => Text::HeldCondition,
            Lock::Chance => Text::HeldChance,
            Lock::Ratchet => Text::HeldRatchet,
            Lock::Length => Text::HeldLength,
            Lock::Chord => Text::HeldChord,
        }
    }

    /// The box's name, which carries its tip, and its caption.
    pub fn text(self) -> (Text, Text) {
        match self {
            Lock::Note => (Text::StepNote, Text::NoteBox),
            Lock::Pitch => (Text::StepPitch, Text::PitchBox),
            Lock::Velocity => (Text::StepVelocity, Text::VelocityBox),
            Lock::Micro => (Text::StepTiming, Text::MicroBox),
            Lock::Condition => (Text::StepCondition, Text::ConditionBox),
            Lock::Chance => (Text::HeldChance, Text::ChanceBox),
            Lock::Ratchet => (Text::HeldRatchet, Text::RatchetBox),
            Lock::Length => (Text::HeldLength, Text::LengthBox),
            Lock::Chord => (Text::HeldChord, Text::ChordBox),
        }
    }

    /// `value` as the box shows it, and as it is read out.
    pub fn shown(self, track: &Track, value: i32) -> (String, String) {
        match self {
            Lock::Note => {
                let name = play::name(track, value).unwrap_or_default();
                (name.clone(), name)
            }
            Lock::Pitch => (signed(value), Text::Semitones.with(signed(value))),
            Lock::Velocity => (value.to_string(), Text::Percent.with(value)),
            Lock::Micro => (signed(value), Text::OfAStep.with(signed(value))),
            Lock::Condition => {
                let (short, long) = condition(TURN[value as usize]);
                (short, long)
            }
            Lock::Chance => (value.to_string(), Text::Percent.with(value)),
            Lock::Ratchet => (Text::Hits.with(value), Text::HitsSaid.with(value)),
            Lock::Length => match LENGTHS.get(value as usize).filter(|&&l| l > 0.0) {
                Some(l) => (l.to_string(), Text::StepsLong.with(l)),
                None => {
                    let gate = match track.kind {
                        TrackKind::Melodic { gate, .. } => gate,
                        TrackKind::Drum { .. } | TrackKind::Kit => 0.0,
                    };
                    let gate = (gate * 100.0).round() / 100.0;
                    (Text::TrackGate.with(gate), Text::TrackGateSaid.with(gate))
                }
            },
            Lock::Chord => match (value as usize)
                .checked_sub(1)
                .and_then(|at| CHORDS.get(at))
            {
                Some((short, long, _)) => ((*short).to_owned(), (*long).to_owned()),
                None => {
                    let none = Text::NoChord.name();
                    (none.to_owned(), none.to_owned())
                }
            },
        }
    }

    /// What the dot display says when it turns to `value`.
    pub fn said(self, track: &Track, value: i32) -> String {
        let (shown, spoken) = self.shown(track, value);
        match self {
            Lock::Note => Text::NoteSaid.with(shown),
            Lock::Pitch => Text::PitchSaid.with(shown),
            Lock::Velocity => Text::VelocitySaid.with(shown),
            Lock::Micro => Text::MicroSaid.with(shown),
            Lock::Condition => Text::PlaysSaid.with(spoken),
            Lock::Chance => Text::ChanceSaid.with(shown),
            Lock::Ratchet => Text::RatchetSaid.with(shown),
            Lock::Length => Text::NoteLengthSaid.with(shown),
            Lock::Chord => Text::ChordSaid.with(spoken),
        }
    }
}

/// A condition's short name for the box and its name read out.
fn condition(code: u32) -> (String, String) {
    let named = |short: Text, long: Text| (short.name().to_owned(), long.name().to_owned());
    match code {
        0 => named(Text::AlwaysShort, Text::Always),
        1 => named(Text::FillShort, Text::Fill),
        2 => named(Text::NotFillShort, Text::NotFill),
        3 => named(Text::FirstShort, Text::First),
        4 => named(Text::NotFirstShort, Text::NotFirst),
        _ => {
            let short = format!("{}:{}", code % 10, code / 10);
            let said = Text::OfLoops.with(&short);
            (short, said)
        }
    }
}

/// `n` with its sign.
fn signed(n: i32) -> String {
    if n > 0 {
        format!("+{n}")
    } else {
        n.to_string()
    }
}

fn hundredths(v: f64) -> i32 {
    (v * 100.0).round() as i32
}

/// What a held pad's drag of `by` points along `axis` sets its step to,
/// from `start`, where the step stood when the drag began.
pub fn dragged(
    project: &Project,
    (track, scale): (&Track, Scale),
    start: &Step,
    axis: Axis,
    by: f32,
) -> (Lock, i32) {
    let lock = match (axis, Lock::of(project, track)[0]) {
        (Axis::Up, first @ (Lock::Note | Lock::Pitch)) => first,
        (Axis::Up, _) | (Axis::Across, Lock::Note | Lock::Pitch) => Lock::Velocity,
        (Axis::Across, _) => Lock::Micro,
    };
    let from = lock.value(project, track, start);
    let by = quickened(by);
    let value = match lock {
        Lock::Note => {
            let by = (by / NOTE_DRAG).round() as i32;
            play::walk(track, scale, from, by).unwrap_or(from)
        }
        Lock::Pitch => from + (by / PITCH_DRAG).round() as i32,
        Lock::Velocity => from + (by / VELOCITY_DRAG).round() as i32,
        _ => from + (by / MICRO_DRAG).round() as i32,
    };
    let range = lock.range(track);
    (lock, value.clamp(*range.start(), *range.end()))
}

/// The edit that turns `lock` to `value` on every step of `picked` that
/// plays, as the box shows `held`'s. A note moves each by one interval,
/// no further than the highest and lowest can go, so a picked phrase
/// keeps its shape. None if none plays or none moves.
pub fn turn(
    project: &Project,
    (track, pattern): (&Track, PatternId),
    (held, picked): (&Step, impl Iterator<Item = usize>),
    lock: Lock,
    value: i32,
) -> Option<Command> {
    let sequence = project.sequence(track.seq, pattern)?;
    let on: Vec<(usize, i32)> = picked
        .filter_map(|step| {
            let on = sequence.steps.get(step)?.as_ref()?;
            Some((step, lock.value(project, track, on)))
        })
        .collect();
    let range = lock.range(track);
    let to: Vec<(usize, i32)> = match lock {
        Lock::Note => {
            let low = on.iter().map(|s| s.1).min()?;
            let high = on.iter().map(|s| s.1).max()?;
            let shift = (value - lock.value(project, track, held))
                .max(range.start() - low)
                .min(range.end() - high);
            on.iter()
                .map(|&(step, note)| (step, note + shift))
                .collect()
        }
        _ => on.iter().map(|&(step, _)| (step, value)).collect(),
    };
    // Every step it reaches, moved or not, so a gesture's target stays.
    (to.iter().zip(&on))
        .any(|(to, was)| to.1 != was.1)
        .then(|| {
            Command::Batch(
                to.iter()
                    .map(|&(step, value)| edit(track.seq, pattern, step, lock.edit(value)))
                    .collect(),
            )
        })
}

/// One edit to `step`.
pub fn edit(track: BlockId, pattern: PatternId, step: usize, edit: StepEdit) -> Command {
    Command::EditStep {
        track,
        pattern,
        step,
        edit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn factory() -> Project {
        Project::legacy_factory()
    }

    fn track<'a>(project: &'a Project, name: &str) -> &'a Track {
        let track = project.tracks().iter().find(|t| t.name == name);
        track.expect("a factory track")
    }

    fn step(project: &Project, track: &Track, step: usize) -> Step {
        let sequence = project
            .sequence(track.seq, PatternId(0))
            .expect("its sequence");
        sequence.steps[step].clone().expect("a lit step")
    }

    /// A step keeps a chord's notes, not its name.
    #[test]
    fn no_two_chords_are_the_same_notes() {
        for (i, (short, name, notes)) in CHORDS.iter().enumerate() {
            assert!(notes.is_sorted_by(|a, b| a < b) && notes[0] > 0, "{name}");
            for (other, also, more) in &CHORDS[i + 1..] {
                assert!(short != other && name != also, "{name} is listed twice");
                assert_ne!(notes, more, "{name} and {also}");
            }
        }
    }

    /// Each step's edit, in the order a batch carries them.
    fn edits(command: Option<Command>) -> Vec<(usize, StepEdit)> {
        let Some(Command::Batch(commands)) = command else {
            panic!("a batch, not {command:?}");
        };
        let edit = |c| match c {
            Command::EditStep { step, edit, .. } => (step, edit),
            other => panic!("a step edit, not {other:?}"),
        };
        commands.into_iter().map(edit).collect()
    }

    #[test]
    fn the_condition_box_turns_through_the_plain_ones_first() {
        assert_eq!(TURN[..5], [0, 3, 4, 1, 2]);
        assert!(TURN[5..].is_sorted(), "then each loop of two to eight");
        let mut every = TURN;
        every.sort_unstable();
        assert_eq!(every, CONDITIONS, "every condition once");
        let last = TURN.len() as i32 - 1;
        assert_eq!(Lock::Condition.range(track(&factory(), "Kick")), 0..=last);
    }

    #[test]
    fn each_track_shows_the_boxes_its_steps_take() {
        let p = factory();
        let [bass, kick, clap] = ["Bass", "Kick", "Clap"].map(|n| track(&p, n));
        let rest = [Lock::Velocity, Lock::Micro, Lock::Condition];
        assert_eq!(Lock::of(&p, bass)[..], [&[Lock::Note][..], &rest].concat());
        assert_eq!(Lock::of(&p, kick)[..], [&[Lock::Pitch][..], &rest].concat());
        assert_eq!(Lock::of(&p, clap), rest, "a drum with no tuning");
    }

    #[test]
    fn a_held_pad_drags_its_tune_up_and_velocity_across_quicker_the_further() {
        let p = factory();
        let [bass, kick, clap] = ["Bass", "Kick", "Clap"].map(|n| track(&p, n));
        let scale = confu_song::Scale {
            key: 9,
            shape: confu_song::Shape::Minor,
        };
        let note = step(&p, bass, 0);
        assert_eq!(
            dragged(&p, (bass, scale), &note, Axis::Across, 14.0),
            (Lock::Velocity, 85 + 10)
        );
        assert_eq!(
            dragged(&p, (bass, scale), &note, Axis::Across, 1.6),
            (Lock::Velocity, 85 + 1),
            "a short drag stays fine"
        );
        assert_eq!(
            dragged(&p, (bass, scale), &note, Axis::Across, -100.0),
            (Lock::Velocity, 5),
            "a long one quickens through the whole range"
        );
        assert_eq!(
            dragged(&p, (bass, scale), &note, Axis::Across, 900.0),
            (Lock::Velocity, 100)
        );
        assert_eq!(
            dragged(&p, (bass, scale), &note, Axis::Across, -900.0),
            (Lock::Velocity, 5)
        );
        // Along A minor from A: B, then C.
        assert_eq!(
            dragged(&p, (bass, scale), &note, Axis::Up, 40.0),
            (Lock::Note, 3)
        );
        assert_eq!(
            dragged(&p, (bass, scale), &note, Axis::Up, -26.0),
            (Lock::Note, -2)
        );
        let hit = step(&p, kick, 0);
        assert_eq!(
            dragged(&p, (kick, scale), &hit, Axis::Up, 27.0),
            (Lock::Pitch, 2)
        );
        assert_eq!(
            dragged(&p, (kick, scale), &hit, Axis::Up, 9e3),
            (Lock::Pitch, PITCH)
        );
        let hit = step(&p, clap, 12);
        assert_eq!(
            dragged(&p, (clap, scale), &hit, Axis::Up, 14.0),
            (Lock::Velocity, 85 + 10),
            "no tune: velocity up"
        );
        assert_eq!(
            dragged(&p, (clap, scale), &hit, Axis::Across, -8.0),
            (Lock::Micro, -2)
        );
        assert_eq!(
            dragged(&p, (clap, scale), &hit, Axis::Across, 9e3),
            (Lock::Micro, 50)
        );
    }

    #[test]
    fn a_turned_note_moves_a_phrase_by_one_interval_within_reach() {
        let p = factory();
        let bass = track(&p, "Bass");
        let held = step(&p, bass, 0);
        // Steps 0, 3 and 6 play the root, the root and its octave; 1 is dark.
        let picked = || [0, 1, 3, 6].into_iter();
        let turn = |value| {
            turn(
                &p,
                (bass, PatternId(0)),
                (&held, picked()),
                Lock::Note,
                value,
            )
        };
        assert_eq!(
            edits(turn(5)),
            [
                (0, StepEdit::Note(5)),
                (3, StepEdit::Note(5)),
                (6, StepEdit::Note(17))
            ]
        );
        let top = *play::reach(bass).expect("a melodic track").end();
        assert_eq!(
            edits(turn(top)),
            [
                (0, StepEdit::Note(top - 12)),
                (3, StepEdit::Note(top - 12)),
                (6, StepEdit::Note(top))
            ],
            "the octave stops at the top, the rest keep its shape"
        );
        assert_eq!(turn(0), None, "no step moves");
    }

    #[test]
    fn other_boxes_set_every_picked_step_and_keep_the_unmoved_in_the_batch() {
        let p = factory();
        let kick = track(&p, "Kick");
        let held = step(&p, kick, 0);
        let picked = [0, 4, 15].into_iter();
        let set = turn(
            &p,
            (kick, PatternId(0)),
            (&held, picked),
            Lock::Velocity,
            85,
        );
        assert_eq!(
            edits(set),
            [0, 4, 15].map(|s| (s, StepEdit::Velocity(0.85))),
            "the last moves, the first two stay in the gesture's target"
        );
        let picked = [0, 4].into_iter();
        let none = turn(
            &p,
            (kick, PatternId(0)),
            (&held, picked),
            Lock::Velocity,
            85,
        );
        assert_eq!(none, None);
        let condition = turn(
            &p,
            (kick, PatternId(0)),
            (&held, [0].into_iter()),
            Lock::Condition,
            1,
        );
        assert_eq!(
            edits(condition),
            [(0, StepEdit::Condition(3))],
            "the first loop"
        );
    }
}
