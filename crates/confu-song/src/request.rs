//! JSON commands shared by browser and native document hosts.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;

use confu_json::Value;

use crate::song::{BARS, Reader, registered};
use crate::{
    Chain, Command, MAX_BLOCKS, PATTERNS, SCENES, STEPS, Scene, SongError, StepEdit, TopologyEdit,
};

impl Command {
    /// Decode a JSON command, refusing any key it does not read.
    /// Document-specific validation happens on apply. The schema uses
    /// stable numeric block and track IDs throughout.
    pub fn from_value(value: &Value) -> Result<Self, SongError> {
        Reader::strict(value, |r| read(r, 0))
    }
}

fn read(r: &Reader<'_>, depth: usize) -> Result<Command, SongError> {
    let kind = r.field("type")?;
    let id = |field| r.field(field)?.block_id();
    let track = || id("track");
    let pattern = || Ok(r.field("pattern")?.index(PATTERNS)? as usize);
    let index = || Ok(r.field("index")?.integer_in(0, MAX_BLOCKS as u32)? as usize);
    let chain = || {
        let r = r.field("chain")?;
        match r.field("kind")?.string()? {
            "voice" => Ok(Chain::Voice(r.field("instrument")?.block_id()?)),
            "master" => Ok(Chain::Master),
            "group" => Ok(Chain::Group(r.field("group")?.block_id()?)),
            "return" => Ok(Chain::Return(
                r.field("send")?.index(crate::MAX_RETURNS)? as usize
            )),
            _ => Err(r.error("expected a voice, group, return or master chain")),
        }
    };
    let topology = |edit| Ok(Command::Topology(edit));
    match kind.string()? {
        "setSample" => Ok(Command::SetSample {
            block: id("block")?,
            sample: r
                .field("sample")?
                .non_null()
                .map(|v| v.sample_ref())
                .transpose()?,
        }),
        "setTempo" => Ok(Command::SetTempo(r.field("value")?.number()?)),
        "setSwing" => Ok(Command::SetSwing(r.field("value")?.number()?)),
        "setTrackName" => Ok(Command::SetTrackName {
            track: track()?,
            name: r.field("name")?.string()?.to_owned(),
        }),
        "setTrackColour" => Ok(Command::SetTrackColour {
            track: track()?,
            colour: r
                .optional("colour")
                .map(|c| c.string().map(str::to_owned))
                .transpose()?,
        }),
        "setParam" => Ok(Command::SetParam {
            block: id("block")?,
            id: r.field("param")?.string()?.to_owned(),
            value: r
                .field("value")?
                .non_null()
                .map(|v| v.number())
                .transpose()?,
        }),
        "setStep" => Ok(Command::SetStep {
            track: track()?,
            pattern: pattern()?,
            step: r.field("step")?.index(STEPS)? as usize,
            value: r.field("value")?.non_null().map(|s| s.step()).transpose()?,
        }),
        "moveNote" => Ok(Command::MoveNote {
            track: track()?,
            pattern: pattern()?,
            from: r.field("from")?.index(STEPS)? as usize,
            to: r.field("to")?.index(STEPS)? as usize,
            note: r.field("note")?.semitones()?,
        }),
        "setPattern" => Ok(Command::SetPattern {
            track: track()?,
            pattern: pattern()?,
            steps: Box::new(r.field("steps")?.pattern(None)?),
        }),
        "editStep" => {
            let e = r.field("edit")?;
            // The one key present names the edit; `null` is a value here
            // (it clears a length or a lock), not an absent key.
            const EDITS: [&str; 13] = [
                "reset",
                "velocity",
                "note",
                "played",
                "micro",
                "chance",
                "condition",
                "ratchet",
                "length",
                "accent",
                "chord",
                "pitch",
                "lock",
            ];
            let Some(kind) = EDITS.into_iter().find(|key| e.value.get(key).is_some()) else {
                return Err(e.error("unknown step edit"));
            };
            let v = e.field(kind)?;
            let chord = |v: &Reader<'_>| {
                v.items()?
                    .iter()
                    .map(|n| n.semitones())
                    .collect::<Result<_, _>>()
            };
            let edit = match kind {
                "reset" if v.boolean()? => StepEdit::Reset,
                "reset" => return Err(v.error("expected true")),
                "velocity" => StepEdit::Velocity(v.number()?),
                "note" => StepEdit::Note(v.semitones()?),
                "played" => StepEdit::Played {
                    note: v.field("note")?.semitones()?,
                    chord: chord(&v.field("chord")?)?,
                    velocity: v.field("velocity")?.number()?,
                },
                "micro" => StepEdit::Micro(v.number()?),
                "chance" => StepEdit::Chance(v.number()?),
                "condition" => StepEdit::Condition(v.integer_in(0, 99)?),
                "ratchet" => StepEdit::Ratchet(v.integer_in(0, 99)?),
                "length" => StepEdit::Length(v.non_null().map(|v| v.number()).transpose()?),
                "accent" => StepEdit::Accent(v.boolean()?),
                "chord" => StepEdit::Chord(chord(&v)?),
                "pitch" => StepEdit::Pitch(v.number()?),
                _ => StepEdit::Lock(
                    v.string()?.to_owned(),
                    e.field("value")?
                        .non_null()
                        .map(|v| v.number())
                        .transpose()?,
                ),
            };
            Ok(Command::EditStep {
                track: track()?,
                pattern: pattern()?,
                step: r.field("step")?.index(STEPS)? as usize,
                edit,
            })
        }
        "setBar" => Ok(Command::SetBar {
            track: track()?,
            pattern: pattern()?,
            bar: r.field("bar")?.index(BARS)? as usize,
            steps: Box::new(r.field("steps")?.bar(None)?),
        }),
        "setLength" => Ok(Command::SetLength {
            track: track()?,
            length: r.field("length")?.integer_in(1, STEPS as u32)?,
        }),
        "setAutomation" => {
            let field = r.field("automation")?;
            let automation = crate::Automation::read(&field)?;
            Ok(Command::SetAutomation {
                track: track()?,
                automation: Box::new(automation),
            })
        }
        "setArrangement" => Ok(Command::SetArrangement(r.field("rows")?.arrangement()?)),
        "setScene" => Ok(Command::SetScene {
            index: r.field("index")?.index(SCENES)? as usize,
            scene: Box::new(Scene {
                params: r.field("params")?.params(|_, _, _| Ok(()))?,
            }),
        }),
        "insertBlock" => topology(TopologyEdit::InsertBlock {
            chain: chain()?,
            index: index()?,
            block: r.field("block")?.block()?,
        }),
        "removeBlock" => topology(TopologyEdit::RemoveBlock(id("block")?)),
        "addReturn" => topology(TopologyEdit::AddReturn {
            send: r.field("send")?.index(crate::MAX_RETURNS)? as usize,
            block: r.field("block")?.block()?,
        }),
        "removeReturn" => topology(TopologyEdit::RemoveReturn(
            r.field("send")?.index(crate::MAX_RETURNS)? as usize,
        )),
        "setBypass" => topology(TopologyEdit::SetBypass {
            block: id("block")?,
            bypass: r.field("bypass")?.boolean()?,
        }),
        "setTrails" => topology(TopologyEdit::SetTrails {
            block: id("block")?,
            trails: r.field("trails")?.boolean()?,
        }),
        "setKey" => topology(TopologyEdit::SetKey {
            block: id("block")?,
            key: r
                .field("key")?
                .non_null()
                .map(|k| k.block_id())
                .transpose()?,
        }),
        "moveBlock" => topology(TopologyEdit::MoveBlock {
            block: id("block")?,
            chain: chain()?,
            index: index()?,
        }),
        "replaceInstrument" => {
            let module = r.field("module")?;
            let d =
                registered(module.string()?).ok_or_else(|| module.error("unknown module type"))?;
            topology(TopologyEdit::ReplaceInstrument {
                block: id("block")?,
                module: d.id,
            })
        }
        "replaceTrackMachine" => topology(TopologyEdit::ReplaceTrackMachine {
            track: track()?,
            kind: r.field("machine")?.track_kind()?,
        }),
        "insertTrack" => topology(TopologyEdit::InsertTrack {
            index: index()?,
            track: Box::new(r.field("track")?.empty_track()?),
            voice: r.optional("voice").map(|v| v.voice()).transpose()?,
        }),
        "moveTrack" => topology(TopologyEdit::MoveTrack {
            track: track()?,
            index: index()?,
        }),
        "removeTrack" => topology(TopologyEdit::RemoveTrack(track()?)),
        "removeVoice" => topology(TopologyEdit::RemoveVoice(id("instrument")?)),
        "splitTrack" => topology(TopologyEdit::SplitTrack {
            track: track()?,
            instrument: id("instrument")?,
            channel: r.field("channel")?.index(confu_modules::mixer::CHANNELS)? as usize,
        }),
        "groupTracks" => topology(TopologyEdit::GroupTracks {
            tracks: r
                .field("tracks")?
                .items()?
                .iter()
                .map(|t| t.block_id())
                .collect::<Result<_, _>>()?,
            strip: id("strip")?,
            name: r.field("name")?.string()?.to_owned(),
        }),
        "ungroup" => topology(TopologyEdit::Ungroup(id("group")?)),
        "setTrackGroup" => topology(TopologyEdit::SetTrackGroup {
            track: track()?,
            group: r
                .field("group")?
                .non_null()
                .map(|g| g.block_id())
                .transpose()?,
        }),
        "moveGroup" => topology(TopologyEdit::MoveGroup {
            group: id("group")?,
            step: r.field("step")?.number()? as i32,
        }),
        "resizeGroup" => topology(TopologyEdit::ResizeGroup {
            group: id("group")?,
            grow: r.field("grow")?.boolean()?,
        }),
        "renameGroup" => topology(TopologyEdit::RenameGroup {
            group: id("group")?,
            name: r.field("name")?.string()?.to_owned(),
        }),
        "batch" if depth < 8 => Ok(Command::Batch(
            r.field("commands")?
                .items()?
                .iter()
                .map(|r| read(r, depth + 1))
                .collect::<Result<_, _>>()?,
        )),
        "batch" => Err(r.error("batch commands nested too deeply")),
        _ => Err(kind.error("unknown command type")),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::*;
    use crate::error::SongError;

    fn decode(text: &str) -> Result<Command, SongError> {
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
                Value::Object(fields) => {
                    &mut fields.iter_mut().find(|(k, _)| k == segment).unwrap().1
                }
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
        let cases: [(String, &str); 7] = [
            (r#"{"type":"setTempo","value":120}"#.into(), "ramp"),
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
                r#"{"type":"batch","commands":[{"type":"setSwing","value":0.1},
                    {"type":"batch","commands":[{"type":"setSwing","value":0}]}]}"#
                    .into(),
                "commands.1.commands.0.ramp",
            ),
            (
                r#"{"type":"setAutomation","track":0,"automation":{"lfos":[{
                    "param":"cutoff","rate":1,"depth":0.5,"shape":[]}]}}"#
                    .into(),
                "automation.lfos.0.sync",
            ),
        ];
        for (text, path) in cases {
            let clean = confu_json::parse(&text).unwrap();
            assert!(Command::from_value(&clean).is_ok(), "{text}");
            assert_eq!(
                Command::from_value(&with_stray_key(clean, path)),
                Err(SongError::Schema {
                    path: path.into(),
                    message: "unexpected key".into()
                }),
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
            decode(r#"{"type":"setAutomation","track":0,"automation":{"lanes":null,"lfos":[]}}"#),
            Ok(Command::SetAutomation {
                track: 0,
                automation: Box::default()
            })
        );
    }
}
