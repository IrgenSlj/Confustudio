//! JSON writers shared by the song file and commands, so a step, block or
//! track has one written form wherever it appears. Key order is the saved
//! order: a fixed, readable order, not a sorted one.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;

use crate::project::{ArrangementRow, SampleRef, Step, Track, TrackKind};
use crate::topology::{Block, BlockId, Voice};

/// An object with these fields, in this order.
pub(crate) fn object(fields: Vec<(&str, Value)>) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

/// A whole number.
pub(crate) fn int(n: impl Into<f64>) -> Value {
    Value::Number(n.into())
}

/// An ID.
pub(crate) fn id(id: BlockId) -> Value {
    int(id)
}

/// Steps in order, `null` for an empty one.
pub(crate) fn steps<'a>(steps: impl IntoIterator<Item = &'a Option<Step>>) -> Value {
    Value::Array(
        steps
            .into_iter()
            .map(|step| step.as_ref().map_or(Value::Null, Step::to_value))
            .collect(),
    )
}

/// A block, its module written as `module` (a stand-in writes the module
/// it stands for).
pub(crate) fn block(block: &Block, module: &str) -> Value {
    let mut fields = vec![("id", id(block.id)), ("module", Value::from(module))];
    if block.bypass {
        fields.push(("bypass", Value::Bool(true)));
    }
    if block.trails {
        fields.push(("trails", Value::Bool(true)));
    }
    if let Some(key) = block.key {
        fields.push(("key", id(key)));
    }
    object(fields)
}

/// A voice chain, each block written by `block`.
pub(crate) fn voice(voice: &Voice, block: impl Fn(&Block) -> Value) -> Value {
    let mut fields = vec![
        ("channel", int(voice.channel as u32)),
        ("instrument", block(&voice.instrument)),
        (
            "effects",
            Value::Array(voice.effects.iter().map(&block).collect()),
        ),
    ];
    if let Some(group) = voice.group {
        fields.push(("group", id(group)));
    }
    object(fields)
}

/// What names a track and its machine, in saved order; the song adds
/// length, patterns, automation and colour after it.
pub(crate) fn track_head(track: &Track) -> Vec<(&'static str, Value)> {
    let mut machine = machine(&track.kind).into_iter();
    let kind = machine.next().expect("a machine starts with its kind");
    let ids = [("id", id(track.seq)), ("instrument", id(track.target))];
    let mut fields = vec![kind, ("name", Value::from(track.name.as_str()))];
    // Saved order: a drum's note comes before the IDs, a scale after them.
    match track.kind {
        TrackKind::Drum { .. } => {
            fields.extend(machine);
            fields.extend(ids);
        }
        TrackKind::Melodic { .. } => {
            fields.extend(ids);
            fields.extend(machine);
        }
    }
    fields
}

/// A track's machine: its kind and what that kind needs.
pub(crate) fn machine(kind: &TrackKind) -> Vec<(&'static str, Value)> {
    match kind {
        TrackKind::Drum { note } => vec![("kind", Value::from("drum")), ("note", int(*note))],
        TrackKind::Melodic { root, rows, gate } => vec![
            ("kind", Value::from("melodic")),
            ("root", Value::Number(*root)),
            (
                "rows",
                Value::Array(rows.iter().map(|&row| Value::Number(row)).collect()),
            ),
            ("gate", Value::Number(*gate)),
        ],
    }
}

/// Arrangement rows.
pub(crate) fn arrangement(rows: &[ArrangementRow]) -> Value {
    Value::Array(
        rows.iter()
            .map(|row| {
                let mut fields = vec![("pattern", int(row.pattern)), ("bars", int(row.bars))];
                if !row.lanes.is_empty() {
                    fields.push((
                        "lanes",
                        Value::Object(
                            row.lanes
                                .iter()
                                .map(|(track, pattern)| (track.to_string(), int(*pattern)))
                                .collect(),
                        ),
                    ));
                }
                object(fields)
            })
            .collect(),
    )
}

/// A param map, `block ID → param ID → value`.
pub(crate) fn params(map: &BTreeMap<BlockId, BTreeMap<String, f64>>) -> Value {
    Value::Object(
        map.iter()
            .map(|(block, inner)| {
                let inner = inner
                    .iter()
                    .map(|(id, value)| (id.clone(), Value::Number(*value)))
                    .collect();
                (block.to_string(), Value::Object(inner))
            })
            .collect(),
    )
}

/// A sample reference's own fields.
pub(crate) fn sample(sample: &SampleRef) -> Vec<(&'static str, Value)> {
    vec![
        ("hash", Value::from(sample.hash.as_str())),
        ("name", Value::from(sample.name.as_str())),
        ("bytes", Value::Number(sample.bytes as f64)),
    ]
}
