//! `confu`: render audio, measure it, export module descriptors, and
//! serve the control protocol.

#![forbid(unsafe_code)]

mod audition;
mod jobs;
mod json;
mod live;
mod load;
mod media;
mod parts;
mod serve;
mod song;
mod wav_file;

use std::path::Path;
use std::process::ExitCode;

use confu_assets::{Key, Sample};
use confu_engine::{DEFAULT_MAX_BLOCK, Engine, Patch};
use confu_json::Value;
use confu_media::wav::{Encoding, Spec};
use confu_render::{
    Mixdown, bind_samples, interleave, loudness, measure, quality, render_engine, report,
};
use confu_sdk::{PPQ, PortKind};
use confu_song::Project;

use crate::media::Media;

const USAGE: &str = "\
confu — CONFUstudio command line

USAGE:
    confu render [PATCH.json | SONG] [--out PATH] [--seconds S] [--sample-rate HZ]
                 [--bits 16|24|32] [--freq HZ] [--level 0..1]
                 [--waveform saw|pulse|triangle|sine] [--pw 0.01..0.99]
        Render a saved song's first pattern on the song timeline, or a
        patch with its engine latency, to a stereo WAV (32-bit float
        unless --bits; 16 is dithered) and check it against the quality
        bar. For the whole arrangement, use export. Without a file,
        renders one oscillator, which the oscillator flags configure.
        Exits non-zero if a check fails.

    confu render --performance-demo [--out PATH] [--seconds S] [--sample-rate HZ]
        Render the factory song with timed repeat, filter, crush and
        tape-stop gestures. The default 16-second render includes all four
        presses.

    confu export SONG [--out PATH.wav] [--tail S] [--bits 16|24|32]
                 [--sample-rate HZ] [--stems]
        Render a saved song from its first row to its end, and its last
        echoes, to a stereo WAV (24-bit unless --bits), as the studio's
        Export WAV does. With --stems, also to the new folder `PATH stems`:
        a 32-bit float WAV for each channel, group and return that sounds,
        all starting with the mix.

    confu load SONG TRACK TAKE.wav... [--pad P | --hits 0..1 | --equal N | --at F,F,...]
               [--out SONG.confu]
        Put a recording on a track, named or by number, which becomes a
        sampler: over its keys, or in the pads of a kit. --pad puts it, and
        the ones after it, on pads from P (0 when there are several); the
        others cut it into pads: at its hits (0.5 suits a drum loop), in
        equal parts, or at these frames. Saves into SONG unless --out.

    confu song [trailer | start]
        Print the factory project as JSON, e.g. to edit by hand and render;
        with trailer, the song the studio brings along; with start,
        the small one START OVER opens.

    confu open SONG [--out SONG.confu]
        Open a saved song, a .confu file or JSON of any version, and print
        it as JSON in the current format, or save it as a .confu file.

    confu compile SONG [--song-mode]
        Print the first song as a patch. With --song-mode, play the
        arrangement instead of repeating its first pattern.

    confu measure [--write-golden [PATH]]
        Print audio levels, control ranges, and the DSP metrics.
        After a successful check, --write-golden stores the metrics as the new
        baseline (default tests/legacy/golden/metrics.json); do this only after a
        genuine improvement.

    confu descriptors
        Print every module descriptor as JSON. The web app's schemas and
        controls are generated from this output.

    confu serve [--song FILE] [--root DIR] [--grant SCOPES] [--write]
        Answer the control protocol on standard input and output, one JSON
        line each way, over a project (the factory one without --song).
        Renders go into --root (default: the song's folder). The caller may
        do everything unless --grant names its scopes: read, edit, render,
        files.write, assets.import. Edits stay in memory unless --write saves the song
        after each. At the end of input, the jobs asked for finish first.

    confu mcp [--song FILE] [--root DIR] [--grant SCOPES] [--write]
              [--tools plain|full]
    confu mcp --live SITE [--port N] [--grant SCOPES] [--tools plain|full]
        The same for agents, as MCP tools. An agent may only read until
        --grant gives it more. It gets the few plain tools, which take names
        and answer in words; `full` adds those that work with IDs.
        --live works on the song open in your browser. It serves the studio
        built at SITE (target/site/next) to this computer alone, at
        http://127.0.0.1:5317/ or another port.

    confu audition-blend TAKE.wav OUT-DIR [SONG]
        Hear a resident take in cue first, then fade it into the groovebox.
        Writes separate stereo program and cue, plus a wired split WAV.

    confu commands schema|docs
        Print the command registry as JSON Schema, or as the Markdown
        reference. tests/protocol/commands.schema.json and docs/COMMANDS.md
        are this output; a test fails when they differ from it.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("render") => render(&args[1..]),
        Some("export") => export(&args[1..]),
        Some("load") => load::run(&args[1..]),
        Some("measure") => measure_command(&args[1..]),
        Some("song") => match args.get(1).map(String::as_str) {
            None => {
                println!("{}", confu_song::Project::factory().to_json());
                Ok(())
            }
            Some("trailer") => {
                println!("{}", confu_song::Project::trailer().to_json());
                Ok(())
            }
            Some("start") => {
                println!("{}", confu_song::Project::start().to_json());
                Ok(())
            }
            Some(other) => Err(format!("no song {other:?}: confu song [trailer | start]")),
        },
        Some("open") => open_project(&args[1..]),
        Some("compile") => compile_song(&args[1..]),
        Some("descriptors") => {
            println!("{}", json::descriptors(confu_modules::REGISTRY));
            Ok(())
        }
        Some("commands") => match args.get(1).map(String::as_str) {
            Some("schema") => {
                println!("{}", confu_song::registry::schema().pretty());
                Ok(())
            }
            Some("docs") => {
                print!("{}", confu_song::registry::reference());
                Ok(())
            }
            _ => Err(format!(
                "confu commands takes `schema` or `docs`\n\n{USAGE}"
            )),
        },
        Some("serve") => serve::run(serve::Wire::Control, &args[1..]),
        Some("mcp") => serve::run(serve::Wire::Mcp, &args[1..]),
        Some("audition-blend") => audition::run(&args[1..]),
        Some("help" | "--help" | "-h") | None => {
            print!("{USAGE}");
            Ok(())
        }
        Some(other) => Err(format!("unknown command `{other}`\n\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn export(args: &[String]) -> Result<(), String> {
    let (mut song, mut out) = (None, "song.wav".to_string());
    let mut params = Vec::new();
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        let field = match flag.as_str() {
            "--out" => {
                out = value()?.clone();
                continue;
            }
            "--tail" => "tail",
            "--bits" => "bits",
            "--sample-rate" => "sampleRate",
            "--stems" => {
                params.push(("stems".to_string(), Value::from(true)));
                continue;
            }
            path if !path.starts_with('-') && song.is_none() => {
                song = Some(path.to_owned());
                continue;
            }
            other => return Err(format!("unknown flag `{other}`")),
        };
        params.push((field.to_string(), parse::<f64>(value()?, flag)?.into()));
    }
    let (project, media) = read_song("export", song.as_slice())?;
    let made = jobs::export(project, media, &out, &params)?;
    println!("{made}");
    Ok(())
}

/// The song, with its recordings, in the one file argument of `confu <command> SONG`.
fn read_song(command: &str, args: &[String]) -> Result<(Project, Media), String> {
    let [path] = args else {
        return Err(format!("usage: confu {command} SONG"));
    };
    song::read(Path::new(path))
}

fn open_project(args: &[String]) -> Result<(), String> {
    match args {
        [from, flag, to] if flag == "--out" => {
            let (to, _writer) = song::claim(Path::new(to))?;
            let (project, media) = song::read(Path::new(from))?;
            song::write(&to, &project, &media)
        }
        _ => {
            println!("{}", read_song("open", args)?.0.to_json());
            Ok(())
        }
    }
}

fn compile_song(args: &[String]) -> Result<(), String> {
    let (song_mode, args) = match args.split_last() {
        Some((last, files)) if last == "--song-mode" => (true, files),
        _ => (false, args),
    };
    println!("{}", song_patch(&read_song("compile", args)?.0, song_mode));
    Ok(())
}

/// The patch a saved project of any version compiles to, as JSON: its
/// first song, cued at its first pattern or in song mode.
fn song_patch(project: &Project, song_mode: bool) -> String {
    let cue = if song_mode {
        confu_song::Cue::arrangement(project)
    } else {
        confu_song::Cue::first(project)
    };
    confu_song::compile(project, cue).to_json()
}

/// The patch `confu render` uses without a patch file: one oscillator.
const TONE_PATCH: &str = r#"{"modules":[{"slot":0,"type":"confu.osc"}],"output":[0,"out"]}"#;

fn render(args: &[String]) -> Result<(), String> {
    let mut out = String::from("confu.wav");
    let mut seconds = None;
    let mut sample_rate = 48_000_u32;
    let mut encoding = Encoding::Float32;
    let mut patch_path: Option<String> = None;
    let mut params: Vec<(&str, f32)> = Vec::new();
    let mut performance_demo = false;

    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let mut value = || {
            it.next()
                .ok_or_else(|| format!("{flag} needs a value"))
                .cloned()
        };
        match flag.as_str() {
            "--out" => out = value()?,
            "--seconds" => seconds = Some(parse(&value()?, flag)?),
            "--sample-rate" => sample_rate = parse(&value()?, flag)?,
            "--bits" => {
                encoding = match value()?.as_str() {
                    "16" => Encoding::Pcm16,
                    "24" => Encoding::Pcm24,
                    "32" => Encoding::Float32,
                    other => return Err(format!("--bits is 16, 24 or 32, not `{other}`")),
                }
            }
            "--performance-demo" => performance_demo = true,
            "--freq" => params.push(("freq", parse(&value()?, flag)?)),
            "--level" => params.push(("level", parse(&value()?, flag)?)),
            "--pw" => params.push(("pulse_width", parse(&value()?, flag)?)),
            "--waveform" => {
                let index = match value()?.as_str() {
                    "saw" => 0.0,
                    "pulse" => 1.0,
                    "triangle" => 2.0,
                    "sine" => 3.0,
                    other => return Err(format!("unknown waveform `{other}`")),
                };
                params.push(("waveform", index));
            }
            path if !path.starts_with('-') && patch_path.is_none() => {
                patch_path = Some(path.to_owned());
            }
            other => return Err(format!("unknown flag `{other}`")),
        }
    }
    let seconds = seconds.unwrap_or(if performance_demo { 16.0 } else { 2.0 });
    if !(seconds > 0.0 && seconds <= 600.0) {
        return Err("--seconds must be in (0, 600]".to_owned());
    }
    if performance_demo && (patch_path.is_some() || !params.is_empty()) {
        return Err("--performance-demo uses the factory song without oscillator flags".to_owned());
    }
    if patch_path.is_some() && !params.is_empty() {
        return Err("oscillator flags only apply without a patch file".to_owned());
    }

    let mut samples = None;
    let patch = if performance_demo {
        let project = confu_song::Project::factory();
        let factory = confu_song::compile(&project, confu_song::Cue::first(&project)).to_json();
        Patch::from_json(&factory, &confu_modules::MODULES)?
    } else if let Some(path) = patch_path {
        let bytes = std::fs::read(&path).map_err(|why| format!("cannot read {path}: {why}"))?;
        // JSON without a `version` is a patch; anything else is a song.
        let patch = (str::from_utf8(&bytes).ok())
            .filter(|t| confu_engine::json::parse(t).is_ok_and(|v| v.get("version").is_none()));
        let text = if let Some(patch) = patch {
            patch.to_owned()
        } else {
            let (project, media) = song::parse(Path::new(&path), &bytes)?;
            samples = Some(media.samples(&project)?);
            song_patch(&project, false)
        };
        Patch::from_json(&text, &confu_modules::MODULES)?
    } else {
        Patch::from_json(TONE_PATCH, &confu_modules::MODULES)?
    };
    let frames = (seconds * f64::from(sample_rate)).round() as usize;
    let (left, right, mut engine) = render_audio(
        &patch,
        sample_rate,
        frames,
        samples,
        params,
        performance_demo,
    )?;

    let bytes = confu_media::wav::write(
        Spec::new(sample_rate, 2, encoding),
        &interleave(&left, &right),
        &[],
    )
    .map_err(|e| format!("cannot write {out}: {e}"))?;
    std::fs::write(&out, bytes).map_err(|e| format!("cannot write {out}: {e}"))?;

    let both: Vec<f32> = left.iter().chain(&right).copied().collect();
    let stats = measure::analyze(&both);
    let lufs = loudness::measure(&[&left, &right], f64::from(sample_rate)).integrated();
    println!(
        "{out}: {seconds} s stereo at {sample_rate} Hz, peak {:.1} dBFS, rms {:.1} dBFS, {lufs:.1} LUFS, dc {:.1e}",
        stats.peak_db(),
        stats.rms_db(),
        stats.dc
    );
    let order = engine.order().to_vec();
    for slot in order {
        let d = engine.descriptor(slot).expect("ordered slots exist");
        if d.outputs.is_empty() {
            continue;
        }
        let [l, r] = engine.take_peak(slot);
        println!(
            "  slot {slot:>3} {:<14} peak {:>6.1} dBFS",
            d.id,
            20.0 * l.max(r).max(1e-10).log10()
        );
    }
    let failures = quality::basic(&stats);
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("quality check failed: {}", failures.join("; ")))
    }
}

