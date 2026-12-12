//! JSON commands shared by browser and native document hosts.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;

use crate::automation;
use crate::project::{BARS, Reader, registered};
use crate::registry;
use crate::write::{self, id, int, object};
use crate::{
    Block, Chain, Command, MAX_BLOCKS, MAX_PATTERNS, MAX_SONGS, PatternId, ProjectError, SCENES,
    STEPS, Scene, SongId, StepEdit, TopologyEdit,
};

impl Command {
    /// Decode a JSON command: it must match its [`registry`] entry, and
    /// the decoder must read every key. What depends on the project (IDs that
    /// exist, a param's range) is checked on apply. The schema uses stable
    /// numeric block and track IDs throughout.
    pub fn from_value(value: &Value) -> Result<Self, ProjectError> {
        registry::check(value)?;
        Reader::strict(value, read)
    }

    /// The command as JSON, in the form [`Command::from_value`] reads:
    /// decoding it gives this command back. History's internal song
    /// restore is written as `restoreProject`, which no client may send.
    pub fn to_value(&self) -> Value {
        let (kind, fields) = fields(self);
        let mut all = vec![("type", Value::from(kind))];
        all.extend(fields);
        object(all)
    }

    /// The command's type name, as [`Command::to_value`] writes it.
    pub fn name(&self) -> &'static str {
        match self {
            // Cheap for the one command whose fields are a whole project.
            Command::RestoreProject(_) => "restoreProject",
            other => fields(other).0,
        }
    }
}

