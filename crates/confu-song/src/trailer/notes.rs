//! The trailer's notes, as text a person can read and change: one mark a
//! step, spaces between beats.

use alloc::vec::Vec;

use crate::project::{Hit, Step, Steps};

/// Steps a bar.
pub(super) const BAR: usize = 16;

/// One bar's chord: its lowest note in semitones above A, and the notes
/// over that one.
type Chord = (i32, [i32; 4]);
/// Am9, Fmaj9, Cadd9 and G6/9, a bar each, voiced so the top hardly moves.
pub(super) const CHORDS: [Chord; 4] = [
    (0, [3, 7, 10, 14]),
    (-4, [4, 7, 11, 14]),
    (-9, [12, 14, 16, 19]),
    (-2, [4, 7, 9, 14]),
];

/// A drum's bars: `.` rests, `1` to `9` hits that loud, `X` hits with an
/// accent.
pub(super) fn drum(bars: &[&str]) -> Steps {
    let mut steps = Steps::default();
    for (bar, text) in bars.iter().enumerate() {
        let marks = text.chars().filter(|c| *c != ' ');
        for (i, mark) in marks.enumerate() {
            steps[bar * BAR + i] = match mark {
                'X' => Some(Step {
                    accent: true,
                    ..Step::new(0.95)
                }),
                _ => mark.to_digit(10).map(|d| Step::new(f64::from(d) / 10.0)),
            };
        }
    }
    steps
}

/// A line's bars, a word a step: `.` rests, a number is semitones above the
/// track's root, `'` accents it and `_` slides it into the next.
pub(super) fn line(bars: &[&str], velocity: f64) -> Steps {
    let mut steps = Steps::default();
    for (bar, text) in bars.iter().enumerate() {
        for (i, word) in text.split_whitespace().enumerate() {
            let note = word.trim_end_matches(['\'', '_']).parse();
            steps[bar * BAR + i] = note.ok().map(|note| Step {
                accent: word.contains('\''),
                length: word.contains('_').then_some(1.2),
                ..Step::on_note(velocity, note)
            });
        }
    }
    steps
}

/// The chords, struck at `at` in each bar, each held `length` steps.
pub(super) fn chords(at: &[(usize, f64)], length: f64) -> Steps {
    let mut steps = Steps::default();
    for (bar, (note, chord)) in CHORDS.iter().enumerate() {
        for &(i, velocity) in at {
            steps[bar * BAR + i] = Some(Step {
                chord: chord.to_vec(),
                length: Some(length),
                ..Step::on_note(velocity, *note)
            });
        }
    }
    steps
}

/// The chords as a hand rolls them: every note a little after the one
/// below, kept as the hits it played, and an answer high up in the bar.
pub(super) fn rolled(velocity: f64) -> Steps {
    let mut steps = Steps::default();
    for (bar, (note, chord)) in CHORDS.iter().enumerate() {
        let roll = |spread: f64, length: f64| -> Vec<Hit> {
            let notes = core::iter::once(0).chain(chord.iter().copied());
            let hits = notes.enumerate().map(|(i, note)| Hit {
                time: i as f64 * spread,
                note,
                velocity: 1.0 - 0.07 * i as f64,
                length,
            });
            hits.collect()
        };
        steps[bar * BAR] = Some(Step {
            hits: roll(0.13, 9.0),
            ..Step::on_note(velocity, *note)
        });
        steps[bar * BAR + 10] = Some(Step {
            hits: roll(0.08, 5.0),
            ..Step::on_note(0.7 * velocity, *note)
        });
    }
    steps
}

/// Long notes: `(step, note, length)`.
pub(super) fn held(notes: &[(usize, i32, f64)], velocity: f64) -> Steps {
    let mut steps = Steps::default();
    for &(at, note, length) in notes {
        steps[at] = Some(Step {
            length: Some(length),
            ..Step::on_note(velocity, note)
        });
    }
    steps
}

/// The snare that leads into a drop: quarters, eighths, sixteenths, then
/// rolls, louder all the way, the last beat only while FILL is on.
pub(super) fn climb() -> Steps {
    let mut steps = Steps::default();
    for i in 0..4 * BAR {
        let every = [4, 2, 1, 1][i / BAR];
        if i % every == 0 {
            steps[i] = Some(Step {
                ratchet: if i >= 3 * BAR + 8 { 2 } else { 1 },
                condition: u32::from(i >= 4 * BAR - 4),
                ..Step::new(0.3 + 0.6 * i as f64 / (4 * BAR) as f64)
            });
        }
    }
    steps
}
