//! `confu mcp --live SITE`: the studio in the person's own browser window as
//! the project an agent works on. This serves the built site to this
//! computer alone, with a script (`live.js`) that answers for the page, and
//! asks it for the song, to take a change, and to play or stop.
//!
//! The window owns the song (`mcp::Page`). It gives out the journal it
//! keeps (`confu_session::journal`), so a change it took is read back there,
//! and so is a hand's that came in between, which then goes back in.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use confu_control::mcp::Page;
use confu_json::Value;
use confu_session::Session;
use confu_song::Project;

/// The port, always the same: a browser keeps a song by its address.
pub const PORT: u16 = 5317;
/// The page's answer to one question. The page gives up before.
const ANSWERS: Duration = Duration::from_secs(8);
/// How long a browser may take over its request.
const READS: Duration = Duration::from_secs(10);
const MAX_HEAD: u64 = 16 << 10;
/// The two newest segments of a journal, each a whole song and its edits.
const MAX_ANSWER: usize = 64 << 20;
/// Edits a hand may make while the window's answer is on its way.
const AFTER: usize = 64;

const SCRIPT: &str = include_str!("live.js");

/// What the page answered: the fields of its address, and its bytes.
type Answer = (HashMap<String, String>, Vec<u8>);

struct Site {
    root: PathBuf,
    port: u16,
    /// The page that connected last, by the number it got.
    page: Mutex<Option<(u64, TcpStream)>>,
    answers: Sender<Answer>,
}

/// The window the site is open in.
pub struct Window {
    site: Arc<Site>,
    answers: Receiver<Answer>,
    /// The number of the newest question.
    asked: RefCell<u64>,
    /// How far the journal had come at the last look, and the song then.
    seen: RefCell<Option<(String, Project)>>,
}

