//! JSON writers shared by the project file and commands, so a step, block
//! or track has one written form wherever it appears. Key order is the saved
//! order: a fixed, readable order, not a sorted one.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_sdk::Signature;

use crate::automation;
use crate::key::KeySource;
use crate::project::{
    Knob, Pattern, Region, Row, SampleRef, Sequence, Song, Sound, Step, SwingGrid, Track,
    TrackKind, Turned,
};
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

/// What a pedal with a key follows.
pub(crate) fn key(key: KeySource) -> Value {
    object(vec![match key {
        KeySource::Notes(track) => ("notes", id(track)),
        KeySource::Sound(track) => ("sound", id(track)),
        KeySource::Return(send) => ("return", int(send as u32)),
    }])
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
        fields.push(("key", self::key(key)));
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

/// A sound's own fields. A piece says only what differs from all of its
/// recording as it was recorded.
pub(crate) fn sound(sound: &Sound) -> Vec<(&'static str, Value)> {
    let region = |region: &Region| {
        let mut fields = Vec::new();
        fields.extend(region.pad.map(|pad| ("pad", int(pad))));
        fields.push(("recording", int(region.recording)));
        fields.extend((region.start != 0).then(|| ("start", int(region.start))));
        fields.extend(region.end.map(|end| ("end", int(end))));
        fields.extend((region.tune != 0.0).then_some(("tune", Value::Number(region.tune))));
        fields.extend((region.gain != 1.0).then_some(("gain", Value::Number(region.gain))));
        object(fields)
    };
    vec![
        ("name", Value::from(sound.name.as_str())),
        (
            "regions",
            Value::Array(sound.regions.iter().map(region).collect()),
        ),
    ]
}

/// What names a track and its machine, in saved order; the project adds
/// colour after it.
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
        TrackKind::Melodic { .. } | TrackKind::Kit => {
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
        TrackKind::Kit => vec![("kind", Value::from("kit"))],
    }
}

/// A time signature, as `3/4`.
pub(crate) fn signature(signature: Signature) -> Value {
    Value::String(signature.to_string())
}

/// Song rows.
pub(crate) fn rows(rows: &[Row]) -> Value {
    Value::Array(
        rows.iter()
            .map(|row| {
                let mut fields = vec![("pattern", int(row.pattern.0)), ("bars", int(row.bars))];
                fields.extend((row.signature).map(|s| ("signature", signature(s))));
                if !row.tracks.is_empty() {
                    let own = row.tracks.iter().map(|(t, p)| (t.to_string(), int(p.0)));
                    fields.push(("tracks", Value::Object(own.collect())));
                }
                if !row.curves.is_empty() {
                    fields.push(("curves", automation::curves_value(&row.curves)));
                }
                object(fields)
            })
            .collect(),
    )
}

/// A song.
pub(crate) fn song(song: &Song) -> Value {
    let mut fields = vec![
        ("id", int(song.id.0)),
        ("name", Value::from(song.name.as_str())),
        ("tempo", Value::Number(song.tempo)),
        ("swing", Value::Number(song.swing)),
    ];
    if song.grid != SwingGrid::default() {
        fields.push(("swingGrid", int(song.grid.note())));
    }
    if song.signature != Signature::COMMON {
        fields.push(("signature", signature(song.signature)));
    }
    fields.extend(song.scale.map(|scale| ("scale", scale.to_value())));
    fields.extend(song.tuning.as_ref().map(|t| ("tuning", t.to_value())));
    fields.push(("rows", rows(&song.rows)));
    object(fields)
}

/// A sequence's own fields: length and the steps worth saving.
pub(crate) fn sequence(sequence: &Sequence) -> Vec<(&'static str, Value)> {
    let s = sequence;
    let mut fields = vec![
        ("length", int(s.length)),
        (
            "steps",
            steps(s.steps.iter().take(s.steps.stored_len(s.length))),
        ),
    ];
    if !s.dice.is_empty() {
        fields.push(("dice", s.dice.to_value()));
    }
    fields
}

/// A pattern: only the sequences that differ from a new one, by track ID.
pub(crate) fn pattern(pattern: &Pattern) -> Value {
    let tracks = pattern
        .tracks
        .iter()
        .filter(|(_, s)| !s.is_default())
        .map(|(&track, s)| {
            let mut fields = vec![("track", id(track))];
            fields.extend(sequence(s));
            object(fields)
        })
        .collect();
    let mut fields = vec![
        ("id", int(pattern.id.0)),
        ("name", Value::from(pattern.name.as_str())),
        ("tracks", Value::Array(tracks)),
    ];
    if !pattern.curves.is_empty() {
        fields.push(("curves", automation::curves_value(&pattern.curves)));
    }
    object(fields)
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

/// Which knob of MIDI gear it is.
pub(crate) fn knob(knob: Knob) -> Vec<(&'static str, Value)> {
    vec![
        ("channel", int(u32::from(knob.channel))),
        ("controller", int(u32::from(knob.controller))),
    ]
}

/// What a knob turns.
pub(crate) fn turned(to: &Turned) -> Vec<(&'static str, Value)> {
    let block = to.block.map(|block| ("block", id(block)));
    let param = ("param", Value::from(to.param.as_str()));
    block.into_iter().chain([param]).collect()
}

/// A sample reference's own fields.
pub(crate) fn sample(sample: &SampleRef) -> Vec<(&'static str, Value)> {
    vec![
        ("hash", Value::from(sample.hash.as_str())),
        ("name", Value::from(sample.name.as_str())),
        ("bytes", Value::Number(sample.bytes as f64)),
    ]
}
