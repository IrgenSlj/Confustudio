//! `doc.hits`: what tracks play in one pattern.

use alloc::format;
use alloc::string::{String, ToString};

use confu_json::Value;
use confu_song::{
    Command, DEFAULT_VELOCITY, PatternId, Project, STEPS, Sequence, Step, Steps, Track,
};

use super::steps::{Voicing, read, written};
use super::{Edit, REVISION, each, page, patterns, pick, text, tracks};
use crate::envelope::Params;
use crate::error::{Code, Error};

/// What a change can do with a track's hits.
pub(crate) const HITS: [&str; 9] = [
    "set", "add", "remove", "clear", "later", "earlier", "thin", "higher", "lower",
];

/// The edit `doc.hits` asks for.
pub(crate) fn hits(project: &Project, params: &[(String, Value)]) -> Result<Edit, Error> {
    let p = Params::new(params, &["pattern", "changes", REVISION])?;
    let names = patterns(project);
    let at = pick(
        "pattern",
        &names,
        &Params::need("pattern", text(&p, "pattern")?)?,
    )?;
    let id = project.patterns()[at].id;
    let mut edit = each(
        project,
        &p,
        &["track", "do", "steps", "by"],
        |project, p| change(project, id, p),
    )?;
    edit.said = format!("Pattern {}\n{}", names[at], edit.said);
    Ok(edit)
}

fn change(project: &Project, id: PatternId, p: &Params) -> Result<(Command, String), Error> {
    let names = tracks(project);
    let at = pick("track", &names, &Params::need("track", text(p, "track")?)?)?;
    let track = &project.tracks()[at];
    let sequence = project.sequence(track.seq, id);
    let sequence =
        sequence.ok_or_else(|| Error::new(Code::NotFound, "no sequence").at("pattern"))?;
    let word = Params::need("do", text(p, "do")?)?.to_lowercase();
    let by = p.integer("by", STEPS as u64)?.unwrap_or(1) as usize;
    let given = listed(p)?;
    let steps = changed(project, track, id, sequence, &word, given.as_deref(), by)
        .map_err(|message| Error::new(Code::OutOfRange, message).at("steps"))?;

    let (was, now) = (written(project, track, sequence), {
        let after = Sequence {
            steps: steps.clone(),
            ..sequence.clone()
        };
        written(project, track, &after)
    });
    let say = |written: &str| {
        if written.is_empty() {
            "silent"
        } else {
            written
        }
        .to_string()
    };
    let mut said = match was == now {
        true => format!("{}: stays {}.", names[at], say(&now)),
        false => format!("{}: was {}; now {}.", names[at], say(&was), say(&now)),
    };
    // A hit nobody hears, where the song leaves a pattern early.
    let song = project.songs().first();
    if let Some(heard) = song.and_then(|song| page::heard(song, track.seq, id))
        && steps
            .iter()
            .take(sequence.length as usize)
            .skip(heard)
            .any(Option::is_some)
    {
        said += &format!(" The song only gets to step {heard} of it.");
    }
    let command = Command::SetSteps {
        track: track.seq,
        pattern: id,
        steps,
    };
    Ok((command, said))
}

/// The `steps` a caller gave, as text or as a list.
fn listed(p: &Params) -> Result<Option<String>, Error> {
    let Some(Value::Array(items)) = p.get("steps") else {
        return text(p, "steps");
    };
    let mut line = String::new();
    for item in items {
        match item {
            Value::Number(n) => line += &format!("{n}, "),
            Value::String(s) => line += &format!("{s}, "),
            _ => return Err(Error::params("steps", "text, as `look` writes steps")),
        }
    }
    Ok(Some(line))
}

