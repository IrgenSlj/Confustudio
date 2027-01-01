//! Steps as text: `1 5 9 13`, with notes `1 A1, 5 C2+E2`, on a kit
//! `1 Deep Kick, 5 Snare+Clap`, and in words `every beat`, `beats 2 4`,
//! `off-beats`, `every 2 steps`, `all`. Steps count from 1. How hard they are
//! comes after: `1 5 9 13 (soft 5; hard 9)`, or `5 soft`. So does how long a
//! note is held: `1 A1 for 16`, or `for 2 beats`, `for a bar`.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use confu_sdk::Signature;
use confu_song::{DEFAULT_VELOCITY, NOTE_LENGTH, Project, Sequence, Step, Track, TrackKind};

use super::strip::{pads, short};

/// The notes of an octave.
pub(super) const LETTERS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// What the steps of a track sound, by the numbers they hold.
pub(super) enum Voicing {
    /// One drum: a step is a hit.
    Drum,
    /// Notes, by the MIDI note of number 0.
    Notes(i32),
    /// Pads, by their names from pad 0 up, if they have any.
    Pads(Vec<String>),
}

impl Voicing {
    pub fn of(project: &Project, track: &Track) -> Self {
        match (&track.kind, track.kind.notes()) {
            (TrackKind::Kit, _) => Self::Pads(pads(project, track)),
            (_, Some((root, _))) => {
                let midi = 60.0 + root * 12.0;
                Self::Notes(if midi < 0.0 { midi - 0.5 } else { midi + 0.5 } as i32)
            }
            (_, None) => Self::Drum,
        }
    }

    /// The name of the sound a step calls `number`.
    fn name(&self, number: i32) -> String {
        match self {
            Self::Drum => String::new(),
            Self::Notes(root) => {
                let midi = root + number;
                let letter = LETTERS[midi.rem_euclid(12) as usize];
                format!("{letter}{}", midi.div_euclid(12) - 1)
            }
            Self::Pads(names) => match usize::try_from(number).ok().and_then(|n| names.get(n)) {
                Some(name) => name.clone(),
                None => format!("P{number}"),
            },
        }
    }

    /// The number of the sound called `name`.
    fn number(&self, name: &str) -> Result<i32, String> {
        let name = name.trim();
        match self {
            Self::Drum => Err(format!(
                "`{name}`: this track is one drum, so write steps alone: `1 5 9 13`."
            )),
            Self::Notes(root) => midi(name).map(|note| note - root).ok_or_else(|| {
                format!("`{name}` is no note: write its letter and octave, as `A1` or `C#3`.")
            }),
            Self::Pads(names) => {
                let named = names.iter().position(|n| n.eq_ignore_ascii_case(name));
                let digits = name.to_lowercase();
                let digits = digits.strip_prefix("pad ").or(digits.strip_prefix('p'));
                (named.map(|n| n as i32))
                    .or_else(|| digits.and_then(|n| n.trim().parse().ok()))
                    .ok_or_else(|| match names.is_empty() {
                        true => format!("`{name}` is no pad: write `P0`, `P1` and so on."),
                        false => format!(
                            "There is no sound called {name}. There are: {}.",
                            names.join(", ")
                        ),
                    })
            }
        }
    }

    /// How steps are written here, to show a caller.
    pub fn shown(&self) -> String {
        match self {
            Self::Drum => "`1 5 9 13`, `every beat`, `beats 2 4` or `off-beats`".to_string(),
            Self::Notes(_) => "`1 A1, 5 C2+E2`, or `1 5 9 13 A1`".to_string(),
            Self::Pads(names) => {
                let one = names.first().map_or("P0", String::as_str);
                format!("`1 {one}, 5 {one}`, or `1 5 9 13 {one}`")
            }
        }
    }
}

