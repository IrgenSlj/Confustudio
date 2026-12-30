//! The jobs of `confu serve` and `confu mcp`: renders, exports, analyses
//! and imports, each inside the granted root. A job looks at `cancel`
//! between two stretches of work far shorter than 100 ms (E3).

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use confu_assets::{Sample, cuts};
use confu_control::{Analysis, Cut, File, Render, Task, Work};
use confu_engine::Patch;
use confu_json::Value;
use confu_render::Mixdown;
use confu_render::loudness::Meter;
use confu_song::{PADS, Project, SAMPLE_NAME, SampleRef};

use crate::media::Media;
use crate::parts::{Parts, Signal};
use crate::song;
use crate::wav_file::{Output, WavFile};

/// Frames rendered between two looks at `cancel`: 21 ms of music.
const CHUNK: usize = 1024;
/// How often `cancel` is looked at while something else works.
const LOOK: Duration = Duration::from_millis(20);

/// What a job may reach.
pub struct Host {
    /// The folder it reads and writes in.
    pub root: PathBuf,
    /// The recordings songs play.
    pub media: Media,
    /// Whether the song is saved where recordings are lost.
    pub text: bool,
}

/// A finished worker result. Only the owner may publish its files.
pub struct Prepared {
    result: Value,
    output: Option<Output>,
}

impl Prepared {
    pub fn publish(self) -> Result<Value, String> {
        if let Some(output) = self.output {
            output.publish()?;
        }
        Ok(self.result)
    }
}

/// Prepares the result without touching the destination.
pub fn run(
    job: &Work,
    host: &Host,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f64),
) -> Result<Prepared, String> {
    let mut go_on = |done: f64| {
        progress(done);
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".to_string());
        }
        Ok(())
    };
    let mut output = None;
    let made = match &job.task {
        Task::Render(render, file) | Task::Export(render, file) => {
            let files = Output::new(inside(&host.root, &file.path)?, file.stems)?;
            let made = write(job, render, file, &host.media, &files, &mut go_on)?;
            output = Some(files);
            made
        }
        Task::Analyze(render) => analyze(job, render, &host.media, &mut go_on)?,
        Task::Import(path, cut) => import(path, *cut, host, &mut go_on)?,
    };
    let field = |(name, value): (&str, Value)| (name.to_string(), value);
    Ok(Prepared {
        result: Value::Object(made.into_iter().map(field).collect()),
        output,
    })
}

/// Exports `project`, whose recordings are in `media`, to `out` as the protocol's `export` does with
/// `params`; what it made, as JSON.
pub fn export(
    project: Project,
    media: Media,
    out: &str,
    params: &[(String, Value)],
) -> Result<Value, String> {
    let out = Path::new(out);
    let name = out.file_name().ok_or("--out names a file")?;
    let folder = out.parent().filter(|p| !p.as_os_str().is_empty());
    let root = folder
        .unwrap_or(Path::new("."))
        .canonicalize()
        .map_err(|e| format!("{}: {e}", out.display()))?;
    let mut asked = vec![("path".to_string(), Value::from(&*name.to_string_lossy()))];
    asked.extend_from_slice(params);
    let task = Task::parse("export", &asked, &project).map_err(|e| e.to_string())?;
    let work = Work {
        id: String::new(),
        revision: 0,
        project,
        task,
    };
    let text = false;
    let host = Host { root, media, text };
    run(&work, &host, &AtomicBool::new(false), |_| {})?.publish()
}