/// A command's type name and its fields, in written order.
fn fields(command: &Command) -> (&'static str, Vec<(&'static str, Value)>) {
    let num = Value::Number;
    let index = |i: usize| int(i as u32);
    let nullable = |value: Option<Value>| value.unwrap_or(Value::Null);
    let pattern = |p: PatternId| int(p.0);
    let song = |s: SongId| int(s.0);
    let step = |track, p, step| {
        vec![
            ("track", id(track)),
            ("pattern", pattern(p)),
            ("step", index(step)),
        ]
    };
    match command {
        Command::SetSample { block, sample } => (
            "setSample",
            vec![
                ("block", id(*block)),
                (
                    "sample",
                    nullable(sample.as_ref().map(|s| object(write::sample(s)))),
                ),
            ],
        ),
        Command::SetTempo { song: s, tempo } => {
            ("setTempo", vec![("song", song(*s)), ("tempo", num(*tempo))])
        }
        Command::SetSwing { song: s, swing } => {
            ("setSwing", vec![("song", song(*s)), ("swing", num(*swing))])
        }
        Command::SetTrackName { track, name } => (
            "setTrackName",
            vec![("track", id(*track)), ("name", Value::from(name.as_str()))],
        ),
        Command::SetTrackColour { track, colour } => (
            "setTrackColour",
            vec![
                ("track", id(*track)),
                ("colour", nullable(colour.as_deref().map(Value::from))),
            ],
        ),
        Command::SetTrackMidiChannel { track, channel } => (
            "setTrackMidiChannel",
            vec![
                ("track", id(*track)),
                ("channel", nullable(channel.map(int))),
            ],
        ),
        Command::SetTrackInput { track, input } => (
            "setTrackInput",
            vec![
                ("track", id(*track)),
                ("input", nullable(input.map(|i| i.to_value()))),
            ],
        ),
        Command::SetParam {
            block,
            id: param,
            value,
        } => (
            "setParam",
            vec![
                ("block", id(*block)),
                ("param", Value::from(param.as_str())),
                ("value", nullable(value.map(num))),
            ],
        ),
        Command::SetStep {
            track,
            pattern,
            step: at,
            value,
        } => {
            let mut fields = step(*track, *pattern, *at);
            fields.push(("value", nullable(value.as_ref().map(crate::Step::to_value))));
            ("setStep", fields)
        }
        Command::MoveNote {
            track,
            pattern: p,
            from,
            to,
            note,
        } => (
            "moveNote",
            vec![
                ("track", id(*track)),
                ("pattern", pattern(*p)),
                ("from", index(*from)),
                ("to", index(*to)),
                ("note", int(*note)),
            ],
        ),
        Command::EditStep {
            track,
            pattern,
            step: at,
            edit,
        } => {
            let mut fields = step(*track, *pattern, *at);
            fields.push(("edit", edit_value(edit)));
            ("editStep", fields)
        }
        Command::SetSteps {
            track,
            pattern: p,
            steps,
        } => (
            "setSteps",
            vec![
                ("track", id(*track)),
                ("pattern", pattern(*p)),
                (
                    "steps",
                    write::steps(steps.iter().take(steps.stored_len(1))),
                ),
            ],
        ),
        Command::SetBar {
            track,
            pattern: p,
            bar,
            steps,
        } => (
            "setBar",
            vec![
                ("track", id(*track)),
                ("pattern", pattern(*p)),
                ("bar", index(*bar)),
                ("steps", write::steps(steps.iter())),
            ],
        ),
        Command::SetLength {
            track,
            pattern: p,
            length,
        } => (
            "setLength",
            vec![
                ("track", id(*track)),
                ("pattern", pattern(*p)),
                ("length", int(*length)),
            ],
        ),
        Command::SetLanes {
            track,
            pattern: p,
            lanes,
        } => (
            "setLanes",
            vec![
                ("track", id(*track)),
                ("pattern", pattern(*p)),
                ("lanes", automation::lanes_value(lanes)),
            ],
        ),
        Command::SetLfos { track, lfos } => (
            "setLfos",
            vec![
                ("track", id(*track)),
                ("lfos", automation::lfos_value(lfos)),
            ],
        ),
        Command::SetRows { song: s, rows } => (
            "setRows",
            vec![("song", song(*s)), ("rows", write::rows(rows))],
        ),
        Command::AddPattern {
            pattern: p,
            name,
            copy,
            at,
        } => {
            let mut fields = vec![
                ("pattern", pattern(*p)),
                ("name", Value::from(name.as_str())),
            ];
            fields.extend(copy.map(|c| ("copy", pattern(c))));
            fields.push(("at", index(*at)));
            ("addPattern", fields)
        }
        Command::RemovePattern(p) => ("removePattern", vec![("pattern", pattern(*p))]),
        Command::RenamePattern { pattern: p, name } => (
            "renamePattern",
            vec![
                ("pattern", pattern(*p)),
                ("name", Value::from(name.as_str())),
            ],
        ),
        Command::MovePattern { pattern: p, at } => (
            "movePattern",
            vec![("pattern", pattern(*p)), ("at", index(*at))],
        ),
        Command::AddSong {
            song: s,
            name,
            copy,
            at,
        } => {
            let mut fields = vec![("song", song(*s)), ("name", Value::from(name.as_str()))];
            fields.extend(copy.map(|c| ("copy", song(c))));
            fields.push(("at", index(*at)));
            ("addSong", fields)
        }
        Command::RemoveSong(s) => ("removeSong", vec![("song", song(*s))]),
        Command::RenameSong { song: s, name } => (
            "renameSong",
            vec![("song", song(*s)), ("name", Value::from(name.as_str()))],
        ),
        Command::MoveSong { song: s, at } => {
            ("moveSong", vec![("song", song(*s)), ("at", index(*at))])
        }
        Command::SetScene { index: at, scene } => (
            "setScene",
            vec![
                ("index", index(*at)),
                ("params", write::params(&scene.params)),
            ],
        ),
        Command::Topology(edit) => topology_fields(edit),
        Command::RestoreProject(project) => {
            ("restoreProject", vec![("project", project.to_value())])
        }
        Command::Batch(commands) => (
            "batch",
            vec![(
                "commands",
                Value::Array(commands.iter().map(Command::to_value).collect()),
            )],
        ),
    }
}

