//! JSON commands shared by browser and native document hosts.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;

use confu_json::Value;

use crate::song::{BARS, Reader, registered};
use crate::{
    Chain, Command, MAX_BLOCKS, PATTERNS, SCENES, STEPS, Scene, SongError, StepEdit, TopologyEdit,
};

impl Command {
    /// Decode a JSON command. Document-specific validation happens on apply.
    /// The schema uses stable numeric block and track IDs throughout.
    pub fn from_value(value: &Value) -> Result<Self, SongError> {
        read(&Reader::root(value), 0)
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
            let num = |key| e.field(key).and_then(|v| v.number());
            let edit = if e.optional("reset").is_some() {
                StepEdit::Reset
            } else if e.optional("velocity").is_some() {
                StepEdit::Velocity(num("velocity")?)
            } else if let Some(note) = e.optional("note") {
                StepEdit::Note(note.semitones()?)
            } else if let Some(played) = e.optional("played") {
                StepEdit::Played {
                    note: played.field("note")?.semitones()?,
                    chord: played
                        .field("chord")?
                        .items()?
                        .iter()
                        .map(|n| n.semitones())
                        .collect::<Result<_, _>>()?,
                    velocity: played.field("velocity")?.number()?,
                }
            } else if e.optional("micro").is_some() {
                StepEdit::Micro(num("micro")?)
            } else if e.optional("chance").is_some() {
                StepEdit::Chance(num("chance")?)
            } else if let Some(c) = e.optional("condition") {
                StepEdit::Condition(c.integer_in(0, 99)?)
            } else if let Some(c) = e.optional("ratchet") {
                StepEdit::Ratchet(c.integer_in(0, 99)?)
            } else if let Some(l) = e.optional("length") {
                StepEdit::Length(l.non_null().map(|v| v.number()).transpose()?)
            } else if let Some(a) = e.optional("accent") {
                StepEdit::Accent(a.boolean()?)
            } else if let Some(c) = e.optional("chord") {
                StepEdit::Chord(
                    c.items()?
                        .iter()
                        .map(|n| n.semitones())
                        .collect::<Result<_, _>>()?,
                )
            } else if e.optional("pitch").is_some() {
                StepEdit::Pitch(num("pitch")?)
            } else if let Some(id) = e.optional("lock") {
                StepEdit::Lock(
                    id.string()?.to_owned(),
                    e.field("value")?
                        .non_null()
                        .map(|v| v.number())
                        .transpose()?,
                )
            } else {
                return Err(e.error("unknown step edit"));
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
            let automation =
                crate::Automation::from_value(field.value).map_err(|m| field.error(&m))?;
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
