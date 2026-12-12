//! The command registry: every command a client may send, each field's
//! type, range and unit, and how history undoes it.
//!
//! [`crate::Command::from_value`] checks a command against its entry
//! before decoding it, and the JSON Schema and the command reference are
//! generated from this table, so the interface, scripts and the assistant
//! meet one contract. Ranges bound what a client may bring in: a project
//! may hold values outside them (a range narrowed since it was saved), and undo
//! and scene recall put those back.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use confu_json::Value;
use confu_sdk::Family;

use crate::ProjectError;
use crate::automation::{LANES, LFOS, MAX_POINTS, RATE_RANGE};
use crate::project::{
    BAR_STEPS, BARS, CHORD_SPAN, CONDITIONS, MAX_BARS, MAX_CHORD, MAX_LOCKS, MAX_PATTERNS,
    MAX_RATCHET, MAX_SONGS, MICRO_RANGE, NOTE_LENGTH, PATTERN_NAME, Reader, SAMPLE_NAME, SCENES,
    SONG_NAME, SONG_ROWS, STEPS, TEMPO_RANGE, TRACK_NAME, check_colour, registered,
};
use crate::project::{INPUTS, MIDI_CHANNELS};
use crate::topology::{GROUP_NAME, MAX_BLOCKS, MAX_RETURNS};

mod reference;
mod schema;

pub use reference::reference;
pub use schema::{command_schema, schema};

/// Raised when a command or field changes meaning or goes away; adding
/// one does not.
pub const VERSION: u32 = 2;

/// Deepest nesting of batches: a batch at this depth is refused.
pub const MAX_DEPTH: usize = 8;

/// One command type.
#[derive(Debug)]
pub struct Spec {
    /// The `type` a client sends.
    pub name: &'static str,
    /// What it does.
    pub doc: &'static str,
    /// Its fields besides `type`.
    pub fields: &'static [Field],
    /// How history undoes it.
    pub undo: Undo,
}

/// How history undoes a command; [`Undo::doc`] says how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undo {
    /// Merged by place.
    Merge,
    /// One step each.
    Step,
    /// Routing or tracks.
    Structural,
    /// A batch.
    Batch,
}

impl Undo {
    /// Every kind, in reference order.
    pub const ALL: [Self; 4] = [Self::Merge, Self::Step, Self::Structural, Self::Batch];

    /// Its name in the reference.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Step => "step",
            Self::Structural => "structural",
            Self::Batch => "batch",
        }
    }

    /// How history undoes it.
    pub const fn doc(self) -> &'static str {
        match self {
            Self::Merge => {
                "It assigns one place, which a gesture may hold: all of one gesture's \
                 values are one undo step, as a drag is."
            }
            Self::Step => "It assigns; one undo step each time.",
            Self::Structural => {
                "It changes routing or tracks; one undo step, never part of a gesture."
            }
            Self::Batch => {
                "Its commands are one undo step; a gesture may hold it while they all \
                 edit steps of one pattern."
            }
        }
    }
}

/// One field of an object.
#[derive(Debug)]
pub struct Field {
    /// Its key.
    pub name: &'static str,
    /// What it holds.
    pub doc: &'static str,
    /// Its type.
    pub ty: Type,
    /// Required; an optional field may be absent or `null`.
    pub required: bool,
}

/// A shape several commands share, written once in the schema.
#[derive(Debug)]
pub struct Def {
    /// Its name in the schema and the reference.
    pub name: &'static str,
    /// What it is.
    pub doc: &'static str,
    /// Its type.
    pub ty: Type,
}