type Made = Vec<(&'static str, Value)>;

/// Called with how far a job is; an error stops it.
type GoOn<'a> = &'a mut dyn FnMut(f64) -> Result<(), String>;

/// `path`, whose folder must be there and inside `root`.
fn inside(root: &Path, path: &str) -> Result<PathBuf, String> {
    let target = root.join(path);
    let (Some(folder), Some(name)) = (target.parent(), target.file_name()) else {
        return Err("path: a file inside the root".into());
    };
    let folder = folder
        .canonicalize()
        .map_err(|_| format!("{path}: no such folder in the root"))?;
    if !folder.starts_with(root) {
        return Err(format!("{path}: outside the root"));
    }
    Ok(folder.join(name))
}

/// Why the file `path` is not read.
pub fn too_long(path: &str) -> String {
    let most = confu_assets::MAX_WAV_BYTES >> 20;
    format!("{path}: longer than {most} MB")
}

/// What `work` gives, which may take long and cannot be stopped: it runs on
/// a thread of its own while `go_on` is asked, and once that says to stop,
/// what it gives is dropped.
fn apart<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
    go_on: &mut dyn FnMut() -> Result<(), String>,
) -> Result<T, String> {
    let (done, given) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = done.send(work());
    });
    loop {
        match given.recv_timeout(LOOK) {
            Ok(made) => return made,
            Err(RecvTimeoutError::Timeout) => go_on()?,
            Err(RecvTimeoutError::Disconnected) => return Err("the work broke off".into()),
        }
    }
}

/// The music of `render`, ready to run.
fn mixdown(
    job: &Work,
    render: &Render,
    media: &Media,
    go_on: GoOn,
) -> Result<(Mixdown, Option<Value>), String> {
    let patch = confu_song::compile(&job.project, render.cue).to_json();
    let patch = Patch::from_json(&patch, &confu_modules::MODULES)?;
    let (play, tail) = render.frame_counts();
    let (media, project) = (media.clone(), job.project.clone());
    let samples = apart(move || Ok(media.samples(&project)?), &mut || go_on(0.0))?;
    // Report what this job actually decoded, including damaged or missing files.
    let missing = Media::absent(&job.project, |key| {
        samples.iter().any(|(loaded, _)| loaded == key)
    });
    let warning = (!missing.is_empty()).then(|| {
        Value::Array(
            missing
                .into_iter()
                .map(|n| Value::from(f64::from(n)))
                .collect(),
        )
    });
    let mix = Mixdown::new(&patch, render.sample_rate, play, tail).playing(samples)?;
    Ok((mix, warning))
}

/// Writes the mix and any stems in one pass into the job's own directory.
fn write(
    job: &Work,
    render: &Render,
    file: &File,
    media: &Media,
    files: &Output,
    go_on: GoOn,
) -> Result<Made, String> {
    let (mut mix, missing) = mixdown(job, render, media, go_on)?;
    if file.stems {
        let listed = job.project.stems();
        let points: Vec<_> = (listed.iter())
            .map(|stem| stem.tap.point(&job.project).ok_or("a stem has no place"))
            .collect::<Result<_, _>>()?;
        mix = mix.listening(&points, CHUNK);
    }
    let path = files.mix();
    let (peak, meter, stems_made) = write_wavs(
        &mut mix,
        job,
        render.sample_rate,
        file.bits,
        &path,
        files.stems().as_deref(),
        go_on,
    )?;
    let bytes = fs::metadata(path).map_err(|e| e.to_string())?.len();
    let mut made = vec![
        ("path", Value::from(file.path.as_str())),
        ("bytes", Value::from(bytes as f64)),
        ("frames", Value::from(mix.frames() as f64)),
        ("peakDb", decibels(peak)),
        ("truePeakDb", tenths(meter.true_peak())),
        ("integratedLufs", tenths(meter.integrated())),
        ("rangeLu", tenths(meter.range())),
    ];
    made.extend(missing.map(|ids| ("missingRecordings", ids)));
    if file.stems {
        let beside = file.path.trim_end_matches(".wav");
        let stem = |(name, peak): (String, f32)| {
            let path = format!("{beside} stems/{name}.wav");
            let fields = [("path", Value::from(path)), ("peakDb", decibels(peak))];
            Value::Object(fields.map(|(k, v)| (k.to_string(), v)).into())
        };
        let list = stems_made.into_iter().map(stem).collect();
        made.push(("stems", Value::Array(list)));
    }
    Ok(made)
}