fn render_audio(
    patch: &Patch,
    sample_rate: u32,
    frames: usize,
    samples: Option<Vec<(Key, Sample)>>,
    params: Vec<(&str, f32)>,
    performance_demo: bool,
) -> Result<(Vec<f32>, Vec<f32>, Engine), String> {
    if let Some(samples) = samples {
        let mut mix = Mixdown::new(patch, sample_rate, frames, 0).playing(samples)?;
        let mut left = vec![0.0; frames];
        let mut right = vec![0.0; frames];
        if frames > 0 {
            mix.next(&mut left, &mut right);
        }
        return Ok((left, right, mix.into_engine()));
    }
    let mut engine = Engine::with_patch(
        &confu_modules::MODULES,
        sample_rate as f32,
        DEFAULT_MAX_BLOCK,
        patch,
    );
    for (id, value) in params {
        engine.set_param_by_id(0, id, value);
    }
    bind_samples(&mut engine, Vec::new())?;
    engine.reset();
    engine.play();
    if performance_demo {
        schedule_performance_demo(&mut engine, patch)?;
    }
    let (left, right) = render_engine(&mut engine, frames);
    Ok((left, right, engine))
}

/// Holds four Punch FX gestures over the factory song: the dry groove plays
/// for a bar, and each hold ends before the next begins.
fn schedule_performance_demo(engine: &mut Engine, patch: &Patch) -> Result<(), String> {
    let (slot, punch) = patch
        .modules
        .iter()
        .find(|module| module.descriptor.id == "confu.punch")
        .map(|module| (module.slot, module.descriptor))
        .ok_or("performance demo requires Punch FX on the factory song's master")?;
    for (id, value, press, release) in [
        ("repeat", 1.0, 4.0, 6.0),
        ("filter", -0.75, 8.0, 10.0),
        ("crush", 0.8, 12.0, 14.0),
        ("tape", 1.0, 16.0, 19.0),
    ] {
        let param = punch
            .param_index(id)
            .ok_or_else(|| format!("performance demo cannot find Punch FX parameter {id}"))?;
        if !engine.schedule(slot, param, value, press * PPQ)
            || !engine.schedule(slot, param, 0.0, release * PPQ)
        {
            return Err(format!("could not schedule performance demo gesture {id}"));
        }
    }
    Ok(())
}

