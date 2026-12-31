//! The command table, with its input shapes and undo policies.

use super::*;
use crate::project::{CONTROLLERS, FINE, RECORDINGS, SOUNDS};

const TRACK: Field = field("track", ID, "The track, by ID.");
const BLOCK: Field = field("block", ID, "The block, by ID.");
const AT_PATTERN: Field = field("pattern", PATTERN, "The pattern, by ID.");
const TUNING: Type = Type::Nullable(&Type::Def(&TUNING_DEF));
const AT_SONG: Field = field("song", SONG, "The song, by ID.");
const PATTERN_NAME_FIELD: Field = field(
    "name",
    Type::Text {
        min: 1,
        max: PATTERN_NAME,
    },
    "Its name.",
);
const SONG_NAME_FIELD: Field = field(
    "name",
    Type::Text {
        min: 1,
        max: SONG_NAME,
    },
    "Its name.",
);
const SOUND: Field = field(
    "sound",
    integer(0, SOUNDS as i64 - 1, ""),
    "The sound, by number.",
);
const AT_STEP: Field = field("step", STEP, "Step, from 0.");
const GROUP: Field = field("group", ID, "The group, by strip ID.");
const GROUP_NAME_FIELD: Field = field(
    "name",
    Type::Text {
        min: 1,
        max: GROUP_NAME,
    },
    "Its name.",
);

const fn spec(name: &'static str, doc: &'static str, undo: Undo, fields: &'static [Field]) -> Spec {
    Spec {
        name,
        doc: kept(doc),
        fields,
        undo,
    }
}

