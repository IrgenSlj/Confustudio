//! The MCP adapter from outside: JSON-RPC lines over the factory project.

use confu_control::mcp::{self, Adapter, Outcome, VERSION};
use confu_control::{Caller, JobState, Scopes, Server};
use confu_json::Value;
use confu_session::{Actor, Session};
use confu_song::Project;

fn server() -> Server {
    let mut n = 0;
    let ids = Box::new(move || {
        n += 1;
        format!("task-{n}")
    });
    Server::new(Session::new(Project::factory()), "s1".to_string(), ids)
}

fn caller(scopes: Scopes) -> Caller {
    Caller {
        actor: Actor::Client(1),
        name: "agent".to_string(),
        scopes,
    }
}

/// The `_meta` every request carries; `tasks` declares the extension.
fn meta(tasks: bool) -> String {
    let extensions = if tasks {
        r#"{"io.modelcontextprotocol/tasks":{}}"#
    } else {
        "{}"
    };
    format!(
        r#""_meta":{{"io.modelcontextprotocol/protocolVersion":"{VERSION}","io.modelcontextprotocol/clientCapabilities":{{"extensions":{extensions}}}}}"#
    )
}

fn line(id: u32, method: &str, params: &str) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{params}}}"#)
}

fn reply(outcome: Outcome) -> Value {
    match outcome {
        Outcome::Reply(text) => confu_json::parse(&text).expect("a reply is JSON"),
        other => panic!("expected a reply, got {other:?}"),
    }
}

fn ask(s: &mut Server, scopes: Scopes, method: &str, params: &str) -> Value {
    reply(mcp::handle(
        s,
        &caller(scopes),
        &line(1, method, params),
        1000.0,
    ))
}

fn call(s: &mut Server, tool: &str, arguments: &str, tasks: bool) -> Outcome {
    let params = format!(
        r#"{{{},"name":"{tool}","arguments":{arguments}}}"#,
        meta(tasks)
    );
    mcp::handle(
        s,
        &caller(Scopes::ALL),
        &line(2, "tools/call", &params),
        1000.0,
    )
}

fn at<'a>(value: &'a Value, path: &[&str]) -> &'a Value {
    path.iter().fold(value, |v, k| {
        v.get(k).unwrap_or_else(|| panic!("{k} in {v}"))
    })
}

fn code(reply: &Value) -> f64 {
    at(reply, &["error", "code"]).as_f64().unwrap()
}

