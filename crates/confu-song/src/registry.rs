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
use crate::automation::{CURVE_POINTS, MAX_POINTS};
use crate::pages::PAGE_STEPS;
use crate::project::{
    CHORD_SPAN, CONDITIONS, End, HIT_LENGTH, HIT_TIME, MAX_BARS, MAX_CHORD, MAX_HITS, MAX_LOCKS,
    MAX_PATTERNS, MAX_RATCHET, MAX_SONGS, MICRO_RANGE, NOTE_LENGTH, PATTERN_NAME, Reader,
    SAMPLE_NAME, SCENES, SECTION_STEPS, SONG_NAME, SONG_ROWS, STEPS, TEMPO_RANGE, TRACK_NAME,
    check_colour, registered,
};
use crate::project::{INPUTS, MIDI_CHANNELS};
use crate::scale::Shape;
use crate::topology::{GROUP_NAME, MAX_BLOCKS, MAX_RETURNS};
use crate::tuning::{CENTS, KEYS, TUNING_NAME, TUNING_NOTES};

mod reference;
mod schema;

pub use reference::reference;
pub use schema::{command_schema, schema};

/// Raised when a command or field changes meaning or goes away; adding
/// one does not.
pub const VERSION: u32 = 5;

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
    /// Any one of these.
    Any(&'static [Type]),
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

/// `doc` where the registry is printed. The browser only checks commands
/// against it, so its download leaves the words out.
const fn kept(doc: &'static str) -> &'static str {
    if cfg!(target_family = "wasm") {
        ""
    } else {
        doc
    }
}

const fn field(name: &'static str, ty: Type, doc: &'static str) -> Field {
    Field {
        name,
        doc: kept(doc),
        ty,
        required: true,
    }
}

const fn optional(name: &'static str, ty: Type, doc: &'static str) -> Field {
    Field {
        name,
        doc: kept(doc),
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
    doc: kept("One step that plays; `null` in its place is an empty step."),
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
        optional(
            "hits",
            Type::List {
                item: &Type::Tuple(&[
                    number(HIT_TIME.0, HIT_TIME.1, "steps"),
                    SEMITONES,
                    UNIT,
                    number(HIT_LENGTH.0, HIT_LENGTH.1, "steps"),
                ]),
                min: 0,
                max: Some(MAX_HITS),
            },
            "Hits as they were played, `[time, note, velocity, length]`, ascending: \
             from the step's start and its note, and a share of its velocity. They \
             play in place of its note, chord, ratchet and length, which it then \
             leaves plain.",
        ),
    ]),
};

const STEP_OR_EMPTY: Type = Type::Nullable(&Type::Def(&STEP_DEF));

/// What a pedal with a key follows.
pub const KEY_DEF: Def = Def {
    name: "key",
    doc: kept(
        "What a ducker or a compressor follows: a track's notes, its sound before the mixer, or \
          a return's sound. A return keys only the master's pedals and other returns, and nothing \
          follows itself.",
    ),
    ty: Type::Either(&[
        &[field("notes", ID, "The track whose notes it follows.")],
        &[field("sound", ID, "The track whose sound it follows.")],
        &[field(
            "return",
            SEND,
            "The return it follows, by send, from 0 (A).",
        )],
    ]),
};

/// An insert: an effect in a chain.
pub const INSERT_DEF: Def = Def {
    name: "insert",
    doc: kept("An effect in a chain."),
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
        optional(
            "key",
            Type::Def(&KEY_DEF),
            "What a ducker or a compressor follows in place of its input.",
        ),
    ]),
};

/// The instrument that starts a voice.
pub const INSTRUMENT_DEF: Def = Def {
    name: "instrument",
    doc: kept("The instrument at the head of a voice."),
    ty: Type::Object(&[
        field("id", ID, "Its block ID, unused in the song."),
        field("module", Type::Module(Family::Sound), "Its module."),
    ]),
};

/// A voice: a mixer channel and its chain.
pub const VOICE_DEF: Def = Def {
    name: "voice",
    doc: kept("A mixer channel with its instrument and inserts."),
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

const DRUM: Field = field("kind", Type::Literal("drum"), "A drum track: one note.");
const DRUM_NOTE: Field = field("note", integer(0, 127, ""), "The MIDI note it plays.");
const MELODIC: Field = field(
    "kind",
    Type::Literal("melodic"),
    "A melodic track: notes on a scale.",
);
const KIT: Field = field(
    "kind",
    Type::Literal("kit"),
    "A kit track: a step's notes are pads, each a sound of its own.",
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

/// What a track plays: one drum note, a melodic scale or a kit's pads.
pub const MACHINE_DEF: Def = Def {
    name: "machine",
    doc: kept("What a track plays: one drum note, notes on a scale, or a kit's pads."),
    ty: Type::Either(&[
        &[DRUM, DRUM_NOTE],
        &[MELODIC, ROOT, ROWS, GATE_FIELD],
        &[KIT],
    ]),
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
    doc: kept("A new track, with no steps yet."),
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
        &[KIT, TRACK_NAME_FIELD, TRACK_ID, TRACK_INSTRUMENT],
    ]),
};

