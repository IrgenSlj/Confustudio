//! The shapes of what moves and tunes a song: curves, modulators, the stick,
//! the knobs of MIDI gear, scales and tunings.

use super::*;
use crate::automation::{CURVE_POINTS, MAX_POINTS};
use crate::scale::Shape;
use crate::tuning::{CENTS, KEYS, TUNING_NAME, TUNING_NOTES};

/// Where a curve's point stands.
const PLACE: Type = below(0.0, SECTION_STEPS as f64, "steps");

/// A control's curve in a pattern or a section.
pub const CURVE_DEF: Def = Def {
    name: "curve",
    doc: kept(
        "Its points alone, or an object with `points`, and `every`, \"bar\" or \"beat\", where \
         a pattern's curve goes round that often from the pattern's start, and `off`, \
         true where it is kept but not played.",
    ),
    ty: Type::Any(&[
        Type::Def(&POINTS_DEF),
        Type::Object(&[
            field("points", Type::Def(&POINTS_DEF), "Its points."),
            optional(
                "every",
                Type::Choice(&["bar", "beat"]),
                "How often it goes round.",
            ),
            optional("off", Type::Bool, "Whether it is kept but not played."),
        ]),
    ]),
};

/// What a curve goes through.
pub const POINTS_DEF: Def = Def {
    name: "points",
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
