//! The tools an agent gets over MCP: each names a method of the dispatcher.

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_song::PADS;

use crate::Scopes;
use crate::envelope::{MAX_BATCH, MAX_ID, MAX_STRING};
use crate::mcp::Profile;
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
}

pub(crate) const TOOLS: [Tool; 14] = [
    Tool {
        name: "outline",
        title: "See the project at a glance",
        method: "doc.outline",
        doc: "Songs, tracks and routing with every ID, and each pattern's `steps` by track ID, \
              `x` played and `.` not, with the params its `curves` draw by block. Start here; \
              `controls` lists what a block is set to.",
        hints: (true, false, true),
    },
    Tool {
        name: "inspect",
        title: "Read the project",
        method: "doc.inspect",
        doc: "The project in its saved form, with its revision, or the part at `path`: keys and \
              array indices joined by dots, as `songs.0.name`.",
        hints: (true, false, true),
    },
    Tool {
        name: "find",
        title: "Find commands",
        method: "commands",
        doc: "The commands that change the project: all of them by name, or those that answer to \
              `query`, best first, or the one called `name`, with the schema each must follow.",
        hints: (true, false, true),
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
    },
    Tool {
        name: "moves",
        title: "See what moves a control",
        method: "doc.moves",
        doc: "What moves the control `param` of `block`: its own `value`, what `set`s it instead \
              (steps, a section's curve, a pattern's, a scene), strongest first, and the \
              modulators `added` to that.",
        hints: (true, false, true),
    },
    Tool {
        name: "propose",
        title: "Preview a change",
        method: "doc.preview",
        doc: "Preview commands or resolve a named hit without editing. Check the target and \
              changes. A hit returns a revision-guarded batch for apply. For example, use the \
              observed revision and a hit with track Kick, section Verse, occurrence 2, step 2, \
              scope occurrence and edit {\"velocity\":0.3}. Supply the song ID.",
        hints: (true, false, true),
    },
    Tool {
        name: "apply",
        title: "Change the project",
        method: "doc.batch",
        doc: "Applies `commands` in order, all or none, as one undo step labelled `label`, if \
              the project is still at `expectedRevision`.",
        hints: (false, true, false),
    },
    Tool {
        name: "preset",
        title: "Give instruments a sound we ship",
        method: "doc.preset",
        doc: "Gives each of `blocks` the sound `name` that comes with its module, as the kit \
              `909`: every control set to it or back to its default, one undo step. `controls` \
              lists the names as `presets`.",
        hints: (false, true, true),
    },
    Tool {
        name: "render",
        title: "Render a song",
        method: "render",
        doc: "Renders `seconds` of a song, from `pattern` (its first by default), to a WAV file \
              at `path`, relative to the folder this server may write. Replaces a file there.",
        hints: (false, true, false),
    },
    Tool {
        name: "export",
        title: "Export a song",
        method: "export",
        doc: "Renders a whole song and `tail` seconds after it to a WAV file at `path`, relative \
              to the folder this server may write. Replaces a file there. With `stems`, also \
              writes each channel, group and return that sounds to a new folder beside it.",
        hints: (false, true, false),
    },
    Tool {
        name: "analyze",
        title: "Measure the sound",
        method: "analyze",
        doc: "Measures a pattern or an arrangement without writing a file. Choose `mode`, optionally \
              `startFrame` and `frames` or `seconds`. Earlier audio establishes the effect state. \
              Returns master levels, loudness validity and each source tap once.",
        hints: (true, false, true),
    },
    Tool {
        name: "import",
        title: "Read a recording",
        method: "import",
        doc: "Reads the WAV file at `path`, relative to the folder this server may read, and \
              gives the `recording` that `load` takes; with `hits` or `equal`, the `starts` to \
              cut it at too. Changes nothing in the project.",
        hints: (true, false, true),
    },
    Tool {
        name: "load",
        title: "Play a recording on a track",
        method: "doc.load",
        doc: "Has `track` play `recording`: over its keys, on one `pad`, or cut at `starts` into \
              pads from 0 up. The track becomes a sampler, with pads a kit, whose steps' notes \
              are the pads the answer lists. One undo step.",
        hints: (false, true, false),
    },
    Tool {
        name: "undo",
        title: "Take back a change",
        method: "doc.undo",
        doc: "Undoes the project’s newest step at `expectedRevision`.",
        hints: (false, true, false),
    },
];