/// A step edit: one key names it.
fn edit_value(edit: &StepEdit) -> Value {
    let num = Value::Number;
    let notes = |notes: &[i32]| Value::Array(notes.iter().map(|&n| int(n)).collect());
    let fields = match edit {
        StepEdit::Reset => vec![("reset", Value::Bool(true))],
        StepEdit::Velocity(v) => vec![("velocity", num(*v))],
        StepEdit::Note(n) => vec![("note", int(*n))],
        StepEdit::Played {
            note,
            chord,
            velocity,
        } => vec![(
            "played",
            object(vec![
                ("note", int(*note)),
                ("chord", notes(chord)),
                ("velocity", num(*velocity)),
            ]),
        )],
        StepEdit::Micro(v) => vec![("micro", num(*v))],
        StepEdit::Chance(v) => vec![("chance", num(*v))],
        StepEdit::Condition(code) => vec![("condition", int(*code))],
        StepEdit::Ratchet(hits) => vec![("ratchet", int(*hits))],
        StepEdit::Length(length) => vec![("length", length.map_or(Value::Null, num))],
        StepEdit::Accent(on) => vec![("accent", Value::Bool(*on))],
        StepEdit::Chord(chord) => vec![("chord", notes(chord))],
        StepEdit::Pitch(semitones) => vec![("pitch", num(*semitones))],
        StepEdit::Lock(param, value) => vec![
            ("lock", Value::from(param.as_str())),
            ("value", value.map_or(Value::Null, num)),
        ],
    };
    object(fields)
}

/// A chain address.
fn chain_value(chain: &Chain) -> Value {
    object(match *chain {
        Chain::Voice(instrument) => vec![
            ("kind", Value::from("voice")),
            ("instrument", id(instrument)),
        ],
        Chain::Master => vec![("kind", Value::from("master"))],
        Chain::Group(group) => vec![("kind", Value::from("group")), ("group", id(group))],
        Chain::Return(send) => vec![("kind", Value::from("return")), ("send", int(send as u32))],
    })
}

/// A topology edit's type name and its fields.
fn topology_fields(edit: &TopologyEdit) -> (&'static str, Vec<(&'static str, Value)>) {
    let block = |block: &Block| write::block(block, block.module);
    let nullable = |value: Option<u32>| value.map_or(Value::Null, id);
    let at = |i: usize| int(i as u32);
    match edit {
        TopologyEdit::InsertBlock {
            chain,
            index,
            block: b,
        } => (
            "insertBlock",
            vec![
                ("chain", chain_value(chain)),
                ("index", at(*index)),
                ("block", block(b)),
            ],
        ),
        TopologyEdit::RemoveBlock(b) => ("removeBlock", vec![("block", id(*b))]),
        TopologyEdit::AddReturn { send, block: b } => {
            ("addReturn", vec![("send", at(*send)), ("block", block(b))])
        }
        TopologyEdit::RemoveReturn(send) => ("removeReturn", vec![("send", at(*send))]),
        TopologyEdit::SetBypass { block: b, bypass } => (
            "setBypass",
            vec![("block", id(*b)), ("bypass", Value::Bool(*bypass))],
        ),
        TopologyEdit::SetTrails { block: b, trails } => (
            "setTrails",
            vec![("block", id(*b)), ("trails", Value::Bool(*trails))],
        ),
        TopologyEdit::SetKey { block: b, key } => {
            ("setKey", vec![("block", id(*b)), ("key", nullable(*key))])
        }
        TopologyEdit::MoveBlock {
            block: b,
            chain,
            index,
        } => (
            "moveBlock",
            vec![
                ("block", id(*b)),
                ("chain", chain_value(chain)),
                ("index", at(*index)),
            ],
        ),
        TopologyEdit::ReplaceInstrument { block: b, module } => (
            "replaceInstrument",
            vec![("block", id(*b)), ("module", Value::from(*module))],
        ),
        TopologyEdit::ReplaceTrackMachine { track, kind } => (
            "replaceTrackMachine",
            vec![
                ("track", id(*track)),
                ("machine", object(write::machine(kind))),
            ],
        ),
        TopologyEdit::InsertTrack {
            index,
            track,
            voice,
        } => {
            let mut fields = vec![
                ("index", at(*index)),
                ("track", object(write::track_head(track))),
            ];
            if let Some(voice) = voice {
                fields.push(("voice", write::voice(voice, block)));
            }
            ("insertTrack", fields)
        }
        TopologyEdit::RemoveTrack(track) => ("removeTrack", vec![("track", id(*track))]),
        TopologyEdit::MoveTrack { track, index } => (
            "moveTrack",
            vec![("track", id(*track)), ("index", at(*index))],
        ),
        TopologyEdit::RemoveVoice(instrument) => {
            ("removeVoice", vec![("instrument", id(*instrument))])
        }
        TopologyEdit::SplitTrack {
            track,
            instrument,
            channel,
        } => (
            "splitTrack",
            vec![
                ("track", id(*track)),
                ("instrument", id(*instrument)),
                ("channel", at(*channel)),
            ],
        ),
        TopologyEdit::GroupTracks {
            tracks,
            strip,
            name,
        } => (
            "groupTracks",
            vec![
                (
                    "tracks",
                    Value::Array(tracks.iter().map(|&t| id(t)).collect()),
                ),
                ("strip", id(*strip)),
                ("name", Value::from(name.as_str())),
            ],
        ),
        TopologyEdit::Ungroup(group) => ("ungroup", vec![("group", id(*group))]),
        TopologyEdit::SetTrackGroup { track, group } => (
            "setTrackGroup",
            vec![("track", id(*track)), ("group", nullable(*group))],
        ),
        TopologyEdit::MoveGroup { group, step } => (
            "moveGroup",
            vec![("group", id(*group)), ("step", int(*step))],
        ),
        TopologyEdit::ResizeGroup { group, grow } => (
            "resizeGroup",
            vec![("group", id(*group)), ("grow", Value::Bool(*grow))],
        ),
        TopologyEdit::RenameGroup { group, name } => (
            "renameGroup",
            vec![("group", id(*group)), ("name", Value::from(name.as_str()))],
        ),
    }
}

