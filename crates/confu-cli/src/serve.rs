//! `confu serve` and `confu mcp`: the control protocol on standard input
//! and output over one project, one JSON line each way. Bounded queues
//! keep input and output off the session owner, which orders replies
//! and publishes the render worker's results.

use std::hash::BuildHasher;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::time::{SystemTime, UNIX_EPOCH};

use confu_control::{Caller, Connection, MAX_REPLY, MAX_REQUEST, Scopes, Server, Work, mcp};
use confu_json::Value;
use confu_session::{Actor, Session};
use confu_song::Project;

use crate::jobs::{self, Host};
use crate::media::Media;
use crate::song;

// Request and reply lines are individually capped by the protocol.
const PENDING_EVENTS: usize = 16;
const PENDING_REPLIES: usize = 16;
const PENDING_REPLY_BYTES: usize = 2 * MAX_REPLY;
const REPLIES_FULL: &str = "too many queued replies; read stdout before sending more requests";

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
    profile: mcp::Profile,
}

impl Options {
    fn parse(wire: Wire, args: &[String]) -> Result<Self, String> {
        let mut song = None;
        let mut root = None;
        let mut scopes = None;
        let mut write = false;
        let mut profile = mcp::Profile::default();
        let mut it = args.iter();
        while let Some(flag) = it.next() {
            let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
            match flag.as_str() {
                "--song" => song = Some(PathBuf::from(value()?)),
                "--root" => root = Some(PathBuf::from(value()?)),
                "--grant" => scopes = Some(Scopes::parse(value()?)?),
                "--write" => write = true,
                "--profile" if wire == Wire::Mcp => {
                    profile = match value()?.as_str() {
                        "compact" => mcp::Profile::Compact,
                        "guided" => mcp::Profile::Guided,
                        _ => return Err("--profile needs compact or guided".into()),
                    }
                }
                other => return Err(format!("unknown flag `{other}`")),
            }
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
            profile,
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

struct Reply {
    line: String,
    pending: Arc<AtomicUsize>,
}

impl Drop for Reply {
    fn drop(&mut self) {
        self.pending.fetch_sub(self.line.len(), Ordering::Relaxed);
    }
}

fn queue_reply(
    out: &SyncSender<Reply>,
    pending: &Arc<AtomicUsize>,
    line: String,
) -> Result<(), String> {
    pending
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |bytes| {
            bytes
                .checked_add(line.len())
                .filter(|sum| *sum <= PENDING_REPLY_BYTES)
        })
        .map_err(|_| REPLIES_FULL.to_owned())?;
    let reply = Reply {
        line,
        pending: Arc::clone(pending),
    };
    out.try_send(reply).map_err(|e| match e {
        TrySendError::Full(_) => REPLIES_FULL.to_owned(),
        TrySendError::Disconnected(_) => "the output writer stopped".to_owned(),
    })
}

/// Serves `wire` until the caller closes its input and every job it asked
/// for has ended.
pub fn run(wire: Wire, args: &[String]) -> Result<(), String> {
    let options = Options::parse(wire, args)?;
    let (mut writer, project, media) = match &options.song {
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
    let mut server = Server::new(Session::new(project), session_id, ids);
    let missing = |project: &Project| media.missing(project);
    let adapter = mcp::Adapter {
        profile: options.profile,
        persistence: match &writer {
            None => mcp::Persistence::Memory,
            Some(w) if w.is_text() => mcp::Persistence::Text,
            Some(_) => mcp::Persistence::Song,
        },
        missing: Some(&missing),
    };
    let caller = Caller {
        actor: Actor::Client(1),
        name: match wire {
            Wire::Control => "cli".into(),
            Wire::Mcp => "mcp".into(),
        },
        scopes: options.scopes,
    };
    let mut connection = Connection::new(caller.clone());

    let (events, inbox) = mpsc::sync_channel(PENDING_EVENTS);
    let reader = events.clone();
    std::thread::spawn(move || read_lines(io::stdin().lock(), &reader));
    let (jobs, queue) = mpsc::sync_channel::<(Work, Arc<AtomicBool>)>(1);
    let host = Host {
        root: options.root.clone(),
        media: media.clone(),
        text: adapter.persistence == mcp::Persistence::Text,
    };
    let worker = events.clone();
    std::thread::spawn(move || work(&queue, &worker, &host));
    let (replies, outgoing) = mpsc::sync_channel(PENDING_REPLIES);
    let output = std::thread::spawn(move || write_replies(&outgoing, &events));
    let pending = Arc::new(AtomicUsize::new(0));
    let send = |line| queue_reply(&replies, &pending, line);
    let mut saved = server.session().rev();
    let mut running: Option<Running> = None;
    // A cancelled request loses its wire ID. Its running job still needs
    // to finish before the slot can be released.
    let mut waiting: Vec<(String, Option<Value>)> = Vec::new();
    let mut ended = false;
    loop {
        if running.is_none()
            && let Some(work) = server.next_job(now_ms())
        {
            let cancel = Arc::new(AtomicBool::new(false));
            running = Some(Running {
                id: work.id.clone(),
                cancel: cancel.clone(),
            });
            jobs.send((work, cancel))
                .map_err(|_| "the render worker stopped".to_string())?;
        }
        if ended && running.is_none() {
            drop(replies);
            return output
                .join()
                .map_err(|_| "the output writer stopped".to_owned())?;
        }
        let Ok(event) = inbox.recv() else {
            return Err("the render worker stopped".into());
        };
        match event {
            Event::Line(line) => {
                let reply = match wire {
                    Wire::Control => Some(server.handle(&mut connection, &line, now_ms())),
                    Wire::Mcp => match adapter.handle(&mut server, &caller, &line, now_ms()) {
                        mcp::Outcome::Reply(reply) => Some(reply),
                        mcp::Outcome::Silent => None,
                        mcp::Outcome::Wait { job, id } => {
                            waiting.push((job, Some(id)));
                            None
                        }
                        mcp::Outcome::Cancelled(request) => {
                            if let Some(at) = waiting
                                .iter()
                                .position(|(_, id)| id.as_ref() == Some(&request))
                            {
                                let (job, id) = &mut waiting[at];
                                let params = [("job".to_string(), Value::from(job.as_str()))];
                                // A job the caller asked for is one it may cancel.
                                let _ = server.call(&caller, "jobs.cancel", &params, now_ms());
                                *id = None;
                                if server.release_job_reply(job) {
                                    waiting.remove(at);
                                }
                            }
                            None
                        }
                    },
                };
                // A change is saved before the reply that confirms it.
                if let Some(writer) = &mut writer
                    && server.session().rev() != saved
                {
                    let path = options.song.as_deref().expect("--write needs --song");
                    writer
                        .save(server.session().project(), &media)
                        .map_err(|e| {
                            format!(
                                "cannot confirm saving revision {} to {}: {e}",
                                server.session().rev(),
                                path.display(),
                            )
                        })?;
                    saved = server.session().rev();
                }
                if let Some(reply) = reply {
                    send(reply)?;
                }
            }
            Event::End => ended = true,
            Event::OutputFailed(error) => return Err(error),
            Event::Progress(id, progress) => server.job_progress(&id, progress, now_ms()),
            Event::Done(id, outcome) => {
                running = None;
                // This thread alone accepts cancellation and publishes completed jobs.
                let outcome = outcome.and_then(|ready| {
                    if server.job_cancelled(&id) {
                        Err("cancelled".into())
                    } else {
                        ready.publish()
                    }
                });
                server.finish_job(&id, outcome, now_ms());
                if let Some(at) = waiting.iter().position(|(job, _)| *job == id) {
                    let (_, request) = waiting.remove(at);
                    if let Some(request) = request {
                        send(mcp::finish(&server, &id, &request))?;
                    }
                    server.release_job_reply(&id);
                }
            }
        }
        if let Some(job) = &running
            && server.job_cancelled(&job.id)
        {
            job.cancel.store(true, Ordering::Relaxed);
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
/// one that is not UTF-8 becomes one the server refuses as not JSON.
fn read_lines(mut input: impl BufRead, events: &SyncSender<Event>) {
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
        if events.send(Event::Line(line)).is_err() {
            return;
        }
    }
    let _ = events.send(Event::End);
}

/// Flushes replies in order, even while the owner dispatches more input.
fn write_replies(outgoing: &Receiver<Reply>, events: &SyncSender<Event>) -> Result<(), String> {
    let mut out = io::stdout().lock();
    for reply in outgoing {
        if let Err(e) = writeln!(out, "{}", reply.line).and_then(|()| out.flush()) {
            let error = format!("cannot answer: {e}");
            let _ = events.try_send(Event::OutputFailed(error.clone()));
            return Err(error);
        }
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
    fn proto_flow_limits_pending_reply_lines_and_bytes() {
        let (out, inbox) = mpsc::sync_channel(PENDING_REPLIES);
        let pending = Arc::new(AtomicUsize::new(0));
        for _ in 0..2 {
            queue_reply(&out, &pending, "x".repeat(MAX_REPLY)).unwrap();
        }
        let first = inbox.recv().unwrap();
        assert!(
            queue_reply(&out, &pending, "next".into()).is_err(),
            "the writer is still holding it"
        );
        drop(first);
        queue_reply(&out, &pending, "next".into()).unwrap();
        for _ in inbox.try_iter() {}
        assert_eq!(pending.load(Ordering::Relaxed), 0);

        for _ in 0..PENDING_REPLIES {
            queue_reply(&out, &pending, "x".into()).unwrap();
        }
        assert!(queue_reply(&out, &pending, "overflow".into()).is_err());
        assert_eq!(pending.load(Ordering::Relaxed), PENDING_REPLIES);
    }
}
