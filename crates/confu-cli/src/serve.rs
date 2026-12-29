//! `confu serve` and `confu mcp`: the control protocol on standard input
//! and output over one project, one JSON line each way. The session owner
//! never waits for the client: threads read and write for it, and while too
//! many replies are on their way out it takes no further request, though it
//! still publishes the render worker's results.

use std::collections::VecDeque;
use std::hash::BuildHasher;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::time::{SystemTime, UNIX_EPOCH};

use confu_control::{Caller, Connection, MAX_REPLY, MAX_REQUEST, Scopes, Server, Work, mcp};
use confu_json::Value;
use confu_session::{Actor, Session};
use confu_song::Project;

use crate::jobs::{self, Host};
use crate::live;
use crate::media::Media;
use crate::song;

// Request and reply lines are individually capped by the protocol.
const PENDING_EVENTS: usize = 16;
/// Requests read and not yet run.
const PENDING_REQUESTS: usize = 16;
const PENDING_REPLIES: usize = 16;
const PENDING_REPLY_BYTES: usize = 2 * MAX_REPLY;

/// What the lines speak.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Wire {
    /// The control protocol (docs/CONTROL-PROTOCOL.md).
    Control,
    /// MCP, whose tools map onto the control protocol.
    Mcp,
}

struct Options {
    song: Option<PathBuf>,
    root: PathBuf,
    scopes: Scopes,
    write: bool,
    tools: mcp::Set,
    /// The built studio to serve, and the port: the song is the one open in
    /// its window.
    live: Option<(PathBuf, u16)>,
}

impl Options {
    fn parse(wire: Wire, args: &[String]) -> Result<Self, String> {
        let mut song = None;
        let mut root = None;
        let mut scopes = None;
        let mut write = false;
        let mut tools = mcp::Set::Plain;
        let mut live = None;
        let mut port = None;
        let mut it = args.iter();
        while let Some(flag) = it.next() {
            let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
            match flag.as_str() {
                "--song" => song = Some(PathBuf::from(value()?)),
                "--root" => root = Some(PathBuf::from(value()?)),
                "--grant" => scopes = Some(Scopes::parse(value()?)?),
                "--write" => write = true,
                "--live" if wire == Wire::Mcp => live = Some(PathBuf::from(value()?)),
                "--port" if wire == Wire::Mcp => {
                    let number = value()?.parse();
                    port = Some(number.map_err(|_| "--port: a number up to 65535")?);
                }
                "--tools" if wire == Wire::Mcp => {
                    tools = match value()?.as_str() {
                        "plain" => mcp::Set::Plain,
                        "full" => mcp::Set::Full,
                        other => return Err(format!("--tools {other}: `plain` or `full`")),
                    }
                }
                other => return Err(format!("unknown flag `{other}`")),
            }
        }
        if live.is_some() && song.is_some() {
            return Err("--live works on the song open in the window; name no --song".into());
        }
        if port.is_some() && live.is_none() {
            return Err("--port is where --live serves the studio".into());
        }
        if write && song.is_none() {
            return Err("--write saves the --song file; name one".into());
        }
        // The command line is the user's own hand; an agent reads until
        // the user grants more.
        let scopes = scopes.unwrap_or(match wire {
            Wire::Control => Scopes::ALL,
            Wire::Mcp => Scopes::READ,
        });
        let root = match (root, &song) {
            (Some(root), _) => root,
            (None, Some(song)) => song
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map_or_else(|| PathBuf::from("."), Path::to_path_buf),
            (None, None) => PathBuf::from("."),
        };
        let root = root
            .canonicalize()
            .map_err(|e| format!("--root {}: {e}", root.display()))?;
        if !root.is_dir() {
            return Err(format!("--root {}: not a folder", root.display()));
        }
        Ok(Self {
            song,
            root,
            scopes,
            write,
            tools,
            live: live.map(|site| (site, port.unwrap_or(live::PORT))),
        })
    }
}

enum Event {
    /// A line from the caller.
    Line(String),
    /// The caller closed its input.
    End,
    /// How far the running job has come.
    Progress(String, f64),
    /// The running job ended.
    Done(String, Result<jobs::Prepared, String>),
    /// A reply of so many bytes is out.
    Written(usize),
    /// Standard output stopped accepting replies.
    OutputFailed(String),
}