fn read(r: &Reader<'_>) -> Result<Command, ProjectError> {
    let kind = r.field("type")?;
    let id = |field| r.field(field)?.block_id();
    let track = || id("track");
    let pattern = || Ok(PatternId(r.field("pattern")?.index(MAX_PATTERNS)?));
    let song = || Ok(SongId(r.field("song")?.index(MAX_SONGS)?));
    let name = || Ok(r.field("name")?.string()?.to_owned());
    let at = |len| Ok(r.field("at")?.index(len)? as usize);
    let copy = |len| r.optional("copy").map(|c| c.index(len)).transpose();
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
        "setTempo" => Ok(Command::SetTempo {
            song: song()?,
            tempo: r.field("tempo")?.number()?,
        }),
        "setSwing" => Ok(Command::SetSwing {
            song: song()?,
            swing: r.field("swing")?.number()?,
        }),
        "setTrackName" => Ok(Command::SetTrackName {
            track: track()?,
            name: r.field("name")?.string()?.to_owned(),
        }),
        "setTrackMidiChannel" => Ok(Command::SetTrackMidiChannel {
            track: track()?,
            channel: r
                .field("channel")?
                .non_null()
                .map(|c| c.midi_channel())
                .transpose()?,
        }),
        "setTrackInput" => Ok(Command::SetTrackInput {
            track: track()?,
            input: r
                .field("input")?
                .non_null()
                .map(|i| i.input())
                .transpose()?,
        }),
        "setTrackColour" => Ok(Command::SetTrackColour {
            track: track()?,
            colour: r
                .field("colour")?
                .non_null()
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
        "setSteps" => Ok(Command::SetSteps {
            track: track()?,
            pattern: pattern()?,
            steps: r.field("steps")?.steps(None)?,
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
            pattern: pattern()?,
            length: r.field("length")?.integer_in(1, STEPS as u32)?,
        }),
        "setLanes" => Ok(Command::SetLanes {
            track: track()?,
            pattern: pattern()?,
            lanes: automation::read_lanes(&r.field("lanes")?)?,
        }),
        "setLfos" => Ok(Command::SetLfos {
            track: track()?,
            lfos: automation::read_lfos(&r.field("lfos")?)?,
        }),
        "setRows" => Ok(Command::SetRows {
            song: song()?,
            rows: r.field("rows")?.rows(None)?,
        }),
        "addPattern" => Ok(Command::AddPattern {
            pattern: pattern()?,
            name: name()?,
            copy: copy(MAX_PATTERNS)?.map(PatternId),
            at: at(MAX_PATTERNS)?,
        }),
        "removePattern" => Ok(Command::RemovePattern(pattern()?)),
        "renamePattern" => Ok(Command::RenamePattern {
            pattern: pattern()?,
            name: name()?,
        }),
        "movePattern" => Ok(Command::MovePattern {
            pattern: pattern()?,
            at: at(MAX_PATTERNS)?,
        }),
        "addSong" => Ok(Command::AddSong {
            song: song()?,
            name: name()?,
            copy: copy(MAX_SONGS)?.map(SongId),
            at: at(MAX_SONGS)?,
        }),
        "removeSong" => Ok(Command::RemoveSong(song()?)),
        "renameSong" => Ok(Command::RenameSong {
            song: song()?,
            name: name()?,
        }),
        "moveSong" => Ok(Command::MoveSong {
            song: song()?,
            at: at(MAX_SONGS)?,
        }),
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
            step: {
                let step = r.field("step")?;
                match step.number()? {
                    -1.0 => -1,
                    1.0 => 1,
                    _ => return Err(step.error("expected -1 or 1")),
                }
            },
        }),
        "resizeGroup" => topology(TopologyEdit::ResizeGroup {
            group: id("group")?,
            grow: r.field("grow")?.boolean()?,
        }),
        "renameGroup" => topology(TopologyEdit::RenameGroup {
            group: id("group")?,
            name: r.field("name")?.string()?.to_owned(),
        }),
        "batch" => Ok(Command::Batch(
            r.field("commands")?
                .items()?
                .iter()
                .map(read)
                .collect::<Result<_, _>>()?,
        )),
        _ => Err(kind.error("unknown command type")),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use alloc::format;
    use alloc::string::{String, ToString};
    use alloc::vec::Vec;

    use super::*;
    use crate::error::ProjectError;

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
                r#"{"type":"setLfos","track":0,"lfos":[{
                    "param":"cutoff","rate":1,"depth":0.5,"shape":[[0,1,0]]}]}"#
                    .into(),
                "lfos.0.sync",
            ),
            (
                r#"{"type":"setLanes","track":0,"pattern":0,"lanes":[{
                    "param":"cutoff","points":[[0,1,0]]}]}"#
                    .into(),
                "lanes.0.shape",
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
    /// writer gives: key order included.
    pub(crate) const SAMPLES: &[&str] = &[
        r#"{"type":"setSample","block":3,"sample":{"hash":"0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a","name":"kick.wav","bytes":4116}}"#,
        r#"{"type":"setSample","block":3,"sample":null}"#,
        r#"{"type":"setTempo","song":1,"tempo":128.5}"#,
        r#"{"type":"setSwing","song":0,"swing":0.25}"#,
        r#"{"type":"setTrackName","track":0,"name":"Kick"}"#,
        r##"{"type":"setTrackColour","track":0,"colour":"#a1b2c3"}"##,
        r#"{"type":"setTrackColour","track":0,"colour":null}"#,
        r#"{"type":"setTrackMidiChannel","track":0,"channel":10}"#,
        r#"{"type":"setTrackMidiChannel","track":0,"channel":null}"#,
        r#"{"type":"setTrackInput","track":0,"input":[3]}"#,
        r#"{"type":"setTrackInput","track":0,"input":[1,2]}"#,
        r#"{"type":"setTrackInput","track":0,"input":null}"#,
        r#"{"type":"setParam","block":3,"param":"cutoff","value":0.5}"#,
        r#"{"type":"setParam","block":3,"param":"cutoff","value":null}"#,
        r#"{"type":"setStep","track":0,"pattern":1,"step":2,"value":{"velocity":0.8,"chance":0.5,"condition":21,"ratchet":2,"micro":-0.25,"locks":{"cutoff":0.3},"accent":true,"note":7,"length":1.5,"chord":[4,7]}}"#,
        r#"{"type":"setStep","track":0,"pattern":1,"step":2,"value":null}"#,
        r#"{"type":"moveNote","track":0,"pattern":1,"from":2,"to":5,"note":-3}"#,
        r#"{"type":"editStep","track":0,"pattern":0,"step":0,"edit":{"reset":true}}"#,
        r#"{"type":"editStep","track":0,"pattern":0,"step":0,"edit":{"velocity":0.5}}"#,
        r#"{"type":"editStep","track":0,"pattern":0,"step":0,"edit":{"note":12}}"#,
        r#"{"type":"editStep","track":0,"pattern":0,"step":0,"edit":{"played":{"note":0,"chord":[3,7],"velocity":0.9}}}"#,
        r#"{"type":"editStep","track":0,"pattern":0,"step":0,"edit":{"micro":0.125}}"#,
        r#"{"type":"editStep","track":0,"pattern":0,"step":0,"edit":{"chance":0.75}}"#,
        r#"{"type":"editStep","track":0,"pattern":0,"step":0,"edit":{"condition":3}}"#,
        r#"{"type":"editStep","track":0,"pattern":0,"step":0,"edit":{"ratchet":4}}"#,
        r#"{"type":"editStep","track":0,"pattern":0,"step":0,"edit":{"length":2}}"#,
        r#"{"type":"editStep","track":0,"pattern":0,"step":0,"edit":{"length":null}}"#,
        r#"{"type":"editStep","track":0,"pattern":0,"step":0,"edit":{"accent":false}}"#,
        r#"{"type":"editStep","track":0,"pattern":0,"step":0,"edit":{"chord":[]}}"#,
        r#"{"type":"editStep","track":0,"pattern":0,"step":0,"edit":{"pitch":-2.5}}"#,
        r#"{"type":"editStep","track":0,"pattern":0,"step":0,"edit":{"lock":"cutoff","value":0.5}}"#,
        r#"{"type":"editStep","track":0,"pattern":0,"step":0,"edit":{"lock":"cutoff","value":null}}"#,
        r#"{"type":"setSteps","track":0,"pattern":2,"steps":[null,{"velocity":1,"chance":1,"condition":0,"ratchet":1,"micro":0,"locks":{}}]}"#,
        r#"{"type":"setSteps","track":0,"pattern":2,"steps":[null]}"#,
        r#"{"type":"setBar","track":0,"pattern":2,"bar":1,"steps":[null,null,null,null,null,null,null,null,null,null,null,null,null,null,null,{"velocity":1,"chance":1,"condition":0,"ratchet":1,"micro":0,"locks":{}}]}"#,
        r#"{"type":"setLength","track":0,"pattern":2,"length":12}"#,
        r#"{"type":"setLanes","track":0,"pattern":2,"lanes":[{"param":"cutoff","points":[[0,0.25,0],[8,1,-0.5]]}]}"#,
        r#"{"type":"setLanes","track":0,"pattern":2,"lanes":[]}"#,
        r#"{"type":"setLfos","track":0,"lfos":[{"param":"cutoff","rate":32,"depth":-0.5,"phase":0.25,"retrigger":"note","shape":[[0,1,0],[0.5,-1,0.5]]}]}"#,
        r#"{"type":"setLfos","track":0,"lfos":[]}"#,
        r#"{"type":"setRows","song":0,"rows":[{"pattern":0,"bars":4},{"pattern":15,"bars":2}]}"#,
        r#"{"type":"setRows","song":0,"rows":[]}"#,
        r#"{"type":"addPattern","pattern":1,"name":"Break","copy":0,"at":1}"#,
        r#"{"type":"addPattern","pattern":15,"name":"P16","at":0}"#,
        r#"{"type":"removePattern","pattern":1}"#,
        r#"{"type":"renamePattern","pattern":1,"name":"Chorus"}"#,
        r#"{"type":"movePattern","pattern":1,"at":0}"#,
        r#"{"type":"addSong","song":1,"name":"Encore","copy":0,"at":1}"#,
        r#"{"type":"addSong","song":15,"name":"Live set","at":0}"#,
        r#"{"type":"removeSong","song":1}"#,
        r#"{"type":"renameSong","song":1,"name":"Opener"}"#,
        r#"{"type":"moveSong","song":1,"at":0}"#,
        r#"{"type":"setScene","index":7,"params":{"3":{"cutoff":0.25}}}"#,
        r#"{"type":"insertBlock","chain":{"kind":"voice","instrument":3},"index":0,"block":{"id":40,"module":"confu.overdrive","bypass":true,"trails":true}}"#,
        r#"{"type":"insertBlock","chain":{"kind":"master"},"index":1,"block":{"id":41,"module":"confu.ducker","key":0}}"#,
        r#"{"type":"removeBlock","block":40}"#,
        r#"{"type":"addReturn","send":1,"block":{"id":42,"module":"confu.reverb"}}"#,
        r#"{"type":"removeReturn","send":1}"#,
        r#"{"type":"setBypass","block":40,"bypass":true}"#,
        r#"{"type":"setTrails","block":40,"trails":false}"#,
        r#"{"type":"setKey","block":41,"key":2}"#,
        r#"{"type":"setKey","block":41,"key":null}"#,
        r#"{"type":"moveBlock","block":40,"chain":{"kind":"group","group":50},"index":0}"#,
        r#"{"type":"moveBlock","block":40,"chain":{"kind":"return","send":0},"index":0}"#,
        r#"{"type":"replaceInstrument","block":3,"module":"confu.poly"}"#,
        r#"{"type":"replaceTrackMachine","track":0,"machine":{"kind":"drum","note":36}}"#,
        r#"{"type":"replaceTrackMachine","track":0,"machine":{"kind":"melodic","root":-2,"rows":[0,2,4,5,7],"gate":0.5}}"#,
        r#"{"type":"insertTrack","index":2,"track":{"kind":"drum","name":"Clap","note":39,"id":60,"instrument":3}}"#,
        r#"{"type":"insertTrack","index":2,"track":{"kind":"melodic","name":"Bass","id":61,"instrument":62,"root":0,"rows":[0,12],"gate":1},"voice":{"channel":5,"instrument":{"id":62,"module":"confu.acid"},"effects":[{"id":63,"module":"confu.delay"}],"group":50}}"#,
        r#"{"type":"removeTrack","track":60}"#,
        r#"{"type":"moveTrack","track":60,"index":0}"#,
        r#"{"type":"removeVoice","instrument":62}"#,
        r#"{"type":"splitTrack","track":60,"instrument":64,"channel":6}"#,
        r#"{"type":"groupTracks","tracks":[0,1],"strip":50,"name":"Drums"}"#,
        r#"{"type":"ungroup","group":50}"#,
        r#"{"type":"setTrackGroup","track":0,"group":50}"#,
        r#"{"type":"setTrackGroup","track":0,"group":null}"#,
        r#"{"type":"moveGroup","group":50,"step":-1}"#,
        r#"{"type":"resizeGroup","group":50,"grow":true}"#,
        r#"{"type":"renameGroup","group":50,"name":"Perc"}"#,
        r#"{"type":"batch","commands":[{"type":"setSwing","song":0,"swing":0},{"type":"batch","commands":[]}]}"#,
    ];

    /// D1: the writer writes what the decoder reads. Each sample decodes,
    /// and writes back to the same JSON, key order included.
    #[test]
    fn pattern_d1_every_command_round_trips() {
        for text in SAMPLES {
            let value = confu_json::parse(text).unwrap();
            let command = Command::from_value(&value).unwrap_or_else(|e| panic!("{text}: {e:?}"));
            assert_eq!(command.to_value().to_string(), *text);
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
}
