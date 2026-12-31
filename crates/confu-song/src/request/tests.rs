use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use confu_json::Value;

use crate::error::ProjectError;
use crate::{Command, PatternId, StepEdit};

fn decode(text: &str) -> Result<Command, ProjectError> {
    Command::from_value(&confu_json::parse(text).unwrap())
}

/// `value` with `stray: 1` added to the object at `path` (dotted keys
/// and array indices).
pub(crate) fn with_stray_key(mut value: Value, path: &str) -> Value {
    let mut segments: Vec<&str> = path.split('.').collect();
    let stray = segments.pop().unwrap();
    let mut at = &mut value;
    for segment in segments {
        at = match at {
            Value::Object(fields) => &mut fields.iter_mut().find(|(k, _)| k == segment).unwrap().1,
            Value::Array(items) => &mut items[segment.parse::<usize>().unwrap()],
            _ => panic!("no `{segment}` in {path}"),
        };
    }
    let Value::Object(fields) = at else {
        panic!("{path} is not in an object")
    };
    fields.push((stray.into(), Value::Number(1.0)));
    value
}

/// C4: a command holding a key its decoder never reads is refused and
/// the error names that key, at any depth: a misspelt or misplaced
/// field is an error, never an edit that silently does less.
#[test]
fn pattern_c4_a_command_refuses_keys_no_decoder_reads() {
    let step = r#""type":"editStep","track":0,"pattern":0,"step":0"#;
    let cases: [(String, &str); 9] = [
        (r#"{"type":"setTempo","song":0,"tempo":120}"#.into(), "ramp"),
        (
            format!(r#"{{{step},"edit":{{"velocity":0.5}}}}"#),
            "edit.note",
        ),
        (
            format!(r#"{{{step},"edit":{{"lock":"cutoff","value":0.5}}}}"#),
            "edit.bar",
        ),
        (
            r#"{"type":"insertBlock","index":0,"chain":{"kind":"master"},
                "block":{"id":40,"module":"confu.overdrive"}}"#
                .into(),
            "chain.instrument",
        ),
        (
            r#"{"type":"insertBlock","index":0,"chain":{"kind":"master"},
                "block":{"id":40,"module":"confu.overdrive"}}"#
                .into(),
            "block.preset",
        ),
        (
            r#"{"type":"batch","commands":[{"type":"setSwing","song":0,"swing":0.1},
                {"type":"batch","commands":[{"type":"setSwing","song":0,"swing":0}]}]}"#
                .into(),
            "commands.1.commands.0.ramp",
        ),
        (
            r#"{"type":"addModulator","modulator":{
                "id":40,"module":"confu.lfo","track":0,"shape":[[0,1,0]]}}"#
                .into(),
            "modulator.sync",
        ),
        (
            r#"{"type":"setCurve","block":8,"param":"cutoff","over":{"pattern":0},"points":[[0,900]]}"#
                .into(),
            "lanes",
        ),
        (
            r#"{"type":"setRows","song":0,"rows":[{"pattern":0,"bars":4}]}"#.into(),
            "rows.0.lanes",
        ),
    ];
    for (text, path) in cases {
        let clean = confu_json::parse(&text).unwrap();
        assert!(Command::from_value(&clean).is_ok(), "{text}");
        assert_eq!(
            Command::from_value(&with_stray_key(clean, path)),
            Err(ProjectError::Schema {
                path: path.into(),
                message: "unexpected key".into()
            }),
        );
    }
}

/// One command of every type and every step edit, each in the form the
/// writer gives: key order included. The fuzzers seed from them too.
pub(crate) fn samples() -> impl Iterator<Item = &'static str> {
    include_str!("../../../../tests/protocol/commands.jsonl").lines()
}

/// D1: the writer writes what the decoder reads. Each sample decodes,
/// and writes back to the same JSON, key order included.
#[test]
fn pattern_d1_every_command_round_trips() {
    for text in samples() {
        let value = confu_json::parse(text).unwrap();
        let command = Command::from_value(&value).unwrap_or_else(|e| panic!("{text}: {e:?}"));
        assert_eq!(command.to_value().to_string(), text);
    }
}

/// The group step is a direction, not a distance.
#[test]
fn a_group_moves_one_place() {
    for step in ["0", "2", "0.5", "-1.5"] {
        assert!(
            decode(&format!(
                r#"{{"type":"moveGroup","group":50,"step":{step}}}"#
            ))
            .is_err()
        );
    }
}

/// C4: `null` reads as an absent optional key, except where the
/// decoder takes it as a value: clearing a step length or a lock.
#[test]
fn pattern_c4_null_is_absent_unless_it_is_the_value() {
    let edit = |edit: &str| {
        decode(&format!(
            r#"{{"type":"editStep","track":0,"pattern":0,"step":0,"edit":{edit}}}"#
        ))
        .map(|command| match command {
            Command::EditStep { edit, .. } => edit,
            other => panic!("{other:?}"),
        })
    };
    assert_eq!(edit(r#"{"length":null}"#), Ok(StepEdit::Length(None)));
    assert_eq!(edit(r#"{"length":2}"#), Ok(StepEdit::Length(Some(2.0))));
    assert_eq!(
        edit(r#"{"lock":"cutoff","value":null}"#),
        Ok(StepEdit::Lock(String::from("cutoff"), None))
    );
    assert_eq!(edit(r#"{"reset":true}"#), Ok(StepEdit::Reset));
    assert!(edit(r#"{"reset":false}"#).is_err());
    assert!(edit("{}").is_err());
    assert_eq!(
        decode(r#"{"type":"setTrackColour","track":0,"colour":null}"#),
        Ok(Command::SetTrackColour {
            track: 0,
            colour: None
        })
    );
    assert_eq!(
        decode(r#"{"type":"addPattern","pattern":1,"name":"B","copy":null,"at":1}"#),
        Ok(Command::AddPattern {
            pattern: PatternId(1),
            name: String::from("B"),
            copy: None,
            at: 1
        })
    );
}