/// The job the worker has.
struct Running {
    id: String,
    cancel: Arc<AtomicBool>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// The replies on their way to standard output, counted until they are out.
struct Replies {
    out: Sender<String>,
    lines: usize,
    bytes: usize,
}

impl Replies {
    /// Whether another request may run, whatever the size of its reply.
    fn room(&self) -> bool {
        self.lines < PENDING_REPLIES && self.bytes + MAX_REPLY <= PENDING_REPLY_BYTES
    }

    fn send(&mut self, line: String) -> Result<(), String> {
        self.lines += 1;
        self.bytes += line.len();
        let stopped = |_| "the output writer stopped".to_owned();
        self.out.send(line).map_err(stopped)
    }

    fn written(&mut self, bytes: usize) {
        self.lines -= 1;
        self.bytes -= bytes;
    }
}

/// The song file that every change is saved to.
struct Saved<'a> {
    writer: song::Writer,
    path: &'a Path,
    media: &'a Media,
    /// The revision it holds.
    revision: u64,
}

/// The session's one owner: what answers a line and what ends a job.
struct Owner<'a> {
    wire: Wire,
    server: Server,
    adapter: mcp::Adapter<'a>,
    connection: Connection,
    saved: Option<Saved<'a>>,
    /// The jobs that MCP requests wait for. A cancelled request loses its
    /// ID: its running job still has to end before the slot is free.
    waiting: Vec<(String, Option<Value>)>,
}

impl Owner<'_> {
    /// Runs one request; its reply, if it has one now. A change is saved
    /// before the reply that confirms it.
    fn answer(&mut self, line: &str) -> Result<Option<String>, String> {
        let reply = match self.wire {
            Wire::Control => Some(self.server.handle(&mut self.connection, line, now_ms())),
            Wire::Mcp => {
                let caller = self.connection.caller();
                match (self.adapter).handle(&mut self.server, caller, line, now_ms()) {
                    mcp::Outcome::Reply(reply) => Some(reply),
                    mcp::Outcome::Silent => None,
                    mcp::Outcome::Wait { job, id } => {
                        self.waiting.push((job, Some(id)));
                        None
                    }
                    mcp::Outcome::Cancelled(request) => {
                        self.cancel(&request);
                        None
                    }
                }
            }
        };
        let revision = self.server.session().rev();
        if let Some(saved) = &mut self.saved
            && saved.revision != revision
        {
            let project = self.server.session().project();
            saved.writer.save(project, saved.media).map_err(|e| {
                let path = saved.path.display();
                format!("cannot confirm saving revision {revision} to {path}: {e}")
            })?;
            saved.revision = revision;
        }
        Ok(reply)
    }

    /// Cancels the job that `request` waits for.
    fn cancel(&mut self, request: &Value) {
        let waits = |(_, id): &(String, Option<Value>)| id.as_ref() == Some(request);
        let Some(at) = self.waiting.iter().position(waits) else {
            return;
        };
        let (job, id) = &mut self.waiting[at];
        let params = [("job".to_string(), Value::from(job.as_str()))];
        // A job the caller asked for is one it may cancel.
        let caller = self.connection.caller();
        let _ = (self.server).call(caller, "jobs.cancel", &params, now_ms());
        *id = None;
        if self.server.release_job_reply(job) {
            self.waiting.remove(at);
        }
    }

    /// Publishes the job `id`, which the worker ended; the reply that
    /// waited for it.
    fn done(&mut self, id: &str, outcome: Result<jobs::Prepared, String>) -> Option<String> {
        // This thread alone accepts cancellation and publishes completed jobs.
        let outcome = outcome.and_then(|ready| {
            if self.server.job_cancelled(id) {
                Err("cancelled".into())
            } else {
                ready.publish()
            }
        });
        self.server.finish_job(id, outcome, now_ms());
        let at = self.waiting.iter().position(|(job, _)| job == id)?;
        let (_, request) = self.waiting.remove(at);
        let reply = request.map(|request| mcp::finish(&self.server, id, &request));
        self.server.release_job_reply(id);
        reply
    }
}