/// The steps of `sequence` once `word` is done to it.
fn changed(
    project: &Project,
    track: &Track,
    id: PatternId,
    sequence: &Sequence,
    word: &str,
    given: Option<&str>,
    by: usize,
) -> Result<Steps, String> {
    let length = sequence.length as usize;
    let voicing = Voicing::of(project, track);
    let signature = project.songs().first().map(|s| s.signature_of(id));
    let signature = signature.unwrap_or_default();
    let beat = 16 / usize::from(signature.unit());
    let named = || read(given.unwrap_or(""), &voicing, length, signature);
    let old = &sequence.steps;
    let mut steps = old.clone();
    match word {
        "set" | "add" | "remove" => {
            let named = named()?;
            if named.is_empty() {
                return Err(format!(
                    "`{word}` needs `steps`: which ones? To empty the track, `clear`."
                ));
            }
            if word == "set" {
                (0..length).for_each(|i| steps[i] = None);
            }
            for (i, sounds) in named {
                steps[i] = match word {
                    "remove" => old[i].clone().and_then(|step| without(step, &sounds)),
                    "add" => Some(with(old[i].clone(), &sounds, &voicing, (i, beat))?),
                    _ if sounds.is_empty() && old[i].is_some() => old[i].clone(),
                    _ => {
                        let bare = old[i].clone().map(|step| Step {
                            note: None,
                            chord: [].into(),
                            hits: [].into(),
                            ..step
                        });
                        Some(with(bare, &sounds, &voicing, (i, beat))?)
                    }
                };
            }
        }
        "clear" => (0..length).for_each(|i| steps[i] = None),
        "later" => (0..length).for_each(|i| steps[(i + by) % length] = old[i].clone()),
        "earlier" => (0..length).for_each(|i| steps[i] = old[(i + by) % length].clone()),
        "thin" => {
            let on = (0..length).filter(|&i| old[i].is_some());
            on.skip(1).step_by(2).for_each(|i| steps[i] = None);
        }
        "higher" | "lower" => {
            let Voicing::Notes(_) = voicing else {
                return Err(format!(
                    "{} plays no notes: there is nothing to move {word}.",
                    track.name
                ));
            };
            let by = if word == "higher" {
                by as i32
            } else {
                -(by as i32)
            };
            for i in 0..length {
                if let Some(step) = &mut steps[i] {
                    step.note = Some(step.note.unwrap_or(0) + by);
                }
            }
        }
        _ => return Err(format!("`do` is one of {}.", HITS.join(", "))),
    }
    in_range(track, &steps[..length])?;
    Ok(steps)
}

/// `step`, or a plain one where there is none, with `sounds` on it: step
/// `at` of bars whose beats have `beat` steps.
fn with(
    step: Option<Step>,
    sounds: &[i32],
    voicing: &Voicing,
    (at, beat): (usize, usize),
) -> Result<Step, String> {
    let fresh = step
        .as_ref()
        .is_none_or(|s| s.note.is_none() && s.hits.is_empty() && s.chord.is_empty());
    if step.is_none() && sounds.is_empty() {
        // A guess here would sound wrong and say nothing.
        let (kind, such) = match voicing {
            Voicing::Drum => ("", ""),
            Voicing::Notes(_) => ("note", "A1"),
            Voicing::Pads(_) => ("sound", "Snare"),
        };
        if !kind.is_empty() {
            let at = at + 1;
            return Err(format!(
                "Say which {kind} plays on step {at}: `{at} {such}`. A beat is {beat} steps."
            ));
        }
    }
    let mut step = step.unwrap_or_else(|| Step::new(DEFAULT_VELOCITY));
    let mut sounds = sounds.iter();
    if fresh && let Some(&first) = sounds.next() {
        step.note = Some(first);
    }
    sounds.try_fold(step, |step, &sound| step.with_pad(sound))
}

/// `step` without `sounds`, or without all of it when none are named.
fn without(step: Step, sounds: &[i32]) -> Option<Step> {
    if sounds.is_empty() {
        return None;
    }
    sounds
        .iter()
        .try_fold(step, |step, &sound| step.without_pad(sound))
}

/// Refuses a sound `track` cannot make.
fn in_range(track: &Track, steps: &[Option<Step>]) -> Result<(), String> {
    let Some((_, (low, high))) = track.kind.notes() else {
        return Ok(());
    };
    let mut sounds = steps.iter().flatten().flat_map(Step::pads);
    match sounds.any(|n| !(low..=high).contains(&f64::from(n))) {
        true => Err("That is outside what the track can play.".to_string()),
        false => Ok(()),
    }
}
