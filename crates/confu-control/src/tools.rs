//! The tools an agent gets over MCP: each names a method of the dispatcher.

pub(crate) mod plain;

use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_song::PADS;

use crate::Scopes;
use crate::envelope::{MAX_BATCH, MAX_STRING};
use crate::server::object;

/// A tool: a method of the protocol, described for a model.
pub(crate) struct Tool {
    pub(crate) name: &'static str,
    pub(crate) title: &'static str,
    pub(crate) method: &'static str,
    pub(crate) doc: &'static str,
    /// Whether it only reads, whether it may destroy, whether repeating it
    /// changes nothing more.
    pub(crate) hints: (bool, bool, bool),
    /// Whether it speaks in names and sentences and needs no ID and no
    /// revision: the few that are enough for most jobs.
    pub(crate) plain: bool,
}

/// Which tools a client gets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Set {
    /// Only the plain ones: a short list that a small model gets right.
    #[default]
    Plain,
    /// Every tool, the plain ones first.
    Full,
}

impl Set {
    /// Its tools.
    pub(crate) fn tools(self) -> impl Iterator<Item = &'static Tool> {
        (TOOLS.iter()).filter(move |tool| tool.plain || self == Self::Full)
    }
}

pub(crate) static TOOLS: [Tool; 19] = [
    Tool {
        name: "look",
        title: "Look at the song",
        method: "doc.look",
        doc: "Read before you answer or change. Without arguments: the song, its tracks with their \
              effects, its sections. With `pattern` or `section`: every track's hits and notes. \
              With `track`: its sound's controls, their values and what turning them up does.",
        hints: (true, false, true),
        plain: true,
    },
    Tool {
        name: "hits",
        title: "Change what tracks play",
        method: "doc.hits",
        doc: "Change what tracks play, in a pattern wherever the song plays it, or in one section \
              alone: all changes at once, as one undo step.",
        hints: (false, true, false),
        plain: true,
    },
    Tool {
        name: "sound",
        title: "Change controls",
        method: "doc.sound",
        doc: "Change volumes, effects and other controls, all at once, as one undo step. Each \
              change gives `to`, `by` or `turn`.",
        hints: (false, true, false),
        plain: true,
    },
    Tool {
        name: "add",
        title: "Add a track or an effect",
        method: "doc.add",
        doc: "Add a new track with an instrument, or an effect to a track. One at a time.",
        hints: (false, false, false),
        plain: true,
    },
    Tool {
        name: "arrange",
        title: "Change the sections",
        method: "doc.arrange",
        doc: "Change the order or the length of the song's sections.",
        hints: (false, true, false),
        plain: true,
    },
    Tool {
        name: "outline",
        title: "See the project at a glance",
        method: "doc.outline",
        doc: "Songs, tracks and routing with every ID, and each pattern's `steps` by track ID, \
              `x` played and `.` not, with the params its `curves` draw by block. A track's \
              `mixer` is the block and the start of the IDs of its volume, mute and sends there, \
              as `ch3_` of `ch3_mute`. For `apply`; `controls` lists what a block is set to. With \
              `since`, only the changes after that revision.",
        hints: (true, false, true),
        plain: false,
    },
    Tool {
        name: "inspect",
        title: "Read the project",
        method: "doc.inspect",
        doc: "The project in its saved form, with its revision, or the part at `path`: keys and \
              array indices joined by dots, as `songs.0.name`.",
        hints: (true, false, true),
        plain: false,
    },
    Tool {
        name: "find",
        title: "Find commands",
        method: "commands",
        doc: "The commands that change the project: all of them by name, or those that answer to \
              `query`, best first, or the one called `name`, with the schema each must follow.",
        hints: (true, false, true),
        plain: false,
    },
    Tool {
        name: "controls",
        title: "List what can be set",
        method: "doc.controls",
        doc: "The controls of `block`, with the `value` each stands at, or of any block of \
              `module`: the `id` that `setParam` takes, the range, the unit and the choices. \
              `query` keeps those whose ID or name holds every word; `more` counts those left out; \
              `presets` names the sounds `preset` takes.",
        hints: (true, false, true),
        plain: false,
    },
    Tool {
        name: "moves",
        title: "See what moves a control",
        method: "doc.moves",
        doc: "What moves the control `param` of `block`: its own `value`, what `set`s it instead \
              (steps, a section's curve, a pattern's, a scene), strongest first, and the \
              modulators `added` to that.",
        hints: (true, false, true),
        plain: false,
    },
    Tool {
        name: "propose",
        title: "Preview a change",
        method: "doc.preview",
        doc: "What `commands`, applied in order, would change, path by path, without changing \
              anything; or the error the first failing command would give. Or a `hit` by its names: \
              the answer says where it is and gives the `batch` for `apply`. Give one of the two.",
        hints: (true, false, true),
        plain: false,
    },
    Tool {
        name: "apply",
        title: "Change the project",
        method: "doc.batch",
        doc: "Applies `commands` in order, all or none, as one undo step labelled `label`, if \
              the project is still at `expectedRevision`.",
        hints: (false, true, false),
        plain: false,
    },
    Tool {
        name: "preset",
        title: "Give instruments a sound we ship",
        method: "doc.preset",
        doc: "Gives each of `blocks` the sound `name` that comes with its module, as the kit \
              `909`: every control set to it or back to its default, one undo step. `controls` \
              lists the names as `presets`.",
        hints: (false, true, true),
        plain: false,
    },
    Tool {
        name: "render",
        title: "Render a song",
        method: "render",
        doc: "Renders `seconds` of a song, from `pattern` (its first by default), to a WAV file \
              at `path`, relative to the folder this server may write. Replaces a file there.",
        hints: (false, true, false),
        plain: false,
    },
    Tool {
        name: "export",
        title: "Export a song",
        method: "export",
        doc: "Renders a whole song and `tail` seconds after it to a WAV file at `path`, relative \
              to the folder this server may write. Replaces a file there. With `stems`, also \
              writes each channel, group and return that sounds to a new folder beside it.",
        hints: (false, true, false),
        plain: false,
    },
    Tool {
        name: "analyze",
        title: "Measure the sound",
        method: "analyze",
        doc: "Measures a pattern or an arrangement without writing a file. Choose `mode`, optionally \
              `startFrame` and `frames` or `seconds`. Earlier audio establishes the effect state. \
              Returns master levels, loudness validity and each source tap once.",
        hints: (true, false, true),
        plain: false,
    },
    Tool {
        name: "import",
        title: "Read a recording",
        method: "import",
        doc: "Reads the WAV file at `path`, relative to the folder this server may read, and \
              gives the `recording` that `load` takes; with `hits` or `equal`, the `starts` to \
              cut it at too. Changes nothing in the project.",
        hints: (true, false, true),
        plain: false,
    },
    Tool {
        name: "load",
        title: "Play a recording on a track",
        method: "doc.load",
        doc: "Has `track` play `recording`: over its keys, on one `pad`, or cut at `starts` into \
              pads from 0 up. The track becomes a sampler, with pads a kit, whose steps' notes \
              are the pads the answer lists. One undo step.",
        hints: (false, true, false),
        plain: false,
    },
    Tool {
        name: "undo",
        title: "Take back a change",
        method: "doc.undo",
        doc: "Takes back your newest step.",
        hints: (false, true, false),
        plain: true,
    },
];

