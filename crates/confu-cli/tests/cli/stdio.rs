//! `confu serve` and `confu mcp` as a client sees them: a child process
//! spoken to one line at a time.

mod flow;
mod musical;
mod profiles;

use std::{io::Read as _, path::PathBuf};

use crate::support::{Client, at, folder, text, until_done};
use confu_json::Value;

const META: &str = r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}"#;
const TASKS_META: &str = r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{"extensions":{"io.modelcontextprotocol/tasks":{}}}}"#;

fn mcp(id: u32, method: &str, params: &str) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{{{META}{params}}}}}"#)
}

fn tool(id: u32, name: &str, arguments: &str) -> String {
    mcp(
        id,
        "tools/call",
        &format!(r#","name":"{name}","arguments":{arguments}"#),
    )
}

#[test]
fn project_file_writer_claims_the_song_until_exit() {
    let dir = folder("writer");
    let path = dir.join("song.json");
    std::fs::write(&path, confu_song::Project::factory().to_json()).unwrap();
    let mut serve = Client::start(&["serve", "--song", "song.json", "--write"], &dir);
    serve.ask(r#"{"id":1,"method":"session.hello","params":{"client":"test"}}"#);
    #[cfg(unix)]
    let alias = {
        std::os::unix::fs::symlink("song.json", dir.join("alias.confu")).unwrap();
        "alias.confu"
    };
    #[cfg(not(unix))]
    let alias = "./song.json";

    let refused = std::process::Command::new(env!("CARGO_BIN_EXE_confu"))
        .args(["mcp", "--song", alias, "--write"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(!refused.status.success());
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("another writer"),
        "{refused:?}"
    );

    let edit = r#"{"type":"setTrackMidiChannel","track":0,"channel":10}"#;
    let reply = serve.ask(&format!(
        r#"{{"id":2,"method":"doc.execute","params":{{"expectedRevision":0,"command":{edit}}}}}"#
    ));
    assert_eq!(at(&reply, "result.revision").as_f64(), Some(1.0));
    let refused = std::process::Command::new(env!("CARGO_BIN_EXE_confu"))
        .args(["open", "song.json", "--out", alias])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("another writer"));
    let mut reader = Client::start(&["mcp", "--song", alias], &dir);
    let read = reader.ask(&tool(3, "inspect", r#"{"path":"tracks.0.midiChannel"}"#));
    assert_eq!(
        at(&read, "result.structuredContent.value").as_f64(),
        Some(10.0)
    );
    assert!(reader.close().1);
    assert!(serve.close().1);

    let mut mcp = Client::start(
        &["mcp", "--song", alias, "--write", "--grant", "read,edit"],
        &dir,
    );
    let reply = mcp.ask(&tool(4, "apply",
        r#"{"expectedRevision":0,"commands":[{"type":"setTrackMidiChannel","track":1,"channel":11}]}"#,
    ));
    assert_eq!(
        at(&reply, "result.structuredContent.revision").as_f64(),
        Some(1.0)
    );
    assert!(mcp.close().1);
    let saved = std::fs::read_to_string(path).unwrap();
    assert!(saved.contains(r#""midiChannel":10"#));
    assert!(saved.contains(r#""midiChannel":11"#));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn project_file_writer_recovers_an_edit_after_external_replacement() {
    for mode in ["serve", "mcp"] {
        let dir = folder(mode);
        let path = dir.join("song.json");
        std::fs::write(&path, confu_song::Project::factory().to_json()).unwrap();
        let (mut writer, mut stderr) = Client::capture_errors(
            &[
                mode,
                "--song",
                "song.json",
                "--write",
                "--grant",
                "read,edit",
            ],
            &dir,
        );
        if mode == "mcp" {
            writer.ask(&mcp(1, "server/discover", ""));
        } else {
            writer.ask(r#"{"id":1,"method":"session.hello","params":{"client":"test"}}"#);
        }
        let replacement = confu_song::Project::trailer().to_json();
        if mode == "mcp" {
            std::fs::write(&path, &replacement).unwrap();
        } else {
            let staging = dir.join("external.json");
            std::fs::write(&staging, &replacement).unwrap();
            std::fs::rename(staging, &path).unwrap();
        }
        let command = r#"{"type":"setTrackMidiChannel","track":0,"channel":10}"#;
        if mode == "mcp" {
            writer.send(&tool(
                2,
                "apply",
                &format!(r#"{{"expectedRevision":0,"commands":[{command}]}}"#),
            ));
        } else {
            writer.send(&format!(
                r#"{{"id":2,"method":"doc.execute","params":{{"expectedRevision":0,"command":{command}}}}}"#
            ));
        }
        let (replies, ok) = writer.close();
        assert!(!ok && replies.is_empty(), "{replies:?}");
        let mut error = String::new();
        stderr.read_to_string(&mut error).unwrap();
        assert!(error.contains("the song changed outside this session"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), replacement);
        let recovered = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .contains(".recovered-")
            })
            .expect("recovery song");
        assert!(error.contains(recovered.file_name().unwrap().to_str().unwrap()));
        let mut reader = Client::start(&["mcp", "--song", recovered.to_str().unwrap()], &dir);
        let read = reader.ask(&tool(3, "inspect", r#"{"path":"tracks.0.midiChannel"}"#));
        assert_eq!(
            at(&read, "result.structuredContent.value").as_f64(),
            Some(10.0)
        );
        assert!(reader.close().1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn proto_mcp_stdio_tools_edit_the_song_and_render_into_the_root() {
    let dir = folder("edit");
    std::fs::write(
        dir.join("song.json"),
        confu_song::Project::factory().to_json(),
    )
    .unwrap();
    let grant = "read,edit,render,files.write";
    let mut c = Client::start(
        &["mcp", "--song", "song.json", "--grant", grant, "--write"],
        &dir,
    );

    let found = c.ask(&mcp(1, "server/discover", ""));
    assert_eq!(text(&found, "result.supportedVersions.0"), "2026-07-28");
    let listed = c.ask(&mcp(2, "tools/list", ""));
    let Value::Array(tools) = at(&listed, "result.tools") else {
        panic!("{listed}")
    };
    let names: Vec<_> = tools.iter().map(|t| text(t, "name")).collect();
    assert_eq!(
        names,
        [
            "look", "hits", "sound", "add", "arrange", "outline", "inspect", "find", "controls",
            "moves", "propose", "apply", "preset", "render", "export", "analyze", "import", "load",
            "undo"
        ]
    );

    let applied = c.ask(&tool(
        3,
        "apply",
        r#"{"expectedRevision":0,"commands":[{"type":"setTrackMidiChannel","track":0,"channel":10}]}"#,
    ));
    assert_eq!(
        at(&applied, "result.structuredContent.revision").as_f64(),
        Some(1.0)
    );
    let saved = std::fs::read_to_string(dir.join("song.json")).unwrap();
    assert!(saved.contains(r#""midiChannel":10"#), "--write saved it");

    // A render answers when it ends; a read asked meanwhile answers first.
    c.send(&tool(4, "render", r#"{"path":"mix.wav","seconds":0.5}"#));
    let read = c.ask(&tool(5, "inspect", r#"{"path":"tracks.0.midiChannel"}"#));
    assert_eq!(at(&read, "id").as_f64(), Some(5.0));
    assert_eq!(
        at(&read, "result.structuredContent.value").as_f64(),
        Some(10.0)
    );
    let rendered = c.read();
    assert_eq!(at(&rendered, "id").as_f64(), Some(4.0));
    assert_eq!(
        text(&rendered, "result.structuredContent.state"),
        "succeeded"
    );
    let peak = at(&rendered, "result.structuredContent.result.peakDb");
    assert!(peak.as_f64().unwrap() > -40.0, "the song plays: {peak}");
    let wav = std::fs::read(dir.join("mix.wav")).unwrap();
    assert_eq!(&wav[..4], b"RIFF");
    assert_eq!(wav.len(), 68 + 24_000 * 2 * 3, "24-bit stereo at 48 kHz");

    let outside = c.ask(&tool(6, "render", r#"{"path":"../mix.wav"}"#));
    assert_eq!(at(&outside, "result.isError"), &Value::Bool(true));
    let (rest, ok) = c.close();
    assert!(rest.is_empty() && ok);
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    let mut left = left;
    left.sort();
    assert_eq!(left, [".song.json.writer.lock", "mix.wav", "song.json"]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn proto_mcp_stdio_an_agent_reads_until_granted_more() {
    let dir = folder("grants");
    let mut c = Client::start(&["mcp"], &dir);
    let read = c.ask(&tool(1, "inspect", r#"{"path":"songs.0.name"}"#));
    assert!(
        read.get("result").unwrap().get("isError").is_none(),
        "{read}"
    );
    for (id, name, arguments) in [
        (
            2,
            "apply",
            r#"{"expectedRevision":0,"commands":[{"type":"setTempo","song":0,"tempo":99}]}"#,
        ),
        (3, "render", r#"{"path":"mix.wav"}"#),
    ] {
        let refused = c.ask(&tool(id, name, arguments));
        assert_eq!(
            text(&refused, "result.structuredContent.error.code"),
            "forbidden",
            "{name}"
        );
    }
    let (rest, ok) = c.close();
    assert!(rest.is_empty() && ok);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn capture_publish_cancel_keeps_the_previous_mix() {
    let dir = folder("cancel-existing");
    let mix = dir.join("mix.wav");
    std::fs::write(&mix, b"previous mix").unwrap();
    let mut c = Client::start(&["mcp", "--grant", "read,render,files.write"], &dir);
    c.send(&tool(1, "render", r#"{"path":"mix.wav","seconds":600}"#));
    // Let the server start the job before the cancellation arrives.
    let read = c.ask(&tool(2, "inspect", r#"{"path":"songs.0.name"}"#));
    assert_eq!(at(&read, "id").as_f64(), Some(2.0));
    c.send(r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#);
    let (rest, ok) = c.close();
    assert!(ok && rest.is_empty());
    assert_eq!(std::fs::read(mix).unwrap(), b"previous mix");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn capture_publish_failed_mix_leaves_no_stems_and_can_retry() {
    let dir = folder("publish-retry");
    let mix = dir.join("mix.wav");
    std::fs::create_dir(&mix).unwrap();
    let mut c = Client::start(&["mcp", "--grant", "read,render,files.write"], &dir);
    let args = r#"{"path":"mix.wav","tail":0,"stems":true}"#;
    let failed = c.ask(&tool(1, "export", args));
    assert_eq!(at(&failed, "result.isError"), &Value::Bool(true));
    std::fs::remove_dir(&mix).unwrap();
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    let retry = c.ask(&tool(2, "export", args));
    assert_eq!(text(&retry, "result.structuredContent.state"), "succeeded");
    assert!(mix.is_file() && dir.join("mix stems").is_dir());
    assert!(c.close().1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn proto_retry_control_after_lost_reply() {
    replay_saved_edit("serve");
}

#[test]
fn proto_retry_mcp_after_lost_reply() {
    replay_saved_edit("mcp");
}

fn replay_saved_edit(mode: &str) {
    let dir = folder(&format!("retry-{mode}"));
    let path = dir.join("song.json");
    std::fs::write(&path, confu_song::Project::factory().to_json()).unwrap();
    let args = [
        mode,
        "--song",
        "song.json",
        "--write",
        "--grant",
        "read,edit",
    ];
    let mut c = Client::start(&args, &dir);
    let hello = if mode == "mcp" {
        c.ask(&tool(1, "inspect", r#"{"path":"tracks.0"}"#))
    } else {
        c.ask(r#"{"id":1,"method":"session.hello","params":{"client":"test"}}"#)
    };
    let prefix = if mode == "mcp" {
        "result.structuredContent"
    } else {
        "result"
    };
    let token = text(&hello, &format!("{prefix}.retryToken"));
    let request = |id, channel| {
        let edit = format!(r#"{{"type":"setTrackMidiChannel","track":0,"channel":{channel}}}"#);
        let body = format!(r#""requestKey":"take-1","retryToken":"{token}","expectedRevision":0"#);
        if mode == "mcp" {
            tool(id, "apply", &format!(r#"{{{body},"commands":[{edit}]}}"#))
        } else {
            format!(r#"{{"id":{id},"method":"doc.execute","params":{{{body},"command":{edit}}}}}"#)
        }
    };
    // The harness keeps the first reply. The client retries without using it.
    let original = c.ask(&request(2, 10));
    assert_eq!(
        at(&original, &format!("{prefix}.revision")).as_f64(),
        Some(1.0)
    );
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains(r#""midiChannel":10"#)
    );
    // A second atomic save would replace the file even for identical bytes.
    #[cfg(unix)]
    let inode = || {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(&path).unwrap().ino()
    };
    #[cfg(unix)]
    let saved = inode();
    let replay = c.ask(&request(3, 10));
    #[cfg(unix)]
    assert_eq!(inode(), saved, "replay saved twice");
    assert_eq!(at(&replay, "id").as_f64(), Some(3.0));
    assert_eq!(at(&original, prefix), at(&replay, prefix));
    let bad = c.ask(&request(4, 11));
    let code = if mode == "mcp" {
        "result.structuredContent.error.code"
    } else {
        "error.code"
    };
    assert_eq!(text(&bad, code), "request_key_mismatch");
    let undo = if mode == "mcp" {
        c.ask(&tool(5, "undo", r#"{"expectedRevision":1}"#))
    } else {
        c.ask(r#"{"id":5,"method":"doc.undo","params":{"expectedRevision":1}}"#)
    };
    assert_eq!(at(&undo, &format!("{prefix}.revision")).as_f64(), Some(2.0));
    assert!(
        !std::fs::read_to_string(&path)
            .unwrap()
            .contains(r#""midiChannel":10"#)
    );
    assert!(c.close().1);

    let mut reopened = Client::start(&args, &dir);
    if mode == "serve" {
        reopened.ask(r#"{"id":1,"method":"session.hello","params":{"client":"test"}}"#);
    }
    assert_eq!(text(&reopened.ask(&request(6, 10)), code), "stale_session");
    assert!(reopened.close().1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn proto_flow_services_cancellation_while_the_client_is_slow_to_read() {
    let dir = folder("slow-reader");
    let mut project = confu_song::Project::factory();
    let first = confu_song::Cue::first(&project).pattern;
    for at in 1..confu_song::MAX_PATTERNS {
        confu_song::Command::AddPattern {
            pattern: confu_song::PatternId(at as u32),
            name: format!("P{at}"),
            copy: Some(first),
            at,
        }
        .apply(&mut project)
        .unwrap();
    }
    let path = dir.join("song.json");
    std::fs::write(&path, project.to_json()).unwrap();
    let mut c = Client::start(
        &[
            "mcp",
            "--song",
            "song.json",
            "--write",
            "--grant",
            "read,edit,render,files.write",
        ],
        &dir,
    );
    c.send(&tool(1, "render", r#"{"path":"long.wav","seconds":600}"#));
    c.send(&tool(2, "inspect", "{}"));
    c.send(r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#);
    c.send(&tool(
        3,
        "apply",
        r#"{"expectedRevision":0,"commands":[{"type":"setTrackMidiChannel","track":0,"channel":10}]}"#,
    ));

    // The following edit must reach disk before we drain the large reply.
    // Reading it first would allow a blocked stdout write to start moving.
    let applied = (0..500).any(|_| {
        if std::fs::read_to_string(&path)
            .unwrap()
            .contains(r#""midiChannel":10"#)
        {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        false
    });
    assert!(applied, "the owner is blocked on stdout");
    let large = c.read();
    assert_eq!(at(&large, "id").as_f64(), Some(2.0));
    assert!(large.to_string().len() > 128 * 1024);
    assert_eq!(at(&c.read(), "id").as_f64(), Some(3.0));
    let (rest, ok) = c.close();
    assert!(ok && rest.is_empty());
    assert!(
        !dir.join("long.wav").exists(),
        "the abandoned render did not publish"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn proto_job_retention_releases_plain_replies_and_keeps_pollable_tasks() {
    let dir = folder("job-retention");
    let mut c = Client::start(&["mcp", "--grant", "read,render"], &dir);
    let task = c.ask(&format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{{TASKS_META},"name":"analyze","arguments":{{"seconds":0.01}}}}}}"#
    ));
    let id = text(&task, "result.taskId");
    let poll = mcp(2, "tasks/get", &format!(r#","taskId":"{id}""#));
    let retained = loop {
        let got = c.ask(&poll);
        if text(&got, "result.status") != "working" {
            break got;
        }
    };
    assert_eq!(text(&retained, "result.status"), "completed");
    for request in 3..68 {
        let got = c.ask(&tool(request, "analyze", r#"{"seconds":0.01}"#));
        assert_eq!(at(&got, "id").as_f64(), Some(f64::from(request)));
        assert_eq!(
            text(&got, "result.structuredContent.state"),
            "succeeded",
            "{got}"
        );
        if request == 3 {
            let finished = text(&got, "result.structuredContent.job");
            let gone = c.ask(&mcp(70, "tasks/get", &format!(r#","taskId":"{finished}""#)));
            assert!(gone.get("error").is_some(), "{gone}");
        }
    }
    assert_eq!(
        c.ask(&poll),
        retained,
        "a pollable result survives delivery"
    );
    assert!(c.close().1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn proto_mcp_stdio_renders_are_tasks_and_a_cancel_leaves_nothing() {
    let dir = folder("tasks");
    let mut c = Client::start(&["mcp", "--grant", "read,render,files.write"], &dir);

    // A client with the tasks extension polls.
    let call = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{{TASKS_META},"name":"render","arguments":{{"path":"task.wav","seconds":0.25}}}}}}"#
    );
    let task = c.ask(&call);
    assert_eq!(text(&task, "result.resultType"), "task");
    let id = text(&task, "result.taskId");
    let poll = format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"tasks/get","params":{{{META},"taskId":"{id}"}}}}"#
    );
    let done = loop {
        let got = c.ask(&poll);
        if text(&got, "result.status") != "working" {
            break got;
        }
        std::thread::yield_now();
    };
    assert_eq!(text(&done, "result.status"), "completed");
    assert_eq!(
        text(&done, "result.result.structuredContent.state"),
        "succeeded"
    );

    // A blocked call the client gives up on is never answered, and its
    // render stops and leaves no file.
    c.send(&tool(3, "render", r#"{"path":"long.wav","seconds":600}"#));
    c.send(r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":3}}"#);
    let read = c.ask(&tool(4, "inspect", r#"{"path":"songs.0.name"}"#));
    assert_eq!(at(&read, "id").as_f64(), Some(4.0));
    let (rest, ok) = c.close();
    assert!(rest.is_empty() && ok, "{rest:?}");
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(left, ["task.wav"]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Links in the root that lead out of it: a folder, a file to read and a
/// file to write over.
#[cfg(unix)]
#[test]
fn proto_mcp_stdio_no_link_leads_out_of_the_root() {
    use std::os::unix::fs::symlink;
    let (dir, away) = (folder("links"), folder("links-away"));
    let mut c = Client::start(&["mcp", "--grant", "read,render,files.write"], &dir);
    c.ask(&tool(1, "render", r#"{"path":"tone.wav","seconds":0.25}"#));
    std::fs::rename(dir.join("tone.wav"), away.join("tone.wav")).unwrap();
    std::fs::write(away.join("mine.wav"), "mine").unwrap();
    symlink(&away, dir.join("folder")).unwrap();
    symlink(away.join("tone.wav"), dir.join("tone.wav")).unwrap();
    symlink(away.join("mine.wav"), dir.join("mix.wav")).unwrap();

    let through = c.ask(&tool(
        2,
        "render",
        r#"{"path":"folder/mix.wav","seconds":0.25}"#,
    ));
    assert_eq!(at(&through, "result.isError"), &Value::Bool(true));
    // The new file takes the link's place and leaves what it led to.
    let over = c.ask(&tool(3, "render", r#"{"path":"mix.wav","seconds":0.25}"#));
    assert_eq!(text(&over, "result.structuredContent.state"), "succeeded");
    assert!(!dir.join("mix.wav").is_symlink());
    let (rest, ok) = c.close();
    assert!(rest.is_empty() && ok);

    let mut c = Client::start(&["serve"], &dir);
    c.ask(r#"{"id":1,"method":"session.hello","params":{"client":"test"}}"#);
    for path in ["tone.wav", "folder/tone.wav"] {
        let asked = format!(r#"{{"id":2,"method":"import","params":{{"path":"{path}"}}}}"#);
        let job = text(&c.ask(&asked), "result.job");
        let (_, done) = until_done(&mut c, &job);
        assert_eq!(text(&done, "result.state"), "failed", "{done}");
        assert!(done.to_string().contains("outside the root"), "{done}");
    }
    assert!(c.close().1);
    assert_eq!(std::fs::read(away.join("mine.wav")).unwrap(), b"mine");
    assert_eq!(std::fs::read_dir(&away).unwrap().count(), 2);
    for made in [dir, away] {
        std::fs::remove_dir_all(made).unwrap();
    }
}

/// Whether `got` has everything `expected` names: objects may hold more
/// keys, arrays match item by item, and `"<any>"` matches any value.
fn matches(got: &Value, expected: &Value) -> bool {
    match (got, expected) {
        (_, Value::String(s)) if s == "<any>" => true,
        (Value::Object(_), Value::Object(fields)) => fields
            .iter()
            .all(|(k, v)| got.get(k).is_some_and(|g| matches(g, v))),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(g, e)| matches(g, e))
        }
        _ => got == expected,
    }
}

/// `tests/control/*.jsonl`: each line sends `send` (a request, or a raw
/// line when a string) and expects a reply that [`matches`] `expect`.
#[test]
fn serve_passes_the_conformance_files() {
    let files = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/control");
    let mut names: Vec<_> = std::fs::read_dir(&files)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .collect();
    names.sort();
    assert!(!names.is_empty());
    for file in names {
        let dir = folder("conformance");
        let mut c = Client::start(&["serve"], &dir);
        let text = std::fs::read_to_string(&file).unwrap();
        for (n, line) in text.lines().enumerate() {
            let case = confu_json::parse(line).unwrap();
            let send = match case.get("send").unwrap() {
                Value::String(raw) => raw.clone(),
                request => request.to_string(),
            };
            let expected = case.get("expect").unwrap();
            let got = c.ask(&send);
            assert!(
                matches(&got, expected),
                "{}:{}\n  got    {got}\n  wanted {expected}",
                file.display(),
                n + 1
            );
        }
        let (rest, ok) = c.close();
        assert!(rest.is_empty() && ok, "{}", file.display());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// The studio's four long jobs, asked for over the protocol: each tells how
/// far it is and what it made, and leaves the song as it was.
#[test]
fn pattern_e3_render_export_analysis_and_import_are_jobs() {
    let dir = folder("kinds");
    let mut c = Client::start(&["serve"], &dir);
    c.ask(r#"{"id":1,"method":"session.hello","params":{"client":"test"}}"#);
    let mut run = |method: &str, params: &str| {
        let asked = c.ask(&format!(
            r#"{{"id":2,"method":"{method}","params":{params}}}"#
        ));
        assert_eq!(text(&asked, "result.state"), "queued", "{asked}");
        let (told, done) = until_done(&mut c, &text(&asked, "result.job"));
        assert!(told.is_sorted(), "{method}: {told:?}");
        assert_eq!(told.last(), Some(&1.0), "{method}");
        assert_eq!(text(&done, "result.state"), "succeeded", "{done}");
        done
    };

    let mix = run("render", r#"{"path":"mix.wav","seconds":2}"#);
    assert_eq!(text(&mix, "result.kind"), "mix");

    // The whole arrangement, or the pattern once, then the tail.
    let whole = run("export", r#"{"path":"song.wav","tail":1}"#);
    assert_eq!(text(&whole, "result.kind"), "export");
    let project = confu_song::Project::factory();
    let ticks = confu_song::Cue::arrangement(&project).ticks(&project);
    let frames = (ticks / 960.0 * 60.0 / project.songs()[0].tempo * 48_000.0).round() + 48_000.0;
    assert_eq!(at(&whole, "result.result.frames").as_f64(), Some(frames));
    let song = std::fs::read(dir.join("song.wav")).unwrap();
    assert_eq!(song.len(), 68 + frames as usize * 6, "24-bit stereo");

    let ears = run("analyze", r#"{"seconds":2}"#);
    assert_eq!(text(&ears, "result.kind"), "analyze");
    let number = |name: &str| {
        at(&ears, &format!("result.result.{name}"))
            .as_f64()
            .unwrap()
    };
    assert!((-40.0..0.0).contains(&number("integratedLufs")));
    assert!(number("truePeakDb") >= number("peakDb") - 0.1);
    assert!((number("crestDb") - (number("peakDb") - number("rmsDb"))).abs() < 0.11);
    assert_eq!(
        number("peakDb"),
        at(&mix, "result.result.peakDb").as_f64().unwrap(),
        "it hears what the render writes"
    );

    // Each channel as it joins the mix, with the names and IDs of its tracks.
    let sources = at(&ears, "result.result.sources").as_array().unwrap();
    let channels: Vec<_> = sources
        .iter()
        .filter(|s| text(s, "tap") == "post")
        .collect();
    let mut tracks: Vec<_> = channels
        .iter()
        .flat_map(|source| at(source, "tracks").as_array().unwrap())
        .collect();
    tracks.sort_by_key(|t| at(t, "track").as_f64().unwrap() as u32);
    let mut expected: Vec<_> = project.tracks().iter().collect();
    expected.sort_by_key(|t| t.seq);
    assert_eq!(tracks.len(), project.tracks().len());
    for (told, track) in tracks.into_iter().zip(expected) {
        assert_eq!(text(told, "name"), track.name);
        assert_eq!(at(told, "track").as_f64(), Some(f64::from(track.seq)));
    }
    assert!(
        channels
            .iter()
            .all(|s| at(s, "peakDb").as_f64().unwrap() < 6.0)
    );
    assert!(
        channels
            .iter()
            .filter_map(|s| at(s, "integratedLufs").as_f64())
            .any(|level| level > -40.0),
        "one is heard"
    );

    let taken = run("import", r#"{"path":"mix.wav"}"#);
    assert_eq!(text(&taken, "result.kind"), "import");
    assert_eq!(at(&taken, "result.result.frames").as_f64(), Some(96_000.0));
    assert_eq!(text(&taken, "result.result.sample").len(), 64);

    let inspected = c.ask(r#"{"id":3,"method":"doc.inspect","params":{"path":"songs.0.name"}}"#);
    assert_eq!(at(&inspected, "result.revision").as_f64(), Some(0.0));
    let refused = c.ask(r#"{"id":4,"method":"import","params":{"path":"../mix.wav"}}"#);
    assert_eq!(text(&refused, "error.path"), "path");
    assert!(c.close().1);
    std::fs::remove_dir_all(dir).unwrap();
}