#[test]
fn discovery_names_the_version_and_the_tasks_extension() {
    let mut s = server();
    let found = ask(
        &mut s,
        Scopes::READ,
        "server/discover",
        &format!("{{{}}}", meta(false)),
    );
    let result = at(&found, &["result"]);
    assert_eq!(at(result, &["resultType"]).as_str(), Some("complete"));
    assert_eq!(
        at(result, &["supportedVersions"]).to_string(),
        format!(r#"["{VERSION}"]"#)
    );
    at(
        result,
        &[
            "capabilities",
            "extensions",
            "io.modelcontextprotocol/tasks",
        ],
    );
    assert_eq!(at(result, &["cacheScope"]).as_str(), Some("public"));
    at(
        result,
        &["_meta", "io.modelcontextprotocol/serverInfo", "version"],
    );
}

#[test]
fn old_and_unversioned_requests_are_refused() {
    let mut s = server();
    let old = ask(
        &mut s,
        Scopes::READ,
        "initialize",
        r#"{"protocolVersion":"2025-11-25"}"#,
    );
    assert_eq!(code(&old), -32022.0);
    assert_eq!(
        at(&old, &["error", "data", "requested"]).as_str(),
        Some("2025-11-25")
    );
    let bare = ask(&mut s, Scopes::READ, "tools/list", "{}");
    assert_eq!(code(&bare), -32602.0);
    let other = r#"{"_meta":{"io.modelcontextprotocol/protocolVersion":"2099-01-01"}}"#;
    assert_eq!(
        code(&ask(&mut s, Scopes::READ, "tools/list", other)),
        -32022.0
    );
    let unknown = ask(
        &mut s,
        Scopes::READ,
        "prompts/list",
        &format!("{{{}}}", meta(false)),
    );
    assert_eq!(code(&unknown), -32601.0);
    let broken = mcp::handle(&mut s, &caller(Scopes::READ), "{", 0.0);
    assert_eq!(code(&reply(broken)), -32700.0);
}

#[test]
fn the_tool_list_is_the_same_for_every_caller() {
    let mut s = server();
    let params = format!("{{{}}}", meta(false));
    let reader = ask(&mut s, Scopes::READ, "tools/list", &params);
    let editor = ask(&mut s, Scopes::ALL, "tools/list", &params);
    assert_eq!(reader.to_string(), editor.to_string());
    let tools = at(&reader, &["result", "tools"]).as_array().unwrap();
    let names: Vec<&str> = tools
        .iter()
        .map(|t| at(t, &["name"]).as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "look", "hits", "sound", "add", "arrange", "outline", "inspect", "find", "controls",
            "moves", "propose", "apply", "preset", "render", "export", "analyze", "import", "load",
            "undo"
        ]
    );
    for tool in tools {
        assert_eq!(at(tool, &["inputSchema", "type"]).as_str(), Some("object"));
    }
    let paged = format!(r#"{{{},"cursor":"x"}}"#, meta(false));
    assert_eq!(
        code(&ask(&mut s, Scopes::READ, "tools/list", &paged)),
        -32602.0
    );
}

#[test]
fn a_small_model_gets_the_plain_tools_alone() {
    let mut s = server();
    let ask = |s: &mut Server, method: &str, params: &str| {
        let line = line(1, method, params);
        reply(Adapter::default().handle(s, &caller(Scopes::ALL), &line, 0.0))
    };
    let listed = ask(&mut s, "tools/list", &format!("{{{}}}", meta(false)));
    let tools = at(&listed, &["result", "tools"]);
    let names = tools.as_array().unwrap().iter().map(|t| at(t, &["name"]));
    let names: Vec<&str> = names.map(|n| n.as_str().unwrap()).collect();
    assert_eq!(names, ["look", "hits", "sound", "add", "arrange", "undo"]);
    assert!(
        tools.to_string().len() < 5_000,
        "{}",
        tools.to_string().len()
    );
    let told = ask(&mut s, "server/discover", &format!("{{{}}}", meta(false)));
    let told = at(&told, &["result", "instructions"]).as_str().unwrap();
    assert!(
        told.contains("`look`") && !told.contains("`apply`"),
        "{told}"
    );
    let other = format!(r#"{{{},"name":"outline"}}"#, meta(false));
    assert_eq!(code(&ask(&mut s, "tools/call", &other)), -32602.0);
}

#[test]
fn plain_tools_answer_in_words_once() {
    let mut s = server();
    let said = |s: &mut Server, tool: &str, arguments: &str| {
        let answer = reply(call(s, tool, arguments, false));
        let result = at(&answer, &["result"]).clone();
        assert!(result.get("structuredContent").is_none(), "{result}");
        let text = at(&at(&result, &["content"]).as_array().unwrap()[0], &["text"]);
        let bad = result.get("isError") == Some(&Value::Bool(true));
        (text.as_str().unwrap().to_string(), bad)
    };
    let quieter = r#"{"changes":[{"track":"Bass","control":"Volume","by":"-3 dB"}]}"#;
    let (text, bad) = said(&mut s, "sound", quieter);
    assert!(
        text.starts_with("Done, as one undo step.\nBass Volume: was ") && !bad,
        "{text}"
    );
    let (text, bad) = said(&mut s, "undo", "{}");
    assert!(text == "Took back your last change." && !bad, "{text}");
    let (text, bad) = said(&mut s, "look", r#"{"track":"Flute"}"#);
    assert!(
        text.starts_with("There is no track called Flute.") && bad,
        "{text}"
    );
    let (text, bad) = said(&mut s, "hits", r#"{"pattern":"P1"}"#);
    assert!(text == "Give a list of `changes`." && bad, "{text}");
    let (text, _) = said(&mut s, "look", "{}");
    let kept = "Changes are kept in memory only: the person saves by starting this with `--write`.";
    assert!(text.trim_end().ends_with(kept), "{text}");
}

#[test]
fn tools_answer_in_results_and_refusals_are_tool_errors() {
    let mut s = server();
    let inspected = reply(call(
        &mut s,
        "inspect",
        r#"{"path":"songs.0.tempo"}"#,
        false,
    ));
    let result = at(&inspected, &["result"]);
    assert_eq!(
        at(result, &["structuredContent", "revision"]).as_f64(),
        Some(0.0)
    );
    assert!(result.get("isError").is_none());

    let found = reply(call(&mut s, "find", r#"{"query":"tempo"}"#, false));
    let rows = at(&found, &["result", "structuredContent", "commands"])
        .as_array()
        .unwrap();
    assert!(
        rows.iter()
            .any(|r| at(r, &["name"]).as_str() == Some("setTempo"))
    );

    let id = s.session().project().songs()[0].id.0;
    let commands = format!(r#"[{{"type":"setTempo","song":{id},"tempo":140}}]"#);
    let stale = reply(call(
        &mut s,
        "apply",
        &format!(r#"{{"expectedRevision":5,"commands":{commands}}}"#),
        false,
    ));
    let result = at(&stale, &["result"]);
    assert_eq!(result.get("isError"), Some(&Value::Bool(true)));
    assert_eq!(
        at(result, &["structuredContent", "error", "code"]).as_str(),
        Some("stale_revision")
    );
    let applied = reply(call(
        &mut s,
        "apply",
        &format!(r#"{{"expectedRevision":0,"commands":{commands},"label":"faster"}}"#),
        false,
    ));
    assert_eq!(
        at(&applied, &["result", "structuredContent", "revision"]).as_f64(),
        Some(1.0)
    );
    assert_eq!(s.session().project().songs()[0].tempo, 140.0);

    let unknown = reply(call(&mut s, "warp", "{}", false));
    assert_eq!(code(&unknown), -32602.0);
}

#[test]
fn a_reader_is_refused_inside_the_tool_result() {
    let mut s = server();
    let params = format!(
        r#"{{{},"name":"render","arguments":{{"path":"a.wav"}}}}"#,
        meta(true)
    );
    let refused = reply(mcp::handle(
        &mut s,
        &caller(Scopes::READ),
        &line(3, "tools/call", &params),
        0.0,
    ));
    assert_eq!(
        at(&refused, &["result", "structuredContent", "error", "code"]).as_str(),
        Some("forbidden")
    );
}

#[test]
fn a_render_is_a_task_for_clients_that_poll() {
    let mut s = server();
    let created = reply(call(&mut s, "render", r#"{"path":"a.wav"}"#, true));
    let task = at(&created, &["result"]);
    assert_eq!(at(task, &["resultType"]).as_str(), Some("task"));
    assert_eq!(at(task, &["status"]).as_str(), Some("working"));
    assert_eq!(
        at(task, &["createdAt"]).as_str(),
        Some("1970-01-01T00:00:01.000Z")
    );
    let id = at(task, &["taskId"]).as_str().unwrap().to_string();

    let get = format!(r#"{{{},"taskId":"{id}"}}"#, meta(true));
    let polled = ask(&mut s, Scopes::ALL, "tasks/get", &get);
    assert_eq!(
        at(&polled, &["result", "resultType"]).as_str(),
        Some("complete")
    );
    assert!(at(&polled, &["result"]).get("result").is_none());

    let work = s.next_job(2000.0).unwrap();
    let made = confu_json::parse(r#"{"frames":384000}"#).unwrap();
    assert_eq!(
        s.finish_job(&work.id, Ok(made), 3000.0),
        Some(JobState::Succeeded)
    );
    let done = ask(&mut s, Scopes::ALL, "tasks/get", &get);
    let done = at(&done, &["result"]);
    assert_eq!(at(done, &["status"]).as_str(), Some("completed"));
    assert_eq!(
        at(done, &["lastUpdatedAt"]).as_str(),
        Some("1970-01-01T00:00:03.000Z")
    );
    assert_eq!(
        at(done, &["result", "structuredContent", "result", "frames"]).as_f64(),
        Some(384000.0)
    );

    let missing = format!(r#"{{{},"taskId":"nope"}}"#, meta(true));
    assert_eq!(
        code(&ask(&mut s, Scopes::ALL, "tasks/get", &missing)),
        -32602.0
    );
    let cancel = ask(&mut s, Scopes::ALL, "tasks/cancel", &get);
    assert_eq!(
        at(&cancel, &["result", "resultType"]).as_str(),
        Some("complete")
    );
}

#[test]
fn a_render_blocks_for_clients_that_do_not() {
    let mut s = server();
    let Outcome::Wait { job, id } = call(&mut s, "render", r#"{"path":"a.wav"}"#, false) else {
        panic!("a plain client waits");
    };
    assert_eq!(id, Value::from(2.0));
    let work = s.next_job(0.0).unwrap();
    assert_eq!(work.id, job);
    s.finish_job(&job, Err("the disk is full".to_string()), 1.0);
    let answer = confu_json::parse(&mcp::finish(&s, &job, &id)).unwrap();
    let result = at(&answer, &["result"]);
    assert_eq!(result.get("isError"), Some(&Value::Bool(true)));
    assert_eq!(
        at(result, &["structuredContent", "error", "message"]).as_str(),
        Some("the disk is full")
    );
}

#[test]
fn notifications_get_no_reply() {
    let mut s = server();
    let who = caller(Scopes::ALL);
    let cancelled =
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":2}}"#;
    assert_eq!(
        mcp::handle(&mut s, &who, cancelled, 0.0),
        Outcome::Cancelled(Value::from(2.0))
    );
    let other = r#"{"jsonrpc":"2.0","method":"notifications/anything"}"#;
    assert_eq!(mcp::handle(&mut s, &who, other, 0.0), Outcome::Silent);
}

#[test]
fn measuring_and_exporting_are_tasks_as_a_render_is() {
    for (tool, arguments) in [
        ("export", r#"{"path":"a.wav","tail":0}"#),
        ("analyze", r#"{"seconds":2}"#),
        ("import", r#"{"path":"a.wav","hits":0.5}"#),
    ] {
        let mut s = server();
        let created = reply(call(&mut s, tool, arguments, true));
        let task = at(&created, &["result", "resultType"]);
        assert_eq!(task.as_str(), Some("task"), "{tool}");
        let mut s = server();
        let Outcome::Wait { job, .. } = call(&mut s, tool, arguments, false) else {
            panic!("a plain client waits for {tool}");
        };
        assert_eq!(s.next_job(0.0).unwrap().id, job);
    }
}

#[test]
fn an_agent_takes_its_own_step_back() {
    let mut s = server();
    let before = s.session().project().clone();
    let base = s.session().rev();
    let apply = format!(
        r#"{{"expectedRevision":{base},"commands":[{{"type":"setTempo","song":{},"tempo":99}}]}}"#,
        before.songs()[0].id
    );
    let done = reply(call(&mut s, "apply", &apply, false));
    let now = at(&done, &["result", "structuredContent", "revision"])
        .as_f64()
        .unwrap();
    assert_ne!(*s.session().project(), before);

    let stale = reply(call(
        &mut s,
        "undo",
        &format!(r#"{{"expectedRevision":{base}}}"#),
        false,
    ));
    assert_eq!(at(&stale, &["result", "isError"]), &Value::Bool(true));
    let undone = reply(call(
        &mut s,
        "undo",
        &format!(r#"{{"expectedRevision":{now}}}"#),
        false,
    ));
    assert_eq!(
        at(&undone, &["result", "structuredContent", "changed"]),
        &Value::Bool(true)
    );
    assert_eq!(*s.session().project(), before);
}

fn retry_token(s: &mut Server) -> String {
    let v = reply(call(s, "inspect", r#"{"path":"tracks.0"}"#, false));
    at(&v, &["result", "structuredContent", "retryToken"])
        .as_str()
        .unwrap()
        .to_string()
}

fn keyed(token: &str, key: &str, rev: u32) -> Vec<(String, Value)> {
    vec![
        ("requestKey".into(), Value::from(key)),
        ("retryToken".into(), Value::from(token)),
        ("expectedRevision".into(), Value::from(f64::from(rev))),
    ]
}

#[test]
fn proto_retry_receipts_are_scoped_to_the_actor_and_current_grants() {
    let mut s = server();
    let first = caller(Scopes::ALL);
    let song = s.session().project().songs()[0].id;
    let token = retry_token(&mut s);
    let request = |base, tempo| {
        let Value::Object(params) = confu_json::parse(&format!(
            r#"{{"requestKey":"change","retryToken":"{token}","expectedRevision":{base},"commands":[{{"type":"setTempo","song":{song},"tempo":{tempo}}}]}}"#,
        )).unwrap() else { panic!("request params") };
        params
    };
    let original = request(0, 100);
    let result = s.call(&first, "doc.batch", &original, 0.0).unwrap();
    assert_eq!(s.call(&first, "doc.batch", &original, 1.0).unwrap(), result);
    assert_eq!(s.session().rev(), 1);
    let revoked = caller(Scopes::READ);
    assert_eq!(
        s.call(&revoked, "doc.batch", &original, 2.0)
            .unwrap_err()
            .code,
        confu_control::Code::Forbidden,
    );
    let other = Caller {
        actor: Actor::Client(2),
        ..first.clone()
    };
    let second = s.call(&other, "doc.batch", &request(1, 110), 3.0).unwrap();
    assert_eq!(at(&second, &["revision"]).as_f64(), Some(2.0));
    assert_eq!(s.call(&first, "doc.batch", &original, 4.0).unwrap(), result);
    assert_eq!(s.session().rev(), 2);
}

#[test]
fn proto_retry_no_op_survives_until_eviction_then_requires_inspection() {
    let mut s = server();
    let actor = caller(Scopes::ALL);
    let token = retry_token(&mut s);
    let undo = |s: &mut Server, token, i: u32| {
        s.call(&actor, "doc.undo", &keyed(token, &i.to_string(), 0), 0.0)
    };
    let no_op = undo(&mut s, &token, 0).unwrap();
    assert_eq!(no_op.get("changed"), Some(&Value::Bool(false)));
    for i in 1..=1024 {
        assert_eq!(undo(&mut s, &token, i).unwrap(), no_op);
    }
    let expired = undo(&mut s, &token, 0).unwrap_err();
    assert_eq!(expired.code.retry().name(), "inspect");
    assert_eq!(undo(&mut s, &token, 1).unwrap(), no_op);
    let fresh = retry_token(&mut s);
    assert_ne!(fresh, token);
    assert_eq!(undo(&mut s, &fresh, 1025).unwrap(), no_op);
    assert_eq!(s.session().rev(), 0);
}

#[test]
fn proto_retry_preserves_refusals_and_checks_the_method_and_fields() {
    let mut s = server();
    let actor = caller(Scopes::ALL);
    let token = retry_token(&mut s);
    let mut params = keyed(&token, "step", 1);
    let first = s.call(&actor, "doc.undo", &params, 0.0).unwrap_err();
    assert_eq!(first.code.name(), "stale_revision");
    let edit = r#"{"expectedRevision":0,"commands":[{"type":"setTrackMidiChannel","track":0,"channel":10}]}"#;
    reply(call(&mut s, "apply", edit, false));
    assert_eq!(s.session().rev(), 1);
    params.reverse();
    assert_eq!(s.call(&actor, "doc.undo", &params, 0.0).unwrap_err(), first);
    assert_eq!(
        s.call(&actor, "doc.redo", &params, 0.0)
            .unwrap_err()
            .code
            .name(),
        "request_key_mismatch"
    );
    for key in ["", &"é".repeat(33)] {
        assert_eq!(
            s.call(&actor, "doc.undo", &keyed(&token, key, 1), 0.0)
                .unwrap_err()
                .path,
            "requestKey"
        );
    }
    let mut lone = keyed(&token, "alone", 1);
    lone.remove(1);
    assert_eq!(
        s.call(&actor, "doc.undo", &lone, 0.0).unwrap_err().path,
        "retryToken"
    );
    let mut gesture = keyed(&token, "gesture", 1);
    gesture.push(("gesture".into(), Value::Null));
    assert_eq!(
        s.call(&actor, "doc.execute", &gesture, 0.0)
            .unwrap_err()
            .path,
        "gesture"
    );
    assert_eq!(s.session().rev(), 1);
}

/// Every tool's definition, as a client lists them.
fn listed(s: &mut Server) -> Vec<Value> {
    let v = ask(
        s,
        Scopes::ALL,
        "tools/list",
        &format!("{{{}}}", meta(false)),
    );
    at(&v, &["result", "tools"]).as_array().unwrap().to_vec()
}

/// A model that sees the retry pair fills it in; it is the host's to send.
#[test]
fn proto_retry_the_pair_is_never_offered_to_a_model() {
    for tool in listed(&mut server()) {
        let text = tool.to_string();
        for key in ["requestKey", "retryToken"] {
            assert!(!text.contains(key), "{key} in {text}");
        }
    }
}

/// Some clients leave out a tool, or refuse the list, over a schema whose
/// root is a choice.
#[test]
fn every_tools_schema_is_a_plain_object_at_its_root() {
    for tool in listed(&mut server()) {
        let schema = at(&tool, &["inputSchema"]);
        assert_eq!(at(schema, &["type"]).as_str(), Some("object"));
        for key in ["oneOf", "anyOf", "allOf", "not", "enum"] {
            assert!(schema.get(key).is_none(), "{key} in {schema}");
        }
    }
}

/// The words that say how to read steps and what may be left out: without
/// them small models wrote over hits they had not seen.
#[test]
fn the_tool_list_says_how_to_read_what_it_gives() {
    let tools = listed(&mut server());
    let doc = |name: &str| {
        let named = |t: &&Value| t.get("name").and_then(Value::as_str) == Some(name);
        let tool = tools.iter().find(named).unwrap();
        at(tool, &["description"]).as_str().unwrap().to_string()
    };
    assert!(doc("outline").contains("`x` played and `.` not"));
    assert!(doc("controls").contains("the `id` that `setParam` takes"));
    assert!(doc("undo").contains("newest step"));
}

#[test]
fn proto_retry_an_old_opening_stays_stale_after_key_reuse() {
    let old = retry_token(&mut server());
    let mut reopened = Server::new(
        Session::new(Project::factory()),
        "s2".into(),
        Box::new(|| unreachable!()),
    );
    let actor = caller(Scopes::ALL);
    let new = retry_token(&mut reopened);
    reopened
        .call(&actor, "doc.undo", &keyed(&new, "x", 0), 0.0)
        .unwrap();
    let err = reopened
        .call(&actor, "doc.undo", &keyed(&old, "x", 0), 0.0)
        .unwrap_err();
    assert_eq!(err.code.name(), "stale_session");
}

#[test]
fn proto_musical_targets_discover_hit_as_an_alternative_to_raw_commands() {
    let mut s = server();
    let tools = ask(
        &mut s,
        Scopes::READ,
        "tools/list",
        &format!("{{{}}}", meta(false)),
    );
    let propose = at(&tools, &["result", "tools"])
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t.get("name").unwrap().as_str() == Some("propose"))
        .unwrap();
    let schema = at(propose, &["inputSchema"]);
    at(schema, &["properties", "commands"]);
    let hit = at(schema, &["properties", "hit"]);
    for key in [
        "song",
        "track",
        "section",
        "step",
        "expectedRevision",
        "scope",
        "edit",
    ] {
        assert!(
            at(hit, &["required"])
                .as_array()
                .unwrap()
                .contains(&Value::from(key))
        );
        at(hit, &["properties", key]);
    }
}