/// The MIDI note called `name`: `A1`, `c#3`, `Bb-1`.
fn midi(name: &str) -> Option<i32> {
    let mut rest = name.chars();
    let letter = rest.next()?.to_ascii_uppercase();
    let note = LETTERS
        .iter()
        .position(|l| l.len() == 1 && l.starts_with(letter))? as i32;
    let rest = rest.as_str();
    let (by, octave) = match rest.chars().next()? {
        '#' | '♯' => (1, rest.trim_start_matches(['#', '♯'])),
        'b' | '♭' => (-1, rest.trim_start_matches(['b', '♭'])),
        _ => (0, rest),
    };
    let octave: i32 = octave.parse().ok().filter(|o| (-1..=9).contains(o))?;
    Some(note + by + 12 * (octave + 1))
}

/// How hard a hit is, as far as a page tells hits apart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Force {
    Soft,
    Normal,
    Hard,
}

impl Force {
    /// A hit up to this velocity is soft, and one made soft plays at
    /// [`Self::SOFT`].
    const SOFTEST: f64 = 0.5;
    const SOFT: f64 = 0.4;
    /// A hit from this velocity up is hard, and so is every accent.
    const HARDEST: f64 = 0.95;

    /// The force people call `word`.
    pub fn called(word: &str) -> Option<Self> {
        Some(match word {
            "soft" | "softer" | "quiet" | "quieter" | "ghost" => Self::Soft,
            "hard" | "harder" | "loud" | "louder" | "accent" | "accented" => Self::Hard,
            "normal" | "medium" => Self::Normal,
            _ => return None,
        })
    }

    fn of(step: &Step) -> Self {
        match step.velocity {
            _ if step.accent => Self::Hard,
            v if v <= Self::SOFTEST => Self::Soft,
            v if v >= Self::HARDEST => Self::Hard,
            _ => Self::Normal,
        }
    }

    /// Makes `step` this hard; one that is keeps its velocity.
    pub fn strike(self, step: &mut Step) {
        if Self::of(step) != self {
            step.accent = self == Self::Hard;
            step.velocity = match self {
                Self::Soft => Self::SOFT,
                Self::Normal => DEFAULT_VELOCITY,
                Self::Hard => 1.0,
            };
        }
    }
}

/// The steps `sequence` plays before it loops, as a caller writes them;
/// empty when it is silent.
pub(super) fn written(project: &Project, track: &Track, sequence: &Sequence) -> String {
    let voicing = Voicing::of(project, track);
    let steps = sequence.steps.iter().take(sequence.length as usize);
    let on = steps
        .enumerate()
        .filter_map(|(i, s)| Some((i + 1, s.as_ref()?)));
    let drum = matches!(voicing, Voicing::Drum);
    let one = |(at, step): (usize, &Step)| {
        if drum {
            return at.to_string();
        }
        let names: Vec<String> = step.pads().iter().map(|&n| voicing.name(n)).collect();
        let long = match (step.length, &voicing) {
            (Some(long), Voicing::Notes(_)) if step.hits.is_empty() => {
                format!(" for {}", short(long))
            }
            _ => String::new(),
        };
        format!("{at} {}{long}", names.join("+"))
    };
    let line: Vec<String> = on.clone().map(one).collect();
    let marks: Vec<String> = [("soft", Force::Soft), ("hard", Force::Hard)]
        .into_iter()
        .filter_map(|(word, force)| {
            let of = on.clone().filter(|(_, step)| Force::of(step) == force);
            let of: Vec<String> = of.map(|(at, _)| at.to_string()).collect();
            (!of.is_empty()).then(|| format!("{word} {}", of.join(" ")))
        })
        .collect();
    let mut line = line.join(if drum { " " } else { ", " });
    if !marks.is_empty() {
        line += &format!(" ({})", marks.join("; "));
    }
    line
}

/// What a caller says of a step.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Named {
    /// The sounds it gives it, none for the step alone.
    pub sounds: Vec<i32>,
    /// How hard it is, if it says so.
    pub force: Option<Force>,
    /// How many steps its notes are held, if it says so.
    pub long: Option<f64>,
}