impl Tool {
    pub(crate) fn required(&self) -> Scopes {
        crate::server::required(self.method)
    }

    pub(crate) fn definition(&self) -> Value {
        self.described(input_schema(self.name))
    }

    /// Its definition, with the schema of what it takes.
    pub(crate) fn described(&self, schema: Value) -> Value {
        let (read_only, destructive, idempotent) = self.hints;
        object(vec![
            ("name", Value::from(self.name)),
            ("title", Value::from(self.title)),
            ("description", Value::from(self.doc)),
            ("inputSchema", schema),
            (
                "annotations",
                object(vec![
                    ("readOnlyHint", Value::Bool(read_only)),
                    ("destructiveHint", Value::Bool(destructive)),
                    ("idempotentHint", Value::Bool(idempotent)),
                    ("openWorldHint", Value::Bool(false)),
                ]),
            ),
        ])
    }
}

pub(crate) fn tools(set: Set) -> Vec<Value> {
    set.tools().map(Tool::definition).collect()
}

fn text(doc: &str) -> Value {
    object(vec![
        ("type", Value::from("string")),
        ("maxLength", Value::from(MAX_STRING as f64)),
        ("description", Value::from(doc)),
    ])
}

fn integer(doc: &str) -> Value {
    object(vec![
        ("type", Value::from("integer")),
        ("minimum", Value::from(0.0)),
        ("description", Value::from(doc)),
    ])
}

