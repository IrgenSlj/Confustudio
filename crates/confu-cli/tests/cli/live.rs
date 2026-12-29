//! `confu mcp --live`: the song in a person's window, here one that these
//! tests play, down to the moment a hand and a change arrive together.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use confu_json::Value;
use confu_session::{Actor, Session};
use confu_song::{Command as Edit, Project};

use crate::support::{Client, at, folder};

/// The program serving a small site, and the port it chose.
struct Served {
    client: Client,
    port: u16,
    site: PathBuf,
}

fn serve(name: &str) -> Served {
    let site = folder(name).join("site");
    std::fs::create_dir_all(&site).unwrap();
    std::fs::write(site.join("index.html"), "<body>studio</body>").unwrap();
    std::fs::write(site.join("trailer.json"), Project::trailer().to_json()).unwrap();
    std::fs::write(site.join("../secret.txt"), "secret").unwrap();
    let args = ["mcp", "--live", "site", "--port", "0"];
    let args = [&args[..], &["--grant", "read,edit", "--tools", "plain"]].concat();
    let (client, errors) = Client::capture_errors(&args, site.parent().unwrap());
    let mut line = String::new();
    BufReader::new(errors).read_line(&mut line).unwrap();
    let port = line.trim_end().trim_end_matches('/').rsplit_once(':');
    let port = port.unwrap().1.parse().unwrap();
    Served { client, port, site }
}

impl Served {
    /// Sends a request with these headers; what comes back.
    fn http(&self, first: &str, headers: &str, body: &[u8]) -> TcpStream {
        let mut to = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        // A question that never comes fails the test, and does not hang it.
        to.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let length = body.len();
        let head = format!("{first} HTTP/1.1\r\n{headers}Content-Length: {length}\r\n\r\n");
        to.write_all(&[head.as_bytes(), body].concat()).unwrap();
        to
    }

    fn get(&self, path: &str, headers: &str) -> String {
        let mut said = String::new();
        let mut from = self.http(&format!("GET {path}"), headers, &[]);
        from.read_to_string(&mut said).unwrap();
        said
    }

    fn host(&self) -> String {
        format!("Host: 127.0.0.1:{}\r\n", self.port)
    }

    fn call(&mut self, tool: &str, arguments: &str) {
        self.client.send(&format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"_meta":{{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}},"name":"{tool}","arguments":{arguments}}}}}"#
        ));
    }

    /// What the call answers, and whether it is a refusal.
    fn said(&mut self) -> (String, bool) {
        let reply = self.client.read();
        let text = at(&reply, "result.content.0.text").as_str().unwrap();
        let refused = at(&reply, "result").get("isError").is_some();
        (text.to_owned(), refused)
    }
}

/// The window: a session that keeps its journal, as the page's does.
struct Window {
    session: Session,
    journal: Vec<u8>,
    events: BufReader<TcpStream>,
}

impl Window {
    fn open(to: &Served) -> Self {
        let mut session = Session::new(Project::trailer());
        let mut events = BufReader::new(to.http("GET /live/events", &to.host(), &[]));
        let mut line = String::new();
        while line.trim() != "retry: 500" {
            line.clear();
            events.read_line(&mut line).unwrap();
        }
        Self {
            journal: session.checkpoint(),
            session,
            events,
        }
    }

    /// The program's next question.
    fn asked(&mut self) -> Value {
        loop {
            let mut line = String::new();
            assert!(self.events.read_line(&mut line).unwrap() > 0, "it hung up");
            if let Some(data) = line.strip_prefix("data: ") {
                return confu_json::parse(data).unwrap();
            }
        }
    }

    fn apply(&mut self, edit: Edit) {
        self.session.apply(Actor::User, None, edit, 0.0).unwrap();
        self.journal.extend(self.session.journal());
    }

    fn at(&self) -> String {
        format!("1.{}", self.journal.len())
    }

    /// Answers `question` with how far the song has come, or with `no`.
    fn answer(&self, to: &Served, question: &Value, no: Option<&str>) {
        let n = at(question, "n").as_f64().unwrap();
        let said = no.map_or_else(|| format!("at={}", self.at()), |no| format!("no={no}"));
        let length = (self.journal.len() as u32).to_le_bytes();
        let body = [&length[..], &self.journal].concat();
        let first = format!("POST /live/answer?n={n}&{said}");
        let mut done = String::new();
        let mut from = to.http(&first, &to.host(), &body);
        from.read_to_string(&mut done).unwrap();
        assert!(done.starts_with("HTTP/1.1 200"), "{done}");
    }

    /// Opens the song that `question` brings, as a file is.
    fn take(&mut self, question: &Value) {
        assert_eq!(at(question, "ask").as_str(), Some("take"), "{question}");
        assert_eq!(at(question, "at").as_str(), Some(&*self.at()));
        let song = Project::from_json(at(question, "song").as_str().unwrap()).unwrap();
        self.apply(Edit::RestoreProject(Box::new(song)));
    }

