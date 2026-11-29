//! `confu`: render audio, measure it, and export module descriptors.

mod json;

use std::fs::File;
use std::io::BufWriter;
use std::process::ExitCode;

use confu_engine::{DEFAULT_MAX_BLOCK, Engine};
use confu_render::{measure, quality, render_engine, wav};

const USAGE: &str = "\
confu — CONFUstudio command line

USAGE:
    confu render [--out PATH] [--seconds S] [--sample-rate HZ] [--freq HZ] [--level 0..1]
        Render the engine to a 32-bit float WAV and check it against the
        quality bar. Exits non-zero if a check fails.

    confu descriptors
        Print every module descriptor as JSON. The web app's schemas and
        controls are generated from this output.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("render") => render(&args[1..]),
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

fn parse<T: std::str::FromStr>(text: &str, flag: &str) -> Result<T, String> {
    text.parse()
        .map_err(|_| format!("{flag}: `{text}` is not a valid number"))
}
