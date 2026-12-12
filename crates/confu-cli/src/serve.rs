//! `confu serve` and `confu mcp`: the control protocol on standard input
//! and output over one project, one JSON line each way. Lines are read on
//! their own thread and renders run on a worker, so requests are answered
//! while a job runs; the main thread owns the server and alone writes.

use std::fs::{self, OpenOptions};
use std::hash::BuildHasher;
use std::io::{self, BufRead, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{SystemTime, UNIX_EPOCH};

use confu_control::{Caller, Connection, JobState, MAX_REQUEST, Scopes, Server, Work, mcp};
use confu_engine::{DEFAULT_MAX_BLOCK, Engine, Patch};
use confu_json::Value;
use confu_media::wav::{Encoder, Encoding, Spec};
use confu_session::{Actor, Session};
use confu_song::Project;

/// What the lines speak.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Wire {
    /// The control protocol (docs/CONTROL-PROTOCOL.md).
    Control,
    /// MCP, whose tools map onto the control protocol.
    Mcp,
}

/// Frames rendered between checks for cancellation.
const CHUNK: usize = 4096;

struct Options {
    song: Option<PathBuf>,
    root: PathBuf,
    scopes: Scopes,
    write: bool,
}

impl Options {
    fn parse(wire: Wire, args: &[String]) -> Result<Self, String> {
        let mut song = None;
        let mut root = None;
        let mut scopes = None;
        let mut write = false;
        let mut it = args.iter();
        while let Some(flag) = it.next() {
            let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
            match flag.as_str() {
                "--song" => song = Some(PathBuf::from(value()?)),
                "--root" => root = Some(PathBuf::from(value()?)),
                "--grant" => scopes = Some(Scopes::parse(value()?)?),
                "--write" => write = true,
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
    Done(String, Result<Value, String>),
}

/// The job the worker has.
struct Running {
    id: String,
    cancel: Arc<AtomicBool>,
    path: PathBuf,
}

/// Serves `wire` until the caller closes its input and every job it asked
/// for has ended.
pub fn run(wire: Wire, args: &[String]) -> Result<(), String> {
    let options = Options::parse(wire, args)?;
    let project = match &options.song {
        Some(path) => {
            let text = fs::read_to_string(path)
                .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            confu_legacy::open(&text).map_err(|e| format!("{}: {e}", path.display()))?
        }
        None => Project::factory(),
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
    let caller = Caller {
        actor: Actor::Client(1),
        name: match wire {
            Wire::Control => "cli".into(),
            Wire::Mcp => "mcp".into(),
        },
        scopes: options.scopes,
    };
    let mut connection = Connection::new(caller.clone());

    let (events, inbox) = mpsc::channel();
    let reader = events.clone();
    std::thread::spawn(move || read_lines(&reader));
    let (jobs, queue) = mpsc::channel::<(Work, Arc<AtomicBool>)>();
    let root = options.root.clone();
    std::thread::spawn(move || work(&queue, &events, &root));

    let mut out = io::stdout().lock();
    let mut send = |line: &str| -> Result<(), String> {
        writeln!(out, "{line}")
            .and_then(|()| out.flush())
            .map_err(|e| format!("cannot answer: {e}"))
    };
    let mut saved = server.session().rev();
    let mut running: Option<Running> = None;
    let mut waiting: Vec<(String, Value)> = Vec::new();
    let mut ended = false;
    loop {
        if running.is_none()
            && let Some(work) = server.next_job(now_ms())
        {
            let cancel = Arc::new(AtomicBool::new(false));
            running = Some(Running {
                id: work.id.clone(),
                cancel: cancel.clone(),
                path: options.root.join(&work.path),
            });
            jobs.send((work, cancel))
                .map_err(|_| "the render worker stopped".to_string())?;
        }
        if ended && running.is_none() {
            return Ok(());
        }
        let Ok(event) = inbox.recv() else {
            return Err("the render worker stopped".into());
        };
        match event {
            Event::Line(line) => {
                let reply = match wire {
                    Wire::Control => Some(server.handle(&mut connection, &line, now_ms())),
                    Wire::Mcp => match mcp::handle(&mut server, &caller, &line, now_ms()) {
                        mcp::Outcome::Reply(reply) => Some(reply),
                        mcp::Outcome::Silent => None,
                        mcp::Outcome::Wait { job, id } => {
                            waiting.push((job, id));
                            None
                        }
                        mcp::Outcome::Cancelled(request) => {
                            if let Some(at) = waiting.iter().position(|(_, id)| *id == request) {
                                let (job, _) = waiting.remove(at);
                                let job = [("job".to_string(), Value::from(job.as_str()))];
                                // A job the caller asked for is one it may cancel.
                                let _ = server.call(&caller, "jobs.cancel", &job, now_ms());
                            }
                            None
                        }
                    },
                };
                // A change is saved before the reply that confirms it.
                if options.write && server.session().rev() != saved {
                    let path = options.song.as_deref().expect("--write needs --song");
                    save(path, &server.session().project().to_json()).map_err(|e| {
                        format!(
                            "cannot save {}: {e}; revision {} is not saved",
                            path.display(),
                            server.session().rev()
                        )
                    })?;
                    saved = server.session().rev();
                }
                if let Some(reply) = reply {
                    send(&reply)?;
                }
            }
            Event::End => ended = true,
            Event::Progress(id, progress) => server.job_progress(&id, progress, now_ms()),
            Event::Done(id, outcome) => {
                let job = running.take().filter(|r| r.id == id);
                let state = server.finish_job(&id, outcome, now_ms());
                // Cancelled after the worker finished: the file goes too.
                if let (Some(job), Some(JobState::Cancelled)) = (job, state) {
                    let _ = fs::remove_file(job.path);
                }
                while let Some(at) = waiting.iter().position(|(job, _)| *job == id) {
                    let (_, request) = waiting.remove(at);
                    send(&mcp::finish(&server, &id, &request))?;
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
fn read_lines(events: &Sender<Event>) {
    let mut input = io::stdin().lock();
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
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let line = String::from_utf8(line).unwrap_or_else(|_| "\u{fffd}".into());
        if events.send(Event::Line(line)).is_err() {
            return;
        }
    }
    let _ = events.send(Event::End);
}

/// Runs the jobs it is given, one at a time.
fn work(queue: &Receiver<(Work, Arc<AtomicBool>)>, events: &Sender<Event>, root: &Path) {
    for (job, cancel) in queue {
        let mut reported = 0.0;
        let progress = |done: f64| {
            if done - reported >= 0.01 {
                reported = done;
                let _ = events.send(Event::Progress(job.id.clone(), done));
            }
        };
        let outcome = render(&job, root, &cancel, progress);
        if events.send(Event::Done(job.id.clone(), outcome)).is_err() {
            return;
        }
    }
}

/// Renders a job's song to its WAV inside `root`. The file is written
/// beside its place and renamed in when whole, so no one reads half a
/// file and a failed or cancelled job leaves none.
fn render(
    job: &Work,
    root: &Path,
    cancel: &AtomicBool,
    progress: impl FnMut(f64),
) -> Result<Value, String> {
    let target = root.join(&job.path);
    let (Some(folder), Some(name)) = (target.parent(), target.file_name()) else {
        return Err("path: a file inside the root".into());
    };
    let folder = folder
        .canonicalize()
        .map_err(|_| format!("{}: no such folder in the root", job.path))?;
    if !folder.starts_with(root) {
        return Err(format!("{}: outside the root", job.path));
    }
    let target = folder.join(name);
    let partial = folder.join(format!(".{}.part", name.to_string_lossy()));
    let written = write_wav(job, &partial, cancel, progress).and_then(|peak| {
        fs::rename(&partial, &target).map_err(|e| e.to_string())?;
        Ok(peak)
    });
    let peak = match written {
        Ok(peak) => peak,
        Err(why) => {
            let _ = fs::remove_file(&partial);
            return Err(why);
        }
    };
    let bytes = fs::metadata(&target).map_or(0, |m| m.len());
    Ok(Value::Object(vec![
        ("path".into(), Value::from(job.path.as_str())),
        ("bytes".into(), Value::from(bytes as f64)),
        (
            "peakDb".into(),
            Value::from((20.0 * f64::from(peak.max(1e-10)).log10() * 10.0).round() / 10.0),
        ),
    ]))
}

/// Writes the job's WAV to `path`, which must not exist; returns its peak.
fn write_wav(
    job: &Work,
    path: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f64),
) -> Result<f32, String> {
    let r = &job.render;
    let patch = confu_song::compile(&job.project, r.cue).to_json();
    let patch = Patch::from_json(&patch, &confu_modules::MODULES)?;
    if patch
        .modules
        .iter()
        .any(|m| m.descriptor.id == "confu.sampler" && !m.data.is_empty())
    {
        return Err("this song plays samples, which the command line cannot load yet".into());
    }
    let encoding = match r.bits {
        16 => Encoding::Pcm16,
        24 => Encoding::Pcm24,
        _ => Encoding::Float32,
    };
    let mut encoder =
        Encoder::new(Spec::new(r.sample_rate, 2, encoding)).map_err(|e| e.to_string())?;
    let mut engine = Engine::with_patch(
        &confu_modules::MODULES,
        r.sample_rate as f32,
        DEFAULT_MAX_BLOCK,
        &patch,
    );
    engine.reset();
    engine.play();
    let io = |e: io::Error| e.to_string();
    // `create_new` never follows a link someone left at the name.
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io)?;
    file.write_all(&vec![0; encoder.header_len()]).map_err(io)?;
    let frames = (r.seconds * f64::from(r.sample_rate)).round() as usize;
    let (mut left, mut right) = (vec![0.0; CHUNK], vec![0.0; CHUNK]);
    let mut interleaved = Vec::with_capacity(2 * CHUNK);
    let mut bytes = Vec::new();
    let mut peak = 0.0_f32;
    let mut done = 0;
    while done < frames {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let n = CHUNK.min(frames - done);
        engine.process(&mut left[..n], &mut right[..n]);
        interleaved.clear();
        for (&l, &r) in left[..n].iter().zip(&right[..n]) {
            peak = peak.max(l.abs()).max(r.abs());
            interleaved.extend([l, r]);
        }
        bytes.clear();
        encoder.push(&interleaved, &mut bytes);
        file.write_all(&bytes).map_err(io)?;
        done += n;
        progress(done as f64 / frames as f64);
    }
    let (header, trailer) = encoder.finish(&[]).map_err(|e| e.to_string())?;
    file.write_all(&trailer).map_err(io)?;
    file.seek(SeekFrom::Start(0)).map_err(io)?;
    file.write_all(&header).map_err(io)?;
    file.sync_all().map_err(io)?;
    Ok(peak)
}

/// Replaces the song file whole: written beside it, then renamed over it.
fn save(path: &Path, json: &str) -> io::Result<()> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let partial = path.with_file_name(format!(".{name}.part"));
    let mut file = fs::File::create(&partial)?;
    file.write_all(json.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(&partial, path)
}
