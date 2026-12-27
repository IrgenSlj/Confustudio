//! Finding a command by the words a person would use, and the name nearest
//! to one that does not exist.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_song::registry::{self, COMMANDS, Spec, Undo};
use confu_song::{BlockId, Project};

use crate::envelope::Params;
use crate::error::{Code, Error, join};
use crate::server::object;

/// The most registry rows a query returns with their schemas.
const MAX_MATCHES: usize = 8;

/// Everyday words for a command that neither its name nor its description
/// holds. A word may stand at several.
const WORDS: [(&str, &str); 36] = [
    ("setTempo", "bpm speed faster slower"),
    ("setSwing", "groove shuffle"),
    ("setSwingGrid", "groove shuffle eighths sixteenths"),
    ("setSignature", "meter metre beats bar waltz"),
    ("setTrackSwing", "groove shuffle"),
    ("setGroupSwing", "groove shuffle"),
    ("setTrackName", "name label"),
    ("setTrackColour", "color"),
    (
        "setParam",
        "control knob fader turn volume level gain loud louder quiet quieter pan mute silence stop solo filter \
         cutoff resonance attack decay sustain release eq send mix sound tone",
    ),
    (
        "setStep",
        "note chord hit trigger velocity accent chance ratchet beat lock",
    ),
    (
        "setSteps",
        "notes melody chords pattern rhythm beat bassline drums sequence clear",
    ),
    ("setBar", "notes melody chords rhythm copy"),
    ("moveNote", "pitch transpose drag"),
    ("setLength", "polymeter loop longer shorter"),
    (
        "setCurve",
        "automation automate sweep fade ramp rise envelope",
    ),
    ("setShape", "lfo waveform"),
    ("setRoute", "modulation modulate lfo wobble vibrato matrix"),
    ("addModulator", "modulation wobble vibrato"),
    (
        "setRows",
        "arrangement arrange section sections structure order intro verse chorus drop",
    ),
    ("renamePattern", "label"),
    ("setRecording", "wav audio file sample"),
    ("setSound", "sampler chop slice kit bank sample"),
    ("playSound", "sampler sample kit"),
    ("setScene", "snapshot"),
    ("lockScene", "snapshot morph"),
    ("assignScene", "crossfade morph crossfader"),
    (
        "insertBlock",
        "add fx pedal reverb delay echo distortion compressor ducker eq plugin",
    ),
    ("removeBlock", "delete fx pedal"),
    ("addReturn", "send fx bus aux"),
    ("setBypass", "disable enable mute pedal"),
    ("setKey", "sidechain duck ducking pump pumping"),
    ("replaceInstrument", "synth change sound"),
    ("insertTrack", "add new instrument create"),
    ("removeTrack", "delete"),
    ("removeSong", "delete"),
    ("batch", "together atomic"),
];

/// Words that say nothing about which command is meant.
const FILLER: [&str; 14] = [
    "a", "an", "the", "to", "of", "in", "on", "for", "and", "my", "it", "is", "with", "how",
];

/// The words of `text` in lower case; a capital starts one, as in
/// `setTempo`.
fn words(text: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut small = false;
    for c in text.chars() {
        if !c.is_alphanumeric() || (c.is_uppercase() && small) {
            words.push(String::new());
        }
        if c.is_alphanumeric() {
            words.last_mut().expect("one word").extend(c.to_lowercase());
        }
        small = c.is_lowercase();
    }
    words.retain(|w| !w.is_empty());
    words
}

/// Whether two words are one but for an ending, as `chord` and `chords`.
fn same(a: &str, b: &str) -> bool {
    a.strip_suffix('s').unwrap_or(a) == b.strip_suffix('s').unwrap_or(b)
}

/// How well `spec` answers to `word`: best by its name, then by an everyday
/// word, by its description, and by a part of either.
fn fit(spec: &Spec, word: &str) -> u32 {
    let holds = |text: &str| words(text).iter().any(|w| same(w, word));
    let mut every = WORDS.iter().filter(|(name, _)| *name == spec.name);
    if words(spec.name).iter().any(|w| w == word) {
        8
    } else if holds(spec.name) {
        7
    } else if every.any(|(_, words)| holds(words)) {
        6
    } else if holds(spec.doc) {
        3
    } else {
        let part = |text: &str| text.to_lowercase().contains(word);
        u32::from(word.len() > 2 && (part(spec.name) || part(spec.doc)))
    }
}

