//! The protocol from outside: lines in, lines out, over the factory project.

use confu_control::{Caller, Connection, JobState, Scopes, Server, Task};
use confu_json::Value;
use confu_session::{Actor, Session};
use confu_song::Project;
use proptest::prelude::*;

pub fn server() -> Server {
    server_with(Project::factory())
}

pub fn server_with(project: Project) -> Server {
    let mut n = 0;
    let ids = Box::new(move || {
        n += 1;
        format!("job-{n}")
    });
    Server::new(Session::new(project), "s1".to_string(), ids)
}

fn connection(scopes: Scopes) -> Connection {
    numbered(7, scopes)
}

fn numbered(n: u32, scopes: Scopes) -> Connection {
    Connection::new(Caller {
        actor: Actor::Client(n),
        name: format!("client {n}"),
        scopes,
    })
}

/// A greeted connection with every scope.
pub fn open(server: &mut Server) -> Connection {
    open_as(server, 7)
}

/// The same for client `n`.
pub fn open_as(server: &mut Server, n: u32) -> Connection {
    let mut c = numbered(n, Scopes::ALL);
    ask(server, &mut c, "session.hello", r#"{"client":"tests"}"#);
    c
}

pub fn ask(server: &mut Server, c: &mut Connection, method: &str, params: &str) -> Value {
    let line = format!(r#"{{"id":1,"method":"{method}","params":{params}}}"#);
    confu_json::parse(&server.handle(c, &line, 1000.0)).expect("a reply is JSON")
}

pub fn result(reply: &Value) -> &Value {
    assert_eq!(reply.get("ok"), Some(&Value::Bool(true)), "{reply}");
    reply.get("result").expect("result")
}

pub fn error(reply: &Value) -> &Value {
    assert_eq!(reply.get("ok"), Some(&Value::Bool(false)), "{reply}");
    reply.get("error").expect("error")
}

pub fn text<'a>(value: &'a Value, path: &[&str]) -> &'a str {
    path.iter()
        .fold(value, |v, k| v.get(k).expect(k))
        .as_str()
        .expect("text")
}

pub fn number(value: &Value, path: &[&str]) -> f64 {
    path.iter()
        .fold(value, |v, k| v.get(k).expect(k))
        .as_f64()
        .expect("number")
}

fn song(server: &Server) -> u32 {
    server.session().project().songs()[0].id.0
}

#[test]
fn hello_comes_first() {
    let mut s = server();
    let mut c = connection(Scopes::READ);
    let refused = ask(&mut s, &mut c, "methods", "{}");
    assert_eq!(text(error(&refused), &["code"]), "unauthenticated");
    let hello = ask(&mut s, &mut c, "session.hello", "{}");
    let hello = result(&hello);
    assert_eq!(number(hello, &["protocol"]), 1.0);
    assert_eq!(text(hello, &["sessionId"]), "s1");
    assert_eq!(number(hello, &["revision"]), 0.0);
    let methods = ask(&mut s, &mut c, "methods", "{}");
    let names: Vec<&str> = result(&methods)
        .get("methods")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .map(|m| text(m, &["name"]))
        .collect();
    assert!(names.contains(&"doc.inspect"));
    assert!(
        !names.contains(&"doc.execute"),
        "a reader is shown no edits"
    );
}

#[test]
fn a_reader_cannot_edit() {
    let mut s = server();
    let mut c = connection(Scopes::READ);
    ask(&mut s, &mut c, "session.hello", "{}");
    let params = format!(
        r#"{{"expectedRevision":0,"command":{{"type":"setTempo","song":{},"tempo":99}}}}"#,
        song(&s)
    );
    let e = ask(&mut s, &mut c, "doc.execute", &params);
    let e = error(&e);
    assert_eq!(text(e, &["code"]), "forbidden");
    assert_eq!(text(e, &["details", "scope"]), "edit");
    assert_eq!(s.session().rev(), 0);
}

