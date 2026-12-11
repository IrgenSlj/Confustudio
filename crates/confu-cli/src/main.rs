//! `confu`: render audio, measure it, and export module descriptors.

mod json;

use std::process::ExitCode;

use confu_engine::{DEFAULT_MAX_BLOCK, Engine, Patch};
use confu_media::wav::{Encoding, Spec};
use confu_render::{interleave, loudness, measure, quality, render_engine, render_module, report};
use confu_sdk::PrepareContext;

const USAGE: &str = "\
confu — CONFUstudio command line

USAGE:
    confu render [PATCH.json] [--out PATH] [--seconds S] [--sample-rate HZ] [--bits 16|24|32]
                 [--freq HZ] [--level 0..1] [--waveform saw|pulse|triangle|sine] [--pw 0.01..0.99]
        Render a patch, playing from the start, to a stereo WAV (32-bit float
        unless --bits; 16 is dithered) and check it against the quality bar. Without a file, renders one
        oscillator, which the oscillator flags configure. Exits non-zero if a
        check fails. Songs, projects and the performance demo render once the
        song crate lands.

    confu measure [--write-golden [PATH]]
        Print the module report (level, loudness, quality bar per module) and
        every DSP metric. --write-golden stores the metrics as the new
        baseline (default tests/legacy/golden/metrics.json); do this only after a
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
        Some("song" | "compile") => Err(SONGS.to_owned()),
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

/// Why song input is refused until the song crate lands.
const SONGS: &str = "songs and projects are not supported yet; render a patch";

/// The patch `confu render` uses without a patch file: one oscillator.
const TONE_PATCH: &str = r#"{"modules":[{"slot":0,"type":"confu.osc"}],"output":[0,"out"]}"#;

fn render(args: &[String]) -> Result<(), String> {
    let mut out = String::from("confu.wav");
    let mut seconds = None;
    let mut sample_rate = 48_000_u32;
    let mut encoding = Encoding::Float32;
    let mut patch_path: Option<String> = None;
    let mut params: Vec<(&str, f32)> = Vec::new();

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
            "--performance-demo" => return Err(SONGS.to_owned()),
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
    let seconds = seconds.unwrap_or(2.0_f32);
    if !(seconds > 0.0 && seconds <= 600.0) {
        return Err("--seconds must be in (0, 600]".to_owned());
    }
    if patch_path.is_some() && !params.is_empty() {
        return Err("oscillator flags only apply without a patch file".to_owned());
    }

    let patch = if let Some(path) = patch_path {
        let text =
            std::fs::read_to_string(&path).map_err(|why| format!("cannot read {path}: {why}"))?;
        if confu_engine::json::parse(&text)?.get("version").is_some() {
            return Err(SONGS.to_owned());
        }
        let patch = Patch::from_json(&text, &confu_modules::MODULES)?;
        if patch
            .modules
            .iter()
            .any(|m| m.descriptor.id == "confu.sampler" && !m.data.is_empty())
        {
            return Err("Sample audio is required. Render the .confu-project bundle.".into());
        }
        patch
    } else {
        Patch::from_json(TONE_PATCH, &confu_modules::MODULES)?
    };
    let mut engine = Engine::with_patch(
        &confu_modules::MODULES,
        sample_rate as f32,
        DEFAULT_MAX_BLOCK,
        &patch,
    );
    for (id, value) in params {
        engine.set_param_by_id(0, id, value);
    }
    engine.reset();
    engine.play();

    let frames = (seconds * sample_rate as f32).round() as usize;
    let (left, right) = render_engine(&mut engine, frames);

    let bytes = confu_media::wav::write(
        Spec::new(sample_rate, 2, encoding),
        &interleave(&left, &right),
        &[],
    )
    .map_err(|e| format!("cannot write {out}: {e}"))?;
    std::fs::write(&out, bytes).map_err(|e| format!("cannot write {out}: {e}"))?;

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