/// The commands that answer to every word of `query`, best first; when
/// none does, those that answer to the most.
pub(crate) fn matching(query: &str) -> Vec<&'static Spec> {
    let mut asked = words(query);
    asked.retain(|w| !FILLER.contains(&w.as_str()));
    let mut found: Vec<(usize, u32, &Spec)> = (COMMANDS.iter())
        .map(|spec| {
            let fits: Vec<u32> = asked.iter().map(|w| fit(spec, w)).collect();
            let hit = fits.iter().filter(|f| **f > 0).count();
            (hit, fits.iter().sum(), spec)
        })
        .filter(|(hit, ..)| *hit > 0)
        .collect();
    let most = found.iter().map(|(hit, ..)| *hit).max().unwrap_or(0);
    found.retain(|(hit, ..)| *hit == most);
    // A stable sort: the registry's order among equals.
    found.sort_by_key(|(_, fit, _)| core::cmp::Reverse(*fit));
    found.into_iter().map(|(.., spec)| spec).collect()
}

/// The one of `names` nearest to `name`, if a slip could explain it.
pub(crate) fn near<'a>(name: &str, names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let name = name.to_lowercase();
    let near = names
        .map(|n| (distance(&name, &n.to_lowercase()), n))
        .min_by_key(|(d, _)| *d)?;
    (near.0 <= (name.chars().count() / 3).max(1)).then_some(near.1)
}

/// How many letters to add, drop or change to make `a` into `b`.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let change = corner + usize::from(x != *y);
            corner = row[j + 1];
            row[j + 1] = change.min(corner + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

/// The registry rows: every command, a query's matches, best first, or one by name.
pub(crate) fn commands(params: &[(String, Value)]) -> Result<Value, Error> {
    if let [(field, name)] = params
        && field == "tool"
    {
        let name = name
            .as_str()
            .ok_or_else(|| Error::params("tool", "a tool name"))?;
        let tool = crate::tools::TOOLS
            .iter()
            .find(|t| t.name == name)
            .ok_or_else(|| Error::new(Code::NotFound, "unknown tool").at("tool"))?;
        return Ok(object(vec![(
            "tool",
            tool.definition(crate::mcp::Profile::Guided),
        )]));
    }
    let p = Params::new(params, &["query", "name"])?;
    let row = |spec: &Spec, schema: bool| {
        let mut fields = vec![
            ("name", Value::from(spec.name)),
            ("doc", Value::from(spec.doc)),
            ("undo", Value::from(undo_name(spec.undo))),
        ];
        if schema {
            fields.push(("schema", registry::command_schema(spec)));
        }
        object(fields)
    };
    let (rows, more) = match (p.string("name")?, p.string("query")?) {
        (Some(name), None) => {
            let spec = registry::find(name).ok_or_else(|| unknown(name).at("name"))?;
            (vec![row(spec, true)], 0)
        }
        (None, Some(query)) => {
            let found = matching(query);
            let more = found.len().saturating_sub(MAX_MATCHES);
            (
                found
                    .iter()
                    .take(MAX_MATCHES)
                    .map(|s| row(s, true))
                    .collect(),
                more,
            )
        }
        (None, None) => (COMMANDS.iter().map(|s| row(s, false)).collect(), 0),
        (Some(_), Some(_)) => return Err(Error::params("", "give `name` or `query`, not both")),
    };
    Ok(object(vec![
        ("registry", Value::from(f64::from(registry::VERSION))),
        ("commands", Value::Array(rows)),
        ("more", Value::from(more as f64)),
    ]))
}

fn undo_name(undo: Undo) -> &'static str {
    match undo {
        Undo::Merge => "merge",
        Undo::Step => "step",
        Undo::Structural => "structural",
        Undo::Batch => "batch",
    }
}

/// No command is called `name`; the nearest that is, if one is near.
pub(crate) fn unknown(name: &str) -> Error {
    let nearest = near(name, COMMANDS.iter().map(|spec| spec.name));
    told(
        Code::UnknownCommand,
        format!("no command `{name}`"),
        nearest,
    )
}

fn told(code: Code, message: String, nearest: Option<&str>) -> Error {
    match nearest {
        Some(name) => {
            Error::new(code, format!("{message}: did you mean `{name}`?")).detail("nearest", name)
        }
        None => Error::new(code, message),
    }
}

/// `e`, or what is wrong before it: `command`, at `at`, names a control its
/// block in `project` does not have.
pub(crate) fn control(project: &Project, command: &Value, at: &str, e: Error) -> Error {
    let missing = || {
        // A refusal for another reason, as a stale revision, stands.
        matches!(e.code, Code::Disabled | Code::NotFound).then_some(())?;
        let block = command.get("block")?.as_f64()? as BlockId;
        let param = command.get("param")?.as_str()?;
        let module = project.block_descriptor(block)?;
        let known = project.drawable(block, param).is_some() || module.param_index(param).is_some();
        (!known).then(|| {
            let nearest = near(param, module.params.iter().map(|p| p.id));
            let message = format!("block {block}, a {}, has no control `{param}`", module.name);
            told(Code::NotFound, message, nearest).at(join(at, "param"))
        })
    };
    missing().unwrap_or(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyday_words_stand_at_commands_there_are() {
        for (name, _) in WORDS {
            assert!(registry::find(name).is_some(), "{name}");
        }
    }
}
