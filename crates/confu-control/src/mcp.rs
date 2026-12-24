//! The control protocol as MCP tools (version 2026-07-28, stateless): one
//! JSON-RPC line in, at most one out. The host frames the lines, gives the
//! caller its grants, runs the jobs and answers a blocked call with
//! [`finish`] when its job ends. A client that declares the tasks
//! extension gets a task for each render instead and polls it.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;

use crate::{Caller, Error, JobState, MAX_BATCH, MAX_REQUEST, MAX_STRING, Server, TTL_MS};

/// The protocol version served.
pub const VERSION: &str = "2026-07-28";

const TASKS: &str = "io.modelcontextprotocol/tasks";
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const META_SERVER: &str = "io.modelcontextprotocol/serverInfo";

/// How long a client may keep the discovery result and the tool list: they
/// change only with the program.
const LIST_TTL_MS: f64 = 3_600_000.0;
/// How often a client should poll a task.
const POLL_MS: f64 = 500.0;

const PARSE_ERROR: f64 = -32700.0;
const INVALID_REQUEST: f64 = -32600.0;
const METHOD_NOT_FOUND: f64 = -32601.0;
const INVALID_PARAMS: f64 = -32602.0;
const UNSUPPORTED_VERSION: f64 = -32022.0;

/// What the host does with a line.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Writes this reply.
    Reply(String),
    /// Writes nothing: the line was a notification.
    Silent,
    /// Writes nothing yet: request `id` waits for job `job`. When the job
    /// ends, the host writes [`finish`]`(server, job, id)`.
    Wait {
        /// The job.
        job: String,
        /// The request waiting on it.
        id: Value,
    },
    /// The client gave up on request `id`: the host cancels the job it
    /// waits on, if any, and never answers it.
    Cancelled(Value),
}

/// Answers one line from `caller`, `now_ms` being the host's time.
pub fn handle(server: &mut Server, caller: &Caller, line: &str, now_ms: f64) -> Outcome {
    if line.len() > MAX_REQUEST {
        return reply_error(
            &Value::Null,
            INVALID_REQUEST,
            "the request is too large",
            None,
        );
    }
    let Ok(Value::Object(fields)) = confu_json::parse(line) else {
        return reply_error(&Value::Null, PARSE_ERROR, "not a JSON object", None);
    };
    let field = |key: &str| fields.iter().find(|(k, _)| k == key).map(|(_, v)| v);
    let id = match field("id") {
        None => None,
        Some(id @ Value::String(_)) => Some(id.clone()),
        Some(id @ Value::Number(n)) if n.fract() == 0.0 => Some(id.clone()),
        Some(_) => {
            return reply_error(
                &Value::Null,
                INVALID_REQUEST,
                "id: a string or an integer",
                None,
            );
        }
    };
    let reply_id = id.clone().unwrap_or(Value::Null);
    let (Some(Value::String(version)), Some(Value::String(method))) =
        (field("jsonrpc"), field("method"))
    else {
        return reply_error(&reply_id, INVALID_REQUEST, "a JSON-RPC 2.0 request", None);
    };
    if version != "2.0" {
        return reply_error(&reply_id, INVALID_REQUEST, "jsonrpc: \"2.0\"", None);
    }
    let empty = Value::Object(Vec::new());
    let params = match field("params") {
        None => &empty,
        Some(params @ Value::Object(_)) => params,
        Some(_) => return reply_error(&reply_id, INVALID_REQUEST, "params: an object", None),
    };
    let Some(id) = id else {
        return match (method.as_str(), params.get("requestId")) {
            ("notifications/cancelled", Some(request)) => Outcome::Cancelled(request.clone()),
            _ => Outcome::Silent,
        };
    };
    match request(server, caller, method, params, &id, now_ms) {
        Ok(Outcome::Reply(result)) => Outcome::Reply(result),
        Ok(other) => other,
        Err((code, message, data)) => reply_error(&id, code, &message, data),
    }
}

type Refusal = (f64, String, Option<Value>);

fn refusal(code: f64, message: impl Into<String>) -> Refusal {
    (code, message.into(), None)
}

