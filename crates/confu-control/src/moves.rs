//! What moves a control besides its own value (A5), for `doc.moves` and for
//! the answer to an edit; and the guard on what sections draw.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_song::{BlockId, Command, Project};

use crate::error::{Error, join};
use crate::server::object;

/// What sets `param` of `block` in place of its own value somewhere in the
/// project, strongest first: a step's lock, a section's curve, a pattern's.
pub(crate) fn drawn(project: &Project, block: BlockId, param: &str) -> Vec<Value> {
    let id = |n: u32| Value::from(f64::from(n));
    let mut set = Vec::new();
    for track in project.tracks().iter().filter(|t| t.target == block) {
        for pattern in project.patterns() {
            let Some(sequence) = pattern.sequence(track.seq) else {
                continue;
            };
            let steps = sequence.steps.iter().take(sequence.length as usize);
            let locked = |step: &confu_song::Step| step.locks.iter().any(|(k, _)| k == param);
            let steps: Vec<Value> = (steps.enumerate())
                .filter(|(_, step)| step.as_ref().is_some_and(locked))
                .map(|(i, _)| Value::from(i as f64))
                .collect();
            if !steps.is_empty() {
                set.push(object(vec![
                    ("by", Value::from("steps")),
                    ("track", id(track.seq)),
                    ("pattern", id(pattern.id.0)),
                    ("steps", Value::Array(steps)),
                ]));
            }
        }
    }
    for song in project.songs() {
        for (i, row) in song.rows.iter().enumerate() {
            if row
                .curves
                .get(&block)
                .is_some_and(|c| c.get(param).is_some_and(|d| !d.off))
            {
                set.push(object(vec![
                    ("by", Value::from("section")),
                    (
                        "over",
                        object(vec![
                            ("row", Value::from(i as f64)),
                            ("song", id(song.id.0)),
                        ]),
                    ),
                ]));
            }
        }
    }
    for pattern in project.patterns() {
        if pattern.curve(block, param).is_some_and(|d| !d.off) {
            set.push(object(vec![
                ("by", Value::from("pattern")),
                ("over", object(vec![("pattern", id(pattern.id.0))])),
            ]));
        }
    }
    set
}

/// The answer to `doc.moves`: the control's own value, what sets it instead
/// and what adds to either.
pub(crate) fn moves(project: &Project, block: BlockId, param: &str) -> Result<Value, Error> {
    let control = project.drawable(block, param).ok_or_else(|| {
        let message = format!("block {} has no control `{param}` a curve can move", block);
        Error::new(crate::Code::NotFound, message).at("param")
    })?;
    let own =
        (project.param(block, param)).unwrap_or_else(|| project.parameter_default(block, control));
    let mut set = drawn(project, block, param);
    let scenes = project.scenes().iter().enumerate();
    set.extend(scenes.filter_map(|(i, scene)| {
        scene.lock(block, param)?;
        Some(object(vec![
            ("by", Value::from("scene")),
            ("scene", Value::from(i as f64)),
        ]))
    }));
    let routes = project.topology().routes.iter();
    let added = routes
        .filter(|r| r.to == block && r.param == param)
        .map(|r| {
            object(vec![
                ("by", Value::from("modulator")),
                ("block", Value::from(f64::from(r.from))),
                ("output", Value::from(r.output)),
                ("amount", Value::from(r.amount)),
            ])
        })
        .collect();
    Ok(object(vec![
        ("block", Value::from(f64::from(block))),
        ("param", Value::from(param)),
        ("value", Value::from(own)),
        ("set", Value::Array(set)),
        ("added", Value::Array(added)),
    ]))
}

/// The controls whose value `command` sets.
pub(crate) fn sets(command: &Command, to: &mut Vec<(BlockId, String)>) {
    match command {
        Command::SetParam { block, id, .. } => {
            let control = (*block, id.clone());
            if !to.contains(&control) {
                to.push(control);
            }
        }
        Command::Batch(commands) => commands.iter().for_each(|c| sets(c, to)),
        _ => {}
    }
}

/// Of the controls an edit `set`, those that something drawn moves, with
/// what: the value just set is not heard there.
pub(crate) fn moved(project: &Project, set: &[(BlockId, String)]) -> Option<Value> {
    let moved = set.iter().filter_map(|(block, param)| {
        let by = drawn(project, *block, param);
        (!by.is_empty()).then(|| {
            object(vec![
                ("block", Value::from(f64::from(*block))),
                ("param", Value::from(param.as_str())),
                ("set", Value::Array(by)),
            ])
        })
    });
    let moved: Vec<Value> = moved.collect();
    (!moved.is_empty()).then_some(Value::Array(moved))
}

/// Refuses a `setRows`, found at `at` in the request, that would drop what
/// sections have of their own without saying so: where a song's rows have
/// `curves` or `tracks`, each new row names that key, `{}` for none.
pub(crate) fn kept(project: &Project, command: &Value, at: &str) -> Result<(), Error> {
    let list = |key| {
        command
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    for (i, inner) in list("commands").enumerate() {
        kept(project, inner, &join(at, &format!("commands.{i}")))?;
    }
    if command.get("type").and_then(Value::as_str) != Some("setRows") {
        return Ok(());
    }
    let song = command.get("song").and_then(Value::as_f64);
    let song = project
        .songs()
        .iter()
        .find(|s| Some(f64::from(s.id.0)) == song);
    let own = song.map_or([false; 2], |s| {
        let rows = &s.rows;
        [
            rows.iter().any(|r| !r.curves.is_empty()),
            rows.iter().any(|r| !r.tracks.is_empty()),
        ]
    });
    for (key, _) in ["curves", "tracks"]
        .into_iter()
        .zip(own)
        .filter(|(_, own)| *own)
    {
        for (i, row) in list("rows").enumerate() {
            if row.get(key).is_none() {
                let message = format!(
                    "sections of this song have `{key}` of their own: name it in every row, \
                     as `doc.inspect` gives it, or `{{}}` for none"
                );
                return Err(Error::params(
                    &join(at, &format!("rows.{i}.{key}")),
                    message,
                ));
            }
        }
    }
    Ok(())
}