fn input_schema(tool: &str) -> Value {
    if let Some(schema) = plain::schema(tool) {
        return schema;
    }
    let choice = |doc: &str, values: &[f64]| {
        object(vec![
            ("description", Value::from(doc)),
            (
                "enum",
                Value::Array(values.iter().map(|v| Value::from(*v)).collect()),
            ),
        ])
    };
    let commands = object(vec![
        ("type", Value::from("array")),
        ("minItems", Value::from(1.0)),
        ("maxItems", Value::from(MAX_BATCH as f64)),
        (
            "description",
            Value::from("Commands as `find` describes them, each an object with its `type`."),
        ),
        ("items", object(vec![("type", Value::from("object"))])),
    ]);
    let path = ("path", text("Where the WAV goes, ending in .wav."));
    let song = (
        "song",
        integer("The song's id; the first song if left out."),
    );
    let pattern = (
        "pattern",
        integer("The pattern's id; the first pattern if left out."),
    );
    let rate = (
        "sampleRate",
        choice(
            "Samples per second; 48000 if left out.",
            &[44_100.0, 48_000.0, 96_000.0],
        ),
    );
    let bits = (
        "bits",
        choice(
            "16 (dithered), 24 or 32 (float); 24 if left out.",
            &[16.0, 24.0, 32.0],
        ),
    );
    let seconds = |name, doc: &str| {
        (
            name,
            object(vec![
                ("type", Value::from("number")),
                (
                    if name == "tail" {
                        "minimum"
                    } else {
                        "exclusiveMinimum"
                    },
                    Value::from(0.0),
                ),
                ("maximum", Value::from(600.0)),
                ("description", Value::from(doc)),
            ]),
        )
    };
    let (properties, required): (Vec<(&str, Value)>, &[&str]) = match tool {
        "outline" => (
            vec![(
                "since",
                integer("Return the change log after this revision instead of the full map."),
            )],
            &[],
        ),
        "inspect" => (
            vec![(
                "path",
                text("Where to look; the whole project, which is long, if left out."),
            )],
            &[],
        ),
        "find" => (
            vec![
                (
                    "query",
                    text("What to do, in everyday words, as `louder` or `add track`."),
                ),
                ("name", text("A command's exact name.")),
            ],
            &[],
        ),
        "controls" => (
            vec![
                ("block", integer("The block's id; this or `module`.")),
                ("module", text("A module's id, as `confu.eq`.")),
                ("query", text("Words the control's id or name holds.")),
            ],
            &[],
        ),
        "moves" => (
            vec![
                ("block", integer("The block's id.")),
                ("param", text("The param's id, as `cutoff`.")),
            ],
            &["block", "param"],
        ),
        "propose" => (vec![("commands", commands), ("hit", hit_schema())], &[]),
        "apply" => (
            vec![
                (
                    "expectedRevision",
                    integer("The revision the change was decided on."),
                ),
                ("commands", commands),
                (
                    "label",
                    text("What the change does, for the log and the undo list."),
                ),
            ],
            &["expectedRevision", "commands"],
        ),
        "undo" => (
            vec![(
                "expectedRevision",
                integer("Only for a change that may not be yours: the revision it left."),
            )],
            &[],
        ),
        "import" => (
            vec![
                ("path", text("The WAV to read, ending in .wav.")),
                (
                    "hits",
                    object(vec![
                        ("type", Value::from("number")),
                        ("minimum", Value::from(0.0)),
                        ("maximum", Value::from(1.0)),
                        (
                            "description",
                            Value::from(
                                "Finds its hits: 0 only the strongest, 1 all, 0.5 a drum loop's.",
                            ),
                        ),
                    ]),
                ),
                (
                    "equal",
                    integer("Or cuts it in this many equal parts, 64 at most."),
                ),
            ],
            &["path"],
        ),
        "preset" => (
            vec![
                (
                    "expectedRevision",
                    integer("The revision the change was decided on."),
                ),
                (
                    "blocks",
                    object(vec![
                        ("type", Value::from("array")),
                        ("description", Value::from("The instruments' block IDs.")),
                        ("items", object(vec![("type", Value::from("integer"))])),
                        ("minItems", Value::from(1.0)),
                        ("maxItems", Value::from(MAX_BATCH as f64)),
                    ]),
                ),
                ("name", text("The sound's name, as `909` or `Solo Cello`.")),
            ],
            &["expectedRevision", "blocks", "name"],
        ),
        "load" => (
            vec![
                (
                    "expectedRevision",
                    integer("The revision the change was decided on."),
                ),
                (
                    "track",
                    integer("The track's `seq`, as `outline` gives it."),
                ),
                (
                    "recording",
                    object(vec![
                        (
                            "type",
                            Value::Array(vec![Value::from("object"), Value::from("integer")]),
                        ),
                        (
                            "description",
                            Value::from(
                                "The `recording` that `import` gave, or the number of one the song has.",
                            ),
                        ),
                    ]),
                ),
                ("pad", integer("The pad it goes on whole, 0 to 63.")),
                (
                    "starts",
                    object(vec![
                        ("type", Value::from("array")),
                        ("minItems", Value::from(1.0)),
                        ("maxItems", Value::from(PADS as f64)),
                        (
                            "description",
                            Value::from(
                                "The frames to cut it at; what is before the first is left out.",
                            ),
                        ),
                        ("items", integer("A frame.")),
                    ]),
                ),
            ],
            &["expectedRevision", "track", "recording"],
        ),
        "export" => (
            vec![
                path,
                song,
                seconds("tail", "The time after the end; 4 if left out."),
                rate,
                bits,
                (
                    "stems",
                    object(vec![
                        ("type", Value::from("boolean")),
                        (
                            "description",
                            Value::from(
                                "Also the song's stems, in 32-bit float; no if left out. Their \
                                 folder must not be there yet.",
                            ),
                        ),
                    ]),
                ),
            ],
            &["path"],
        ),
        "analyze" => (
            vec![
                song,
                pattern,
                ("mode", text("pattern (default) or arrangement.")),
                (
                    "startFrame",
                    integer("First output frame to measure; 0 if left out."),
                ),
                (
                    "frames",
                    integer("Window length in frames, when seconds is omitted."),
                ),
                seconds(
                    "seconds",
                    "Window length; 8 for a pattern if omitted with frames.",
                ),
                seconds("tail", "Arrangement release tail; 0 if left out."),
                rate,
            ],
            &[],
        ),
        _ => (
            vec![
                path,
                song,
                pattern,
                seconds("seconds", "The length; 8 if left out."),
                rate,
                bits,
            ],
            &["path"],
        ),
    };
    closed(properties, required)
}