fn request(
    server: &mut Server,
    caller: &Caller,
    method: &str,
    params: &Value,
    id: &Value,
    now_ms: f64,
) -> Result<Outcome, Refusal> {
    let supported = || Value::Array(vec![Value::from(VERSION)]);
    if method == "initialize" {
        let requested = params
            .get("protocolVersion")
            .cloned()
            .unwrap_or(Value::Null);
        return Err((
            UNSUPPORTED_VERSION,
            format!("this server speaks MCP {VERSION}, without initialize"),
            Some(object(vec![
                ("supported", supported()),
                ("requested", requested),
            ])),
        ));
    }
    let meta = params.get("_meta");
    let Some(requested) = meta
        .and_then(|m| m.get(META_VERSION))
        .and_then(Value::as_str)
    else {
        return Err(refusal(
            INVALID_PARAMS,
            format!("_meta.{META_VERSION}: missing"),
        ));
    };
    if requested != VERSION {
        return Err((
            UNSUPPORTED_VERSION,
            format!("this server speaks MCP {VERSION}"),
            Some(object(vec![
                ("supported", supported()),
                ("requested", Value::from(requested)),
            ])),
        ));
    }
    let tasks = meta
        .and_then(|m| m.get(META_CAPABILITIES))
        .and_then(|c| c.get("extensions"))
        .and_then(|e| e.get(TASKS))
        .is_some();
    let result = match method {
        "server/discover" => complete(vec![
            ("supportedVersions", supported()),
            (
                "capabilities",
                object(vec![
                    ("tools", object(vec![])),
                    ("extensions", object(vec![(TASKS, object(vec![]))])),
                ]),
            ),
            ("instructions", Value::from(INSTRUCTIONS)),
            ("ttlMs", Value::from(LIST_TTL_MS)),
            ("cacheScope", Value::from("public")),
        ]),
        "tools/list" => {
            if params.get("cursor").is_some() {
                return Err(refusal(INVALID_PARAMS, "cursor: the list has one page"));
            }
            complete(vec![
                ("tools", tools()),
                ("ttlMs", Value::from(LIST_TTL_MS)),
                ("cacheScope", Value::from("public")),
            ])
        }
        "tools/call" => return call(server, caller, params, id, tasks, now_ms),
        "tasks/get" => {
            let task = task_id(params)?;
            let (state, created, updated, job) =
                server.job_view(task).ok_or_else(|| unknown_task(task))?;
            let mut fields = task_fields(task, state, created, updated);
            fields[0] = ("resultType", Value::from("complete"));
            if state.finished() {
                fields.push(("result", tool_result(job_result(server, task, job))));
            }
            with_server(fields)
        }
        "tasks/cancel" => {
            let task = task_id(params)?;
            server
                .call(
                    caller,
                    "jobs.cancel",
                    &[("job".to_string(), Value::from(task))],
                    now_ms,
                )
                .map_err(|_| unknown_task(task))?;
            complete(vec![])
        }
        "tasks/update" => {
            let task = task_id(params)?;
            server.job_view(task).ok_or_else(|| unknown_task(task))?;
            return Err(refusal(INVALID_PARAMS, "a render never asks for input"));
        }
        _ => return Err(refusal(METHOD_NOT_FOUND, format!("no method `{method}`"))),
    };
    Ok(Outcome::Reply(reply(id, result)))
}

fn call(
    server: &mut Server,
    caller: &Caller,
    params: &Value,
    id: &Value,
    tasks: bool,
    now_ms: f64,
) -> Result<Outcome, Refusal> {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return Err(refusal(INVALID_PARAMS, "name: the tool to call"));
    };
    let Some(tool) = TOOLS.iter().find(|t| t.name == name) else {
        return Err(refusal(INVALID_PARAMS, format!("no tool `{name}`")));
    };
    let arguments = match params.get("arguments") {
        None => &[][..],
        Some(Value::Object(fields)) => fields.as_slice(),
        Some(_) => return Err(refusal(INVALID_PARAMS, "arguments: an object")),
    };
    let outcome = server.call(caller, tool.method, arguments, now_ms);
    let job = match (tool.method, &outcome) {
        ("render", Ok(job)) => job
            .get("job")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        _ => None,
    };
    let Some(job) = job else {
        return Ok(Outcome::Reply(reply(id, tool_result(outcome))));
    };
    if !tasks {
        return Ok(Outcome::Wait {
            job,
            id: id.clone(),
        });
    }
    let (state, created, updated, _) = server.job_view(&job).expect("the job was just made");
    Ok(Outcome::Reply(reply(
        id,
        with_server(task_fields(&job, state, created, updated)),
    )))
}

