//! What a job does, checked whole when it is asked for.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::ops::Range;

use confu_json::Value;
use confu_song::{Cue, PADS, PatternId, Project, SongId};

use crate::envelope::Params;
use crate::jobs::object;
use crate::{Code, Error};

/// The longest stretch a render or an analysis covers, in seconds; also the
/// longest tail of an export.
const MAX_SECONDS: f64 = 600.0;
/// The longest song an export takes, its tail included, in seconds.
const MAX_EXPORT: f64 = 3600.0;
/// The tail an export has unless it is asked for another, in seconds: time
/// for echoes and rooms to fade.
pub const TAIL: f64 = 4.0;

/// What a job does. Its paths are relative: the host resolves them inside
/// the root it granted.
#[derive(Clone, Debug, PartialEq)]
pub enum Task {
    /// Renders some seconds of a song to a WAV file.
    Render(Render, File),
    /// Renders a song from its first row to its end, with a tail, to a WAV
    /// file.
    Export(Render, File),
    /// Renders some seconds of a song and measures them.
    Analyze(Analysis),
    /// Reads the WAV file at this path as a recording, and says where to cut
    /// it if asked how.
    Import(String, Option<Cut>),
}

/// How an import finds where to cut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cut {
    /// At its hits: from 0, only the strongest, to 1, all.
    Hits(f64),
    /// In this many equal parts.
    Equal(u32),
}

/// A stretch of a song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Render {
    /// The song and the pattern it starts on.
    pub cue: Cue,
    /// How long it plays, in seconds.
    pub seconds: f64,
    /// How long it rings on once it has stopped, in seconds.
    pub tail: f64,
    /// Samples per second.
    pub sample_rate: u32,
}

impl Render {
    /// Play and release lengths on the output timeline.
    pub fn frame_counts(&self) -> (usize, usize) {
        let frames = |seconds| rounded_frames(seconds, f64::from(self.sample_rate));
        (frames(self.seconds), frames(self.tail))
    }
}

fn rounded_frames(seconds: f64, rate: f64) -> usize {
    let frames = seconds * rate;
    let whole = frames as usize;
    whole + usize::from(frames - whole as f64 >= 0.5)
}

/// A window of a render. Audio before it establishes the effect state.
#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    /// Timeline that supplies the window.
    pub render: Render,
    /// Half-open range of output frames to measure.
    pub window: Range<usize>,
}

impl Analysis {
    /// The source and window the caller can use to interpret the readings.
    pub fn fields(&self) -> Vec<(&'static str, Value)> {
        let cue = self.render.cue;
        let mode = if cue.song_mode {
            "arrangement"
        } else {
            "pattern"
        };
        let mut fields = alloc::vec![
            ("mode", Value::from(mode)),
            ("song", Value::from(f64::from(cue.song.0))),
            (
                "sampleRate",
                Value::from(f64::from(self.render.sample_rate))
            ),
            ("startFrame", Value::from(self.window.start as f64)),
            ("frames", Value::from(self.window.len() as f64)),
            ("playInFrames", Value::from(self.window.start as f64)),
            (
                "tailFrames",
                Value::from(self.render.frame_counts().1 as f64)
            ),
        ];
        if !cue.song_mode {
            fields.push(("pattern", Value::from(f64::from(cue.pattern.0))));
        }
        fields
    }
}

/// The WAV file a job writes.
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    /// Where it goes.
    pub path: String,
    /// 16 (dithered), 24 or 32 (float).
    pub bits: u16,
    /// Whether the song's stems go in a folder beside it.
    pub stems: bool,
}

impl Task {
    /// The task the protocol's `method` (`render`, `export`, `analyze` or
    /// `import`) asks for with `params`, on `project`.
    pub fn parse(
        method: &str,
        params: &[(String, Value)],
        project: &Project,
    ) -> Result<Self, Error> {
        let fields: &[&str] = match method {
            "render" => &["path", "song", "pattern", "seconds", "sampleRate", "bits"],
            "export" => &["path", "song", "tail", "sampleRate", "bits", "stems"],
            "analyze" => &[
                "song",
                "pattern",
                "seconds",
                "sampleRate",
                "mode",
                "startFrame",
                "frames",
                "tail",
            ],
            _ => &["path", "hits", "equal"],
        };
        let p = Params::new(params, fields)?;
        let path = || -> Result<String, Error> {
            let path = Params::need("path", p.string("path")?)?;
            relative_wav(path).map_err(|why| Error::params("path", why))?;
            Ok(path.to_string())
        };
        let task = match method {
            "render" => Self::Render(stretch(&p, project)?, file(&p, path()?)?),
            "export" => Self::Export(whole(&p, project, TAIL)?, file(&p, path()?)?),
            "analyze" => Self::Analyze(analysis(&p, project)?),
            _ => Self::Import(path()?, cut(&p)?),
        };
        Ok(task)
    }

