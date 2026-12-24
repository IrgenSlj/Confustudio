//! JSON commands shared by browser and native document hosts.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;

use crate::automation;
use crate::modulators::modulator_value;
use crate::project::{Reader, registered};
use crate::registry;
use crate::scale::Scale;
use crate::stick::Stick;
use crate::write::{self, id, int, object};
use crate::{
    Block, Chain, Command, End, MAX_BLOCKS, MAX_PATTERNS, MAX_SONGS, PatternId, Project,
    ProjectError, RECORDINGS, SCENES, SONG_ROWS, SOUNDS, STEPS, Scene, SongId, Span, StepEdit,
    TopologyEdit,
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

    /// Decodes a command this device wrote down itself, such as one in a
    /// journal: unlike a client's it may restore a whole project, as an
    /// undo does.
    pub fn from_log(value: &Value) -> Result<Self, ProjectError> {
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
        Command::SetRecording { recording, value } => (
            "setRecording",
            vec![
                ("recording", int(*recording)),
                (
                    "value",
                    nullable(value.as_ref().map(|s| object(write::sample(s)))),
                ),
            ],
        ),
        Command::SetSound { sound, value } => (
            "setSound",
            vec![
                ("sound", int(*sound)),
                (
                    "value",
                    nullable(value.as_ref().map(|s| object(write::sound(s)))),
                ),
            ],
        ),
        Command::PlaySound { block, sound } => (
            "playSound",
            vec![("block", id(*block)), ("sound", nullable(sound.map(int)))],
        ),
        Command::SetTempo { song: s, tempo } => {
            ("setTempo", vec![("song", song(*s)), ("tempo", num(*tempo))])
        }
        Command::SetSwing { song: s, swing } => {
            ("setSwing", vec![("song", song(*s)), ("swing", num(*swing))])
        }
        Command::SetSwingGrid { song: s, grid } => (
            "setSwingGrid",
            vec![("song", song(*s)), ("grid", int(grid.note()))],
        ),
        Command::SetSignature {
            song: s,
            signature: to,
        } => (
            "setSignature",
            vec![("song", song(*s)), ("signature", write::signature(*to))],
        ),
        Command::SetScale { song: s, scale } => (
            "setScale",
            vec![
                ("song", song(*s)),
                ("scale", nullable(scale.map(Scale::to_value))),
            ],
        ),
        Command::SetGroupSwing { group, swing } => (
            "setGroupSwing",
            vec![("group", id(*group)), ("swing", num(*swing))],
        ),
        Command::SetTrackSwing { track, swing } => (
            "setTrackSwing",
            vec![("track", id(*track)), ("swing", num(*swing))],
        ),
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
        Command::SetStick { track, stick } => (
            "setStick",
            vec![
                ("track", id(*track)),
                ("stick", nullable(stick.as_ref().map(Stick::to_value))),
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
            step,
            steps,
        } => (
            "setBar",
            vec![
                ("track", id(*track)),
                ("pattern", pattern(*p)),
                ("step", index(*step)),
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
        Command::SetCurve {
            block,
            param,
            over,
            points,
        } => {
            let mut fields = vec![
                ("block", id(*block)),
                ("param", Value::from(param.as_str())),
            ];
            let over = match over {
                Span::Pattern(p) => vec![("pattern", pattern(*p))],
                Span::Section { song: s, row } => {
                    vec![("row", Value::from(*row as f64)), ("song", song(*s))]
                }
            };
            fields.push(("over", object(over)));
            let points = points.as_ref();
            fields.push((
                "points",
                points.map_or(Value::Null, |c| automation::curve_value(c)),
            ));
            ("setCurve", fields)
        }
        Command::SetShape { block, shape } => (
            "setShape",
            vec![
                ("block", id(*block)),
                ("shape", automation::points_value(shape)),
            ],
        ),
        Command::SetRoute {
            from,
            output,
            to,
            param,
            amount,
        } => (
            "setRoute",
            vec![
                ("from", id(*from)),
                ("output", Value::from(*output)),
                ("to", id(*to)),
                ("param", Value::from(param.as_str())),
                ("amount", amount.map_or(Value::Null, Value::Number)),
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
        Command::LockScene {
            index: at,
            block,
            id: param,
            value,
        } => (
            "lockScene",
            vec![
                ("index", index(*at)),
                ("block", id(*block)),
                ("param", Value::from(param.as_str())),
                ("value", nullable(value.map(num))),
            ],
        ),
        Command::AssignScene { end, index: at } => (
            "assignScene",
            vec![
                ("end", Value::from(End::NAMES[end.index()])),
                ("index", index(*at)),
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
        TopologyEdit::AddModulator(modulator) => (
            "addModulator",
            vec![("modulator", modulator_value(modulator))],
        ),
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
            let key = key.map_or(Value::Null, write::key);
            ("setKey", vec![("block", id(*b)), ("key", key)])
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
    let scene = || Ok(r.field("index")?.index(SCENES)? as usize);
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
        "setRecording" => Ok(Command::SetRecording {
            recording: r.field("recording")?.index(RECORDINGS)?,
            value: (r.field("value")?.non_null())
                .map(|v| v.sample_ref())
                .transpose()?,
        }),
        "setSound" => Ok(Command::SetSound {
            sound: r.field("sound")?.index(SOUNDS)?,
            value: (r.field("value")?.non_null())
                .map(|v| v.sound())
                .transpose()?,
        }),
        "playSound" => Ok(Command::PlaySound {
            block: id("block")?,
            sound: (r.field("sound")?.non_null())
                .map(|v| v.index(SOUNDS))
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
        "setSwingGrid" => Ok(Command::SetSwingGrid {
            song: song()?,
            grid: r.field("grid")?.swing_grid()?,
        }),
        "setSignature" => Ok(Command::SetSignature {
            song: song()?,
            signature: r.field("signature")?.signature()?,
        }),
        "setScale" => Ok(Command::SetScale {
            song: song()?,
            scale: r
                .field("scale")?
                .non_null()
                .map(|s| s.scale())
                .transpose()?,
        }),
        "setGroupSwing" => Ok(Command::SetGroupSwing {
            group: id("group")?,
            swing: r.field("swing")?.number()?,
        }),
        "setTrackSwing" => Ok(Command::SetTrackSwing {
            track: track()?,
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
        "setStick" => Ok(Command::SetStick {
            track: track()?,
            stick: r
                .field("stick")?
                .non_null()
                .map(|s| s.stick())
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
            step: r.field("step")?.index(STEPS)? as usize,
            steps: r.field("steps")?.bar()?,
        }),
        "setLength" => Ok(Command::SetLength {
            track: track()?,
            pattern: pattern()?,
            length: r.field("length")?.integer_in(1, STEPS as u32)?,
        }),
        "setCurve" => Ok(Command::SetCurve {
            block: id("block")?,
            param: r.field("param")?.string()?.into(),
            over: {
                let over = r.field("over")?;
                match over.optional("row") {
                    Some(row) => Span::Section {
                        song: SongId(over.field("song")?.index(MAX_SONGS)?),
                        row: row.index(SONG_ROWS)? as usize,
                    },
                    None => Span::Pattern(PatternId(over.field("pattern")?.index(MAX_PATTERNS)?)),
                }
            },
            points: (r.field("points")?.non_null())
                .map(|points| automation::read_curve(&points))
                .transpose()?,
        }),
        "setShape" => Ok(Command::SetShape {
            block: id("block")?,
            shape: automation::read_points(r.field("shape")?)?,
        }),
        "setRoute" => Ok(Command::SetRoute {
            from: id("from")?,
            output: r.control_output()?,
            to: id("to")?,
            param: r.field("param")?.string()?.to_owned(),
            amount: r
                .field("amount")?
                .non_null()
                .map(|v| v.number())
                .transpose()?,
        }),
        "addModulator" => topology(TopologyEdit::AddModulator(
            r.field("modulator")?.modulator()?,
        )),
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
            index: scene()?,
            scene: Box::new(Scene {
                params: r.field("params")?.params(|_, _, _| Ok(()))?,
            }),
        }),
        "lockScene" => Ok(Command::LockScene {
            index: scene()?,
            block: id("block")?,
            id: r.field("param")?.string()?.to_owned(),
            value: r
                .field("value")?
                .non_null()
                .map(|v| v.number())
                .transpose()?,
        }),
        "assignScene" => {
            let name = r.field("end")?;
            let end = End::NAMES.iter().position(|n| name.string() == Ok(n));
            let end = end.ok_or_else(|| name.error("expected a or b"))?;
            Ok(Command::AssignScene {
                end: End::ALL[end],
                index: scene()?,
            })
        }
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
                .map(|k| k.key_source())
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
        // Only a log holds it: the registry, which every client's command
        // meets first, does not know it.
        "restoreProject" => Ok(Command::RestoreProject(Box::new(Project::from_value(
            &r.field("project")?.keep(),
        )?))),
        _ => Err(kind.error("unknown command type")),
    }
}

#[cfg(test)]
pub(crate) mod tests;