/// The reply to request `id`, which waited for `job` to end.
pub fn finish(server: &Server, job: &str, id: &Value) -> String {
    let outcome = match server.job_view(job) {
        Some((_, _, _, value)) => job_result(server, job, value),
        None => Err(Error::new(
            crate::Code::NotFound,
            format!("job `{job}` expired"),
        )),
    };
    reply(id, tool_result(outcome))
}

/// A finished job as the outcome of the call that made it.
fn job_result(server: &Server, job: &str, value: Value) -> Result<Value, Error> {
    match server.job_outcome(job) {
        Some(Ok(_)) => Ok(value),
        Some(Err(why)) => Err(Error::new(crate::Code::Disabled, why).detail("job", value)),
        None => {
            Err(Error::new(crate::Code::Disabled, "the render was cancelled").detail("job", value))
        }
    }
}

fn task_id(params: &Value) -> Result<&str, Refusal> {
    params
        .get("taskId")
        .and_then(Value::as_str)
        .ok_or_else(|| refusal(INVALID_PARAMS, "taskId: missing"))
}

fn unknown_task(task: &str) -> Refusal {
    refusal(
        INVALID_PARAMS,
        format!("no task `{task}`: unknown or expired"),
    )
}

/// A task's fields, `resultType` first.
fn task_fields(
    task: &str,
    state: JobState,
    created: f64,
    updated: f64,
) -> Vec<(&'static str, Value)> {
    let status = match state {
        JobState::Queued | JobState::Running => "working",
        JobState::Succeeded | JobState::Failed => "completed",
        JobState::Cancelled => "cancelled",
    };
    let mut fields = vec![
        ("resultType", Value::from("task")),
        ("taskId", Value::from(task)),
        ("status", Value::from(status)),
        ("createdAt", Value::from(iso8601(created))),
        ("lastUpdatedAt", Value::from(iso8601(updated))),
        ("ttlMs", Value::from(TTL_MS)),
    ];
    if state == JobState::Queued {
        fields.push((
            "statusMessage",
            Value::from("waiting for the render before it"),
        ));
    }
    if !state.finished() {
        fields.push(("pollIntervalMs", Value::from(POLL_MS)));
    }
    fields
}

/// A tool's outcome as a CallToolResult: the value as structured content
/// and as text; a refusal as an error result the model reads.
fn tool_result(outcome: Result<Value, Error>) -> Value {
    let (value, error) = match outcome {
        Ok(value) => (value, false),
        Err(e) => (object(vec![("error", e.to_value())]), true),
    };
    let text = object(vec![
        ("type", Value::from("text")),
        ("text", Value::from(value.to_string())),
    ]);
    let mut fields = vec![
        ("resultType", Value::from("complete")),
        ("content", Value::Array(vec![text])),
        ("structuredContent", value),
    ];
    if error {
        fields.push(("isError", Value::Bool(true)));
    }
    object(fields)
}