impl Window {
    /// Serves the site at `root` on `port`.
    pub fn open(root: &Path, port: u16) -> Result<Self, String> {
        let page = root.join("index.html");
        let built = std::fs::read_to_string(&page).is_ok_and(|text| text.contains("</body>"));
        if !built {
            let root = root.display();
            return Err(format!("--live {root}: not a built studio (index.html)"));
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .map_err(|e| format!("cannot serve on port {port}: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let (answers, answered) = mpsc::channel();
        let site = Arc::new(Site {
            root: root.to_path_buf(),
            port,
            page: Mutex::new(None),
            answers,
        });
        let served = site.clone();
        std::thread::spawn(move || {
            for (n, stream) in (1..).zip(listener.incoming()) {
                let (Ok(stream), site) = (stream, served.clone()) else {
                    continue;
                };
                // A browser that goes away in the middle is no fault of ours.
                std::thread::spawn(move || site.answer(n, &stream).unwrap_or_default());
            }
        });
        Ok(Self {
            site,
            answers: answered,
            asked: RefCell::new(0),
            seen: RefCell::new(None),
        })
    }

    /// The address to open.
    pub fn address(&self) -> String {
        format!("http://127.0.0.1:{}/", self.site.port)
    }

    /// Asks the page, and waits for what it says.
    fn ask(&self, what: &str, mut fields: Vec<(String, Value)>) -> Result<Answer, String> {
        let n = *self.asked.borrow() + 1;
        self.asked.replace(n);
        fields.push(("n".into(), Value::from(n as f64)));
        fields.push(("ask".into(), Value::from(what)));
        let line = format!("data: {}\n\n", Value::Object(fields));
        let sent = {
            let mut page = self.site.page();
            let sent = page.as_mut().map(|(_, to)| to.write_all(line.as_bytes()));
            matches!(sent, Some(Ok(())))
        };
        if !sent {
            return Err(format!(
                "No window has the song open. Ask the person to open {} in their browser, then try again.",
                self.address()
            ));
        }
        loop {
            let Ok((said, body)) = self.answers.recv_timeout(ANSWERS) else {
                return Err("The window did not answer. Ask the person to reload it.".into());
            };
            // An answer to an older question came too late to count.
            if said.get("n").and_then(|x| x.parse().ok()) != Some(n) {
                continue;
            }
            return match said.get("no") {
                None => Ok((said, body)),
                Some(no) => Err(self.refusal(no, said.get("why").map_or("", String::as_str))),
            };
        }
    }

    fn refusal(&self, no: &str, why: &str) -> String {
        match no {
            "hands" => "Nothing changed: the person is playing or moving controls right now. Try \
                        again in a moment."
                .into(),
            "changed" => AGAIN.into(),
            "silent" => format!(
                "A browser starts no sound before a first touch. Ask the person to press Play \
                 once at {}.",
                self.address()
            ),
            "elsewhere" => "The groovebox's keys are not on the screen. Ask the person to go to \
                            the GROOVER, or to press it themselves."
                .into(),
            "unsaid" => format!("The display stays as it is: {why}"),
            "unheard" => "The window did not follow. Ask the person to press it themselves.".into(),
            _ if why.is_empty() => "Nothing changed: the window did not take it.".into(),
            _ => format!("Nothing changed: the window did not take it. It says: {why}"),
        }
    }

    /// The session in the page's journal. Without one the page still has
    /// the song that a first visit opens.
    fn journal(&self, body: &[u8]) -> Result<Session, String> {
        let segments = unframed(body).ok_or("The window's answer broke off. Try again.")?;
        let project = |text: &str| Project::from_json(text);
        let found = Session::recover(&segments, project)
            .map_err(|e| format!("The window's song cannot be read here: {e}"))?;
        if let Some(found) = found {
            return Ok(found.session);
        }
        let path = self.site.root.join("trailer.json");
        crate::song::read(&path).map(|(project, _)| Session::new(project))
    }

    /// Has the page open `song`, if its journal is still `at` there. Returns
    /// the journal's session after.
    fn put(&self, at: &str, song: &Project) -> Result<(String, Session), String> {
        let fields = vec![
            ("at".into(), Value::from(at)),
            ("song".into(), Value::from(song.to_json())),
        ];
        let (said, body) = self.ask("take", fields)?;
        Ok((
            said.get("at").cloned().unwrap_or_default(),
            self.journal(&body)?,
        ))
    }
}

const AGAIN: &str = "Nothing changed: the person changed the song meanwhile, and theirs stays. \
                     Look at it again, then decide again.";

/// Goes back in `session` to where it holds `song`; whether it does.
fn back_to(session: &mut Session, song: &Project) -> bool {
    use confu_session::Actor;
    (0..AFTER).any(|_| session.project() == song || !matches!(session.undo(Actor::User), Ok(true)))
        && session.project() == song
}

impl Page for Window {
    fn song(&self) -> Result<Project, String> {
        let (said, body) = self.ask("song", Vec::new())?;
        let at = said.get("at").cloned().unwrap_or_default();
        let project = self.journal(&body)?.project().clone();
        self.seen.replace(Some((at, project.clone())));
        Ok(project)
    }

    fn take(&self, song: &Project) -> Result<(), String> {
        let (at, before) = self.seen.take().ok_or(AGAIN)?;
        let (at, mut session) = self.put(&at, song)?;
        if !back_to(&mut session, song) {
            return Err("The window has another song now. Look at it again.".into());
        }
        // The step under the change is the song it was made on, or that of a
        // hand that was quicker by a moment: then theirs goes back in.
        let under = matches!(session.undo(confu_session::Actor::User), Ok(true));
        if under && *session.project() != before {
            self.put(&at, session.project())?;
            return Err(AGAIN.into());
        }
        Ok(())
    }

    fn play(&self, on: bool) -> Result<bool, String> {
        let (said, _) = self.ask("play", vec![("on".into(), Value::Bool(on))])?;
        Ok(!said.contains_key("was"))
    }

    fn say(&self, text: &str, console: Option<&str>) -> Result<(), String> {
        let fields = vec![
            ("text".into(), Value::from(text)),
            ("console".into(), Value::from(console.unwrap_or_default())),
        ];
        self.ask("say", fields).map(|_| ())
    }
}

/// The parts of `bytes`, each after its length.
fn unframed(mut bytes: &[u8]) -> Option<Vec<&[u8]>> {
    let mut parts = Vec::new();
    while !bytes.is_empty() {
        let (length, rest) = bytes.split_first_chunk::<4>()?;
        let (part, rest) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        parts.push(part);
        bytes = rest;
    }
    Some(parts)
}

/// A request as far as this server reads it.
struct Request {
    post: bool,
    path: String,
    query: String,
    /// The headers, their names in small letters.
    headers: HashMap<String, String>,
}

impl Request {
    fn read(input: &mut impl BufRead) -> Option<Self> {
        let mut head = input.take(MAX_HEAD).lines();
        let first = head.next()?.ok()?;
        let mut words = first.split(' ');
        let (method, target) = (words.next()?, words.next()?);
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let mut headers = HashMap::new();
        loop {
            let line = head.next()?.ok()?;
            if line.is_empty() {
                break;
            }
            let (name, value) = line.split_once(':')?;
            headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
        }
        Some(Self {
            post: method == "POST",
            path: path.to_owned(),
            query: query.to_owned(),
            headers,
        })
    }

    /// Whether the site's own page asks: a page of another site reaches this
    /// computer too, by its number or by a name that points here.
    fn ours(&self, port: u16) -> bool {
        let is = |name: &str, value: &str| self.headers.get(name).is_none_or(|x| x == value);
        let host = format!("127.0.0.1:{port}");
        self.headers.get("host") == Some(&host)
            && is("origin", &format!("http://{host}"))
            && (!self.path.starts_with("/live/") || is("sec-fetch-site", "same-origin"))
    }
}

/// The fields of a query, decoded.
fn fields(query: &str) -> HashMap<String, String> {
    let decoded = |text: &str| {
        let mut bytes = Vec::new();
        let mut rest = text.bytes();
        while let Some(b) = rest.next() {
            bytes.push(match b {
                b'+' => b' ',
                b'%' => {
                    let mut digit = || (rest.next()? as char).to_digit(16);
                    match (digit(), digit()) {
                        (Some(high), Some(low)) => (high * 16 + low) as u8,
                        _ => b'?',
                    }
                }
                b => b,
            });
        }
        String::from_utf8_lossy(&bytes).into_owned()
    };
    (query.split('&').filter_map(|pair| pair.split_once('=')))
        .map(|(name, value)| (decoded(name), decoded(value)))
        .collect()
}

fn kind(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("wasm") => "application/wasm",
        Some("json") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    }
}

fn reply(mut to: &TcpStream, status: &str, kind: &str, body: &[u8]) -> io::Result<()> {
    write!(
        to,
        "HTTP/1.1 {status}\r\ncontent-type: {kind}\r\ncontent-length: {}\r\ncache-control: no-store\r\nconnection: close\r\n\r\n",
        body.len()
    )?;
    to.write_all(body)
}

impl Site {
    fn page(&self) -> std::sync::MutexGuard<'_, Option<(u64, TcpStream)>> {
        self.page.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Answers request number `n`, the only one on its connection.
    fn answer(&self, n: u64, stream: &TcpStream) -> io::Result<()> {
        stream.set_read_timeout(Some(READS))?;
        let mut input = BufReader::new(stream);
        let no = |status| reply(stream, status, "text/plain", status.as_bytes());
        let Some(request) = Request::read(&mut input) else {
            return no("400 Bad Request");
        };
        if !request.ours(self.port) {
            return no("403 Forbidden");
        }
        match (request.post, request.path.as_str()) {
            (false, "/live/events") => self.connect(n, stream),
            (true, "/live/answer") => {
                let length = request.headers.get("content-length");
                let length = length.map_or(Some(0), |x| x.parse::<usize>().ok());
                let Some(length) = length.filter(|&n| n <= MAX_ANSWER) else {
                    return no("413 Content Too Large");
                };
                let mut body = Vec::new();
                input.take(length as u64).read_to_end(&mut body)?;
                if body.len() == length {
                    // Nobody listens once the program ends.
                    let _ = self.answers.send((fields(&request.query), body));
                }
                no("200 OK")
            }
            (false, path) => match self.file(path) {
                Some((kind, bytes)) => reply(stream, "200 OK", kind, &bytes),
                None => no("404 Not Found"),
            },
            (true, _) => no("405 Method Not Allowed"),
        }
    }

    /// Makes the page at `stream` the window, until it goes or another
    /// comes.
    fn connect(&self, n: u64, mut stream: &TcpStream) -> io::Result<()> {
        stream.write_all(
            b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-store\r\n\r\nretry: 500\n\n",
        )?;
        *self.page() = Some((n, stream.try_clone()?));
        stream.set_read_timeout(None)?;
        // The page sends nothing more: this ends when it goes.
        let _ = stream.read(&mut [0]);
        let mut page = self.page();
        if page.as_ref().is_some_and(|(there, _)| *there == n) {
            *page = None;
        }
        Ok(())
    }

    /// The site's file at `path`, its page with the script in it.
    fn file(&self, path: &str) -> Option<(&'static str, Vec<u8>)> {
        let path = path.trim_start_matches('/');
        let path = Path::new(if path.is_empty() { "index.html" } else { path });
        let inside = |part| matches!(part, Component::Normal(_));
        if !path.components().all(inside) {
            return None;
        }
        let mut bytes = std::fs::read(self.root.join(path)).ok()?;
        if path == Path::new("index.html") {
            let script = format!("<script type=\"module\">\n{SCRIPT}</script>\n</body>");
            let page = String::from_utf8(bytes).ok()?;
            bytes = page.replacen("</body>", &script, 1).into_bytes();
        }
        Some((kind(path), bytes))
    }
}