/// Where a block sits.
pub const CHAIN_DEF: Def = Def {
    name: "chain",
    doc: kept("A chain of inserts."),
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

/// Where a curve's point stands.
const PLACE: Type = below(0.0, SECTION_STEPS as f64, "steps");

/// A control's curve in a pattern or a section.
pub const CURVE_DEF: Def = Def {
    name: "curve",
    doc: kept(
        "Points ascending in steps, below 64 in a pattern, or in sixteenths of a whole \
         section, with values in the control's own unit, as `setParam` takes \
         them. `[at, value]` draws a line to the next point, a third item from -1 to 1 bends \
         it, `[at, value, \"hold\"]` stays, and `[at, null]` lets go: the control's own value \
         rules until the next point. The first value counts from the loop's start and the last \
         to its end. Switches and choices always hold.",
    ),
    ty: Type::List {
        item: &Type::Any(&[
            Type::Tuple(&[PLACE, Type::Nullable(&ANY)]),
            Type::Tuple(&[PLACE, ANY, number(-1.0, 1.0, "")]),
            Type::Tuple(&[PLACE, ANY, Type::Literal("hold")]),
        ]),
        min: 1,
        max: Some(CURVE_POINTS),
    },
};

/// One cycle of a modulator's wave.
pub const SHAPE_DEF: Def = Def {
    name: "shape",
    doc: kept(
        "One cycle as breakpoints `[at, value, tension]`, ascending in `at`; \
          tension bends the segment after it.",
    ),
    ty: Type::List {
        item: &Type::Tuple(&[
            below(0.0, 1.0, ""),
            number(-1.0, 1.0, ""),
            number(-1.0, 1.0, ""),
        ]),
        min: 1,
        max: Some(MAX_POINTS),
    },
};

/// A modulator.
pub const MODULATOR_DEF: Def = Def {
    name: "modulator",
    doc: kept("A block that makes no sound: `setRoute` joins it to the params it moves."),
    ty: Type::Object(&[
        field("id", ID, "Its block ID, unused in the song."),
        field("module", Type::Choice(&["confu.lfo"]), "Its module."),
        field("track", ID, "The track whose notes it hears, by ID."),
        field("shape", Type::Def(&SHAPE_DEF), "Its wave."),
    ]),
};

/// One way of the stick.
const PUSH: Type = Type::Object(&[
    field("param", Type::Param, "A param of the track's instrument."),
    field(
        "amount",
        number(-1.0, 1.0, ""),
        "How much of the param's range the whole way moves it.",
    ),
]);

/// What the stick moves on a track.
pub const STICK_DEF: Def = Def {
    name: "stick",
    doc: "What each way of the stick moves; one left out moves nothing.",
    ty: Type::Object(&[
        optional("up", PUSH, "Pushed up."),
        optional("down", PUSH, "Pushed down."),
        optional("left", PUSH, "Pushed left."),
        optional("right", PUSH, "Pushed right."),
    ]),
};

/// What a knob of MIDI gear turns.
pub const TURNED_DEF: Def = Def {
    name: "turned",
    doc: "A control a knob of MIDI gear turns.",
    ty: Type::Object(&[
        optional(
            "block",
            ID,
            "Its block; left out, it is the playing song's `tempo` or `swing`.",
        ),
        field(
            "param",
            Type::Param,
            "The param, or the `swing` of a track or a group.",
        ),
    ]),
};

/// A key and a scale.
pub const SCALE_DEF: Def = Def {
    name: "scale",
    doc: "A key and the scale on it, for every melodic track.",
    ty: Type::Object(&[
        field(
            "key",
            integer(0, 11, "semitones"),
            "The key's note, from C.",
        ),
        field("shape", Type::Choice(&Shape::NAMES), "The scale."),
    ]),
};

/// Which pitch each key plays.
pub const TUNING_DEF: Def = Def {
    name: "tuning",
    doc: "A scale and the keys that play it, as `.scl` and `.kbm` files tell them.",
    ty: Type::Object(&[
        field(
            "name",
            Type::Text {
                min: 1,
                max: TUNING_NAME,
            },
            "What it is called.",
        ),
        field(
            "cents",
            Type::List {
                item: &number(-CENTS, CENTS, "cents"),
                min: 1,
                max: Some(TUNING_NOTES),
            },
            "Its notes above the first; the last is the period, 1200 for an octave.",
        ),
        optional(
            "keys",
            Type::Def(&TUNING_KEYS_DEF),
            "Which key plays which note; left out, each plays the next from middle C up.",
        ),
    ]),
};

/// Which key plays which note of a tuning.
pub const TUNING_KEYS_DEF: Def = Def {
    name: "keymap",
    doc: "Which key plays which note of a tuning.",
    ty: Type::Object(&[
        field("first", KEY, "The first key it tunes; those below stay."),
        field("last", KEY, "The last key it tunes; those above stay."),
        field("middle", KEY, "The key of the scale's first note."),
        field("reference", KEY, "The key whose pitch is known."),
        field(
            "turn",
            NOTE,
            "The notes from one turn of `notes` to the next: an octave's.",
        ),
        field("hertz", number(1.0, 20_000.0, "Hz"), "The known pitch."),
        field(
            "notes",
            Type::List {
                item: &Type::Nullable(&NOTE),
                min: 0,
                max: Some(KEYS),
            },
            "The note each key plays from the middle up, over and over; `null` plays \
             nothing. Empty: every key plays the next note.",
        ),
    ]),
};
const KEY: Type = integer(0, KEYS as i64 - 1, "");
const NOTE: Type = integer(0, TUNING_NOTES as i64, "");

/// Param values by block.
pub const PARAMS_DEF: Def = Def {
    name: "params",
    doc: kept("Param values: block ID → param ID → value in the param's range."),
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
    doc: kept("A row of a song: a pattern played for some bars."),
    ty: Type::Object(&[
        field("pattern", PATTERN, "The pattern, by ID."),
        field("bars", integer(1, MAX_BARS as i64, "bars"), "Length."),
        optional(
            "signature",
            SIGNATURE,
            "Its own time signature; absent follows the song's.",
        ),
        optional(
            "tracks",
            Type::Map {
                key: Key::Id,
                value: &PATTERN,
                max: None,
            },
            "The tracks that play another pattern here: track ID → pattern.",
        ),
        optional(
            "curves",
            Type::Map {
                key: Key::Id,
                value: &Type::Map {
                    key: Key::Param,
                    value: &Type::Def(&CURVE_DEF),
                    max: None,
                },
                max: None,
            },
            "Its own curves, which play over the pattern's: block ID → param ID → curve.",
        ),
    ]),
};

/// A time signature: every one of [`Signature::all`], in its order.
const SIGNATURE: Type = Type::Choice(&[
    "2/4", "3/4", "4/4", "5/4", "6/4", "7/4", "4/8", "5/8", "6/8", "7/8", "8/8", "9/8", "10/8",
    "11/8", "12/8", "13/8", "14/8", "15/8",
]);

/// Every shared shape, in reference order.
pub const DEFS: [&Def; 22] = [
    &STEP_DEF,
    &MACHINE_DEF,
    &TRACK_DEF,
    &INSTRUMENT_DEF,
    &KEY_DEF,
    &INSERT_DEF,
    &VOICE_DEF,
    &CHAIN_DEF,
    &SAMPLE_DEF,
    &REGION_DEF,
    &SOUND_DEF,
    &CURVE_DEF,
    &SHAPE_DEF,
    &MODULATOR_DEF,
    &STICK_DEF,
    &TURNED_DEF,
    &DICE_DEF,
    &SCALE_DEF,
    &TUNING_DEF,
    &TUNING_KEYS_DEF,
    &PARAMS_DEF,
    &ROW_DEF,
];

mod commands;
pub use commands::COMMANDS;
mod dice;
pub use dice::DICE_DEF;
mod sounds;
pub use sounds::{REGION_DEF, SAMPLE_DEF, SOUND_DEF};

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
    if let Some((_, value)) = entries
        .iter()
        .find(|(key, _)| tag != Some(key) && !fields.iter().any(|f| f.name == key))
    {
        return Err(r.child(value).error("unexpected key"));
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
        Type::Any(types) => {
            // The first says what is wrong: it is the plainest.
            let first = check_type(r, &types[0], depth);
            let mut rest = types[1..].iter();
            match rest.any(|ty| check_type(r, ty, depth).is_ok()) {
                true => Ok(()),
                false => first,
            }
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
                let entry = r.child(v);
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
pub(crate) mod tests;