fn measure_command(args: &[String]) -> Result<(), String> {
    let golden_path = match args {
        [] => None,
        [flag] if flag == "--write-golden" => Some("tests/legacy/golden/metrics.json".to_owned()),
        [flag, path] if flag == "--write-golden" => Some(path.clone()),
        _ => {
            return Err(format!(
                "usage: confu measure [--write-golden [PATH]]\n\n{USAGE}"
            ));
        }
    };

    println!("modules (1 s, 48 kHz)");
    let mut failed = false;
    for descriptor in confu_modules::REGISTRY {
        let fixture = quality::diagnose(descriptor, report::SR, DEFAULT_MAX_BLOCK)?;
        if fixture.outputs.is_empty() {
            println!("  {}  no signal outputs", descriptor.id);
        }
        for (port, samples) in descriptor.outputs.iter().zip(&fixture.outputs) {
            let stats = measure::analyze(samples);
            let failures = quality::signal(descriptor, port, &stats, fixture.recording);
            failed |= !failures.is_empty();
            let reading = match port.kind {
                PortKind::Audio => {
                    let lufs = loudness::measure(&[samples], f64::from(report::SR)).integrated();
                    let source = if fixture.recording {
                        "recording"
                    } else {
                        "audio"
                    };
                    format!(
                        "{source}  peak {:.1} dBFS  rms {:.1} dBFS  {lufs:.1} LUFS  dc {:.1e}",
                        stats.peak_db(),
                        stats.rms_db(),
                        stats.dc
                    )
                }
                PortKind::Control => {
                    let (lo, hi) = samples
                        .iter()
                        .copied()
                        .filter(|x| x.is_finite())
                        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), x| {
                            (lo.min(x), hi.max(x))
                        });
                    format!("control  {lo:.3} to {hi:.3}")
                }
            };
            let verdict = if failures.is_empty() {
                "ok".into()
            } else {
                failures.join("; ")
            };
            println!(
                "  {:<20} {:<8} {reading}  {verdict}",
                descriptor.id, port.id
            );
        }
    }

    println!("\ndsp metrics (lower is better)");
    let metrics = report::dsp_metrics();
    for m in &metrics {
        println!("  {:<48} {:>10.4}", m.name, m.value);
    }

    finish_measure(failed, golden_path.as_deref().map(Path::new), &metrics)
}

