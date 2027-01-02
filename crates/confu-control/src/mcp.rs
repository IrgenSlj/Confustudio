//! The control protocol as MCP tools (version 2026-07-28, stateless): one
//! JSON-RPC line in, at most one out. The host frames the lines, gives the
//! caller its grants, runs the jobs and answers a blocked call with
//! [`finish`] when its job ends. A client that declares the tasks
//! extension gets a task for each render instead and polls it.

mod host;
mod page;
pub use host::{Adapter, Persistence};
pub use page::Page;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;

use crate::envelope::{MAX_SAFE, too_large};
pub use crate::tools::Set;
use crate::tools::tools;
use crate::{Caller, Error, JobState, MAX_ID, MAX_REPLY, MAX_REQUEST, Server, TTL_MS};

/// The protocol version served.
pub const VERSION: &str = "2026-07-28";

const TASKS: &str = "io.modelcontextprotocol/tasks";
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const META_SERVER: &str = "io.modelcontextprotocol/serverInfo";

// A new stdio process can be another build with other grants.
const LIST_TTL_MS: f64 = 0.0;
/// How often a client should poll a task.
const POLL_MS: f64 = 500.0;

const PARSE_ERROR: f64 = -32700.0;
const INVALID_REQUEST: f64 = -32600.0;
const METHOD_NOT_FOUND: f64 = -32601.0;
const INVALID_PARAMS: f64 = -32602.0;
const SERVER_ERROR: f64 = -32000.0;
const UNSUPPORTED_VERSION: f64 = -32022.0;

/// What a model reads before the plain tools.
const PLAIN: &str = "Tools over one open CONFUstudio project. `look` first: a page in plain words, with the names \
     that the other tools take. Then `hits` for what tracks play, `sound` for volumes, effects and \
     the tempo, `add` for a new track or effect, `arrange` for the sections; put all changes of a kind in one call. Each answer says \
     what was and what is now, so there is no need to look again. `undo` takes your last change back.";

/// And before the rest.
const REST: &str = "For everything else, such as curves, modulators and recordings, work \
     with IDs: `outline` shows them at a glance, with your access, and `inspect` any part in full; look up the commands that change it with `find` \
     and what a block can be set to with `controls`, check a change with `propose`, and make it \
     with `apply` at the revision `outline`, `inspect` or `propose` gave: a stale revision is \
     refused, so read again and decide again. Where a curve moves a control its own value is not \
     heard: `moves` says what does, and `setCurve` draws. `preset` gives instruments a sound we \
     ship, such as a drum kit by its name. Each `apply` is one undo step for the person at the \
     device. `analyze` measures how loud it sounds; `render` \
     writes some seconds as a WAV file and `export` the whole song. `import` reads a WAV and finds \
     its hits, and `load` has a track play it.";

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

/// Answers one line from `caller`, who gets every tool, `now_ms` being the
/// host's time.
pub fn handle(server: &mut Server, caller: &Caller, line: &str, now_ms: f64) -> Outcome {
    let adapter = Adapter {
        tools: Set::Full,
        ..Adapter::default()
    };
    adapter.handle(server, caller, line, now_ms)
}