/// The mix's peak and loudness, and the name and peak of each stem.
type Written = (f32, Box<Meter>, Vec<(String, f32)>);

/// Writes `mix` to `path` and the song's stems, which it listens to, into
/// the folder `stems`; neither may exist. A stem that never sounds gets no
/// file.
fn write_wavs(
    mix: &mut Mixdown,
    job: &Work,
    sample_rate: u32,
    bits: u16,
    path: &Path,
    stems: Option<&Path>,
    go_on: GoOn,
) -> Result<Written, String> {
    let frames = mix.frames();
    let mut whole = WavFile::create(path, frames, sample_rate, bits, None)?;
    let mut meter = Box::new(Meter::new(f64::from(sample_rate)));
    let mut parts = Vec::new();
    if let Some(folder) = stems {
        for stem in job.project.stems() {
            let path = folder.join(format!("{}.wav", stem.name));
            fs::create_dir_all(path.parent().unwrap_or(folder)).map_err(|e| e.to_string())?;
            // Float: a channel may be louder than a fixed-point file holds.
            let file = WavFile::create(&path, frames, sample_rate, 32, Some(0))?;
            parts.push((file, path, stem.name));
        }
    }
    let (mut left, mut right) = (vec![0.0; CHUNK], vec![0.0; CHUNK]);
    loop {
        go_on(mix.progress())?;
        let n = mix.next(&mut left, &mut right);
        if n == 0 {
            break;
        }
        whole.push(&left[..n], &right[..n])?;
        meter.process(&left[..n], &right[..n]);
        for (i, (file, ..)) in parts.iter_mut().enumerate() {
            let [left, right] = mix.stem(i).unwrap_or_default();
            file.push(left, right)?;
        }
    }
    let mut made = Vec::new();
    for (file, path, name) in parts {
        let peak = file.finish()?;
        if peak == 0.0 {
            fs::remove_file(&path).map_err(|e| e.to_string())?;
            // A group's folder goes with the last of its files.
            let _ = path.parent().map(fs::remove_dir);
            continue;
        }
        made.push((name, peak));
    }
    Ok((whole.finish()?, meter, made))
}

/// A peak in decibels, to a tenth.
fn decibels(peak: f32) -> Value {
    tenths(20.0 * f64::from(peak.max(1e-10)).log10())
}

/// Measures the music as a listener meets it, writing nothing.
fn analyze(job: &Work, analysis: &Analysis, media: &Media, go_on: GoOn) -> Result<Made, String> {
    let rate = f64::from(analysis.render.sample_rate);
    let mut parts = Parts::of(&job.project, rate);
    let (mix, missing) = mixdown(job, &analysis.render, media, go_on)?;
    let mut mix = mix.listening(&parts.points, CHUNK);
    let mut master = Signal::new(rate);
    let (mut left, mut right) = (vec![0.0; CHUNK], vec![0.0; CHUNK]);
    let window = &analysis.window;
    let mut done = 0;
    while done < window.end {
        go_on(done as f64 / window.end as f64)?;
        let count = (window.end - done).min(CHUNK);
        let n = mix.next(&mut left[..count], &mut right[..count]);
        if n == 0 {
            return Err("analysis window ran past the render".into());
        }
        parts.hear(&mix, window);
        master.hear(&left[..n], &right[..n], window);
        done += n;
    }
    let mut fields = analysis.fields();
    fields.extend(master.report());
    fields.extend(missing.map(|ids| ("missingRecordings", ids)));
    fields.extend([
        ("revision", Value::from(job.revision as f64)),
        ("tap", Value::from("master")),
        ("sources", parts.levels(&job.project)),
    ]);
    Ok(fields)
}