impl Tool {
    pub(crate) fn required(&self) -> Scopes {
        crate::server::required(self.method)
    }

    pub(crate) fn definition(&self, profile: Profile) -> Value {
        let (read_only, destructive, idempotent) = self.hints;
        let scopes = self.required().names().join(", ");
        let mut fields = vec![
            ("name", Value::from(self.name)),
            ("inputSchema", input_schema(self.name)),
            (
                "annotations",
                object(vec![
                    ("readOnlyHint", Value::Bool(read_only)),
                    ("destructiveHint", Value::Bool(destructive)),
                    ("idempotentHint", Value::Bool(idempotent)),
                    ("openWorldHint", Value::Bool(false)),
                ]),
            ),
        ];
        let doc = match profile {
            Profile::Compact => match self.name {
                "outline" => "Song map, revision and access, or changes since a revision",
                "propose" => "Preview commands or a named hit. Returns a batch for a hit",
                "render" => "Render pattern to WAV, replacing path",
                "export" => "Export arrangement to WAV, replacing path",
                "apply" => "One undoable batch at expectedRevision",
                _ => self.title,
            },
            Profile::Guided => {
                let task = match self.name {
                    "propose" | "apply" | "preset" | "undo" => "Edit",
                    "render" | "export" | "analyze" => "Audio",
                    "import" | "load" => "Samples",
                    _ => "Explore",
                };
                fields.push(("title", Value::from(format!("{task} · {}", self.title))));
                self.doc
            }
        };
        fields.push(("description", Value::from(format!("{doc} [{scopes}]"))));
        object(fields)
    }
}

pub(crate) fn tools(profile: Profile) -> Value {
    Value::Array(TOOLS.iter().map(|t| t.definition(profile)).collect())
}

fn input_schema(tool: &str) -> Value {
    let text = |doc: &str| {
        object(vec![
            ("type", Value::from("string")),
            ("maxLength", Value::from(MAX_STRING as f64)),
            ("description", Value::from(doc)),
        ])
    };
    let integer = |doc: &str| {
        object(vec![
            ("type", Value::from("integer")),
            ("minimum", Value::from(0.0)),
            ("description", Value::from(doc)),
        ])
    };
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
    let (mut properties, required): (Vec<(&str, Value)>, &[&str]) = match tool {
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
                (
                    "tool",
                    text("Full help for one tool instead of a command search."),
                ),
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
            vec![("expectedRevision", integer("The revision to take back."))],
            &["expectedRevision"],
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
    if required.contains(&"expectedRevision") {
        properties.push(("requestKey", object(vec![
            ("type", Value::from("string")),
            ("minLength", Value::from(1.0)),
            ("maxLength", Value::from(MAX_ID as f64)),
            ("description", Value::from("Unique edit key (up to 64 bytes). With retryToken, resend unchanged only after a lost reply.")),
        ])));
        properties.push((
            "retryToken",
            text("From inspect. Send with requestKey and keep both unchanged on retry."),
        ));
    }
    let mut schema = vec![
        ("type", Value::from("object")),
        ("properties", object(properties)),
        ("additionalProperties", Value::Bool(false)),
    ];
    if tool == "propose" {
        let choice = |name: &str| object(vec![("required", Value::Array(vec![Value::from(name)]))]);
        schema.push((
            "oneOf",
            Value::Array(vec![choice("commands"), choice("hit")]),
        ));
    }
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