/// The steps `text` names, from 0, with what it says of each: of a sequence
/// of `length`, in bars of `signature`.
pub(super) fn read(
    text: &str,
    voicing: &Voicing,
    length: usize,
    signature: Signature,
) -> Result<BTreeMap<usize, Named>, String> {
    let bar = usize::from(signature.eighths()) * 2;
    let beat = 16 / usize::from(signature.unit());
    let text = text.replace("(soft)", "soft").replace("(hard)", "hard");
    let mut found: BTreeMap<usize, Named> = BTreeMap::new();
    for part in text.split([',', ';', '\n', '(']) {
        let words: Vec<String> = part.split_whitespace().map(clean).collect();
        let words: Vec<&str> = (words.iter().map(String::as_str))
            .filter(|w| !matches!(*w, "" | "on" | "at" | "the" | "step" | "and"))
            .collect();
        // `soft 3 7` says it of all that follow, `3 soft` of what it is after.
        let (all, words) = match words.split_first() {
            Some((first, rest)) if Force::called(first).is_some() => (Force::called(first), rest),
            _ => (None, &words[..]),
        };
        for group in groups(words) {
            let last = group.last().and_then(|word| Force::called(word));
            let group = &group[..group.len() - usize::from(last.is_some())];
            let (group, long) = match group.iter().position(|&w| w == "for") {
                Some(at) => {
                    let long = held(&group[at + 1..], bar, beat, voicing)?;
                    (&group[..at], Some(long))
                }
                None => (group, None),
            };
            // `1 C2 hard for 4` says the same as `1 C2 for 4 hard`.
            let (group, last) = match group.split_last() {
                Some((word, rest)) if last.is_none() && Force::called(word).is_some() => {
                    (rest, Force::called(word))
                }
                _ => (group, last),
            };
            let (steps, sounds) = place(group, bar, beat, length).ok_or_else(|| {
                format!("`{}`: write steps as {}.", group.join(" "), voicing.shown())
            })?;
            if let Some(out) = steps.iter().find(|&&s| s == 0 || s > length) {
                return Err(format!(
                    "There is no step {out}: this track has steps 1 to {length} here."
                ));
            }
            let sounds = match sounds.join(" ") {
                none if none.is_empty() => Vec::new(),
                names => (names.split('+').map(|n| voicing.number(n))).collect::<Result<_, _>>()?,
            };
            for step in steps {
                let named = found.entry(step - 1).or_default();
                named.sounds.extend(&sounds);
                named.force = last.or(all).or(named.force);
                named.long = long.or(named.long);
            }
        }
    }
    Ok(found)
}

/// The steps a note is held `for`: `16`, `2 beats`, `a bar`.
fn held(words: &[&str], bar: usize, beat: usize, voicing: &Voicing) -> Result<f64, String> {
    if !matches!(voicing, Voicing::Notes(_)) {
        return Err("Only notes are held `for` some steps: this track plays drums.".to_string());
    }
    let count = |word: &str| match word {
        "a" | "one" => Some(1.0),
        _ => word.parse::<f64>().ok(),
    };
    let long = match words {
        [n] | [n, "steps" | "step"] => count(n),
        [n, "beats" | "beat"] => count(n).map(|n| n * beat as f64),
        [n, "bars" | "bar"] => count(n).map(|n| n * bar as f64),
        _ => None,
    };
    let (least, most) = NOTE_LENGTH;
    long.filter(|long| (least..=most).contains(long))
        .ok_or_else(|| {
            let said = words.join(" ");
            format!("`for {said}`: hold a note `for 4`, in steps, at most {most}.")
        })
}

/// A word without what a caller may wrap it in.
fn clean(word: &str) -> String {
    let word = word.trim_matches(['`', '"', '\'', '.', ':', '(', ')', '[', ']']);
    word.to_lowercase()
}

