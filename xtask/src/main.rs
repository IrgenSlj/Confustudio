//! Repository tasks. `cargo xtask help` lists them.

mod check;
mod layers;
mod ledger;
mod manual;
mod oracle;
mod realtime;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// Result type for every task: the error is printed for the user.
pub type Result<T = ()> = std::result::Result<T, String>;

const HELP: &str = "\
cargo xtask <task>

  status                 milestone, ledger progress, next row, blocked questions
  check [--fast]         everything CI runs (--fast: format, layers, ledger, guards, build)
  ledger pass <id>...    run the rows' checks (each once) and mark them passing
  ledger verify          rerun the check of every passing row
  ledger fmt             rewrite the ledger one row per line
  milestone <Mn>         fail unless every row up to Mn passes; advance the state when it does
  oracle diff <id|all> [--bin PATH]
                         run the current CLI (or PATH) and compare with the legacy hashes
  oracle legacy          build the legacy CLI from its tag and reproduce every hash
  layers                 fail on a dependency that points up a layer
  loom                   test the real-time primitives, then model-check them";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["status"] => ledger::status(),
        ["check"] => check::all(false),
        ["check", "--fast"] => check::all(true),
        ["ledger", "pass", ids @ ..] if !ids.is_empty() => ledger::pass(ids),
        ["ledger", "verify"] => ledger::verify(),
        ["ledger", "fmt"] => ledger::normalize(),
        ["milestone", m] => ledger::milestone(m),
        ["oracle", "diff", id] => oracle::diff(id, None),
        ["oracle", "diff", id, "--bin", bin] => oracle::diff(id, Some(PathBuf::from(bin))),
        ["oracle", "legacy"] => oracle::legacy(),
        ["layers"] => layers::check(),
        ["loom"] => check::rt(),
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

/// Reads and parses a JSON file under the root.
pub fn read_json<T: serde::de::DeserializeOwned>(path: &str) -> Result<T> {
    let text = std::fs::read_to_string(root().join(path)).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))
}