/// Every command a client may send.
pub const COMMANDS: &[Spec] = &[
    spec(
        "setRecording",
        "Keep a recording in the song, in place of another, or take one out \
         that no sound uses.",
        Undo::Step,
        &[
            field(
                "recording",
                integer(0, RECORDINGS as i64 - 1, ""),
                "The recording, by number.",
            ),
            field(
                "value",
                Type::Nullable(&Type::Def(&SAMPLE_DEF)),
                "Its file; `null` takes it out.",
            ),
        ],
    ),
    spec(
        "setSound",
        "Put a sound in the song's bank, in place of another, or take one \
         out that no sampler plays.",
        Undo::Merge,
        &[
            SOUND,
            field(
                "value",
                Type::Nullable(&Type::Def(&SOUND_DEF)),
                "What it plays; `null` takes it out.",
            ),
        ],
    ),
    spec(
        "playSound",
        "Give a sampler a sound of the bank to play, or none.",
        Undo::Step,
        &[
            field("block", ID, "The sampler, by block ID."),
            field(
                "sound",
                Type::Nullable(&integer(0, SOUNDS as i64 - 1, "")),
                "The sound, by number; `null` plays nothing.",
            ),
        ],
    ),
    spec(
        "mapKnob",
        "Tie a knob, fader or button of MIDI gear to a control of the song, \
         or let it go.",
        Undo::Merge,
        &[
            field(
                "channel",
                integer(1, MIDI_CHANNELS as i64, ""),
                "The channel it sends on.",
            ),
            field(
                "controller",
                integer(0, CONTROLLERS as i64 - 1, ""),
                "Its controller number.",
            ),
            field(
                "to",
                Type::Nullable(&Type::Def(&TURNED_DEF)),
                "What it turns; `null` lets it go.",
            ),
        ],
    ),
    spec(
        "setTempo",
        "Set a song's tempo.",
        Undo::Merge,
        &[
            AT_SONG,
            field(
                "tempo",
                number(TEMPO_RANGE.0, TEMPO_RANGE.1, "BPM"),
                "Tempo.",
            ),
        ],
    ),
    spec(
        "setSwing",
        "Set a song's swing.",
        Undo::Merge,
        &[
            AT_SONG,
            field("swing", UNIT, "Swing: 0 straight, 1 the most."),
        ],
    ),
    spec(
        "setSwingGrid",
        "Choose what a song's swing leans on.",
        Undo::Merge,
        &[
            AT_SONG,
            field(
                "grid",
                Type::Among(&[8, 16]),
                "Every second eighth (8) or sixteenth (16).",
            ),
        ],
    ),
    spec(
        "setSignature",
        "Set a song's time signature.",
        Undo::Merge,
        &[
            AT_SONG,
            field("signature", SIGNATURE, "Its beats and bars."),
        ],
    ),
    spec(
        "setScale",
        "Set a song's key and scale: what the piano roll and the pads light \
         on every melodic track. It moves no note.",
        Undo::Merge,
        &[
            AT_SONG,
            field(
                "scale",
                Type::Nullable(&Type::Def(&SCALE_DEF)),
                "The key and scale; `null` is chromatic on C.",
            ),
        ],
    ),
    spec(
        "setGroupSwing",
        "Set the swing a group's tracks add to the song's.",
        Undo::Merge,
        &[GROUP, field("swing", UNIT, "Swing: 0 follows the song.")],
    ),
    spec(
        "setTrackSwing",
        "Set the swing a track adds to its group's and the song's.",
        Undo::Merge,
        &[
            TRACK,
            field("swing", UNIT, "Swing: 0 follows its group and the song."),
        ],
    ),
    spec(
        "setTrackFine",
        "Tune a melodic track's notes, on whatever instrument plays them.",
        Undo::Merge,
        &[
            TRACK,
            field(
                "cents",
                number(-FINE, FINE, "cents"),
                "How far up, or down below 0.",
            ),
        ],
    ),
    spec(
        "setTuning",
        "Tune a song's keys: which pitch each plays on every melodic track without its own \
         tuning. Notes that sound keep theirs.",
        Undo::Merge,
        &[
            AT_SONG,
            field("tuning", TUNING, "The tuning; `null` is equal temperament."),
        ],
    ),
    spec(
        "setTrackTuning",
        "Tune the keys of one melodic track.",
        Undo::Merge,
        &[
            TRACK,
            field("tuning", TUNING, "The tuning; `null` follows the song's."),
        ],
    ),
    spec(
        "setTrackName",
        "Rename a track.",
        Undo::Merge,
        &[TRACK, TRACK_NAME_FIELD],
    ),
    spec(
        "setTrackColour",
        "Colour a track.",
        Undo::Merge,
        &[
            TRACK,
            field(
                "colour",
                Type::Nullable(&Type::Colour),
                "Its colour; `null` takes its role's.",
            ),
        ],
    ),
    spec(
        "setTrackMidiChannel",
        "Claim a MIDI channel for a track: a note on it plays the track whatever \
         is selected, and every track claiming it plays together.",
        Undo::Merge,
        &[
            TRACK,
            field(
                "channel",
                Type::Nullable(&integer(1, MIDI_CHANNELS as i64, "")),
                "The channel; `null` follows the selection.",
            ),
        ],
    ),
    spec(
        "setTrackInput",
        "Set the audio input a track samples, or where the gear it plays comes \
         back. Inputs are logical: the host's device setup maps them to device \
         channels.",
        Undo::Merge,
        &[
            TRACK,
            field(
                "input",
                Type::Nullable(&Type::List {
                    item: &integer(1, INPUTS as i64, ""),
                    min: 1,
                    max: Some(2),
                }),
                "One input, or left and right; `null` takes none.",
            ),
        ],
    ),
    spec(
        "setStick",
        "Set what the performance strip's stick moves on a track while it is \
         pushed. It moves nothing in the song.",
        Undo::Merge,
        &[
            TRACK,
            field(
                "stick",
                Type::Nullable(&Type::Def(&STICK_DEF)),
                "Its four ways; `null` starts with pitch and vibrato, or a drum's tune and decay.",
            ),
        ],
    ),
    spec(
        "setParam",
        "Set a block's param, or return it to its default.",
        Undo::Merge,
        &[
            BLOCK,
            field("param", Type::Param, "The param."),
            field(
                "value",
                Type::Nullable(&ANY),
                "A value in the param's range; `null` returns it to its default.",
            ),
        ],
    ),
    spec(
        "setStep",
        "Set or clear one step.",
        Undo::Merge,
        &[
            TRACK,
            AT_PATTERN,
            AT_STEP,
            field("value", STEP_OR_EMPTY, "The step; `null` clears it."),
        ],
    ),
    spec(
        "moveNote",
        "Move a melodic note to an empty step, or change its pitch in place.",
        Undo::Step,
        &[
            TRACK,
            AT_PATTERN,
            field("from", STEP, "Its step."),
            field(
                "to",
                STEP,
                "The step it moves to; the same step changes only its pitch.",
            ),
            field("note", SEMITONES, "Its note there, above the track's root."),
        ],
    ),
    spec(
        "editStep",
        "Change one thing about a step, as a gesture on its pad does. An empty \
         step starts from the track's default step.",
        Undo::Merge,
        &[
            TRACK,
            AT_PATTERN,
            AT_STEP,
            field(
                "edit",
                Type::Either(&[
                    &[field(
                        "reset",
                        Type::True,
                        "Back to the track's default step.",
                    )],
                    &[field("velocity", UNIT, "How hard it plays.")],
                    &[field(
                        "note",
                        SEMITONES,
                        "Melodic note above the track's root.",
                    )],
                    &[field(
                        "played",
                        Type::Object(&[
                            field("note", SEMITONES, "The lowest note, above the root."),
                            field("chord", CHORD, "The other notes, from it."),
                            field("velocity", UNIT, "How hard."),
                        ]),
                        "Notes and velocity from one played gesture; each is its \
                         own undo step.",
                    )],
                    &[field(
                        "micro",
                        number(MICRO_RANGE.0, MICRO_RANGE.1, "steps"),
                        "Timing offset.",
                    )],
                    &[field("chance", UNIT, "Chance it plays each time round.")],
                    &[field("condition", CONDITION, CONDITION_DOC)],
                    &[field(
                        "ratchet",
                        integer(1, MAX_RATCHET as i64, ""),
                        "Hits in the step.",
                    )],
                    &[field(
                        "length",
                        Type::Nullable(&GATE),
                        "The note's own gate; `null` plays the track's.",
                    )],
                    &[field("accent", Type::Bool, "Accented.")],
                    &[field(
                        "chord",
                        CHORD,
                        "Extra notes from the step's note, ascending, none of them 0.",
                    )],
                    &[field(
                        "pitch",
                        number(-127.0, 127.0, "semitones"),
                        "Pitch from the voice's tuning, as a lock; 0 removes the lock.",
                    )],
                    &[
                        field(
                            "lock",
                            Type::Param,
                            "Lock this param of the track's instrument.",
                        ),
                        field(
                            "value",
                            Type::Nullable(&ANY),
                            "A value in the param's range; `null` unlocks it.",
                        ),
                    ],
                ]),
                "The change, named by its one key.",
            ),
        ],
    ),
    spec(
        "setSteps",
        "Replace all the steps of one track in a pattern (paste, clear).",
        Undo::Merge,
        &[
            TRACK,
            AT_PATTERN,
            field(
                "steps",
                Type::List {
                    item: &STEP_OR_EMPTY,
                    min: 1,
                    max: Some(STEPS),
                },
                "Its steps from the first; the rest are empty.",
            ),
        ],
    ),
    spec(
        "setBar",
        "Replace a bar of a track in a pattern, or a part of one; the rest is kept.",
        Undo::Step,
        &[
            TRACK,
            AT_PATTERN,
            field("step", index(STEPS), "The first step replaced."),
            field(
                "steps",
                Type::List {
                    item: &STEP_OR_EMPTY,
                    min: 1,
                    max: Some(PAGE_STEPS),
                },
                "Its steps.",
            ),
        ],
    ),
    spec(
        "setDice",
        "Set what a track rolls in a pattern: how its steps vary as they play, and the \
         rhythm they were dealt. It writes no steps.",
        Undo::Merge,
        &[
            TRACK,
            AT_PATTERN,
            field("dice", Type::Def(&DICE_DEF), "The rolls; `{}` for none."),
        ],
    ),
    spec(
        "setLength",
        "Set how many steps a track plays in a pattern; steps past it are kept.",
        Undo::Merge,
        &[
            TRACK,
            AT_PATTERN,
            field("length", integer(1, STEPS as i64, "steps"), "Length."),
        ],
    ),
    spec(
        "setCurve",
        "Draw a control's curve in a pattern or over a section, or take it away.",
        Undo::Merge,
        &[
            field(
                "block",
                ID,
                "The block with the control: an instrument, a pedal, an LFO, a group, the \
                 master or the mixer, which also has `fill`.",
            ),
            field("param", Type::Param, "The param."),
            field(
                "over",
                Type::Either(&[
                    &[AT_PATTERN],
                    &[
                        field("row", index(SONG_ROWS), "The section, by its row."),
                        AT_SONG,
                    ],
                ]),
                "What it runs over: the loop of a pattern, or a section of a song.",
            ),
            field(
                "points",
                Type::Nullable(&Type::Def(&CURVE_DEF)),
                "The curve; `null` takes it away.",
            ),
        ],
    ),
    spec(
        "setShape",
        "Draw a modulator's wave.",
        Undo::Merge,
        &[
            field("block", ID, "The modulator, by block ID."),
            field("shape", Type::Def(&SHAPE_DEF), "The wave."),
        ],
    ),
    spec(
        "setRoute",
        "Let a modulator move a param.",
        Undo::Merge,
        &[
            field("from", ID, "The modulator, by block ID."),
            field("output", Type::Choice(&["out"]), "Its output."),
            field("to", ID, "The block it moves, by ID."),
            field("param", Type::Param, "The param it moves."),
            field(
                "amount",
                Type::Nullable(&number(-1.0, 1.0, "")),
                "How much of the param's range a full output moves it; `null` \
                 removes the route.",
            ),
        ],
    ),
    spec(
        "setRows",
        "Replace a song's rows.",
        Undo::Merge,
        &[
            AT_SONG,
            field(
                "rows",
                Type::List {
                    item: &Type::Def(&ROW_DEF),
                    min: 0,
                    max: Some(SONG_ROWS),
                },
                "Its rows in order; none loops the current pattern.",
            ),
        ],
    ),
    spec(
        "addPattern",
        "Add a pattern to the bank: a copy of another, which then changes \
         apart, or empty.",
        Undo::Step,
        &[
            field("pattern", PATTERN, "Its ID, unused in the bank."),
            PATTERN_NAME_FIELD,
            optional("copy", PATTERN, "The pattern to copy; absent is empty."),
            field("at", index(MAX_PATTERNS), "Its place in the bank, from 0."),
        ],
    ),
    spec(
        "removePattern",
        "Remove a pattern and every song row that plays it; the bank keeps \
         at least one.",
        Undo::Step,
        &[AT_PATTERN],
    ),
    spec(
        "renamePattern",
        "Rename a pattern.",
        Undo::Merge,
        &[AT_PATTERN, PATTERN_NAME_FIELD],
    ),
    spec(
        "movePattern",
        "Move a pattern in the bank.",
        Undo::Step,
        &[
            AT_PATTERN,
            field("at", index(MAX_PATTERNS), "Its new place, from 0."),
        ],
    ),
    spec(
        "addSong",
        "Add a song: a copy of another's tempo, swing, signature, scale and rows, or empty.",
        Undo::Step,
        &[
            field("song", SONG, "Its ID, unused in the project."),
            SONG_NAME_FIELD,
            optional("copy", SONG, "The song to copy; absent is empty."),
            field("at", index(MAX_SONGS), "Its place among the songs, from 0."),
        ],
    ),
    spec(
        "removeSong",
        "Remove a song; the project keeps at least one.",
        Undo::Step,
        &[AT_SONG],
    ),
    spec(
        "renameSong",
        "Rename a song.",
        Undo::Merge,
        &[AT_SONG, SONG_NAME_FIELD],
    ),
    spec(
        "moveSong",
        "Move a song among the songs.",
        Undo::Step,
        &[
            AT_SONG,
            field("at", index(MAX_SONGS), "Its new place, from 0."),
        ],
    ),
    spec(
        "setScene",
        "Replace a scene (paste, clear).",
        Undo::Merge,
        &[
            field("index", index(SCENES), "Scene, from 0."),
            field("params", Type::Def(&PARAMS_DEF), "The values it recalls."),
        ],
    ),
    spec(
        "lockScene",
        "Set a param's value in a scene, or let it play the song's.",
        Undo::Merge,
        &[
            field("index", index(SCENES), "Scene, from 0."),
            BLOCK,
            field("param", Type::Param, "The param."),
            field(
                "value",
                Type::Nullable(&ANY),
                "A value in the param's range; `null` lets it go.",
            ),
        ],
    ),
    spec(
        "assignScene",
        "Put a scene on A or B, the ends of the scenes' fader.",
        Undo::Merge,
        &[
            field("end", Type::Choice(&End::NAMES), "Which end."),
            field("index", index(SCENES), "Scene, from 0."),
        ],
    ),
    spec(
        "insertBlock",
        "Insert an effect into a chain.",
        Undo::Structural,
        &[
            field("chain", Type::Def(&CHAIN_DEF), "The chain."),
            field("index", SLOT, "Where, from the top of the chain."),
            field("block", Type::Def(&INSERT_DEF), "The effect."),
        ],
    ),
    spec(
        "removeBlock",
        "Remove an effect from its chain, or a modulator and its routes.",
        Undo::Structural,
        &[BLOCK],
    ),
    spec(
        "addModulator",
        "Add a modulator, such as an LFO.",
        Undo::Structural,
        &[field(
            "modulator",
            Type::Def(&MODULATOR_DEF),
            "The modulator.",
        )],
    ),
    spec(
        "addReturn",
        "Add a return channel with its pedal.",
        Undo::Structural,
        &[
            field("send", SEND, "Its send, from 0 (A)."),
            field("block", Type::Def(&INSERT_DEF), "Its pedal."),
        ],
    ),
    spec(
        "removeReturn",
        "Remove a return channel.",
        Undo::Structural,
        &[field("send", SEND, "Its send, from 0 (A).")],
    ),
    spec(
        "setBypass",
        "Switch an effect off or on; it keeps its settings.",
        Undo::Structural,
        &[BLOCK, field("bypass", Type::Bool, "Off.")],
    ),
    spec(
        "setTrails",
        "Let a bypassed effect's tail ring out, or cut it.",
        Undo::Structural,
        &[BLOCK, field("trails", Type::Bool, "Ring out.")],
    ),
    spec(
        "setKey",
        "Set what a ducker or a compressor follows. A ducker hears its key only while its `source` is 1 (Key).",
        Undo::Structural,
        &[
            BLOCK,
            field(
                "key",
                Type::Nullable(&Type::Def(&KEY_DEF)),
                "The key; `null` for its own input.",
            ),
        ],
    ),
    spec(
        "moveBlock",
        "Move an effect, within its chain or to another.",
        Undo::Structural,
        &[
            BLOCK,
            field("chain", Type::Def(&CHAIN_DEF), "The chain."),
            field("index", SLOT, "Where, from the top of the chain."),
        ],
    ),
    spec(
        "replaceInstrument",
        "Swap a voice's instrument, keeping its ID and chain.",
        Undo::Structural,
        &[
            field("block", ID, "The instrument, by block ID."),
            field("module", Type::Module(Family::Sound), "The new instrument."),
        ],
    ),
    spec(
        "replaceTrackMachine",
        "Make a track a drum lane, melodic or a kit, or change its note or scale. A drum \
         lane given another note keeps its instrument; most changes of kind bring a new one.",
        Undo::Structural,
        &[
            TRACK,
            field("machine", Type::Def(&MACHINE_DEF), "What it plays."),
        ],
    ),
    spec(
        "insertTrack",
        "Add a track, with a voice of its own or on an existing one.",
        Undo::Structural,
        &[
            field("index", SLOT, "Where, from the first track."),
            field("track", Type::Def(&TRACK_DEF), "The track."),
            optional(
                "voice",
                Type::Def(&VOICE_DEF),
                "Its new voice; absent plays the voice its instrument starts.",
            ),
        ],
    ),
    spec(
        "moveTrack",
        "Move a track.",
        Undo::Structural,
        &[TRACK, field("index", SLOT, "Where, from the first track.")],
    ),
    spec(
        "removeTrack",
        "Remove a track. Its voice stays, on its channel: `removeVoice` takes it out.",
        Undo::Structural,
        &[TRACK],
    ),
    spec(
        "removeVoice",
        "Remove a voice that no track plays any more, with its effects, and free its channel.",
        Undo::Structural,
        &[field(
            "instrument",
            ID,
            "The voice, by its instrument's block ID.",
        )],
    ),
    spec(
        "splitTrack",
        "Give a track that shares a voice one of its own: a copy of the \
         instrument on a free channel.",
        Undo::Structural,
        &[
            TRACK,
            field("instrument", ID, "The copy's block ID, unused in the song."),
            field("channel", CHANNEL, "Its mixer channel, free."),
        ],
    ),
    spec(
        "groupTracks",
        "Group adjacent tracks on a new group strip.",
        Undo::Structural,
        &[
            field(
                "tracks",
                Type::List {
                    item: &ID,
                    min: 1,
                    max: None,
                },
                "The tracks, by ID, side by side.",
            ),
            field("strip", ID, "The strip's block ID, unused in the song."),
            GROUP_NAME_FIELD,
        ],
    ),
    spec(
        "ungroup",
        "Remove a group; its tracks feed the master.",
        Undo::Structural,
        &[GROUP],
    ),
    spec(
        "setTrackGroup",
        "Route a track's voice to a group, or to the master.",
        Undo::Structural,
        &[
            TRACK,
            field(
                "group",
                Type::Nullable(&ID),
                "The group, by strip ID; `null` for the master.",
            ),
        ],
    ),
    spec(
        "moveGroup",
        "Move a group's tracks one place, past the next track or group.",
        Undo::Structural,
        &[
            GROUP,
            field("step", Type::Among(&[-1, 1]), "-1 left, 1 right."),
        ],
    ),
    spec(
        "resizeGroup",
        "Grow a group by the track on its right, or shrink it by its last.",
        Undo::Structural,
        &[GROUP, field("grow", Type::Bool, "Grow; false shrinks.")],
    ),
    spec(
        "renameGroup",
        "Rename a group.",
        Undo::Structural,
        &[GROUP, GROUP_NAME_FIELD],
    ),
    spec(
        "batch",
        "Several commands as one: all apply or none, and one undo step.",
        Undo::Batch,
        &[field(
            "commands",
            Type::List {
                item: &Type::Command,
                min: 0,
                max: None,
            },
            "The commands, in order.",
        )],
    ),
];