#[test]
fn edits_name_the_revision_they_saw() {
    let mut s = server();
    let mut c = open(&mut s);
    let params = format!(
        r#"{{"expectedRevision":0,"command":{{"type":"setTempo","song":{},"tempo":99}}}}"#,
        song(&s)
    );
    let done = ask(&mut s, &mut c, "doc.execute", &params);
    assert_eq!(number(result(&done), &["revision"]), 1.0);
    let again = ask(&mut s, &mut c, "doc.execute", &params);
    let e = error(&again);
    assert_eq!(text(e, &["code"]), "stale_revision");
    assert_eq!(text(e, &["retry"]), "inspect");
    assert_eq!(number(e, &["details", "currentRevision"]), 1.0);
    let missing = ask(&mut s, &mut c, "doc.undo", "{}");
    assert_eq!(text(error(&missing), &["path"]), "expectedRevision");
    let undone = ask(&mut s, &mut c, "doc.undo", r#"{"expectedRevision":1}"#);
    assert_eq!(number(result(&undone), &["revision"]), 2.0);
    assert_eq!(
        s.session().project().songs()[0].tempo,
        Project::factory().songs()[0].tempo
    );
}

/// A gesture of one connection: tempo `value` at `phase`, at `now_ms`.
fn gesture(s: &mut Server, c: &mut Connection, phase: &str, value: Option<f64>, now: f64) -> Value {
    let rev = s.session().rev();
    let command = value.map_or(String::new(), |v| {
        format!(
            r#","command":{{"type":"setTempo","song":{},"tempo":{v}}}"#,
            song(s)
        )
    });
    let params = format!(
        r#"{{"expectedRevision":{rev}{command},"gesture":{{"id":"g","phase":"{phase}"}}}}"#
    );
    let line = format!(r#"{{"id":1,"method":"doc.execute","params":{params}}}"#);
    confu_json::parse(&s.handle(c, &line, now)).expect("a reply is JSON")
}

/// A drag over the protocol is one undo step that holds its target: the
/// other caller gets `target_held`, naming the holder, until it ends or
/// its lease runs out. A cancel puts the start back.
#[test]
fn a_gesture_holds_its_target_until_it_ends() {
    let mut s = server();
    let mut a = open(&mut s);
    let mut b = Connection::new(Caller {
        actor: Actor::Client(8),
        name: "client 8".to_string(),
        scopes: Scopes::ALL,
    });
    ask(&mut s, &mut b, "session.hello", r#"{"client":"other"}"#);
    let start = s.session().project().songs()[0].tempo;
    for (n, phase) in ["begin", "update", "update"].into_iter().enumerate() {
        result(&gesture(&mut s, &mut a, phase, Some(100.0 + n as f64), 0.0));
    }
    let held = error(&gesture(&mut s, &mut b, "begin", Some(90.0), 10.0)).clone();
    assert_eq!(text(&held, &["code"]), "target_held");
    assert_eq!(text(&held, &["retry"]), "inspect");
    assert_eq!(text(&held, &["details", "holder"]), "tests");
    result(&gesture(&mut s, &mut a, "end", Some(110.0), 20.0));
    let rev = s.session().rev();
    let undone = ask(
        &mut s,
        &mut b,
        "doc.undo",
        &format!(r#"{{"expectedRevision":{rev}}}"#),
    );
    result(&undone);
    assert_eq!(s.session().project().songs()[0].tempo, start, "one step");

    // A lost caller lets go after the lease; a cancel restores.
    result(&gesture(&mut s, &mut a, "begin", Some(80.0), 100.0));
    error(&gesture(&mut s, &mut b, "begin", Some(70.0), 2_000.0));
    result(&gesture(&mut s, &mut b, "begin", Some(70.0), 2_100.0));
    result(&gesture(&mut s, &mut b, "update", Some(75.0), 2_200.0));
    let cancelled = gesture(&mut s, &mut b, "cancel", None, 2_300.0);
    assert_eq!(result(&cancelled).get("changed"), Some(&Value::Bool(true)));
    assert_eq!(s.session().project().songs()[0].tempo, 80.0);
    let bad = gesture(&mut s, &mut b, "cancel", Some(1.0), 2_400.0);
    assert_eq!(text(error(&bad), &["path"]), "command");
}

#[test]
fn a_batch_applies_whole_or_names_the_step_that_failed() {
    let mut s = server();
    let mut c = open(&mut s);
    let id = song(&s);
    let bad = format!(
        r#"{{"expectedRevision":0,"label":"faster","commands":[{{"type":"setTempo","song":{id},"tempo":99}},{{"type":"setTempo","song":{id},"tempo":9000}}]}}"#
    );
    let e = ask(&mut s, &mut c, "doc.batch", &bad);
    let e = error(&e);
    assert_eq!(text(e, &["code"]), "out_of_range");
    assert_eq!(text(e, &["path"]), "commands.1.tempo");
    assert_eq!(number(e, &["details", "step"]), 1.0);
    assert_eq!(s.session().rev(), 0);
    assert_eq!(*s.session().project(), Project::factory());

    let unknown = r#"{"expectedRevision":0,"commands":[{"type":"warp"}]}"#;
    let e = ask(&mut s, &mut c, "doc.batch", unknown);
    assert_eq!(text(error(&e), &["code"]), "unknown_command");
    assert_eq!(text(error(&e), &["path"]), "commands.0.type");

    let good = bad.replace("9000", "100");
    let done = ask(&mut s, &mut c, "doc.batch", &good);
    assert_eq!(number(result(&done), &["revision"]), 1.0);
    let log = ask(&mut s, &mut c, "doc.log", r#"{"since":0}"#);
    let change = &result(&log)
        .get("changes")
        .and_then(Value::as_array)
        .unwrap()[0];
    assert_eq!(text(change, &["caller"]), "tests");
    assert_eq!(text(change, &["label"]), "faster");
    assert_eq!(
        change.get("commands").unwrap().to_string(),
        r#"["setTempo","setTempo"]"#
    );
}

#[test]
fn a_preview_changes_nothing() {
    let mut s = server();
    let mut c = open(&mut s);
    let params = format!(
        r#"{{"commands":[{{"type":"setTempo","song":{},"tempo":133}}]}}"#,
        song(&s)
    );
    let preview = ask(&mut s, &mut c, "doc.preview", &params);
    let preview = result(&preview);
    assert_eq!(preview.get("changed"), Some(&Value::Bool(true)));
    let change = &preview.get("changes").and_then(Value::as_array).unwrap()[0];
    assert_eq!(text(change, &["path"]), "songs.0.tempo");
    assert_eq!(number(change, &["after"]), 133.0);
    assert_eq!(s.session().rev(), 0);
    assert_eq!(*s.session().project(), Project::factory());
}

#[test]
fn inspect_reads_by_canonical_path() {
    let mut s = server();
    let mut c = open(&mut s);
    let name = ask(&mut s, &mut c, "doc.inspect", r#"{"path":"songs.0.name"}"#);
    assert_eq!(
        text(result(&name), &["value"]),
        s.session().project().songs()[0].name
    );
    for path in ["songs.00.name", "songs.-1", "songs.0.nothing", "songs."] {
        let e = ask(
            &mut s,
            &mut c,
            "doc.inspect",
            &format!(r#"{{"path":"{path}"}}"#),
        );
        assert_eq!(text(error(&e), &["code"]), "not_found", "{path}");
    }
}

#[test]
fn malformed_lines_are_refused_with_their_id() {
    let mut s = server();
    let mut c = open(&mut s);
    let reply = |s: &mut Server, c: &mut Connection, line: &str| {
        confu_json::parse(&s.handle(c, line, 0.0)).unwrap()
    };
    let e = reply(&mut s, &mut c, "{");
    assert_eq!(e.get("id"), Some(&Value::Null));
    assert_eq!(text(error(&e), &["code"]), "parse_error");
    let e = reply(
        &mut s,
        &mut c,
        r#"{"id":"a","method":"methods","params":{},"x":1}"#,
    );
    assert_eq!(text(&e, &["id"]), "a");
    assert_eq!(text(error(&e), &["code"]), "invalid_params");
    let e = reply(
        &mut s,
        &mut c,
        r#"{"id":2,"method":"doc.inspect","params":{"deep":true}}"#,
    );
    assert_eq!(text(error(&e), &["path"]), "deep");
    let e = reply(&mut s, &mut c, r#"{"id":3,"method":"nope","params":{}}"#);
    assert_eq!(text(error(&e), &["code"]), "unknown_method");
}

#[test]
fn renders_run_as_jobs_the_host_executes() {
    let mut s = server();
    let mut c = open(&mut s);
    for (path, code) in [
        ("../out.wav", "invalid_params"),
        ("/tmp/out.wav", "invalid_params"),
        ("a/.hidden.wav", "invalid_params"),
        ("out.mp3", "invalid_params"),
    ] {
        let e = ask(&mut s, &mut c, "render", &format!(r#"{{"path":"{path}"}}"#));
        assert_eq!(text(error(&e), &["code"]), code, "{path}");
    }
    let e = ask(
        &mut s,
        &mut c,
        "render",
        r#"{"path":"a.wav","sampleRate":22050}"#,
    );
    assert_eq!(text(error(&e), &["path"]), "sampleRate");
    let e = ask(&mut s, &mut c, "render", r#"{"path":"a.wav","song":999}"#);
    assert_eq!(text(error(&e), &["code"]), "not_found");

    let job = ask(
        &mut s,
        &mut c,
        "render",
        r#"{"path":"mix/a.wav","seconds":2}"#,
    );
    let job = result(&job);
    assert_eq!(text(job, &["job"]), "job-1");
    assert_eq!(text(job, &["state"]), "queued");
    ask(&mut s, &mut c, "render", r#"{"path":"b.wav"}"#);

    let work = s.next_job(10.0).expect("the first job runs");
    assert_eq!(work.id, "job-1");
    let Task::Render(render, file) = &work.task else {
        panic!("{:?}", work.task)
    };
    assert_eq!(file.path, "mix/a.wav");
    assert_eq!(render.seconds, 2.0);
    assert!(s.next_job(10.0).is_none(), "one job runs at a time");
    s.job_progress("job-1", 0.5, 20.0);
    s.job_progress("job-1", 0.25, 20.0);
    let got = ask(&mut s, &mut c, "jobs.get", r#"{"job":"job-1"}"#);
    assert_eq!(
        number(result(&got), &["progress"]),
        0.5,
        "progress never goes back"
    );
    let made = confu_json::parse(r#"{"frames":96000}"#).unwrap();
    assert_eq!(
        s.finish_job("job-1", Ok(made), 30.0),
        Some(JobState::Succeeded)
    );
    let got = ask(&mut s, &mut c, "jobs.get", r#"{"job":"job-1"}"#);
    assert_eq!(number(result(&got), &["result", "frames"]), 96000.0);

    let work = s.next_job(40.0).expect("the second job runs");
    ask(
        &mut s,
        &mut c,
        "jobs.cancel",
        &format!(r#"{{"job":"{}"}}"#, work.id),
    );
    assert!(s.job_cancelled(&work.id));
    let state = s.finish_job(&work.id, Ok(Value::Null), 50.0);
    assert_eq!(
        state,
        Some(JobState::Cancelled),
        "a cancel wins over the outcome"
    );
    let e = ask(&mut s, &mut c, "jobs.get", r#"{"job":"job-9"}"#);
    assert_eq!(text(error(&e), &["code"]), "not_found");
}

/// A request from a small vocabulary, valid or not.
fn any_request() -> impl Strategy<Value = (String, String)> {
    let tempo = prop_oneof![Just(-1.0), 20.0..400.0f64, Just(9000.0)];
    let base = 0u64..4;
    prop_oneof![
        (base.clone(), tempo.clone()).prop_map(|(b, t)| (
            "doc.execute".to_string(),
            format!(r#"{{"expectedRevision":{b},"command":{{"type":"setTempo","song":SONG,"tempo":{t}}}}}"#)
        )),
        (base.clone(), tempo.clone(), tempo.clone()).prop_map(|(b, t, u)| (
            "doc.batch".to_string(),
            format!(r#"{{"expectedRevision":{b},"commands":[{{"type":"setTempo","song":SONG,"tempo":{t}}},{{"type":"setSwing","song":SONG,"swing":{u}}}]}}"#)
        )),
        tempo.clone().prop_map(|t| (
            "doc.sound".to_string(),
            format!(r#"{{"changes":[{{"track":"Song","control":"Tempo","to":{t}}},{{"track":"Bass","control":"Volume","turn":"up"}}]}}"#)
        )),
        (0u32..40, 0u32..70).prop_map(|(a, b)| (
            "doc.hits".to_string(),
            format!(r#"{{"pattern":"PATTERN","changes":[{{"track":"Kick","do":"add","steps":"{a}"}},{{"track":"Bass","do":"higher","by":{b}}}]}}"#)
        )),
        (0u32..3, 0u32..20).prop_map(|(at, step)| (
            "doc.hits".to_string(),
            format!(r#"{{"section":"{at}","changes":[{{"track":"Kick","do":"add","steps":"{step} soft"}},{{"track":"Hat","do":"hard"}}]}}"#)
        )),
        (base.clone(), 0u32..3).prop_map(|(at, bars)| (
            "doc.arrange".to_string(),
            format!(r#"{{"section":"{at}","do":"copy","bars":{bars}}}"#)
        )),
        (0u32..4).prop_map(|n| {
            let what = ["Strings", "Reverb", "Kick", "Banjo"][n as usize];
            ("doc.add".to_string(), format!(r#"{{"what":"{what}","track":"Bass"}}"#))
        }),
        Just(("doc.undo".to_string(), "{}".to_string())),
        base.clone().prop_map(|b| ("doc.undo".to_string(), format!(r#"{{"expectedRevision":{b}}}"#))),
        base.clone().prop_map(|b| ("doc.redo".to_string(), format!(r#"{{"expectedRevision":{b}}}"#))),
        base.clone().prop_map(|b| (
            "doc.execute".to_string(),
            format!(r#"{{"expectedRevision":{b},"command":{{"type":"setTempo","song":SONG}}}}"#)
        )),
        (base, tempo, prop_oneof![Just("begin"), Just("update"), Just("end"), Just("cancel"), Just("hold")])
            .prop_map(|(b, t, phase)| (
                "doc.execute".to_string(),
                format!(r#"{{"expectedRevision":{b},"command":{{"type":"setTempo","song":SONG,"tempo":{t}}},"gesture":{{"id":"g","phase":"{phase}"}}}}"#)
            )),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A refused request changes nothing: not the project, its revision or
    /// its undo history.
    #[test]
    fn a_refusal_changes_nothing(requests in proptest::collection::vec(any_request(), 1..24)) {
        let mut s = server();
        let mut c = open(&mut s);
        let id = song(&s).to_string();
        let pattern = s.session().project().patterns()[0].name.clone();
        for (method, params) in requests {
            let before = (
                s.session().project().clone(),
                s.session().rev(),
                s.session().history().next_undo().cloned(),
                s.session().history().next_redo().cloned(),
            );
            let reply = ask(&mut s, &mut c, &method, &params.replace("SONG", &id).replace("PATTERN", &pattern));
            if reply.get("ok") == Some(&Value::Bool(false)) {
                let after = (
                    s.session().project().clone(),
                    s.session().rev(),
                    s.session().history().next_undo().cloned(),
                    s.session().history().next_redo().cloned(),
                );
                prop_assert!(before == after, "{method} {params} changed the session: {reply}");
            } else {
                let rev = result(&reply).get("revision").and_then(Value::as_f64).unwrap();
                prop_assert_eq!(rev as u64, s.session().rev());
            }
        }
    }
}
