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
        Reader::strict(value, read::read)
    }

    /// Decodes a command this device wrote down itself, such as one in a
    /// journal: unlike a client's it may restore a whole project, as an
    /// undo does.
    pub fn from_log(value: &Value) -> Result<Self, ProjectError> {
        Reader::strict(value, read::read)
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
        Command::MapKnob { knob, to } => {
            let mut fields = write::knob(*knob);
            let to = to.as_ref().map(|to| object(write::turned(to)));
            fields.push(("to", nullable(to)));
            ("mapKnob", fields)
        }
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
        Command::SetTuning { song: s, tuning } => (
            "setTuning",
            vec![
                ("song", song(*s)),
                ("tuning", nullable(tuning.as_ref().map(|t| t.to_value()))),
            ],
        ),
        Command::SetTrackTuning { track, tuning } => (
            "setTrackTuning",
            vec![
                ("track", id(*track)),
                ("tuning", nullable(tuning.as_ref().map(|t| t.to_value()))),
            ],
        ),
        Command::SetTrackFine { track, cents } => (
            "setTrackFine",
            vec![("track", id(*track)), ("cents", num(*cents))],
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
        Command::SetDice {
            track,
            pattern: p,
            dice,
        } => (
            "setDice",
            vec![
                ("track", id(*track)),
                ("pattern", pattern(*p)),
                ("dice", dice.to_value()),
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

mod read;

#[cfg(test)]
pub(crate) mod tests;
