//! `confu`: render audio, measure it, and export module descriptors.

mod json;

use std::fs::File;
use std::io::BufWriter;
use std::process::ExitCode;

use confu_engine::{DEFAULT_MAX_BLOCK, Engine};
use confu_render::{loudness, measure, quality, render_engine, render_module, report, wav};
use confu_sdk::PrepareContext;

const USAGE: &str = "\
confu — CONFUstudio command line

USAGE:
    confu render [--out PATH] [--seconds S] [--sample-rate HZ] [--freq HZ] [--level 0..1]
                 [--waveform saw|pulse|triangle|sine] [--pw 0.01..0.99]
        Render the engine to a 32-bit float WAV and check it against the
        quality bar. Exits non-zero if a check fails.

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

fn render(args: &[String]) -> Result<(), String> {
    let mut out = String::from("confu.wav");
    let mut seconds = 2.0_f32;
    let mut sample_rate = 48_000_u32;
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
            "--seconds" => seconds = parse(&value()?, flag)?,
            "--sample-rate" => sample_rate = parse(&value()?, flag)?,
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
            other => return Err(format!("unknown flag `{other}`")),
        }
    }
    if !(seconds > 0.0 && seconds <= 600.0) {
        return Err("--seconds must be in (0, 600]".to_owned());
    }

    let mut engine = Engine::new(sample_rate as f32, DEFAULT_MAX_BLOCK);
    for (id, value) in params {
        engine.set_param_by_id(id, value);
    }
    engine.reset();

    let frames = (seconds * sample_rate as f32).round() as usize;
    let samples = render_engine(&mut engine, frames);

    let file = File::create(&out).map_err(|e| format!("cannot create {out}: {e}"))?;
    wav::write_f32(&mut BufWriter::new(file), sample_rate, 1, &samples)
        .map_err(|e| format!("cannot write {out}: {e}"))?;

    let stats = measure::analyze(&samples);
    println!(
        "{out}: {seconds} s at {sample_rate} Hz, peak {:.1} dBFS, rms {:.1} dBFS, dc {:.1e}",
        stats.peak_db(),
        stats.rms_db(),
        stats.dc
    );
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
