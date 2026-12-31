//! Repository tasks. `cargo xtask help` lists them.

#![forbid(unsafe_code)]

mod art;
mod check;
mod demangle;
mod json;
mod layers;
mod lean;
mod ledger;
mod manual;
mod mutants;
mod oracle;
mod order;
mod realtime;
use confu_assets::sha256;
mod size;
mod tests;
mod touched;
mod wasm;
mod web;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// Result type for every task: the error is printed for the user.
pub type Result<T = ()> = std::result::Result<T, String>;

const HELP: &str = "\
cargo xtask <task>

  status [MILESTONE]     ledger progress, next rows, blocked questions
  check [--fast | --strict] [--part tests | app | render | lints]
                         the gate (--fast: format, layers, ledger, guards, build;
                         --strict: lints, mutants and loom fail, not advise);
                         --part: one of the four CI runs side by side
  ledger pass <id>...    batch compatible checks and mark the proven rows passing
  ledger judge DIR       hold the results the gate's parts saved in DIR against every
                         passing row, and count the tests
  ledger verify [release | browser | oracle | phone] [--since REV]
                         rerun the check of every passing row (release: the rows
                         built in release and the oracle; phone: the journeys in
                         the phone engine, left out otherwise;
                         browser, oracle: only the journeys, only the oracle);
                         --since: only rows a change since REV can reach
  ledger fmt             rewrite the ledger one row per line
  milestone <Mn>         fail unless every row up to Mn passes; advance the state when it does
  oracle diff <id|all> [--bin PATH]
                         run the current CLI (or PATH) and compare with the legacy hashes
  oracle legacy          build the legacy CLI from its tag and reproduce every hash
  layers                 fail on a dependency that points up a layer
  mutants [--list | --check] [--all] [--jobs N] [FILE...]
                         plant faults one at a time in the core functions not recorded as
                         tested, run the tests, record those caught; --check runs nothing
  loom                   test the real-time primitives, then model-check them
  art PACKAGE [FACE]     the faces' pictures, from the designer's package into
                         assets/prints (CONFU_BROWSER, cwebp)
  web [--record | draft | test [ROW]]
                         build the engine for the browser, audit its imports, exports and
                         size (--record: accept the size), assemble target/site/next;
                         draft: the same in seconds, to look at, its size not judged;
                         test: run the host's tests (those named by ROW) on it
  web browser [phone]    the journeys in CONFU_BROWSER, or (phone) in the phone engine";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["status"] => ledger::status(None),
        ["status", milestone] => ledger::status(Some(milestone)),
        ["check"] => check::all(check::Part::All, false, false),
        ["check", "--fast"] => check::all(check::Part::All, true, false),
        ["check", "--strict"] => check::all(check::Part::All, false, true),
        ["check", "--part", part] => {
            check::Part::named(part).and_then(|part| check::all(part, false, false))
        }
        ["check", "--strict", "--part", part] => {
            check::Part::named(part).and_then(|part| check::all(part, false, true))
        }
        ["ledger", "pass", ids @ ..] if !ids.is_empty() => ledger::pass(ids),
        ["ledger", "judge", dir] => ledger::judge(Path::new(dir)),
        ["ledger", "verify", rest @ ..] => ledger::verify_cli(rest),
        ["ledger", "fmt"] => ledger::normalize(),
        ["milestone", m] => ledger::milestone(m),
        ["oracle", "diff", id] => oracle::diff(id, None),
        ["oracle", "diff", id, "--bin", bin] => oracle::diff(id, Some(PathBuf::from(bin))),
        ["oracle", "legacy"] => oracle::legacy(),
        ["layers"] => layers::check(),
        ["mutants", rest @ ..] => mutants::cli(rest),
        ["loom"] => check::rt(),
        ["art", package] => art::build(package, None),
        ["art", package, face] => art::build(package, Some(face)),
        ["web", rest @ ..] => web::cli(rest),
        [] | ["help"] | ["--help"] | ["-h"] => {
            println!("{HELP}");
            Ok(())
        }
        _ => Err(format!("unknown task\n\n{HELP}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

/// The repository root (the parent of this crate).
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in the repository")
        .to_path_buf()
}

/// Runs a command in `dir`, inheriting output, and fails on a non-zero exit.
pub fn run(dir: &Path, program: &str, args: &[&str]) -> Result {
    let status = Command::new(program)
        .args(args)
        .current_dir(dir)
        .status()
        .map_err(|e| format!("{program}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{program} {}` failed", args.join(" ")))
    }
}

/// Runs a command in `dir` and returns its stdout.
pub fn output(dir: &Path, program: &str, args: &[&str]) -> Result<Vec<u8>> {
    let out = Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(format!(
            "`{program} {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}