/// Serves `wire` until the caller closes its input and every job it asked
/// for has ended.
pub fn run(wire: Wire, args: &[String]) -> Result<(), String> {
    let options = Options::parse(wire, args)?;
    let (writer, project, media) = match &options.song {
        Some(path) if options.write => {
            let (writer, project, media) = song::Writer::open(path)?;
            (Some(writer), project, media)
        }
        Some(path) => {
            let (project, media) = song::read(path)?;
            (None, project, media)
        }
        None => (None, Project::factory(), Media::default()),
    };
    let window = match &options.live {
        None => None,
        Some((site, port)) => Some(live::Window::open(site, *port)?),
    };
    if let Some(window) = &window {
        eprintln!("The studio is at {}", window.address());
    }
    let random = std::collections::hash_map::RandomState::new();
    let mut count = 0_u64;
    let mut unguessable = move || {
        count += 1;
        format!(
            "{:016x}{:016x}",
            random.hash_one((count, 0)),
            random.hash_one((count, 1))
        )
    };
    let session_id = format!("s-{}", unguessable());
    let ids = Box::new(move || format!("j-{}", unguessable()));
    let server = Server::new(Session::new(project), session_id, ids);
    let missing = |project: &Project| media.missing(project);
    let adapter = mcp::Adapter {
        persistence: match &writer {
            None if window.is_some() => mcp::Persistence::Window,
            None => mcp::Persistence::Memory,
            Some(w) if w.is_text() => mcp::Persistence::Text,
            Some(_) => mcp::Persistence::Song,
        },
        missing: Some(&missing),
        tools: options.tools,
        page: window.as_ref().map(|window| window as &dyn mcp::Page),
    };
    let caller = Caller {
        actor: Actor::Client(1),
        name: match wire {
            Wire::Control => "cli".into(),
            Wire::Mcp => "mcp".into(),
        },
        scopes: options.scopes,
    };
    let text = adapter.persistence == mcp::Persistence::Text;
    let saved = writer.map(|writer| Saved {
        writer,
        path: options.song.as_deref().expect("--write needs --song"),
        media: &media,
        revision: server.session().rev(),
    });
    let mut owner = Owner {
        wire,
        server,
        adapter,
        connection: Connection::new(caller),
        saved,
        waiting: Vec::new(),
    };

    let (events, inbox) = mpsc::sync_channel(PENDING_EVENTS);
    // The reader spends a permit on each request and gets it back when the
    // request runs, so `held` stays short.
    let (permits, spent) = mpsc::sync_channel(PENDING_REQUESTS);
    let mut held = VecDeque::<String>::new();
    let reader = events.clone();
    std::thread::spawn(move || read_lines(io::stdin().lock(), &permits, &reader));
    let (jobs, queue) = mpsc::sync_channel::<(Work, Arc<AtomicBool>)>(1);
    let host = Host {
        root: options.root.clone(),
        media: media.clone(),
        text,
    };
    let worker = events.clone();
    std::thread::spawn(move || work(&queue, &worker, &host));
    let (out, outgoing) = mpsc::channel();
    let output = std::thread::spawn(move || write_replies(&outgoing, &events));
    let mut replies = Replies {
        out,
        lines: 0,
        bytes: 0,
    };
    let mut running: Option<Running> = None;
    let mut ended = false;
    loop {
        if running.is_none()
            && let Some(work) = owner.server.next_job(now_ms())
        {
            let cancel = Arc::new(AtomicBool::new(false));
            running = Some(Running {
                id: work.id.clone(),
                cancel: cancel.clone(),
            });
            jobs.send((work, cancel))
                .map_err(|_| "the render worker stopped".to_string())?;
        }
        if replies.room()
            && let Some(line) = held.pop_front()
        {
            let _ = spent.try_recv();
            if let Some(reply) = owner.answer(&line)? {
                replies.send(reply)?;
            }
            if let Some(job) = &running
                && owner.server.job_cancelled(&job.id)
            {
                job.cancel.store(true, Ordering::Relaxed);
            }
            continue;
        }
        if ended && running.is_none() && held.is_empty() {
            // The writer drains what is left with nobody to tell.
            drop((replies, inbox));
            return output
                .join()
                .map_err(|_| "the output writer stopped".to_owned())?;
        }
        let Ok(event) = inbox.recv() else {
            return Err("the render worker stopped".into());
        };
        match event {
            Event::Line(line) => held.push_back(line),
            Event::End => ended = true,
            Event::Written(bytes) => replies.written(bytes),
            Event::OutputFailed(error) => return Err(error),
            Event::Progress(id, progress) => owner.server.job_progress(&id, progress, now_ms()),
            Event::Done(id, outcome) => {
                running = None;
                if let Some(reply) = owner.done(&id, outcome) {
                    replies.send(reply)?;
                }
            }
        }
    }
}