/// Reads a WAV as a recording: how a song names it, what it holds, and
/// where to cut it.
fn import(path: &str, cut: Option<Cut>, host: &Host, go_on: GoOn) -> Result<Made, String> {
    if host.text {
        return Err(song::NO_SOUND.into());
    }
    let root = &host.root;
    let target = inside(root, path)?;
    let target = target
        .canonicalize()
        .map_err(|_| format!("{path}: no such file"))?;
    if !target.starts_with(root) {
        return Err(format!("{path}: outside the root"));
    }
    let mut file = fs::File::open(&target).map_err(|e| format!("{path}: {e}"))?;
    let long = file.metadata().map_or(0, |m| m.len()) as usize;
    if long > confu_assets::MAX_WAV_BYTES {
        return Err(too_long(path));
    }
    let mut wav = Vec::with_capacity(long);
    loop {
        go_on(0.5 * wav.len() as f64 / long.max(1) as f64)?;
        let before = wav.len();
        let mut part = Read::take(&mut file, 1 << 20);
        part.read_to_end(&mut wav).map_err(|e| e.to_string())?;
        if wav.len() == before || wav.len() > confu_assets::MAX_WAV_BYTES {
            break;
        }
    }
    let media = host.media.clone();
    let work = move || {
        let pcm = confu_media::recording::import(&wav)?;
        let header = confu_assets::Header::parse(&pcm)?;
        let starts = match cut {
            None => None,
            Some(cut) => Some(starts(&Sample::from_canonical(&pcm)?, cut)?),
        };
        media.keep(&pcm)?;
        Ok((header, recording(&pcm, &target), starts))
    };
    let made = apart(work, &mut || go_on(0.5));
    let (header, recording, starts) = made.map_err(|why| format!("{path}: {why}"))?;
    go_on(1.0)?;
    let seconds = f64::from(header.frames) / f64::from(header.rate);
    let mut made = vec![
        ("sample", Value::from(recording.hash.as_str())),
        ("recording", named(&recording)),
        ("frames", Value::from(f64::from(header.frames))),
        ("channels", Value::from(f64::from(header.channels))),
        ("sampleRate", Value::from(f64::from(header.rate))),
        ("seconds", Value::from(seconds)),
    ];
    let list = |starts: Vec<u32>| {
        starts
            .iter()
            .map(|&at| Value::from(f64::from(at)))
            .collect()
    };
    made.extend(starts.map(|starts| ("starts", Value::Array(list(starts)))));
    Ok(made)
}

/// `recording` as `doc.load` takes it.
fn named(recording: &SampleRef) -> Value {
    let fields = [
        ("hash", Value::from(recording.hash.as_str())),
        ("name", Value::from(recording.name.as_str())),
        ("bytes", Value::from(recording.bytes as f64)),
    ];
    Value::Object(fields.map(|(k, v)| (k.to_string(), v)).into())
}

/// How a song names the recording `pcm`, read from the file `path`: by the
/// file's name without its ending.
pub fn recording(pcm: &[u8], path: &Path) -> SampleRef {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let plain = stem.chars().filter(|c| !c.is_control());
    let mut name: String = plain.take(SAMPLE_NAME).collect();
    if name.is_empty() {
        name.push_str("Recording");
    }
    SampleRef {
        hash: confu_assets::sha256::hex(pcm),
        name,
        bytes: pcm.len(),
    }
}

/// The frames to cut `sample` at, as many as there are pads at most.
pub fn starts(sample: &Sample, cut: Cut) -> Result<Vec<u32>, String> {
    let how = match cut {
        Cut::Hits(amount) => cuts::How::Hits(amount as f32),
        Cut::Equal(parts) => cuts::How::Equal(parts as usize),
    };
    let starts = cuts::starts(sample, how);
    match (starts.len(), cut) {
        (0, _) => Err("no hit is heard: cut it in equal parts, or by hand".into()),
        (n, Cut::Hits(_)) if n > PADS => Err(format!(
            "{n} hits, more than {PADS} pads: ask for fewer with a lower amount"
        )),
        _ => Ok(starts),
    }
}

