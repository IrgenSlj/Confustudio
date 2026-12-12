//! `confu serve` and `confu mcp` as a client sees them: a child process
//! spoken to one line at a time.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use confu_json::Value;

struct Client {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Client {
    fn start(args: &[&str], folder: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_confu"))
            .args(args)
            .current_dir(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
        }
    }

    fn send(&mut self, line: &str) {
        let input = self.input.as_mut().unwrap();
        writeln!(input, "{line}").unwrap();
        input.flush().unwrap();
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0, "no reply");
        confu_json::parse(&line).unwrap()
    }

    fn ask(&mut self, line: &str) -> Value {
        self.send(line);
        self.read()
    }

    /// Closes the input; the lines still to come, and whether it exited 0.
    fn close(mut self) -> (Vec<Value>, bool) {
        drop(self.input.take());
        let rest = self
            .output
            .lines()
            .map(|l| confu_json::parse(&l.unwrap()).unwrap())
            .collect();
        (rest, self.child.wait().unwrap().success())
    }
}

/// An empty folder of the test's own.
fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("confu-stdio-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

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

fn at<'a>(value: &'a Value, path: &str) -> &'a Value {
    path.split('.').fold(value, |v, key| match v {
        Value::Array(items) => &items[key.parse::<usize>().unwrap()],
        _ => v
            .get(key)
            .unwrap_or_else(|| panic!("no `{path}` in {value}")),
    })
}

fn text(value: &Value, path: &str) -> String {
    at(value, path).as_str().unwrap().to_owned()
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
    assert_eq!(names, ["inspect", "find", "propose", "apply", "render"]);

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
    assert_eq!(left.len(), 2, "no partial files: {left:?}");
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