/// The schema of an object with these fields and no others.
pub(crate) fn closed(properties: Vec<(&str, Value)>, required: &[&str]) -> Value {
    let mut schema = vec![
        ("type", Value::from("object")),
        ("properties", object(properties)),
        ("additionalProperties", Value::Bool(false)),
    ];
    if !required.is_empty() {
        schema.push((
            "required",
            Value::Array(required.iter().map(|r| Value::from(*r)).collect()),
        ));
    }
    object(schema)
}

fn hit_schema() -> Value {
    let name = |doc: &str| {
        object(vec![
            (
                "type",
                Value::Array(vec![Value::from("integer"), Value::from("string")]),
            ),
            ("minimum", Value::from(0.0)),
            ("description", Value::from(doc)),
        ])
    };
    let count = |start: f64, doc: &str| {
        object(vec![
            ("type", Value::from("integer")),
            ("minimum", Value::from(start)),
            ("description", Value::from(doc)),
        ])
    };
    let properties = object(vec![
        (
            "expectedRevision",
            count(0.0, "Revision observed before choosing the hit."),
        ),
        ("song", name("Song name or ID.")),
        ("track", name("Track name or ID.")),
        ("section", name("Main pattern name or ID of the section.")),
        (
            "occurrence",
            count(
                1.0,
                "Which use of this section in the song. Required if repeated.",
            ),
        ),
        ("bar", count(1.0, "Bar within this section, default 1.")),
        ("step", count(1.0, "Sixteenth within this bar, from 1.")),
        (
            "scope",
            object(vec![
                (
                    "enum",
                    Value::Array(vec![Value::from("occurrence"), Value::from("pattern")]),
                ),
                (
                    "description",
                    Value::from("One isolated hit or every use of its pattern."),
                ),
            ]),
        ),
        (
            "edit",
            object(vec![
                ("type", Value::from("object")),
                (
                    "description",
                    Value::from("One editStep edit, e.g. {\"velocity\":0.3}."),
                ),
            ]),
        ),
    ]);
    let required = [
        "expectedRevision",
        "song",
        "track",
        "section",
        "step",
        "scope",
        "edit",
    ]
    .into_iter()
    .map(Value::from)
    .collect();
    object(vec![
        ("type", Value::from("object")),
        ("properties", properties),
        ("required", Value::Array(required)),
        ("additionalProperties", Value::Bool(false)),
    ])
}