fn complete(mut fields: Vec<(&'static str, Value)>) -> Value {
    fields.insert(0, ("resultType", Value::from("complete")));
    with_server(fields)
}

fn with_server(mut fields: Vec<(&'static str, Value)>) -> Value {
    let info = object(vec![
        ("name", Value::from("confu")),
        ("version", Value::from(env!("CARGO_PKG_VERSION"))),
    ]);
    fields.push(("_meta", object(vec![(META_SERVER, info)])));
    object(fields)
}

fn reply(id: &Value, result: Value) -> String {
    object(vec![
        ("jsonrpc", Value::from("2.0")),
        ("id", id.clone()),
        ("result", result),
    ])
    .to_string()
}

fn reply_error(id: &Value, code: f64, message: &str, data: Option<Value>) -> Outcome {
    let mut error = vec![
        ("code", Value::from(code)),
        ("message", Value::from(message)),
    ];
    error.extend(data.map(|d| ("data", d)));
    Outcome::Reply(
        object(vec![
            ("jsonrpc", Value::from("2.0")),
            ("id", id.clone()),
            ("error", object(error)),
        ])
        .to_string(),
    )
}

const INSTRUCTIONS: &str = "Tools over one open CONFUstudio project. Read it with `inspect`, \
     look up the commands that change it with `find` and what a block can be set to with \
     `controls`, check a change with `propose`, and make \
     it with `apply` at the revision `inspect` or `propose` gave: a stale revision is refused, \
     so read again and decide again. Where a curve moves a control its own value is not heard: \
     `moves` says what does, and `setCurve` draws. Each `apply` is one undo step for the person at the \
     device. `render` writes a WAV file of a song.";

/// A tool: a method of the protocol, described for a model.
struct Tool {
    name: &'static str,
    title: &'static str,
    method: &'static str,
    doc: &'static str,
    /// Whether it only reads, whether it may destroy, whether repeating it
    /// changes nothing more.
    hints: (bool, bool, bool),
}

const TOOLS: [Tool; 7] = [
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
              `query` keeps those whose ID or name holds every word; `more` counts those left out.",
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
        doc: "What `commands`, applied in order, would change, path by path, without changing \
              anything; or the error the first failing command would give.",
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
        name: "render",
        title: "Render a song",
        method: "render",
        doc: "Renders `seconds` of a song, from `pattern` (its first by default), to a WAV file \
              at `path`, relative to the folder this server may write. Replaces a file there.",
        hints: (false, true, false),
    },
];

fn tools() -> Value {
    let list = TOOLS
        .iter()
        .map(|tool| {
            let (read_only, destructive, idempotent) = tool.hints;
            object(vec![
                ("name", Value::from(tool.name)),
                ("title", Value::from(tool.title)),
                ("description", Value::from(tool.doc)),
                ("inputSchema", input_schema(tool.name)),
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
        })
        .collect();
    Value::Array(list)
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
    let (properties, required): (Vec<(&str, Value)>, &[&str]) = match tool {
        "inspect" => (
            vec![(
                "path",
                text("Where to look; the whole project if left out."),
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
        "propose" => (vec![("commands", commands)], &["commands"]),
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
        _ => (
            vec![
                ("path", text("Where the WAV goes, ending in .wav.")),
                (
                    "song",
                    integer("The song's id; the first song if left out."),
                ),
                (
                    "pattern",
                    integer("The pattern's id; the first pattern if left out."),
                ),
                (
                    "seconds",
                    object(vec![
                        ("type", Value::from("number")),
                        ("exclusiveMinimum", Value::from(0.0)),
                        ("maximum", Value::from(600.0)),
                        ("description", Value::from("The length; 8 if left out.")),
                    ]),
                ),
                (
                    "sampleRate",
                    choice(
                        "Samples per second; 48000 if left out.",
                        &[44_100.0, 48_000.0, 96_000.0],
                    ),
                ),
                (
                    "bits",
                    choice(
                        "16 (dithered), 24 or 32 (float); 24 if left out.",
                        &[16.0, 24.0, 32.0],
                    ),
                ),
            ],
            &["path"],
        ),
    };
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

/// Unix time in ms as an ISO 8601 UTC date, to the millisecond.
pub fn iso8601(ms: f64) -> String {
    let ms = if ms.is_finite() && ms > 0.0 {
        ms as i64
    } else {
        0
    };
    let (days, rem) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    // Days to a civil date, after Howard Hinnant's `civil_from_days`.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3_600_000,
        rem / 60_000 % 60,
        rem / 1000 % 60,
        rem % 1000
    )
}

fn object(fields: Vec<(&str, Value)>) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_utc_to_the_millisecond() {
        assert_eq!(iso8601(0.0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso8601(951_782_400_000.0), "2000-02-29T00:00:00.000Z");
        assert_eq!(iso8601(4_107_542_399_999.0), "2100-02-28T23:59:59.999Z");
    }
}