    fn tempo(&mut self, bpm: f32) {
        let song = self.session.project().songs()[0].id.0;
        let edit = format!(r#"{{"type":"setTempo","song":{song},"tempo":{bpm}}}"#);
        let edit = Edit::from_value(&confu_json::parse(&edit).unwrap()).unwrap();
        self.apply(edit);
    }
}

const KICK: &str = r#"{"pattern":"Groove","changes":[{"track":"Kick","do":"set","steps":"1 9"}]}"#;

#[test]
fn live_takes_a_change_and_the_hands_stay() {
    let mut served = serve("live-takes");
    let mut window = Window::open(&served);
    window.tempo(97.0);
    served.call("hits", KICK);
    let question = window.asked();
    assert_eq!(at(&question, "ask").as_str(), Some("song"));
    window.answer(&served, &question, None);
    let question = window.asked();
    window.take(&question);
    // A hand right after it is the person's next edit, and no conflict.
    let taken = window.session.project().clone();
    window.tempo(98.0);
    window.answer(&served, &question, None);
    let (said, refused) = served.said();
    assert!(!refused && said.contains("1 9"), "{said}");
    assert!(taken != Project::trailer());

    served.call("look", "{}");
    let question = window.asked();
    window.answer(&served, &question, None);
    assert!(served.said().0.contains("98"));
    assert!(served.client.close().1);
}

#[test]
fn live_puts_back_a_hand_that_was_quicker_by_a_moment() {
    let mut served = serve("live-moment");
    let mut window = Window::open(&served);
    served.call("hits", KICK);
    let question = window.asked();
    window.answer(&served, &question, None);
    // The page looked, found the song as it was, and then a hand moved.
    let question = window.asked();
    let late = at(&question, "song").as_str().unwrap().to_owned();
    window.tempo(97.0);
    let hand = window.session.project().clone();
    let song = Project::from_json(&late).unwrap();
    window.apply(Edit::RestoreProject(Box::new(song)));
    window.answer(&served, &question, None);
    let question = window.asked();
    window.take(&question);
    window.answer(&served, &question, None);
    let (said, refused) = served.said();
    assert!(refused && said.contains("theirs stays"), "{said}");
    assert!(*window.session.project() == hand);
}

#[test]
fn live_says_what_the_window_would_not_do() {
    let mut served = serve("live-refuses");
    served.call("look", "{}");
    let (said, refused) = served.said();
    let address = format!("http://127.0.0.1:{}/", served.port);
    assert!(refused && said.contains(&address), "{said}");

    let mut window = Window::open(&served);
    for (no, words) in [
        ("hands", "right now"),
        ("changed", "theirs stays"),
        ("refused&why=Not+here%2E", "It says: Not here."),
    ] {
        served.call("hits", KICK);
        let question = window.asked();
        window.answer(&served, &question, None);
        let question = window.asked();
        window.answer(&served, &question, Some(no));
        let (said, refused) = served.said();
        assert!(refused && said.contains(words), "{no}: {said}");
    }
}

#[test]
fn live_serves_its_own_page_and_no_other_site() {
    let served = serve("live-guard");
    let host = served.host();
    let page = served.get("/", &host);
    assert!(page.contains("studio<script type=\"module\">"), "{page}");
    assert!(page.contains("EventSource"));
    for path in ["/../secret.txt", "/%2e%2e/secret.txt", "//etc/hosts", "/no"] {
        let said = served.get(path, &host);
        assert!(said.starts_with("HTTP/1.1 404"), "{path}: {said}");
    }
    let port = served.port;
    for (path, headers) in [
        // A name of theirs that points at this computer.
        ("/", format!("Host: evil.example:{port}\r\n")),
        ("/", String::new()),
        (
            "/live/events",
            format!("{host}Origin: http://evil.example\r\n"),
        ),
        (
            "/live/events",
            format!("{host}Sec-Fetch-Site: cross-site\r\n"),
        ),
        ("/live/events", format!("{host}Origin: null\r\n")),
    ] {
        let said = served.get(path, &headers);
        assert!(said.starts_with("HTTP/1.1 403"), "{path} {headers}: {said}");
    }
    assert!(served.site.is_dir());
}

#[test]
fn live_needs_a_built_site_and_takes_no_song_file() {
    let dir = folder("live-options");
    let refused = |args: &[&str]| {
        let run = Command::new(env!("CARGO_BIN_EXE_confu"))
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(!run.status.success());
        String::from_utf8(run.stderr).unwrap()
    };
    assert!(refused(&["mcp", "--live", "."]).contains("not a built studio"));
    let both = refused(&["mcp", "--live", ".", "--song", "a.confu"]);
    assert!(both.contains("name no --song"), "{both}");
    assert!(refused(&["mcp", "--port", "80"]).contains("--live"));
    assert!(refused(&["serve", "--live", "."]).contains("unknown flag"));
}
