//! What the tools in plain words take, described for a small model: few
//! fields, each with an example of what to write.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;

use super::closed;
use crate::plain::{HITS, TURNS, addable};
use crate::server::object;

// No limits here: a short list is read better, and the server holds them.
fn typed(kind: &str, doc: &str) -> Value {
    object(vec![
        ("type", Value::from(kind)),
        ("description", Value::from(doc)),
    ])
}

pub(crate) fn text(doc: &str) -> Value {
    typed("string", doc)
}

fn integer(doc: &str) -> Value {
    typed("integer", doc)
}

pub(crate) fn word(doc: &str, words: &[&str]) -> Value {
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
        ("items", closed(fields, required)),
    ]);
    ("changes", list)
}

/// The schema of `tool`, if it is one of the five.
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
                 earlier: move all by `by` steps, going round; thin: drop every second hit; \
                 higher and lower: all notes by `by` semitones; soft, hard and normal: how \
                 hard these are, or all";
            let steps = "As `look` writes them: `1 5 9 13`, with notes `1 A1, 5 C2+E2 for 4` (steps long); `3 soft` \
                 or `7 hard`; or `every beat`, `beats 2 4`, `off-beats` (3 7 11 15)";
            let change = vec![
                ("track", text("Its name.")),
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
                        text("Or a section's, as `Groove (2)`: that one alone."),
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
        "add" => {
            let names = addable();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            closed(
                vec![
                    ("what", word("Instrument or effect", &names)),
                    ("name", text("The new track's name, 8 letters at most")),
                    (
                        "track",
                        text("What gets the effect; a group or `Master` too"),
                    ),
                    ("instead", text("The track it replaces")),
                ],
                &["what"],
            )
        }
        "arrange" => closed(
            vec![
                ("section", text("Its name.")),
                (
                    "do",
                    word("What to do", &["move", "copy", "remove", "bars"]),
                ),
                ("before", text("Before this section")),
                ("after", text("Or after this one")),
                ("bars", integer("Its length")),
            ],
            &["section", "do"],
        ),
        _ => return None,
    })
}
