//! A project at a glance: its saved form without the settings, and each
//! track's steps as a line of text, so an agent reads a page, not a book.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_song::{Project, Track};

use crate::server::object;

/// The parts of `project`, under the names its saved form gives them.
pub(crate) fn outline(project: &Project) -> Vec<(&'static str, Value)> {
    let saved = project.to_value();
    let mut parts: Vec<(&'static str, Value)> = ["songs", "tracks", "routing"]
        .into_iter()
        .filter_map(|part| Some((part, saved.get(part)?.clone())))
        .collect();
    let tracks = parts.iter_mut().find(|(part, _)| *part == "tracks");
    if let Some((_, Value::Array(tracks))) = tracks {
        for (track, shown) in project.tracks().iter().zip(tracks) {
            if let Value::Object(fields) = shown {
                fields.extend(mixer(project, track).map(|m| ("mixer".to_string(), m)));
            }
        }
    }
    let patterns = saved.get("patterns").and_then(Value::as_array);
    let patterns = patterns.unwrap_or_default().iter().map(pattern).collect();
    parts.push(("patterns", Value::Array(patterns)));
    parts
}

/// Where `track`'s volume, mute and sends are: the mixer's block, and how
/// their IDs start there. The routing counts channels from 0 and these IDs
/// from 1, so nobody should have to work it out.
fn mixer(project: &Project, track: &Track) -> Option<Value> {
    let topology = project.topology();
    let channel = topology.voice(track.target)?.channel + 1;
    Some(object(vec![
        ("block", Value::from(f64::from(topology.mixer))),
        ("controls", Value::from(format!("ch{channel}_"))),
    ]))
}

fn pattern(saved: &Value) -> Value {
    let kept = |name| saved.get(name).cloned().unwrap_or(Value::Null);
    let tracks = saved.get("tracks").and_then(Value::as_array);
    let steps = tracks.unwrap_or_default().iter().filter_map(line).collect();
    let mut fields = vec![
        ("id", kept("id")),
        ("name", kept("name")),
        ("steps", Value::Object(steps)),
    ];
    if let Some(Value::Object(blocks)) = saved.get("curves")
        && !blocks.is_empty()
    {
        let drawn = |params: &Value| match params {
            Value::Object(params) => params
                .iter()
                .map(|(id, _)| Value::from(id.as_str()))
                .collect(),
            _ => Vec::new(),
        };
        let curves = blocks
            .iter()
            .map(|(block, params)| (block.clone(), Value::Array(drawn(params))));
        fields.push(("curves", Value::Object(curves.collect())));
    }
    object(fields)
}

/// A sequence's track and its steps, `x` played and `.` not, as far as it
/// loops; none for a silent one.
fn line(sequence: &Value) -> Option<(String, Value)> {
    let track = sequence.get("track")?;
    let length = sequence.get("length")?.as_f64()? as usize;
    let steps = sequence.get("steps")?.as_array()?;
    let line: String = (steps.iter().take(length))
        .map(|step| if *step == Value::Null { '.' } else { 'x' })
        .collect();
    line.contains('x')
        .then(|| (track.to_string(), Value::from(line)))
}
