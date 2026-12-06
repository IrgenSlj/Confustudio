//! `confu`: render audio, measure it, and export module descriptors.

mod json;
mod project;

use std::fs::File;
use std::io::BufWriter;
use std::process::ExitCode;

use confu_engine::{DEFAULT_MAX_BLOCK, Engine, Patch};
use confu_render::{
    interleave, loudness, measure, quality, render_engine, render_module, report, wav,
};
use confu_sdk::{PPQ, PrepareContext};

const USAGE: &str = "\
confu — CONFUstudio command line

USAGE:
    confu render [PATCH.json | SONG.json | SONG.confu-project] [--out PATH] [--seconds S] [--sample-rate HZ]
                 [--freq HZ] [--level 0..1] [--waveform saw|pulse|triangle|sine] [--pw 0.01..0.99]
        Render a patch, or a song saved by the web app (any version), playing
        from the start, to a stereo 32-bit float WAV and check it against the
        quality bar. Without a file, renders one oscillator, which the
        oscillator flags configure. Exits non-zero if a check fails.

    confu render --performance-demo [--out PATH] [--seconds S] [--sample-rate HZ]
        Render the factory song with timed repeat, filter, crush and tape-stop
        gestures. The default 16-second render includes all four releases.

    confu song
        Print the factory song (the document the web app starts with) as
        JSON, e.g. to edit by hand and render.

    confu compile SONG.json
        Migrate a song and print the engine patch JSON.

    confu measure [--write-golden [PATH]]
        Print the module report (level, loudness, quality bar per module) and
        every DSP metric. --write-golden stores the metrics as the new
        baseline (default tests/golden/metrics.json); do this only after a
        genuine improvement.

    confu descriptors
        Print every module descriptor as JSON. The web app's schemas and
        controls are generated from this output.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("render") => render(&args[1..]),
        Some("measure") => measure_command(&args[1..]),
        Some("song") => {
            println!("{}", confu_doc::Song::factory().to_json());
            Ok(())
        }
        Some("compile") => compile_song(&args[1..]),
        Some("descriptors") => {
            println!("{}", json::descriptors(confu_modules::REGISTRY));
            Ok(())
        }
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

fn compile_song(args: &[String]) -> Result<(), String> {
    let [path] = args else {
        return Err("usage: confu compile SONG.json".to_owned());
    };
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let song = confu_doc::Song::from_json(&text).map_err(|error| error.to_string())?;
    println!("{}", confu_doc::compile(&song).to_json());
    Ok(())
}

/// The patch to render from a file's text: a song document (it has
/// `version`) is migrated and compiled; anything else is a patch.
fn patch_text(text: &str) -> Result<String, String> {
    let value = confu_engine::json::parse(text)?;
    if value.get("version").is_none() {
        return Ok(text.to_owned());
    }
    let song = confu_doc::migrate(&value).map_err(|e| e.to_string())?;
    Ok(confu_doc::compile(&song).to_json())
}

/// The patch `confu render` uses without a patch file: one oscillator.
const TONE_PATCH: &str = r#"{"modules":[{"slot":0,"type":"confu.osc"}],"output":[0,"out"]}"#;

