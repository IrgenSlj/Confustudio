//! What the tools in plain words take, described for a small model: few
//! fields, each with an example of what to write.

use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;

use super::{closed, integer, text};
use crate::envelope::MAX_BATCH;
use crate::plain::{HITS, TURNS};
use crate::server::object;

fn word(doc: &str, words: &[&str]) -> Value {
    let words = words.iter().map(|w| Value::from(*w)).collect();
    object(vec![
        ("type", Value::from("string")),
        ("enum", Value::Array(words)),
        ("description", Value::from(doc)),
    ])
}

/// A list of changes with these fields.
fn changes(fields: Vec<(&str, Value)>, required: &[&str]) -> (&'static str, Value) {
    let list = object(vec![
        ("type", Value::from("array")),
        ("minItems", Value::from(1.0)),
        ("maxItems", Value::from(MAX_BATCH as f64)),
        ("items", closed(fields, required)),
    ]);
    ("changes", list)
}

/// The schema of `tool`, if it is one of the four.
pub(super) fn schema(tool: &str) -> Option<Value> {
    Some(match tool {
        "look" => closed(
            vec![
                ("pattern", text("A pattern's name.")),
                ("section", text("Or a section's, as `Groove (2)`.")),
                ("track", text("A track's name.")),
            ],
            &[],
        ),
        "hits" => {
            let does = "set: exactly these; add and remove: these too; clear: none; later and \
                 earlier: move all by `by` steps, going round; thin: take out every second hit; \
                 higher and lower: move all notes by `by` semitones; soft, hard and normal: how \
                 hard these hits are, or all";
            let steps = "As `look` writes them: `1 5 9 13`, with notes `1 A1, 5 C2+E2`; `3 soft` \
                 or `7 hard`; or `every beat`, `beats 2 4`, `off-beats`";
            let change = vec![
                ("track", text("Its name, such as Kick.")),
                ("do", word(does, &HITS)),
                ("steps", text(steps)),
                ("by", integer("1 if left out")),
            ];
            closed(
                vec![
                    (
                        "pattern",
                        text("Its name: changes every section that plays it."),
                    ),
                    (
                        "section",
                        text("Or a section's name, as `Groove (2)`: changes that one alone."),
                    ),
                    changes(change, &["track", "do"]),
                ],
                &["changes"],
            )
        }
        "sound" => {
            let track = "Its name; or a group, a return, `Master` or `Song` (Tempo, Swing).";
            let to = "The new value, as `look` writes it: `-6 dB`, `450`, `on`; for a drum's Kit \
                 `808`, `909`, `Jungle`...";
            let ways = TURNS.map(|(name, _)| name);
            let change = vec![
                ("track", text(track)),
                (
                    "control",
                    text("Its name: Volume, Mute, Pan, Cutoff, Reverb Send, Kit..."),
                ),
                ("to", text(to)),
                ("by", text("Or a change: `+3 dB`, `-20%`")),
                ("turn", word("Or just a direction", &ways)),
            ];
            closed(vec![changes(change, &["track", "control"])], &["changes"])
        }
        "arrange" => closed(
            vec![
                ("section", text("Its name.")),
                (
                    "do",
                    word("What to do with it", &["move", "copy", "remove", "bars"]),
                ),
                ("before", text("Put it before this section")),
                ("after", text("Or after this one")),
                ("bars", integer("How long it is, in bars")),
            ],
            &["section", "do"],
        ),
        _ => return None,
    })
}