fn finish_measure(
    failed: bool,
    golden_path: Option<&Path>,
    metrics: &[report::Metric],
) -> Result<(), String> {
    if failed {
        return Err("a module failed the quality bar".to_owned());
    }
    if let Some(path) = golden_path {
        let name = path.display();
        std::fs::write(path, report::to_golden_json(metrics))
            .map_err(|e| format!("cannot write {name}: {e}"))?;
        println!("\nwrote {name}");
    }
    Ok(())
}

fn parse<T: std::str::FromStr>(text: &str, flag: &str) -> Result<T, String> {
    text.parse()
        .map_err(|_| format!("{flag}: `{text}` is not a valid number"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_measure_keeps_the_golden_when_audio_fails() {
        let path = std::env::temp_dir().join(format!("confu-measure-{}.json", std::process::id()));
        std::fs::write(&path, "previous metrics").unwrap();
        let descriptor = &confu_modules::sampler::DESCRIPTOR;
        let biased = measure::analyze(&[0.5; 64]);
        let failed = quality::signal(descriptor, &descriptor.outputs[0], &biased, true);
        assert!(
            failed
                .iter()
                .any(|message| message.starts_with("DC offset"))
        );
        assert!(finish_measure(!failed.is_empty(), Some(&path), &[]).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "previous metrics");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn performance_demo_returns_to_the_dry_groove_after_each_gesture() {
        let project = confu_song::Project::factory();
        let factory = confu_song::compile(&project, confu_song::Cue::first(&project)).to_json();
        let patch = Patch::from_json(&factory, &confu_modules::MODULES).unwrap();
        let rate = 12_000.0_f32;
        let frame = |beat: f64| (beat * 60.0 * f64::from(rate) / patch.tempo).round() as usize;
        let render = |demo| {
            let mut engine =
                Engine::with_patch(&confu_modules::MODULES, rate, DEFAULT_MAX_BLOCK, &patch);
            engine.play();
            if demo {
                schedule_performance_demo(&mut engine, &patch).unwrap();
            }
            render_engine(&mut engine, frame(21.0))
        };
        let (dry_l, dry_r) = render(false);
        let (demo_l, demo_r) = render(true);

        let matches_dry = |start, end| {
            [(&dry_l, &demo_l), (&dry_r, &demo_r)]
                .into_iter()
                .all(|(dry, demo)| {
                    dry[frame(start)..frame(end)]
                        .iter()
                        .zip(&demo[frame(start)..frame(end)])
                        .all(|(dry, demo)| dry.to_bits() == demo.to_bits())
                })
        };
        assert!(matches_dry(0.0, 4.0), "the opening bar is dry");
        for (start, end) in [(4.25, 6.0), (8.5, 10.0), (12.5, 14.0), (16.5, 19.0)] {
            assert!(!matches_dry(start, end), "gesture at beat {start}");
        }
        for (start, end) in [(7.0, 8.0), (11.5, 12.0), (15.0, 16.0), (20.0, 21.0)] {
            assert!(matches_dry(start, end), "dry groove from beat {start}");
        }
    }
}