    /// The kind `jobs.get` names.
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Render(..) => "mix",
            Self::Export(..) => "export",
            Self::Analyze(_) => "analyze",
            Self::Import(..) => "import",
        }
    }

    /// The path it writes, if it writes one.
    pub fn writes(&self) -> Option<&str> {
        match self {
            Self::Render(_, file) | Self::Export(_, file) => Some(&file.path),
            _ => None,
        }
    }

    /// Everything it was asked for, what was left out included.
    pub(crate) fn params(&self) -> Value {
        let (render, file, path) = match self {
            Self::Render(render, file) | Self::Export(render, file) => {
                (Some(render), Some(file), Some(&file.path))
            }
            Self::Analyze(analysis) => return object(analysis.fields()),
            Self::Import(path, _) => (None, None, Some(path)),
        };
        let mut fields = Vec::new();
        fields.extend(path.map(|p| ("path", Value::from(p.as_str()))));
        if let Some(r) = render {
            fields.push(("song", Value::from(f64::from(r.cue.song.0))));
            if !matches!(self, Self::Export(..)) {
                fields.push(("pattern", Value::from(f64::from(r.cue.pattern.0))));
            }
            fields.push(("seconds", Value::from(r.seconds)));
            if matches!(self, Self::Export(..)) {
                fields.push(("tail", Value::from(r.tail)));
            }
            fields.push(("sampleRate", Value::from(f64::from(r.sample_rate))));
        }
        if let Self::Import(_, Some(cut)) = self {
            fields.push(match *cut {
                Cut::Hits(amount) => ("hits", Value::from(amount)),
                Cut::Equal(parts) => ("equal", Value::from(f64::from(parts))),
            });
        }
        fields.extend(file.map(|f| ("bits", Value::from(f64::from(f.bits)))));
        fields.extend((file.filter(|f| f.stems)).map(|_| ("stems", Value::from(true))));
        object(fields)
    }
}

fn cut(p: &Params) -> Result<Option<Cut>, Error> {
    let hits = p.number("hits")?;
    let equal = p.integer("equal", PADS as u64)?;
    match (hits, equal) {
        (None, None) => Ok(None),
        (Some(amount), None) if (0.0..=1.0).contains(&amount) => Ok(Some(Cut::Hits(amount))),
        (Some(_), None) => Err(Error::new(Code::OutOfRange, "0 to 1").at("hits")),
        (None, Some(0)) => Err(Error::new(Code::OutOfRange, "1 or more").at("equal")),
        (None, Some(parts)) => Ok(Some(Cut::Equal(parts as u32))),
        (Some(_), Some(_)) => Err(Error::params("", "give `hits` or `equal`, not both")),
    }
}

fn song(p: &Params, project: &Project) -> Result<SongId, Error> {
    let song = match p.integer("song", u64::from(u32::MAX))? {
        Some(id) => SongId(id as u32),
        None => Cue::first(project).song,
    };
    match project.song(song) {
        Some(_) => Ok(song),
        None => Err(Error::new(Code::NotFound, format!("no song {}", song.0)).at("song")),
    }
}

fn sample_rate(p: &Params) -> Result<u32, Error> {
    let rate = p
        .integer("sampleRate", u64::from(u32::MAX))?
        .unwrap_or(48_000);
    if ![44_100, 48_000, 96_000].contains(&rate) {
        return Err(Error::new(Code::OutOfRange, "44100, 48000 or 96000").at("sampleRate"));
    }
    Ok(rate as u32)
}

fn file(p: &Params, path: String) -> Result<File, Error> {
    let bits = p.integer("bits", 64)?.unwrap_or(24);
    if ![16, 24, 32].contains(&bits) {
        return Err(Error::new(Code::OutOfRange, "16, 24 or 32").at("bits"));
    }
    let bits = bits as u16;
    let stems = p.flag("stems")?.unwrap_or(false);
    Ok(File { path, bits, stems })
}