/// `words` cut where a step's number follows a sound: `1 a1 5 c2`.
fn groups<'a>(words: &'a [&'a str]) -> impl Iterator<Item = &'a [&'a str]> {
    let number = |w: &str| w.parse::<usize>().is_ok();
    words.chunk_by(move |a, b| {
        number(a)
            || !number(b)
            || matches!(*a, "beats" | "every" | "beat" | "steps" | "pad" | "for")
    })
}

/// The steps, from 1, that the first of `words` name, and the words after
/// them.
fn place<'a>(
    words: &'a [&'a str],
    bar: usize,
    beat: usize,
    length: usize,
) -> Option<(Vec<usize>, &'a [&'a str])> {
    let every = |from: usize, by: usize| (from..=length).step_by(by.max(1)).collect();
    let numbers =
        |words: &[&str]| -> Vec<usize> { words.iter().map_while(|w| w.parse().ok()).collect() };
    let words = words.strip_prefix(&["steps"]).unwrap_or(words);
    let steps = numbers(words);
    if !steps.is_empty() {
        let after = &words[steps.len()..];
        return Some((steps, after));
    }
    Some(match words {
        ["every" | "each", "beat", rest @ ..] => (every(1, beat), rest),
        ["every" | "each", "bar", rest @ ..] => (every(1, bar), rest),
        ["every" | "each", "off-beat" | "offbeat", rest @ ..] => (every(1 + beat / 2, beat), rest),
        ["every", n, "steps", rest @ ..] => (every(1, n.parse().ok()?), rest),
        ["every" | "all", "steps", rest @ ..] | ["all" | "every", rest @ ..] => (every(1, 1), rest),
        ["off-beats" | "offbeats", rest @ ..] | ["off", "beats", rest @ ..] => {
            (every(1 + beat / 2, beat), rest)
        }
        ["beats" | "beat", rest @ ..] => {
            let beats = numbers(rest);
            let after = &rest[beats.len()..];
            if beats.is_empty() {
                return Some((every(1, beat), after));
            }
            if beats.iter().any(|&b| b == 0 || (b - 1) * beat >= bar) {
                return None;
            }
            let bars = (0..length).step_by(bar);
            let in_bar = |bar| beats.iter().map(move |b| bar + (b - 1) * beat + 1);
            (
                bars.flat_map(in_bar).filter(|&s| s <= length).collect(),
                after,
            )
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    fn steps(text: &str, voicing: &Voicing) -> Result<Vec<(usize, Vec<i32>)>, String> {
        let found = read(text, voicing, 16, Signature::COMMON)?;
        Ok(found
            .into_iter()
            .map(|(at, named)| (at + 1, named.sounds))
            .collect())
    }

    fn drum(text: &str) -> Vec<usize> {
        let found = steps(text, &Voicing::Drum).unwrap_or_else(|e| panic!("{text}: {e}"));
        found.into_iter().map(|(at, _)| at).collect()
    }

    #[test]
    fn steps_read_as_numbers_and_as_words() {
        for (text, right) in [
            ("1 5 9 13", &[1, 5, 9, 13][..]),
            ("1, 5, 9, 13", &[1, 5, 9, 13]),
            ("on steps 3 and 7", &[3, 7]),
            ("every beat", &[1, 5, 9, 13]),
            ("beats 2 4", &[5, 13]),
            ("beats 2 and 4", &[5, 13]),
            ("off-beats", &[3, 7, 11, 15]),
            ("Every 4 steps", &[1, 5, 9, 13]),
            ("every bar", &[1]),
            ("every beat, 15", &[1, 5, 9, 13, 15]),
        ] {
            assert_eq!(drum(text), right, "{text}");
        }
        assert_eq!(drum("all").len(), 16);
        assert_eq!(drum(""), []);
    }

    #[test]
    fn a_hit_says_how_hard_it_is_before_or_after() {
        use Force::{Hard, Soft};
        let bass = Voicing::Notes(33);
        for (text, voicing, right) in [
            (
                "1 3 5 (soft 3; hard 5)",
                &Voicing::Drum,
                [None, Some(Soft), Some(Hard)],
            ),
            (
                "1, 3 soft, 5 hard",
                &Voicing::Drum,
                [None, Some(Soft), Some(Hard)],
            ),
            ("1 3 soft 5", &Voicing::Drum, [Some(Soft), Some(Soft), None]),
            (
                "1 A1 for 2, 3 C2 soft for 2, 5 E2 for 2 hard",
                &bass,
                [None, Some(Soft), Some(Hard)],
            ),
            (
                "ghost 1 3, 5",
                &Voicing::Drum,
                [Some(Soft), Some(Soft), None],
            ),
            (
                "1 A1, 3 C2 soft, 5 E2 (hard 5)",
                &bass,
                [None, Some(Soft), Some(Hard)],
            ),
        ] {
            let found = read(text, voicing, 16, Signature::COMMON).unwrap();
            assert_eq!(
                found.keys().copied().collect::<Vec<_>>(),
                [0, 2, 4],
                "{text}"
            );
            let forces: Vec<_> = found.into_values().map(|n| n.force).collect();
            assert_eq!(forces, right, "{text}");
        }
    }

    #[test]
    fn beats_follow_the_signature() {
        let waltz = Signature::new(3, 4).unwrap();
        let eighths = Signature::new(6, 8).unwrap();
        let at = |text, signature| {
            let found = read(text, &Voicing::Drum, 24, signature).unwrap();
            found.into_keys().map(|s| s + 1).collect::<Vec<_>>()
        };
        assert_eq!(at("beats 1", waltz), [1, 13]);
        assert_eq!(at("beats 1 4", eighths), [1, 7, 13, 19]);
        assert!(read("beats 4", &Voicing::Drum, 24, waltz).is_err());
    }

    #[test]
    fn notes_read_with_commas_and_without() {
        let bass = Voicing::Notes(33);
        let right = [(1, [0].into()), (5, [3, 7].into())];
        assert_eq!(steps("1 A1, 5 C2+E2", &bass).unwrap(), right);
        assert_eq!(steps("1 a1 5 c2+e2", &bass).unwrap(), right);
        assert_eq!(steps("1: A1; 5: C2 + E2", &bass).unwrap(), right);
        assert_eq!(
            steps("beats 1 2 Bb1", &bass).unwrap(),
            [(1, [1].into()), (5, [1].into())]
        );
        for text in ["1 H1", "1 A", "A1", "0", "17", "first"] {
            assert!(steps(text, &bass).unwrap_err().ends_with('.'), "{text}");
        }
    }

    #[test]
    fn a_note_is_held_for_steps_beats_or_bars() {
        let pad = Voicing::Notes(57);
        for (text, right) in [
            ("1 A3+C4+E4 for 16", Ok(vec![(0, Some(16.0))])),
            (
                "1 a3 for a bar soft, 5 c4 for 2 beats, 9 e4",
                Ok(vec![(0, Some(16.0)), (4, Some(8.0)), (8, None)]),
            ),
            ("1 A3 for 0.5", Ok(vec![(0, Some(0.5))])),
            ("1 A3 for 5 bars", Err("at most 64")),
            ("1 A3 for ever", Err("hold a note")),
        ] {
            let found = read(text, &pad, 16, Signature::COMMON);
            match (found, right) {
                (Ok(found), Ok(right)) => {
                    let long: Vec<_> = found.iter().map(|(&at, n)| (at, n.long)).collect();
                    assert_eq!(long, right, "{text}");
                }
                (Err(told), Err(right)) => assert!(told.contains(right), "{text}: {told}"),
                (found, _) => panic!("{text}: {found:?}"),
            }
        }
        let drum = read("1 for 4", &Voicing::Drum, 16, Signature::COMMON);
        assert!(drum.unwrap_err().contains("Only notes"));
    }

    #[test]
    fn a_kits_sounds_go_by_name() {
        let kit = Voicing::Pads(["Deep Kick", "Snare"].map(String::from).into());
        assert_eq!(
            steps("1 deep kick+snare, 9 P1", &kit).unwrap(),
            [(1, [0, 1].into()), (9, [1].into())]
        );
        assert!(
            steps("1 gong", &kit)
                .unwrap_err()
                .contains("Deep Kick, Snare")
        );
        assert!(
            steps("1 A1", &Voicing::Drum)
                .unwrap_err()
                .contains("one drum")
        );
    }
}
