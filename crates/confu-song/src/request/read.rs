//! Reads a command from JSON.

use super::*;

pub(super) fn read(r: &Reader<'_>) -> Result<Command, ProjectError> {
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
        "mapKnob" => Ok(Command::MapKnob {
            knob: r.knob()?,
            to: (r.field("to")?.non_null())
                .map(|to| to.turned())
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
        "setTrackFine" => Ok(Command::SetTrackFine {
            track: track()?,
            cents: r.field("cents")?.number()?,
        }),
        "setTuning" => Ok(Command::SetTuning {
            song: song()?,
            tuning: r.field("tuning").and_then(|_| r.tuning())?,
        }),
        "setTrackTuning" => Ok(Command::SetTrackTuning {
            track: track()?,
            tuning: r.field("tuning").and_then(|_| r.tuning())?,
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
        "setDice" => Ok(Command::SetDice {
            track: track()?,
            pattern: pattern()?,
            dice: r.field("dice")?.dice()?,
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