/// The host's time, in ms since 1970, which task timestamps show.
fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Sends each line of standard input, then `End`. A line longer than the
/// protocol allows is cut there, so the server refuses it by its size, and
/// one that is not UTF-8 becomes one the server refuses as not JSON. Each
/// waits for a permit first, and what the client sends meanwhile waits in
/// the pipe.
fn read_lines(mut input: impl BufRead, permits: &SyncSender<()>, events: &SyncSender<Event>) {
    let limit = MAX_REQUEST as u64 + 1;
    loop {
        let mut line = Vec::new();
        match Read::take(&mut input, limit).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if line.last() == Some(&b'\n') {
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
        } else if line.len() as u64 == limit {
            let mut rest = Vec::new();
            while let Ok(n) = Read::take(&mut input, limit).read_until(b'\n', &mut rest) {
                if n == 0 || rest.last() == Some(&b'\n') {
                    break;
                }
                rest.clear();
            }
        }
        if line.len() <= MAX_REQUEST && line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let line = String::from_utf8(line).unwrap_or_else(|_| "\u{fffd}".into());
        if permits.send(()).is_err() || events.send(Event::Line(line)).is_err() {
            return;
        }
    }
    let _ = events.send(Event::End);
}

/// Flushes replies in order, even while the owner dispatches more input.
fn write_replies(outgoing: &Receiver<String>, events: &SyncSender<Event>) -> Result<(), String> {
    let mut out = io::stdout().lock();
    for reply in outgoing {
        if let Err(e) = writeln!(out, "{reply}").and_then(|()| out.flush()) {
            let error = format!("cannot answer: {e}");
            let _ = events.send(Event::OutputFailed(error.clone()));
            return Err(error);
        }
        // Nobody listens once the owner only waits for the last replies.
        let _ = events.send(Event::Written(reply.len()));
    }
    Ok(())
}

/// Runs the jobs it is given, one at a time.
fn work(queue: &Receiver<(Work, Arc<AtomicBool>)>, events: &SyncSender<Event>, host: &Host) {
    for (job, cancel) in queue {
        let mut reported = 0.0;
        let progress = |done: f64| {
            if done - reported >= 0.01 {
                reported = done;
                let _ = events.try_send(Event::Progress(job.id.clone(), done));
            }
        };
        let outcome = jobs::run(&job, host, &cancel, progress);
        if events.send(Event::Done(job.id.clone(), outcome)).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_gets_the_plain_tools_unless_it_asks_for_all() {
        let set = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(ToString::to_string).collect();
            Options::parse(Wire::Mcp, &args).map(|options| options.tools)
        };
        assert_eq!(set(&[]), Ok(mcp::Set::Plain));
        assert_eq!(set(&["--tools", "plain"]), Ok(mcp::Set::Plain));
        assert_eq!(set(&["--tools", "full"]), Ok(mcp::Set::Full));
        let told = set(&["--tools", "small"]).unwrap_err();
        assert_eq!(told, "--tools small: `plain` or `full`");
    }

    #[test]
    fn proto_flow_limits_pending_reply_lines_and_bytes() {
        let (out, _writer) = mpsc::channel();
        let mut replies = Replies {
            out,
            lines: 0,
            bytes: 0,
        };
        for _ in 0..PENDING_REPLIES {
            assert!(replies.room());
            replies.send("x".into()).unwrap();
        }
        assert!(!replies.room(), "as many lines as may wait");
        replies.written(1);
        assert!(replies.room());
        replies.send("x".repeat(MAX_REPLY)).unwrap();
        for _ in 1..PENDING_REPLIES {
            replies.written(1);
        }
        assert!(replies.room(), "the longest reply still fits beside one");
        replies.send("x".into()).unwrap();
        assert!(!replies.room(), "beside more it might not");
        replies.written(MAX_REPLY);
        assert!(replies.room());
        assert!(replies.bytes == 1 && replies.lines == 1);
    }
}