impl Adapter<'_> {
    /// Handle one request under the host's file policy.
    pub fn handle(&self, server: &mut Server, caller: &Caller, line: &str, now_ms: f64) -> Outcome {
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
            Some(id @ Value::String(s)) if s.len() <= MAX_ID => Some(id.clone()),
            Some(id @ Value::Number(n)) if n.fract() == 0.0 && n.abs() <= MAX_SAFE => {
                Some(id.clone())
            }
            Some(_) => {
                return reply_error(
                    &Value::Null,
                    INVALID_REQUEST,
                    "id: a string of at most 64 bytes or a safe integer",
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
        match request(self, server, caller, method, params, &id, now_ms) {
            Ok(Outcome::Reply(result)) => Outcome::Reply(result),
            Ok(other) => other,
            Err((code, message, data)) => reply_error(&id, code, &message, data),
        }
    }
}

type Refusal = (f64, String, Option<Value>);

fn refusal(code: f64, message: impl Into<String>) -> Refusal {
    (code, message.into(), None)
}

fn request(
    adapter: &Adapter,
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
            (
                "instructions",
                Value::from({
                    let window = adapter.page.map_or("", |_| page::TOLD);
                    match adapter.tools {
                        Set::Plain => format!("{PLAIN}{window}"),
                        Set::Full => format!("{PLAIN}{window} {REST}"),
                    }
                }),
            ),
            ("ttlMs", Value::from(LIST_TTL_MS)),
            ("cacheScope", Value::from("public")),
        ]),
        "tools/list" => {
            if params.get("cursor").is_some() {
                return Err(refusal(INVALID_PARAMS, "cursor: the list has one page"));
            }
            let mut listed = tools(adapter.tools);
            listed.extend(adapter.page.into_iter().flat_map(|_| page::definitions()));
            complete(vec![
                ("tools", Value::Array(listed)),
                ("ttlMs", Value::from(LIST_TTL_MS)),
                ("cacheScope", Value::from("public")),
            ])
        }
        "tools/call" => return call(adapter, server, caller, params, id, tasks, now_ms),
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
    adapter: &Adapter,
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
    let arguments = match params.get("arguments") {
        None => &[][..],
        Some(Value::Object(fields)) => fields.as_slice(),
        Some(_) => return Err(refusal(INVALID_PARAMS, "arguments: an object")),
    };
    if let Some(page) = adapter.page
        && page::TOOLS.iter().any(|tool| tool.name == name)
    {
        let result = said(page::own(page, name, caller, arguments));
        return Ok(Outcome::Reply(reply(id, result)));
    }
    let Some(tool) = adapter.tools.tools().find(|t| t.name == name) else {
        return Err(refusal(INVALID_PARAMS, format!("no tool `{name}`")));
    };
    let method = if name == "outline" && arguments.iter().any(|(key, _)| key == "since") {
        "doc.log"
    } else {
        tool.method
    };
    let run = |server: &mut Server| server.call(caller, method, arguments, now_ms);
    let mut outcome = match adapter.page {
        // Its sounds are the window's: a recording read here would be
        // missing there.
        Some(_) if matches!(name, "import" | "load") => Err(Error::new(
            crate::Code::Disabled,
            "the song is open in the person's window: they load a recording there",
        )),
        Some(page) => page::call(page, server, caller, arguments, run),
        None => run(server),
    };
    if matches!(name, "outline" | "inspect")
        && let Ok(Value::Object(fields)) = &mut outcome
    {
        if name == "outline" {
            fields.push(("sessionId".into(), Value::from(server.session_id())));
        }
        fields.push(("access".into(), adapter.access(server, caller)));
    }
    // The whole song's page also says whether anything is kept.
    if name == "look"
        && arguments.is_empty()
        && matches!(adapter.persistence, Persistence::Memory)
        && let Ok(Value::Object(fields)) = &mut outcome
        && let Some((_, Value::String(page))) = fields.iter_mut().find(|(key, _)| key == "text")
    {
        page.push_str(
            "\nChanges are kept in memory only: the person saves by starting this with `--write`.",
        );
    }
    let job = match (tool.method, &outcome) {
        ("render" | "export" | "analyze" | "import", Ok(job)) => job
            .get("job")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        _ => None,
    };
    let Some(job) = job else {
        let dated = arguments.iter().any(|(key, _)| key == "expectedRevision");
        let result = match tool.plain && !dated {
            true => said(outcome),
            false => tool_result(outcome),
        };
        return Ok(Outcome::Reply(reply(id, result)));
    };
    if !tasks {
        server.own_job_reply(&job);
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
            Err(Error::new(crate::Code::Disabled, "the job was cancelled").detail("job", value))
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

/// A plain tool's outcome as a CallToolResult: its text and nothing else,
/// which a model would read twice.
fn said(outcome: Result<Value, Error>) -> Value {
    let (text, error) = match &outcome {
        Ok(value) => {
            let text = value.get("text").and_then(Value::as_str);
            (text.unwrap_or_default().to_string(), false)
        }
        Err(e) => (e.sentence(), true),
    };
    let text = object(vec![
        ("type", Value::from("text")),
        ("text", Value::from(text)),
    ]);
    let mut fields = vec![
        ("resultType", Value::from("complete")),
        ("content", Value::Array(vec![text])),
    ];
    if error {
        fields.push(("isError", Value::Bool(true)));
    }
    object(fields)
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
    let line = object(vec![
        ("jsonrpc", Value::from("2.0")),
        ("id", id.clone()),
        ("result", result),
    ])
    .to_string();
    if line.len() <= MAX_REPLY {
        return line;
    }
    let error = too_large("reply", MAX_REPLY);
    error_line(id, SERVER_ERROR, &error.message, Some(error.to_value()))
}

fn reply_error(id: &Value, code: f64, message: &str, data: Option<Value>) -> Outcome {
    Outcome::Reply(error_line(id, code, message, data))
}

fn error_line(id: &Value, code: f64, message: &str, data: Option<Value>) -> String {
    let mut error = vec![
        ("code", Value::from(code)),
        ("message", Value::from(message)),
    ];
    error.extend(data.map(|d| ("data", d)));
    object(vec![
        ("jsonrpc", Value::from("2.0")),
        ("id", id.clone()),
        ("error", object(error)),
    ])
    .to_string()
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
    fn proto_flow_checks_the_encoded_reply_with_both_mcp_copies() {
        let value = Value::from("\"".repeat(crate::MAX_REPLY / 4));
        assert!(value.to_string().len() < crate::MAX_REPLY);
        let id = Value::from("large-read");
        let line = reply(&id, tool_result(Ok(value)));
        assert!(
            line.len() <= crate::MAX_REPLY,
            "encoded reply was {} bytes",
            line.len()
        );
        let got = confu_json::parse(&line).unwrap();
        assert_eq!(got.get("id"), Some(&id));
        let error = got.get("error").unwrap().get("data").unwrap();
        assert_eq!(error.get("code").and_then(Value::as_str), Some("too_large"));
    }

    #[test]
    fn dates_are_utc_to_the_millisecond() {
        assert_eq!(iso8601(0.0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso8601(951_782_400_000.0), "2000-02-29T00:00:00.000Z");
        assert_eq!(iso8601(4_107_542_399_999.0), "2100-02-28T23:59:59.999Z");
    }
}
