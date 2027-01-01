//! `doc.hits`: what tracks play in one pattern, or in one section.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};

use confu_json::Value;
use confu_sdk::Signature;
use confu_song::{Command, DEFAULT_VELOCITY, Project, STEPS, Sequence, Step, Steps, Track};

use super::place::Place;
use super::steps::{Force, Named, Voicing, read, written};
use super::{Edit, REVISION, each, kept, pick, text, tracks};
use crate::envelope::Params;
use crate::error::{Code, Error};

/// What a change can do with a track's hits.
pub(crate) const HITS: [&str; 12] = [
    "set", "add", "remove", "clear", "later", "earlier", "thin", "higher", "lower", "soft", "hard",
    "normal",
];

/// The edit `doc.hits` asks for.
pub(crate) fn hits(project: &Project, params: &[(String, Value)]) -> Result<Edit, Error> {
    let p = Params::new(params, &["pattern", "section", "changes", REVISION])?;
    let given = |key| Ok::<_, Error>(text(&p, key)?.filter(|name| !name.trim().is_empty()));
    let (pattern, section) = (given("pattern")?, given("section")?);
    let (pattern, section) = (pattern.as_deref(), section.as_deref());
    let head = Place::find(project, pattern, section).map_err(kept)?.head();
    let mut edit = each(
        project,
        &p,
        &["track", "do", "steps", "by"],
        |project, p| change(project, &Place::find(project, pattern, section)?, p),
    )?;
    edit.said = format!("{head}\n{}", edit.said);
    Ok(edit)
}

fn change(project: &Project, place: &Place, p: &Params) -> Result<(Command, String), Error> {
    let names = tracks(project);
    let at = pick("track", &names, &Params::need("track", text(p, "track")?)?)?;
    let track = &project.tracks()[at];
    let sequence = place.sequence(track.seq);
    let sequence =
        sequence.ok_or_else(|| Error::new(Code::NotFound, "no sequence").at("pattern"))?;
    let word = Params::need("do", text(p, "do")?)?.to_lowercase();
    let by = p.integer("by", STEPS as u64)?.unwrap_or(1) as usize;
    let given = listed(p)?;
    let mut lane = Lane {
        track,
        sequence,
        voicing: Voicing::of(project, track),
        signature: place.signature(),
    };
    let mut steps = lane.changed(&word, given.as_deref(), by);
    // An empty track plays a bar. Steps past it take the others' length.
    let longer = Sequence {
        length: place.longest(),
        ..sequence.clone()
    };
    let empty = sequence.steps.iter().all(Option::is_none);
    if steps.is_err() && empty && longer.length > sequence.length {
        lane.sequence = &longer;
        steps = lane.changed(&word, given.as_deref(), by);
    }
    let (sequence, was) = (lane.sequence, sequence);
    let steps = steps.map_err(|message| Error::new(Code::OutOfRange, message).at("steps"))?;

    let (was, now) = (written(project, track, was), {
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
    // A hit nobody hears, where the song leaves a pattern early.
    let heard = place.heard(track.seq).filter(|&heard| {
        let mut late = steps.iter().take(sequence.length as usize).skip(heard);
        late.any(Option::is_some)
    });
    let changed = sequence.steps != steps;
    let (command, new) = place.put(track.seq, steps, sequence.length)?;
    let from = match new {
        Some(pattern) => format!(" (now from {pattern})"),
        None => place.from(track.seq),
    };
    let head = format!("{}{from}", names[at]);
    let mut said = match was == now {
        true => format!("{head}: stays {}.", say(&now)),
        false => format!("{head}: was {}; now {}.", say(&was), say(&now)),
    };
    if let Some(heard) = heard {
        said += &format!(" The song only gets to step {heard} of it.");
    }
    let without = place.without(track.seq);
    if changed && !without.is_empty() {
        let has = if without.len() == 1 { "has" } else { "have" };
        said += &format!(
            " Not in {}, which {has} its own {}.",
            without.join(", "),
            names[at]
        );
    }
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

/// What one track plays, to change.
struct Lane<'a> {
    track: &'a Track,
    sequence: &'a Sequence,
    voicing: Voicing,
    signature: Signature,
}

impl Lane<'_> {
    /// The steps once `word` is done to them.
    fn changed(&self, word: &str, given: Option<&str>, by: usize) -> Result<Steps, String> {
        let length = self.sequence.length as usize;
        let old = &self.sequence.steps;
        let mut steps = old.clone();
        match word {
            "set" | "add" | "remove" => self.placed(word, given.unwrap_or(""), &mut steps)?,
            "clear" => (0..length).for_each(|i| steps[i] = None),
            "later" => (0..length).for_each(|i| steps[(i + by) % length] = old[i].clone()),
            "earlier" => (0..length).for_each(|i| steps[i] = old[(i + by) % length].clone()),
            "thin" => {
                let on = (0..length).filter(|&i| old[i].is_some());
                on.skip(1).step_by(2).for_each(|i| steps[i] = None);
            }
            "higher" | "lower" => {
                let Voicing::Notes(_) = self.voicing else {
                    return Err(format!(
                        "{} plays no notes: there is nothing to move {word}.",
                        self.track.name
                    ));
                };
                let by = if word == "higher" {
                    by as i32
                } else {
                    -(by as i32)
                };
                for step in steps.iter_mut().take(length).flatten() {
                    step.note = Some(step.note.unwrap_or(0) + by);
                }
            }
            _ => {
                let force = Force::called(word)
                    .ok_or_else(|| format!("`do` is one of {}.", HITS.join(", ")))?;
                let named = self.named(given.unwrap_or("all"))?;
                let mut struck = false;
                for (i, _) in named {
                    if let Some(step) = &mut steps[i] {
                        force.strike(step);
                        struck = true;
                    }
                }
                if !struck {
                    return Err(format!("There is no hit there to make {word}."));
                }
            }
        }
        in_range(self.track, &steps[..length])?;
        Ok(steps)
    }

    fn named(&self, given: &str) -> Result<BTreeMap<usize, Named>, String> {
        let length = self.sequence.length as usize;
        read(given, &self.voicing, length, self.signature)
    }

    /// Sets, adds or removes the steps `given` names.
    fn placed(&self, word: &str, given: &str, steps: &mut Steps) -> Result<(), String> {
        let named = self.named(given)?;
        if named.is_empty() {
            return Err(format!(
                "`{word}` needs `steps`: which ones? To empty the track, `clear`."
            ));
        }
        let old = &self.sequence.steps;
        if word == "set" {
            (0..self.sequence.length as usize).for_each(|i| steps[i] = None);
        }
        let beat = 16 / usize::from(self.signature.unit());
        for (i, named) in named {
            let Named {
                sounds,
                force,
                long,
            } = named;
            steps[i] = match word {
                "remove" => old[i].clone().and_then(|step| without(step, &sounds)),
                "add" => Some(with(old[i].clone(), &sounds, &self.voicing, (i, beat))?),
                _ if sounds.is_empty() && old[i].is_some() => old[i].clone(),
                _ => {
                    let bare = old[i].clone().map(|step| Step {
                        note: None,
                        chord: [].into(),
                        hits: [].into(),
                        ..step
                    });
                    Some(with(bare, &sounds, &self.voicing, (i, beat))?)
                }
            };
            if let (Some(force), Some(step)) = (force, &mut steps[i]) {
                force.strike(step);
            }
            if let (Some(_), Some(step)) = (long, &mut steps[i]) {
                step.length = long;
            }
        }
        Ok(())
    }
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