/// What a field holds.
#[derive(Debug)]
pub enum Type {
    /// `true` or `false`.
    Bool,
    /// Only `true`: the key's presence is the edit.
    True,
    /// A number in `min..=max`, or `min..max` when `below`. Infinite
    /// bounds mean none.
    Number {
        /// Least value.
        min: f64,
        /// Greatest value, or the bound below it.
        max: f64,
        /// `max` itself is out of range.
        below: bool,
        /// Unit, for people; empty for a plain amount.
        unit: &'static str,
    },
    /// A block or track ID: a whole number in `0..=u32::MAX`.
    Id,
    /// A whole number in `min..=max`, a multiple of `step`.
    Integer {
        /// Least value.
        min: i64,
        /// Greatest value.
        max: i64,
        /// What the value is a multiple of; 1 for any whole number.
        step: i64,
        /// Unit, for people.
        unit: &'static str,
    },
    /// One of these whole numbers.
    Among(&'static [i64]),
    /// Text of `min..=max` characters, none of them a control character.
    Text {
        /// Fewest characters.
        min: usize,
        /// Most characters.
        max: usize,
    },
    /// The lowercase hex SHA-256 of a sample file.
    Hash,
    /// One of these strings.
    Choice(&'static [&'static str]),
    /// Exactly this string.
    Literal(&'static str),
    /// A palette name or a lowercase `#rrggbb`.
    Colour,
    /// The ID of a registered module of this family.
    Module(Family),
    /// A param ID. Which params a block has depends on the block, so
    /// applying the command checks it against the block's descriptor.
    Param,
    /// `null` or the inner type.
    Nullable(&'static Type),
    /// An array.
    List {
        /// Each item.
        item: &'static Type,
        /// Fewest items.
        min: usize,
        /// Most items, if bounded.
        max: Option<usize>,
    },
    /// An array of exactly these items, in order.
    Tuple(&'static [Type]),
    /// An object with exactly these fields.
    Object(&'static [Field]),
    /// One of several objects, told apart by its first field: a literal
    /// the object's field equals, or else a key it holds.
    Either(&'static [&'static [Field]]),
    /// An object of entries `key → value`.
    Map {
        /// What its keys are.
        key: Key,
        /// Each value.
        value: &'static Type,
        /// Most entries, if bounded.
        max: Option<usize>,
    },
    /// A shared shape.
    Def(&'static Def),
    /// A command, in a batch.
    Command,
}

/// The keys of a [`Type::Map`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Block or track IDs, in canonical decimal.
    Id,
    /// Param IDs.
    Param,
}

const fn field(name: &'static str, ty: Type, doc: &'static str) -> Field {
    Field {
        name,
        doc,
        ty,
        required: true,
    }
}

const fn optional(name: &'static str, ty: Type, doc: &'static str) -> Field {
    Field {
        name,
        doc,
        ty,
        required: false,
    }
}

const fn number(min: f64, max: f64, unit: &'static str) -> Type {
    Type::Number {
        min,
        max,
        below: false,
        unit,
    }
}

const fn below(min: f64, max: f64, unit: &'static str) -> Type {
    Type::Number {
        min,
        max,
        below: true,
        unit,
    }
}

const fn integer(min: i64, max: i64, unit: &'static str) -> Type {
    Type::Integer {
        min,
        max,
        step: 1,
        unit,
    }
}

/// A whole number below `len`.
const fn index(len: usize) -> Type {
    integer(0, len as i64 - 1, "")
}

const ANY: Type = number(f64::NEG_INFINITY, f64::INFINITY, "");
const UNIT: Type = number(0.0, 1.0, "");
const ID: Type = Type::Id;
const PATTERN: Type = index(MAX_PATTERNS);
const SONG: Type = index(MAX_SONGS);
const STEP: Type = index(STEPS);
const SEND: Type = index(MAX_RETURNS);
const SLOT: Type = integer(0, MAX_BLOCKS as i64, "");
const CHANNEL: Type = index(confu_modules::mixer::CHANNELS);
const SEMITONES: Type = integer(-127, 127, "semitones");
const CHORD: Type = Type::List {
    item: &integer(-(CHORD_SPAN as i64), CHORD_SPAN as i64, "semitones"),
    min: 0,
    max: Some(MAX_CHORD),
};
const GATE: Type = number(NOTE_LENGTH.0, NOTE_LENGTH.1, "steps");

/// [`CONDITIONS`] as JSON numbers.
const CONDITION_CODES: [i64; CONDITIONS.len()] = {
    let mut codes = [0; CONDITIONS.len()];
    let mut i = 0;
    while i < codes.len() {
        codes[i] = CONDITIONS[i] as i64;
        i += 1;
    }
    codes
};
const CONDITION: Type = Type::Among(&CONDITION_CODES);
const CONDITION_DOC: &str = "Trig condition: 0 always, 1 fill, 2 not fill, 3 first, 4 not \
                             first, 10·b + a the a-th of every b loops (2 ≤ b ≤ 8, 1 ≤ a ≤ b).";

/// One step that plays.
pub const STEP_DEF: Def = Def {
    name: "step",
    doc: "One step that plays; `null` in its place is an empty step.",
    ty: Type::Object(&[
        field("velocity", UNIT, "How hard it plays."),
        field("chance", UNIT, "Chance it plays each time round."),
        field("condition", CONDITION, CONDITION_DOC),
        field(
            "ratchet",
            integer(1, MAX_RATCHET as i64, ""),
            "Hits in the step.",
        ),
        field(
            "micro",
            number(MICRO_RANGE.0, MICRO_RANGE.1, "steps"),
            "Timing offset.",
        ),
        field(
            "locks",
            Type::Map {
                key: Key::Param,
                value: &ANY,
                max: Some(MAX_LOCKS),
            },
            "Param locks of the track's instrument, param ID → value in the \
             param's range. An accent takes one of the slots.",
        ),
        optional("accent", Type::Bool, "Accented."),
        optional(
            "note",
            SEMITONES,
            "Melodic note above the track's root; drum steps have none.",
        ),
        optional(
            "length",
            GATE,
            "The note's own gate; absent plays the track's.",
        ),
        optional(
            "chord",
            CHORD,
            "Extra notes from the step's note, ascending, none of them 0.",
        ),
    ]),
};

const STEP_OR_EMPTY: Type = Type::Nullable(&Type::Def(&STEP_DEF));

/// An insert: an effect in a chain.
pub const INSERT_DEF: Def = Def {
    name: "insert",
    doc: "An effect in a chain.",
    ty: Type::Object(&[
        field("id", ID, "Its block ID, unused in the song."),
        field("module", Type::Module(Family::Effect), "Its module."),
        optional(
            "bypass",
            Type::Bool,
            "Switched off: it keeps its settings and the signal goes around it.",
        ),
        optional(
            "trails",
            Type::Bool,
            "When bypassed, its tail rings out instead of stopping.",
        ),
        optional("key", ID, "A ducker's key: the track whose notes duck it."),
    ]),
};

/// The instrument that starts a voice.
pub const INSTRUMENT_DEF: Def = Def {
    name: "instrument",
    doc: "The instrument at the head of a voice.",
    ty: Type::Object(&[
        field("id", ID, "Its block ID, unused in the song."),
        field("module", Type::Module(Family::Sound), "Its module."),
    ]),
};

/// A voice: a mixer channel and its chain.
pub const VOICE_DEF: Def = Def {
    name: "voice",
    doc: "A mixer channel with its instrument and inserts.",
    ty: Type::Object(&[
        field("channel", CHANNEL, "Mixer channel, from 0."),
        field("instrument", Type::Def(&INSTRUMENT_DEF), "The instrument."),
        field(
            "effects",
            Type::List {
                item: &Type::Def(&INSERT_DEF),
                min: 0,
                max: Some(MAX_BLOCKS),
            },
            "Inserts in signal order.",
        ),
        optional(
            "group",
            ID,
            "The group it feeds, by strip ID; absent feeds the master.",
        ),
    ]),
};

/// A sample file a sampler plays.
pub const SAMPLE_DEF: Def = Def {
    name: "sample",
    doc: "A sample file in the song's media, by content hash.",
    ty: Type::Object(&[
        field("hash", Type::Hash, "SHA-256 of the canonical file."),
        field(
            "name",
            Type::Text {
                min: 1,
                max: SAMPLE_NAME,
            },
            "File name to show.",
        ),
        field(
            "bytes",
            Type::Integer {
                min: (confu_assets::HEADER_BYTES + 4) as i64,
                max: (confu_assets::HEADER_BYTES + confu_assets::MAX_SAMPLE_BYTES) as i64,
                step: 4,
                unit: "bytes",
            },
            "Size of the canonical file, header included.",
        ),
    ]),
};

const DRUM: Field = field("kind", Type::Literal("drum"), "A drum track: one note.");
const DRUM_NOTE: Field = field("note", integer(0, 127, ""), "The MIDI note it plays.");
const MELODIC: Field = field(
    "kind",
    Type::Literal("melodic"),
    "A melodic track: notes on a scale.",
);
const ROOT: Field = field("root", number(-8.0, 8.0, "octaves"), "Root, from middle C.");
const ROWS: Field = field(
    "rows",
    Type::List {
        item: &number(-128.0, 128.0, "semitones"),
        min: 1,
        max: None,
    },
    "The scale: the pad rows, in semitones from the root.",
);
const GATE_FIELD: Field = field("gate", GATE, "How long notes hold.");

/// What a track plays: one drum note or a melodic scale.
pub const MACHINE_DEF: Def = Def {
    name: "machine",
    doc: "What a track plays: one drum note, or notes on a scale.",
    ty: Type::Either(&[&[DRUM, DRUM_NOTE], &[MELODIC, ROOT, ROWS, GATE_FIELD]]),
};

const TRACK_NAME_FIELD: Field = field(
    "name",
    Type::Text {
        min: 1,
        max: TRACK_NAME,
    },
    "Its name.",
);
const TRACK_ID: Field = field("id", ID, "Its ID, unused in the song.");
const TRACK_INSTRUMENT: Field = field("instrument", ID, "The instrument it plays, by block ID.");

/// A new, empty track.
pub const TRACK_DEF: Def = Def {
    name: "track",
    doc: "A new track, with no steps yet.",
    ty: Type::Either(&[
        &[
            DRUM,
            TRACK_NAME_FIELD,
            DRUM_NOTE,
            TRACK_ID,
            TRACK_INSTRUMENT,
        ],
        &[
            MELODIC,
            TRACK_NAME_FIELD,
            TRACK_ID,
            TRACK_INSTRUMENT,
            ROOT,
            ROWS,
            GATE_FIELD,
        ],
    ]),
};

/// Where a block sits.
pub const CHAIN_DEF: Def = Def {
    name: "chain",
    doc: "A chain of inserts.",
    ty: Type::Either(&[
        &[
            field("kind", Type::Literal("voice"), "A voice's inserts."),
            field("instrument", ID, "The voice, by its instrument's block ID."),
        ],
        &[field(
            "kind",
            Type::Literal("master"),
            "The master inserts, before the limiter.",
        )],
        &[
            field("kind", Type::Literal("group"), "A group's inserts."),
            field("group", ID, "The group, by strip ID."),
        ],
        &[
            field("kind", Type::Literal("return"), "A return channel's pedal."),
            field("send", SEND, "The send, from 0 (A)."),
        ],
    ]),
};

/// A sequence's automation lanes.
pub const LANES_DEF: Def = Def {
    name: "lanes",
    doc: "Lanes drawn on the track's instrument params, for one pattern.",
    ty: Type::List {
        item: &Type::Object(&[
            field("param", Type::Param, "The param, unique among lanes."),
            field(
                "points",
                Type::List {
                    item: &Type::Tuple(&[
                        below(0.0, STEPS as f64, "steps"),
                        UNIT,
                        number(-1.0, 1.0, ""),
                    ]),
                    min: 1,
                    max: Some(MAX_POINTS),
                },
                "Breakpoints `[at, value, tension]`, ascending in `at`; \
                 value is normalized, tension bends the segment after it.",
            ),
        ]),
        min: 0,
        max: Some(LANES),
    },
};

/// A track's LFOs.
pub const LFOS_DEF: Def = Def {
    name: "lfos",
    doc: "LFOs on the track's instrument params; they run in every pattern.",
    ty: Type::List {
        item: &Type::Object(&[
            field("param", Type::Param, "The param it moves."),
            field(
                "rate",
                number(RATE_RANGE.0, RATE_RANGE.1, "steps"),
                "One cycle.",
            ),
            field("depth", number(-1.0, 1.0, ""), "Normalized amount."),
            optional("phase", below(0.0, 1.0, ""), "Start phase; absent is 0."),
            optional(
                "retrigger",
                Type::Choice(&["free", "bar", "note"]),
                "What restarts it: nothing (from the song's start), each bar \
                 or each note; absent is free.",
            ),
            field(
                "shape",
                Type::List {
                    item: &Type::Tuple(&[
                        below(0.0, 1.0, ""),
                        number(-1.0, 1.0, ""),
                        number(-1.0, 1.0, ""),
                    ]),
                    min: 1,
                    max: Some(MAX_POINTS),
                },
                "One cycle as breakpoints `[at, value, tension]`, ascending in `at`.",
            ),
        ]),
        min: 0,
        max: Some(LFOS),
    },
};

/// Param values by block.
pub const PARAMS_DEF: Def = Def {
    name: "params",
    doc: "Param values: block ID → param ID → value in the param's range.",
    ty: Type::Map {
        key: Key::Id,
        value: &Type::Map {
            key: Key::Param,
            value: &ANY,
            max: None,
        },
        max: None,
    },
};

/// One row of a song.
pub const ROW_DEF: Def = Def {
    name: "row",
    doc: "A row of a song: a pattern played for some bars.",
    ty: Type::Object(&[
        field("pattern", PATTERN, "The pattern, by ID."),
        field("bars", integer(1, MAX_BARS as i64, "bars"), "Length."),
    ]),
};

/// Every shared shape, in reference order.
pub const DEFS: [&Def; 12] = [
    &STEP_DEF,
    &MACHINE_DEF,
    &TRACK_DEF,
    &INSTRUMENT_DEF,
    &INSERT_DEF,
    &VOICE_DEF,
    &CHAIN_DEF,
    &SAMPLE_DEF,
    &LANES_DEF,
    &LFOS_DEF,
    &PARAMS_DEF,
    &ROW_DEF,
];

const TRACK: Field = field("track", ID, "The track, by ID.");
const BLOCK: Field = field("block", ID, "The block, by ID.");
const AT_PATTERN: Field = field("pattern", PATTERN, "The pattern, by ID.");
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
        doc,
        fields,
        undo,
    }
}

/// Every command a client may send.
pub const COMMANDS: &[Spec] = &[
    spec(
        "setSample",
        "Load a sample into a sampler, or empty it.",
        Undo::Step,
        &[
            field("block", ID, "The sampler, by block ID."),
            field(
                "sample",
                Type::Nullable(&Type::Def(&SAMPLE_DEF)),
                "The sample; `null` empties it.",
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
        "Replace one bar of a track in a pattern; the rest is kept.",
        Undo::Step,
        &[
            TRACK,
            AT_PATTERN,
            field("bar", index(BARS), "Bar, from 0."),
            field(
                "steps",
                Type::List {
                    item: &STEP_OR_EMPTY,
                    min: BAR_STEPS,
                    max: Some(BAR_STEPS),
                },
                "Its steps.",
            ),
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
        "setLanes",
        "Replace a track's automation lanes in a pattern.",
        Undo::Merge,
        &[
            TRACK,
            AT_PATTERN,
            field("lanes", Type::Def(&LANES_DEF), "The lanes."),
        ],
    ),
    spec(
        "setLfos",
        "Replace a track's LFOs.",
        Undo::Merge,
        &[TRACK, field("lfos", Type::Def(&LFOS_DEF), "The LFOs.")],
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
        "Add a song: a copy of another's tempo, swing and rows, or empty.",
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
        "Replace a scene (capture, clear).",
        Undo::Merge,
        &[
            field("index", index(SCENES), "Scene, from 0."),
            field("params", Type::Def(&PARAMS_DEF), "The values it recalls."),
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
        "Remove an effect from its chain.",
        Undo::Structural,
        &[BLOCK],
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
        "Set the track whose notes duck a ducker.",
        Undo::Structural,
        &[
            BLOCK,
            field(
                "key",
                Type::Nullable(&ID),
                "The track, by ID; `null` for none.",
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
        "Make a track drum or melodic, or change its note or scale.",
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
        "Remove a track; its voice goes when no other track plays it.",
        Undo::Structural,
        &[TRACK],
    ),
    spec(
        "removeVoice",
        "Remove a voice and the tracks that play it.",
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

/// The entry for a command type.
pub fn find(name: &str) -> Option<&'static Spec> {
    COMMANDS.iter().find(|spec| spec.name == name)
}

/// Checks a command against the registry: its type is known, every field
/// is present and of its type and range, and it holds no other key.
pub fn check(value: &Value) -> Result<&'static Spec, ProjectError> {
    command(&Reader::root(value), 0)
}

fn command(r: &Reader<'_>, depth: usize) -> Result<&'static Spec, ProjectError> {
    let kind = r.field("type")?;
    let spec = find(kind.string()?).ok_or_else(|| kind.error("unknown command type"))?;
    if spec.undo == Undo::Batch && depth >= MAX_DEPTH {
        return Err(r.error("batch commands nested too deeply"));
    }
    object(r, spec.fields, Some("type"), depth)?;
    Ok(spec)
}

/// Checks a closed object: `fields`, and `tag` when given, and no other key.
fn object(
    r: &Reader<'_>,
    fields: &[Field],
    tag: Option<&str>,
    depth: usize,
) -> Result<(), ProjectError> {
    let entries = r
        .value
        .as_object()
        .ok_or_else(|| r.error("expected an object"))?;
    if let Some((key, value)) = entries
        .iter()
        .find(|(key, _)| tag != Some(key) && !fields.iter().any(|f| f.name == key))
    {
        return Err(r.child(key, value).error("unexpected key"));
    }
    for f in fields {
        match r.value.get(f.name) {
            None | Some(Value::Null) if !f.required => {}
            _ => check_type(&r.field(f.name)?, &f.ty, depth)?,
        }
    }
    Ok(())
}

/// The shape of an [`Type::Either`] that `value` names, by its first field.
fn shape<'a>(shapes: &'a [&'a [Field]], value: &Value) -> Option<&'a [Field]> {
    shapes.iter().copied().find(|shape| {
        let first = &shape[0];
        match (&first.ty, value.get(first.name)) {
            (Type::Literal(literal), Some(v)) => v.as_str() == Some(*literal),
            (_, found) => found.is_some(),
        }
    })
}

/// How a shape is named: its first field's literal, or else its key.
fn shape_name(shape: &[Field]) -> &'static str {
    match shape[0].ty {
        Type::Literal(literal) => literal,
        _ => shape[0].name,
    }
}

/// `n` as JSON writes it.
fn show(n: f64) -> String {
    Value::Number(n).to_string()
}

fn check_type(r: &Reader<'_>, ty: &Type, depth: usize) -> Result<(), ProjectError> {
    let whole = |r: &Reader<'_>| {
        let n = r.number()?;
        if n.fract() == 0.0 {
            Ok(n)
        } else {
            Err(r.error("expected a whole number"))
        }
    };
    match ty {
        Type::Bool => r.boolean().map(drop),
        Type::True => match r.value {
            Value::Bool(true) => Ok(()),
            _ => Err(r.error("expected true")),
        },
        Type::Number {
            min,
            max,
            below,
            unit: _,
        } => {
            let n = r.number()?;
            if n < *min || n > *max || (*below && n == *max) {
                let end = if *below { ".." } else { "..=" };
                return Err(r.out_of_range(&format!(
                    "{} outside {}{end}{}",
                    show(n),
                    show(*min),
                    show(*max)
                )));
            }
            Ok(())
        }
        Type::Id => {
            let n = whole(r)?;
            if !(0.0..=f64::from(u32::MAX)).contains(&n) {
                return Err(r.error(&format!("{} is not an ID", show(n))));
            }
            Ok(())
        }
        Type::Integer {
            min,
            max,
            step,
            unit: _,
        } => {
            let n = whole(r)?;
            if n < *min as f64 || n > *max as f64 {
                return Err(r.out_of_range(&format!("{} outside {min}..={max}", show(n))));
            }
            if n % *step as f64 != 0.0 {
                return Err(r.error(&format!("{} is not a multiple of {step}", show(n))));
            }
            Ok(())
        }
        Type::Among(values) => {
            let n = whole(r)?;
            if !values.iter().any(|&v| v as f64 == n) {
                let listed: Vec<String> = values.iter().map(i64::to_string).collect();
                return Err(r.error(&format!("{} is not one of {}", show(n), listed.join(", "))));
            }
            Ok(())
        }
        Type::Text { min, max } => {
            let text = r.string()?;
            let count = text.chars().count();
            if count < *min || count > *max {
                return Err(r.error(&format!("expected {min} to {max} characters")));
            }
            if text.chars().any(char::is_control) {
                return Err(r.error("expected no control characters"));
            }
            Ok(())
        }
        Type::Hash => match confu_assets::parse_key(r.string()?) {
            Some(_) => Ok(()),
            None => Err(r.error("expected 64 lowercase hex digits")),
        },
        Type::Choice(choices) => {
            let text = r.string()?;
            if choices.contains(&text) {
                Ok(())
            } else {
                Err(r.error(&format!("expected one of {}", choices.join(", "))))
            }
        }
        Type::Literal(literal) => {
            if r.string()? == *literal {
                Ok(())
            } else {
                Err(r.error(&format!("expected {literal}")))
            }
        }
        Type::Colour => check_colour(r.string()?).map_err(|why| r.error(&why)),
        Type::Module(family) => match registered(r.string()?) {
            Some(d) if d.block.family == *family => Ok(()),
            Some(_) => Err(r.error(&format!("expected a {} module", family.as_str()))),
            None => Err(r.error("unknown module type")),
        },
        Type::Param => {
            if r.string()?.is_empty() {
                Err(r.error("expected a param ID"))
            } else {
                Ok(())
            }
        }
        Type::Nullable(inner) => match r.value {
            Value::Null => Ok(()),
            _ => check_type(r, inner, depth),
        },
        Type::List { item, min, max } => {
            let items = r.items()?;
            if items.len() < *min || max.is_some_and(|max| items.len() > max) {
                let most = max.map_or(String::from("any number of"), |max| max.to_string());
                return Err(r.error(&format!("expected {min} to {most} items")));
            }
            items.iter().try_for_each(|i| check_type(i, item, depth))
        }
        Type::Tuple(types) => {
            let items = r.items()?;
            if items.len() != types.len() {
                return Err(r.error(&format!("expected {} items", types.len())));
            }
            items
                .iter()
                .zip(*types)
                .try_for_each(|(i, ty)| check_type(i, ty, depth))
        }
        Type::Object(fields) => object(r, fields, None, depth),
        Type::Either(shapes) => {
            if r.value.as_object().is_none() {
                return Err(r.error("expected an object"));
            }
            match shape(shapes, r.value) {
                Some(fields) => object(r, fields, None, depth),
                None => {
                    let names: Vec<&str> = shapes.iter().map(|s| shape_name(s)).collect();
                    Err(r.error(&format!("expected one of {}", names.join(", "))))
                }
            }
        }
        Type::Map { key, value, max } => {
            let entries = r
                .value
                .as_object()
                .ok_or_else(|| r.error("expected an object"))?;
            if let Some(max) = max
                && entries.len() > *max
            {
                return Err(r.error(&format!("expected at most {max} entries")));
            }
            for (k, v) in entries {
                let entry = r.child(k, v);
                match key {
                    Key::Id if k.parse::<u32>().map(|id| id.to_string()).as_ref() != Ok(k) => {
                        return Err(entry.error("expected a block ID key"));
                    }
                    Key::Param if k.is_empty() => {
                        return Err(entry.error("expected a param ID key"));
                    }
                    _ => {}
                }
                check_type(&entry, value, depth)?;
            }
            Ok(())
        }
        Type::Def(def) => check_type(r, &def.ty, depth),
        Type::Command => command(r, depth + 1).map(drop),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use alloc::collections::BTreeSet;
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;

    use super::*;
    use crate::project::TRACK_COLOURS;
    use crate::request::tests::samples;
    use crate::{Command, StepEdit};

    /// Values a type accepts, its bounds included, and values just past
    /// them that it refuses.
    #[derive(Default)]
    pub(crate) struct Cases {
        pub(crate) ok: Vec<Value>,
        pub(crate) bad: Vec<Value>,
    }

    fn num(n: f64) -> Value {
        Value::Number(n)
    }

    fn repeat(value: &Value, n: usize) -> Value {
        Value::Array(vec![value.clone(); n])
    }

    fn module(family: Family) -> &'static str {
        confu_modules::REGISTRY
            .iter()
            .find(|d| d.block.family == family)
            .expect("a module of each family a command names")
            .id
    }

    fn cases(ty: &Type) -> Cases {
        let (ok, bad) = match ty {
            Type::Bool => (vec![false.into(), true.into()], vec![num(1.0)]),
            Type::True => (vec![true.into()], vec![false.into()]),
            Type::Number {
                min, max, below, ..
            } => {
                let mut ok = vec![num(0f64.clamp(*min, *max))];
                let mut bad = vec![Value::from("0")];
                if min.is_finite() {
                    ok.push(num(*min));
                    bad.push(num(min.next_down()));
                }
                if max.is_finite() {
                    if *below {
                        ok.push(num(max.next_down()));
                        bad.push(num(*max));
                    } else {
                        ok.push(num(*max));
                        bad.push(num(max.next_up()));
                    }
                }
                (ok, bad)
            }
            Type::Id => (
                vec![num(0.0), num(f64::from(u32::MAX))],
                vec![num(-1.0), num(f64::from(u32::MAX) + 1.0), num(0.5)],
            ),
            Type::Integer { min, max, step, .. } => {
                let (min, max) = (*min as f64, *max as f64);
                let base = 0f64.clamp(min, max);
                let mut bad = vec![num(min - 1.0), num(max + 1.0), num(base + 0.5)];
                if *step > 1 {
                    bad.push(num(min + 1.0));
                }
                (vec![num(base), num(min), num(max)], bad)
            }
            Type::Among(values) => {
                let (first, last) = (values[0], values[values.len() - 1]);
                let mut bad = vec![num(last as f64 + 1.0), num(first as f64 + 0.5)];
                bad.extend(
                    (first..last)
                        .find(|n| !values.contains(n))
                        .map(|gap| num(gap as f64)),
                );
                (values.iter().map(|&v| num(v as f64)).collect(), bad)
            }
            Type::Text { min, max } => {
                let text = |n: usize| Value::from("é".repeat(n));
                let mut bad = vec![text(max + 1), Value::from("a\u{7}")];
                bad.extend(min.checked_sub(1).map(text));
                (vec![text(*min), text(*max)], bad)
            }
            Type::Hash => (
                vec![Value::from("0a".repeat(32))],
                vec![Value::from("0A".repeat(32)), Value::from("0".repeat(63))],
            ),
            Type::Choice(choices) => (
                choices.iter().map(|&c| Value::from(c)).collect(),
                vec![Value::from("")],
            ),
            Type::Literal(literal) => (
                vec![Value::from(*literal)],
                vec![Value::from(format!("{literal}s"))],
            ),
            Type::Colour => {
                let mut ok: Vec<Value> = TRACK_COLOURS.iter().map(|&c| Value::from(c)).collect();
                ok.push(Value::from("#a1b2c3"));
                let bad = ["#A1B2C3", "#a1b2c", "red"].map(Value::from).to_vec();
                (ok, bad)
            }
            Type::Module(family) => {
                let other = match family {
                    Family::Sound => Family::Effect,
                    _ => Family::Sound,
                };
                (
                    vec![Value::from(module(*family))],
                    vec![Value::from(module(other)), Value::from("confu.none")],
                )
            }
            Type::Param => (vec![Value::from("cutoff")], vec![Value::from("")]),
            Type::Nullable(inner) => {
                let mut c = cases(inner);
                c.ok.push(Value::Null);
                return c;
            }
            Type::List { item, min, max } => {
                let item = cases(item);
                let n = (*min).max(1).min(max.unwrap_or(usize::MAX));
                let mut ok: Vec<Value> = item.ok.iter().map(|v| repeat(v, n)).collect();
                let mut bad: Vec<Value> = item.bad.iter().map(|v| repeat(v, n)).collect();
                ok.push(repeat(&item.ok[0], *min));
                bad.extend(min.checked_sub(1).map(|n| repeat(&item.ok[0], n)));
                if let Some(max) = max {
                    ok.push(repeat(&item.ok[0], *max));
                    bad.push(repeat(&item.ok[0], max + 1));
                }
                (ok, bad)
            }
            Type::Tuple(types) => {
                let items: Vec<Cases> = types.iter().map(cases).collect();
                let base: Vec<Value> = items.iter().map(|c| c.ok[0].clone()).collect();
                let with = |i: usize, v: &Value| {
                    let mut items = base.clone();
                    items[i] = v.clone();
                    Value::Array(items)
                };
                let mut ok = vec![Value::Array(base.clone())];
                let mut bad = vec![Value::Array(base[1..].to_vec())];
                for (i, c) in items.iter().enumerate() {
                    ok.extend(c.ok.iter().map(|v| with(i, v)));
                    bad.extend(c.bad.iter().map(|v| with(i, v)));
                }
                (ok, bad)
            }
            Type::Object(fields) => return object_cases(fields, None),
            Type::Either(shapes) => {
                let mut c = Cases {
                    ok: Vec::new(),
                    bad: vec![Value::Object(Vec::new())],
                };
                for shape in *shapes {
                    let s = object_cases(shape, None);
                    c.ok.extend(s.ok);
                    c.bad.extend(s.bad);
                }
                return c;
            }
            Type::Map { key, value, max } => {
                let value = cases(value);
                let key_of = |i: usize| match key {
                    Key::Id => format!("{i}"),
                    Key::Param => format!("p{i}"),
                };
                let one = |k: &str, v: &Value| Value::Object(vec![(k.into(), v.clone())]);
                let mut ok = vec![Value::Object(Vec::new())];
                ok.extend(value.ok.iter().map(|v| one(&key_of(3), v)));
                let mut bad: Vec<Value> = value.bad.iter().map(|v| one(&key_of(3), v)).collect();
                let bad_keys: &[&str] = match key {
                    Key::Id => &["03", "-1", "4294967296", "x"],
                    Key::Param => &[""],
                };
                bad.extend(bad_keys.iter().map(|k| one(k, &value.ok[0])));
                if let Some(max) = max {
                    let entries = |n: usize| {
                        Value::Object((0..n).map(|i| (key_of(i), value.ok[0].clone())).collect())
                    };
                    ok.push(entries(*max));
                    bad.push(entries(max + 1));
                }
                (ok, bad)
            }
            Type::Def(def) => return cases(&def.ty),
            Type::Command => (
                vec![confu_json::parse(r#"{"type":"setSwing","song":0,"swing":0}"#).unwrap()],
                vec![confu_json::parse(r#"{"type":"setSwung","value":0}"#).unwrap()],
            ),
        };
        Cases { ok, bad }
    }

    /// Cases of a closed object: every field at each value its type
    /// accepts, optional ones absent and null; one field past its bounds,
    /// a required one missing, a key too many.
    fn object_cases(fields: &[Field], tag: Option<(&str, &str)>) -> Cases {
        let each: Vec<Cases> = fields.iter().map(|f| cases(&f.ty)).collect();
        let build = |change: Option<(usize, Option<&Value>)>| {
            let mut entries: Vec<(String, Value)> = tag
                .map(|(k, v)| (k.into(), Value::from(v)))
                .into_iter()
                .collect();
            for (i, f) in fields.iter().enumerate() {
                match change {
                    Some((at, None)) if at == i => {}
                    Some((at, Some(v))) if at == i => entries.push((f.name.into(), v.clone())),
                    _ => entries.push((f.name.into(), each[i].ok[0].clone())),
                }
            }
            Value::Object(entries)
        };
        let mut c = Cases {
            ok: vec![build(None)],
            bad: Vec::new(),
        };
        for (i, f) in fields.iter().enumerate() {
            c.ok.extend(each[i].ok.iter().map(|v| build(Some((i, Some(v))))));
            c.bad
                .extend(each[i].bad.iter().map(|v| build(Some((i, Some(v))))));
            if f.required {
                c.bad.push(build(Some((i, None))));
            } else {
                c.ok.push(build(Some((i, None))));
                c.ok.push(build(Some((i, Some(&Value::Null)))));
            }
        }
        let Value::Object(mut extra) = build(None) else {
            unreachable!()
        };
        extra.push(("stray".into(), num(1.0)));
        c.bad.push(Value::Object(extra));
        c
    }

    pub(crate) fn command_cases(spec: &Spec) -> Cases {
        object_cases(spec.fields, Some(("type", spec.name)))
    }

    /// D1: the samples cover the registry, one command of each type at
    /// least, and each matches its entry.
    #[test]
    fn pattern_d1_the_samples_cover_the_registry() {
        let mut seen = BTreeSet::new();
        for text in samples() {
            let value = confu_json::parse(text).unwrap();
            let spec = check(&value).unwrap_or_else(|e| panic!("{text}: {e:?}"));
            assert_eq!(Some(spec.name), value.get("type").and_then(Value::as_str));
            seen.insert(spec.name);
        }
        let all: BTreeSet<&str> = COMMANDS.iter().map(|s| s.name).collect();
        assert_eq!(seen, all);
        assert_eq!(all.len(), COMMANDS.len(), "a command type listed twice");
    }

    /// D1: what the registry accepts, the decoder decodes and the writer
    /// writes back; what it refuses at a bound, a missing field or a stray
    /// key, decoding refuses too.
    #[test]
    fn pattern_d1_the_decoder_agrees_with_the_registry() {
        for spec in COMMANDS {
            let c = command_cases(spec);
            for value in &c.ok {
                assert!(check(value).is_ok(), "{}: {value}", spec.name);
                let command = Command::from_value(value)
                    .unwrap_or_else(|e| panic!("{}: {value}: {e:?}", spec.name));
                assert_eq!(
                    Command::from_value(&command.to_value()).as_ref(),
                    Ok(&command),
                    "{value}"
                );
            }
            for value in &c.bad {
                assert!(check(value).is_err(), "{}: accepted {value}", spec.name);
                assert!(
                    Command::from_value(value).is_err(),
                    "{}: decoded {value}",
                    spec.name
                );
            }
        }
    }

    /// D1: each command's undo kind is how history treats it: merged by
    /// target, one step each, a topology edit, or a batch.
    #[test]
    fn pattern_d1_undo_kinds_agree_with_history() {
        for spec in COMMANDS {
            for value in command_cases(spec).ok {
                let command = Command::from_value(&value).unwrap();
                let topology = matches!(command, Command::Topology(_));
                let batch = matches!(command, Command::Batch(_));
                let played = matches!(
                    command,
                    Command::EditStep {
                        edit: StepEdit::Played { .. },
                        ..
                    }
                );
                let agrees = match spec.undo {
                    Undo::Merge => command.target().is_some() || played,
                    Undo::Step => command.target().is_none() && !topology && !batch,
                    Undo::Structural => topology,
                    Undo::Batch => batch,
                };
                assert!(agrees, "{}: {:?} for {value}", spec.name, spec.undo);
            }
        }
    }

    /// Batches nest at most [`MAX_DEPTH`] deep.
    #[test]
    fn batches_nest_to_a_bound() {
        let nested = |depth: usize| {
            let mut text = String::from(r#"{"type":"setSwing","song":0,"swing":0}"#);
            for _ in 0..depth {
                text = format!(r#"{{"type":"batch","commands":[{text}]}}"#);
            }
            confu_json::parse(&text).unwrap()
        };
        assert!(Command::from_value(&nested(MAX_DEPTH)).is_ok());
        let deep = Command::from_value(&nested(MAX_DEPTH + 1)).unwrap_err();
        assert!(
            matches!(&deep, ProjectError::Schema { message, .. } if message == "batch commands nested too deeply"),
            "{deep:?}"
        );
    }

    /// Every way the table could contradict itself: shapes of an
    /// [`Type::Either`] it cannot tell apart, repeated field names, empty
    /// ranges.
    #[test]
    fn the_table_is_well_formed() {
        fn walk(ty: &Type) {
            match ty {
                Type::Number { min, max, .. } => assert!(min < max),
                Type::Integer { min, max, step, .. } => {
                    assert!(min <= max && *step >= 1);
                    assert!(min % step == 0 && max % step == 0, "bounds off the step");
                }
                Type::Among(values) => assert!(values.windows(2).all(|w| w[0] < w[1])),
                Type::Text { min, max } => assert!(min <= max),
                Type::Choice(choices) => assert!(!choices.is_empty()),
                Type::Nullable(inner) => {
                    assert!(!matches!(inner, Type::Nullable(_)));
                    walk(inner);
                }
                Type::List { item, min, max } => {
                    assert!(max.is_none_or(|max| *min <= max));
                    walk(item);
                }
                Type::Tuple(types) => types.iter().for_each(walk),
                Type::Object(fields) => fields_well_formed(fields),
                Type::Either(shapes) => {
                    let mut tags = BTreeSet::new();
                    for shape in *shapes {
                        assert!(shape[0].required);
                        assert!(tags.insert(shape_name(shape)), "two shapes named the same");
                        fields_well_formed(shape);
                    }
                    let literal = shapes.iter().map(|s| matches!(s[0].ty, Type::Literal(_)));
                    assert!(
                        literal.clone().all(|l| l) || literal.clone().all(|l| !l),
                        "shapes told apart one way"
                    );
                }
                Type::Map { value, .. } => walk(value),
                Type::Def(def) => walk(&def.ty),
                _ => {}
            }
        }
        fn fields_well_formed(fields: &[Field]) {
            let names: BTreeSet<&str> = fields.iter().map(|f| f.name).collect();
            assert_eq!(names.len(), fields.len(), "a field listed twice");
            assert!(!names.contains("type"));
            fields.iter().for_each(|f| walk(&f.ty));
        }
        for spec in COMMANDS {
            fields_well_formed(spec.fields);
        }
        for def in DEFS {
            walk(&def.ty);
        }
    }
}
