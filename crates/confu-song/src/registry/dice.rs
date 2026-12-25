//! The entry for what a track rolls in a pattern.

use super::{Def, STEP, Type, UNIT, field, integer, optional};
use crate::STEPS;

const SEED: Type = integer(0, u32::MAX as i64, "");

/// What a track rolls in a pattern.
pub const DICE_DEF: Def = Def {
    name: "dice",
    doc: "What a track rolls in a pattern; one left out rolls nothing.",
    ty: Type::Object(&[
        optional(
            "deal",
            Type::Object(&[
                field("random", Type::Bool, "On any steps, else evenly spread."),
                field(
                    "hits",
                    integer(1, STEPS as i64, "steps"),
                    "Steps that play.",
                ),
                field("turn", STEP, "Steps the rhythm is turned later by."),
                field("notes", Type::Bool, "Notes from the song's scale."),
                field("seed", SEED, "What the random steps and notes come from."),
            ]),
            "The rhythm its steps were dealt. It changes no step itself: `setSteps` does.",
        ),
        optional(
            "vary",
            Type::Object(&[
                field("velocity", UNIT, "How much louder and softer."),
                field("timing", UNIT, "How much early and late."),
                field("length", UNIT, "How much longer and shorter."),
                field(
                    "seed",
                    SEED,
                    "What the variation comes from: the same always plays the same.",
                ),
            ]),
            "How its steps vary as they play; the steps stay as they are.",
        ),
    ]),
};