/// `x` to a tenth.
pub(crate) fn tenths(x: f64) -> Value {
    Value::from((x * 10.0).round() / 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_publish_cancel_after_the_last_sample_keeps_the_old_mix() {
        let root = std::env::temp_dir().join(format!("confu-late-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let mix = root.join("mix.wav");
        fs::write(&mix, b"previous mix").unwrap();
        let project = Project::factory();
        let params = [
            ("path".to_string(), Value::from("mix.wav")),
            ("stems".to_string(), Value::Bool(true)),
            ("tail".to_string(), Value::from(0.0)),
        ];
        let task = Task::parse("export", &params, &project).unwrap();
        let work = Work {
            id: "late".into(),
            revision: 0,
            project,
            task,
        };
        let host = Host {
            root: root.canonicalize().unwrap(),
            media: Media::default(),
            text: false,
        };
        let ready = run(&work, &host, &AtomicBool::new(false), |_| {}).unwrap();
        // The cancellation beat the worker's completion message to the owner.
        assert!(fs::read(&mix).unwrap() == b"previous mix");
        assert!(!host.root.join("mix stems").exists());
        drop(ready);
        assert_eq!(fs::read_dir(&host.root).unwrap().count(), 1);
        fs::remove_dir_all(host.root).unwrap();
    }

    /// Every format it offers, the loudness told with it the one the music
    /// has at that rate.
    #[test]
    fn capture_export_formats() {
        let folder = std::env::temp_dir().join(format!("confu-formats-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let get = |made: &Value, key: &str| made.get(key).and_then(Value::as_f64).unwrap();
        let mut told = Vec::new();
        for (rate, bits) in [(44_100_u32, 16_u32), (48_000, 24), (96_000, 32)] {
            let out = folder.join(format!("{rate}.wav"));
            let asked = [
                ("tail", 0.0),
                ("sampleRate", f64::from(rate)),
                ("bits", f64::from(bits)),
            ]
            .map(|(name, x)| (name.to_string(), Value::from(x)));
            let song = Project::factory();
            let made = export(song, Media::default(), out.to_str().unwrap(), &asked).unwrap();
            let file = confu_media::wav::read(&fs::read(&out).unwrap())
                .unwrap()
                .spec;
            assert_eq!((file.sample_rate, file.channels), (rate, 2));
            let sound = get(&made, "frames") * f64::from(2 * bits / 8);
            let head = get(&made, "bytes") - sound;
            assert!((44.0..200.0).contains(&head), "{bits} bits: {head}");
            assert!(get(&made, "truePeakDb") >= get(&made, "peakDb") - 0.1);
            told.push(["integratedLufs", "rangeLu"].map(|key| get(&made, key)));
        }
        assert!((-40.0..0.0).contains(&told[0][0]), "{told:?}");
        for other in &told[1..] {
            for (a, b) in told[0].iter().zip(other) {
                assert!((a - b).abs() <= 0.3, "{told:?}");
            }
        }
        fs::remove_dir_all(folder).unwrap();
    }

    /// As a person and an agent may ask, and beside what an export that broke off left.
    #[test]
    fn exports_to_one_place_at_once_all_succeed() {
        let folder = std::env::temp_dir().join(format!("confu-exports-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(".mix.wav.part"), "half").unwrap();
        let out = folder.join("mix.wav");
        let one = || {
            let short = [("tail".to_string(), Value::from(0.0))];
            export(
                Project::factory(),
                Media::default(),
                out.to_str().unwrap(),
                &short,
            )
        };
        let made: Vec<_> = std::thread::scope(|s| {
            let all: Vec<_> = (0..4).map(|_| s.spawn(one)).collect();
            all.into_iter().map(|one| one.join().unwrap()).collect()
        });
        for one in made {
            one.unwrap();
        }
        assert_eq!(&fs::read(&out).unwrap()[..4], b"RIFF");
        assert_eq!(
            fs::read_dir(&folder).unwrap().count(),
            2,
            "none is left half"
        );
        fs::remove_dir_all(folder).unwrap();
    }
}