fn render(args: &[String]) -> Result<(), String> {
    let mut out = String::from("confu.wav");
    let mut seconds = None;
    let mut sample_rate = 48_000_u32;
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
    let seconds = seconds.unwrap_or(if performance_demo { 16.0_f32 } else { 2.0 });
    if !(seconds > 0.0 && seconds <= 600.0) {
        return Err("--seconds must be in (0, 600]".to_owned());
    }
    if performance_demo && (patch_path.is_some() || !params.is_empty()) {
        return Err("--performance-demo uses the factory song without oscillator flags".to_owned());
    }
    if patch_path.is_some() && !params.is_empty() {
        return Err("oscillator flags only apply without a patch file".to_owned());
    }

    let mut bundle = Vec::new();
    let patch = if performance_demo {
        Patch::from_json(&confu_doc::compile(&confu_doc::Song::factory()).to_json())?
    } else if let Some(path) = patch_path {
        let bytes = project::read_file(&path)?;
        if bytes.starts_with(project::TAG) {
            let (patch, assets) = project::read_bundle(&bytes)?;
            bundle = assets;
            patch
        } else {
            let text =
                std::str::from_utf8(&bytes).map_err(|why| format!("cannot read {path}: {why}"))?;
            let patch = Patch::from_json(&patch_text(text)?)?;
            if patch
                .modules
                .iter()
                .any(|m| m.descriptor.id == "confu.sampler" && !m.data.is_empty())
            {
                return Err("Sample audio is required. Render the .confu-project bundle.".into());
            }
            patch
        }
    } else {
        Patch::from_json(TONE_PATCH)?
    };
    let mut engine = Engine::with_patch(sample_rate as f32, DEFAULT_MAX_BLOCK, &patch);
    for (key, asset) in bundle {
        if !engine.install_sample(key, asset) {
            return Err("Project exceeds the engine sample budget".into());
        }
    }
    for (id, value) in params {
        engine.set_param_by_id(0, id, value);
    }
    engine.reset();
    engine.play();
    if performance_demo {
        schedule_performance_demo(&mut engine, &patch)?;
    }

    let frames = (seconds * sample_rate as f32).round() as usize;
    let (left, right) = render_engine(&mut engine, frames);

    let file = File::create(&out).map_err(|e| format!("cannot create {out}: {e}"))?;
    wav::write_f32(
        &mut BufWriter::new(file),
        sample_rate,
        2,
        &interleave(&left, &right),
    )
    .map_err(|e| format!("cannot write {out}: {e}"))?;

    let both: Vec<f32> = left.iter().chain(&right).copied().collect();
    let stats = measure::analyze(&both);
    let lufs = loudness::measure(&[&left, &right], f64::from(sample_rate)).integrated;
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

fn schedule_performance_demo(engine: &mut Engine, patch: &Patch) -> Result<(), String> {
    let (slot, punch) = patch
        .modules
        .iter()
        .find(|module| module.descriptor.id == "confu.punch")
        .map(|module| (module.slot, module.descriptor))
        .ok_or("performance demo requires Punch FX on the factory song's master")?;

    // Let the dry groove play for one bar. End each hold before the next one.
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
        [flag] if flag == "--write-golden" => Some("tests/golden/metrics.json".to_owned()),
        [flag, path] if flag == "--write-golden" => Some(path.clone()),
        _ => {
            return Err(format!(
                "usage: confu measure [--write-golden [PATH]]\n\n{USAGE}"
            ));
        }
    };

    println!("modules (1 s at defaults, 48 kHz)");
    let mut failed = false;
    for descriptor in confu_modules::REGISTRY {
        let mut module = confu_modules::create(descriptor.id)
            .ok_or_else(|| format!("{} is registered but not creatable", descriptor.id))?;
        module.prepare(&PrepareContext {
            sample_rate: report::SR,
            max_block: DEFAULT_MAX_BLOCK,
        });
        let params: Vec<f32> = descriptor.params.iter().map(|p| p.default).collect();
        module.reset(&params);
        let samples = render_module(module.as_mut(), &params, 48_000, DEFAULT_MAX_BLOCK);
        let stats = measure::analyze(&samples);
        let lufs = loudness::measure(&[&samples], f64::from(report::SR)).integrated;
        let failures = quality::basic(&stats);
        failed |= !failures.is_empty();
        println!(
            "  {:<16} peak {:>6.1} dBFS  rms {:>6.1} dBFS  {:>6.1} LUFS  dc {:>8.1e}  {}",
            descriptor.id,
            stats.peak_db(),
            stats.rms_db(),
            lufs,
            stats.dc,
            if failures.is_empty() {
                "ok".to_owned()
            } else {
                failures.join("; ")
            }
        );
    }

    println!("\ndsp metrics (lower is better)");
    let metrics = report::dsp_metrics();
    for m in &metrics {
        println!("  {:<48} {:>10.4}", m.name, m.value);
    }

    if let Some(path) = golden_path {
        std::fs::write(&path, report::to_golden_json(&metrics))
            .map_err(|e| format!("cannot write {path}: {e}"))?;
        println!("\nwrote {path}");
    }
    if failed {
        Err("a module failed the quality bar".to_owned())
    } else {
        Ok(())
    }
}

fn parse<T: std::str::FromStr>(text: &str, flag: &str) -> Result<T, String> {
    text.parse()
        .map_err(|_| format!("{flag}: `{text}` is not a valid number"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn performance_demo_returns_to_the_dry_groove_after_each_gesture() {
        let patch =
            Patch::from_json(&confu_doc::compile(&confu_doc::Song::factory()).to_json()).unwrap();
        let rate = 12_000.0_f32;
        let frame = |beat: f64| (beat * 60.0 * f64::from(rate) / patch.tempo).round() as usize;
        let render = |demo| {
            let mut engine = Engine::with_patch(rate, DEFAULT_MAX_BLOCK, &patch);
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