/// `seconds` of a song from its `pattern`.
fn stretch(p: &Params, project: &Project) -> Result<Render, Error> {
    let song = song(p, project)?;
    let pattern = match p.integer("pattern", u64::from(u32::MAX))? {
        Some(id) => PatternId(id as u32),
        None => Cue::first(project).pattern,
    };
    if project.pattern(pattern).is_none() {
        return Err(Error::new(Code::NotFound, format!("no pattern {}", pattern.0)).at("pattern"));
    }
    let seconds = p.number("seconds")?.unwrap_or(8.0);
    if !(seconds > 0.0 && seconds <= MAX_SECONDS) {
        return Err(Error::new(
            Code::OutOfRange,
            format!("more than 0 and at most {MAX_SECONDS} seconds"),
        )
        .at("seconds"));
    }
    Ok(Render {
        cue: Cue {
            song,
            pattern,
            song_mode: false,
        },
        seconds,
        tail: 0.0,
        sample_rate: sample_rate(p)?,
    })
}

/// A song from its first row to its end, and its tail.
fn whole(p: &Params, project: &Project, default_tail: f64) -> Result<Render, Error> {
    let cue = Cue {
        song: song(p, project)?,
        ..Cue::arrangement(project)
    };
    let tail = p.number("tail")?.unwrap_or(default_tail);
    if !(0.0..=MAX_SECONDS).contains(&tail) {
        return Err(Error::new(Code::OutOfRange, format!("0 to {MAX_SECONDS} seconds")).at("tail"));
    }
    let seconds = cue.seconds(project);
    if seconds + tail > MAX_EXPORT {
        return Err(Error::new(
            Code::OutOfRange,
            format!("the song and its tail last more than {MAX_EXPORT} seconds"),
        )
        .at("song"));
    }
    Ok(Render {
        cue,
        seconds,
        tail,
        sample_rate: sample_rate(p)?,
    })
}

fn analysis(p: &Params, project: &Project) -> Result<Analysis, Error> {
    let mut render = match p.string("mode")? {
        None | Some("pattern") => {
            if p.get("tail").is_some() {
                return Err(Error::params(
                    "tail",
                    "only an arrangement has a release tail",
                ));
            }
            stretch(p, project)?
        }
        Some("arrangement") => {
            if p.get("pattern").is_some() {
                return Err(Error::params(
                    "pattern",
                    "the arrangement selects its own patterns",
                ));
            }
            whole(p, project, 0.0)?
        }
        _ => return Err(Error::params("mode", "pattern or arrangement")),
    };
    let rate = f64::from(render.sample_rate);
    let max = (rate * MAX_SECONDS) as usize;
    let (play, tail) = render.frame_counts();
    let available = if render.cue.song_mode {
        play + tail
    } else {
        max
    };
    let start = p.integer("startFrame", available as u64)?.unwrap_or(0) as usize;
    let exact = p.integer("frames", max as u64)?.map(|n| n as usize);
    let seconds = p.number("seconds")?;
    let length = match (exact, seconds, render.cue.song_mode) {
        (Some(_), Some(_), _) => return Err(Error::params("frames", "give frames or seconds")),
        (Some(frames), None, _) => frames,
        (None, Some(s), _) if s > 0.0 && s <= MAX_SECONDS => rounded_frames(s, rate),
        (None, Some(_), _) => {
            return Err(
                Error::new(Code::OutOfRange, "more than 0 and at most 600 seconds").at("seconds"),
            );
        }
        (None, None, true) => available - start,
        (None, None, false) => play,
    };
    if length == 0 || length > available - start {
        return Err(Error::new(
            Code::OutOfRange,
            "the window must contain frames and fit its timeline",
        )
        .at("frames"));
    }
    let end = start + length;
    if !render.cue.song_mode {
        render.seconds = end as f64 / rate;
    }
    Ok(Analysis {
        render,
        window: start..end,
    })
}

/// Checks a render path: relative, plain names joined by `/`, ending in
/// `.wav`. The host still resolves it against its root and refuses any
/// link that leads out.
fn relative_wav(path: &str) -> Result<(), &'static str> {
    if !path.ends_with(".wav") {
        return Err("a path ending in .wav");
    }
    let plain = |name: &str| {
        !name.is_empty()
            && name != "."
            && name != ".."
            && !name.contains(['\\', ':'])
            && !name.starts_with('.')
    };
    if path.starts_with('/') || !path.split('/').all(plain) {
        return Err("a path inside the root: names joined by `/`, none empty, hidden, `.` or `..`");
    }
    Ok(())
}
