//! The gate's test run. Cargo builds every test program in one go; then
//! several run side by side, as each spends part of its time on one core, the
//! slowest of the last run first, so that none is left to finish alone.
//! A program that passes prints one line, one that fails its whole output.

use crate::json::{self, Fields};
use crate::ledger::{self, Binary, verdicts};
use crate::{Result, root};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Instant;

/// How many programs run at once: 99 s with two, 83 s with three or four
/// (2026-12-24, 8 cores).
const AT_ONCE: usize = 3;

/// The programs that time their own work: each runs alone, after the rest.
const TIMED: &str = "budget";

/// The seconds each program took last time, by its name, a line each.
const TIMES: &str = "target/test-times";

struct Program {
    /// Its crate and target, as `confu-app/app`.
    name: String,
    path: PathBuf,
    /// The crate's folder, where cargo would run it.
    dir: PathBuf,
    package: String,
    binary: Binary,
}

struct Ran {
    program: Program,
    /// How many tests it holds, or `None` if it failed.
    held: Option<u64>,
    secs: f64,
    log: String,
}

/// Runs the programs that `cargo <args>` builds and saves each test's verdict
/// as `<part>.txt` for `ledger judge`. One that fails does not hide the
/// results of the rest.
pub fn run(part: &str, args: &[&str]) -> Result {
    let (timed, mut rest): (Vec<_>, Vec<_>) = (build(args)?.into_iter()).partition(|p| {
        p.path
            .file_name()
            .is_some_and(|f| f.to_string_lossy().starts_with(TIMED))
    });
    let file = root().join(TIMES);
    let mut times = times(&std::fs::read_to_string(&file).unwrap_or_default());
    slowest_first(&mut rest, &times);
    let mut results = side_by_side(rest, AT_ONCE);
    results.extend(side_by_side(timed, 1));
    times.extend(results.iter().map(|r| (r.program.name.clone(), r.secs)));
    let lines = times
        .iter()
        .map(|(name, secs)| format!("{secs:.1} {name}\n"));
    // Without it the next run only starts in cargo's order.
    let _ = std::fs::write(&file, lines.collect::<String>());
    let failed: Vec<&str> = (results.iter())
        .filter_map(|r| r.held.is_none().then_some(r.program.name.as_str()))
        .collect();
    if !failed.is_empty() {
        return Err(format!("failed in {}", failed.join(", ")));
    }
    let programs = results.iter().map(|r| ledger::Program {
        package: &r.program.package,
        binary: &r.program.binary,
        log: &r.log,
    });
    ledger::save_proof(
        &root().join(ledger::PROOF).join(format!("{part}.txt")),
        programs,
    )
}

/// Builds the test programs and reads where cargo put each.
fn build(args: &[&str]) -> Result<Vec<Program>> {
    let out = Command::new("cargo")
        .args(args)
        .args(["--no-run", "--message-format=json-render-diagnostics"])
        .current_dir(root())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("cargo: {e}"))?;
    if !out.status.success() {
        return Err(format!("`cargo {}` does not build", args.join(" ")));
    }
    let programs = programs(&String::from_utf8_lossy(&out.stdout))?;
    if programs.is_empty() {
        return Err(format!("`cargo {}` built no test program", args.join(" ")));
    }
    Ok(programs)
}

/// The test programs in cargo's messages, one JSON object per line.
fn programs(messages: &str) -> Result<Vec<Program>> {
    let mut programs = Vec::new();
    for line in messages.lines().filter(|l| l.starts_with('{')) {
        let message = json::parse(line.as_bytes())?;
        if message.text("reason")? != "compiler-artifact" {
            continue;
        }
        let Some(path) = message.maybe_text("executable")? else {
            continue;
        };
        // A binary that an integration test starts is built beside it.
        if !message.field("profile")?.flag("test")? {
            continue;
        }
        let manifest = PathBuf::from(message.text("manifest_path")?);
        let dir = manifest.parent().unwrap_or(Path::new("/")).to_path_buf();
        let package = dir.file_name().unwrap_or_default().to_string_lossy();
        let package = package.into_owned();
        let target = message.field("target")?;
        let name = target.text("name")?;
        let kinds = target.list("kind")?;
        let is = |kind: &str| kinds.iter().any(|k| k.to_string() == format!("\"{kind}\""));
        programs.push(Program {
            name: format!("{package}/{name}"),
            path: PathBuf::from(path),
            dir,
            package,
            binary: if is("test") {
                Binary::Test(name.replace('-', "_"))
            } else if is("bin") {
                Binary::Main
            } else {
                Binary::Lib
            },
        });
    }
    Ok(programs)
}

/// The programs' seconds in the lines of [`TIMES`].
fn times(lines: &str) -> BTreeMap<String, f64> {
    let line = |l: &str| {
        let (secs, name) = l.split_once(' ')?;
        Some((name.to_string(), secs.parse().ok()?))
    };
    lines.lines().filter_map(line).collect()
}

/// Puts the slowest first; one that never ran may be the slowest of all.
fn slowest_first(programs: &mut [Program], times: &BTreeMap<String, f64>) {
    let secs = |p: &Program| times.get(&p.name).copied().unwrap_or(f64::INFINITY);
    programs.sort_by(|a, b| secs(b).total_cmp(&secs(a)));
}

/// Runs `programs` in their order, `at_once` at a time.
fn side_by_side(programs: Vec<Program>, at_once: usize) -> Vec<Ran> {
    let next = Mutex::new(programs.into_iter());
    let results = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..at_once {
            scope.spawn(|| {
                while let Some(p) = { next.lock().unwrap().next() } {
                    let ran = one(p);
                    results.lock().unwrap().push(ran);
                }
            });
        }
    });
    results.into_inner().unwrap()
}

fn one(p: Program) -> Ran {
    let start = Instant::now();
    let out = Command::new(&p.path).current_dir(&p.dir).output();
    let secs = start.elapsed().as_secs_f64();
    let (passed, text) = match out {
        Ok(o) => {
            let text = [o.stdout, o.stderr].concat();
            (
                o.status.success(),
                String::from_utf8_lossy(&text).into_owned(),
            )
        }
        Err(e) => (false, e.to_string()),
    };
    let lines = verdicts(&text).count() as u64;
    // A test whose line is lost would be missing from the ledger's proof.
    let held = held(&text).filter(|&n| passed && n == lines);
    match held {
        Some(0) => {}
        Some(n) => println!("tests: {} {n} in {secs:.1} s", p.name),
        None => {
            let quiet = text.lines().filter(|l| !l.ends_with(" ... ok"));
            let quiet: Vec<&str> = quiet.collect();
            println!("{}\ntests: {} FAILED", quiet.join("\n"), p.name);
        }
    }
    Ran {
        program: p,
        held,
        secs,
        log: text,
    }
}

/// How many tests a program said it runs, the ignored ones included.
fn held(text: &str) -> Option<u64> {
    let line = text.lines().find_map(|l| l.strip_prefix("running "))?;
    line.split(' ').next()?.parse().ok()
}

#[cfg(test)]
mod test {
    use super::*;

    fn shell(name: &str, path: &str) -> Program {
        Program {
            name: name.into(),
            path: path.into(),
            dir: "/".into(),
            package: name.into(),
            binary: Binary::Lib,
        }
    }

    #[test]
    fn the_run_takes_the_test_programs_from_cargos_messages() {
        let artifact = |name: &str, executable: &str, test: bool| {
            format!(
                r#"{{"reason":"compiler-artifact","manifest_path":"/r/crates/confu-app/Cargo.toml","target":{{"kind":["test"],"name":"{name}"}},"profile":{{"test":{test}}},"executable":{executable}}}"#
            )
        };
        let messages = [
            artifact("egui", "null", false),
            artifact("confu", r#""/t/confu""#, false),
            artifact("app", r#""/t/app-1""#, true),
            r#"{"reason":"build-finished","success":true}"#.to_string(),
        ];
        let programs = programs(&messages.join("\n")).unwrap();
        assert_eq!(programs.len(), 1);
        assert_eq!(programs[0].name, "confu-app/app");
        assert_eq!(programs[0].package, "confu-app");
        assert_eq!(programs[0].binary, Binary::Test("app".into()));
        assert_eq!(programs[0].path, Path::new("/t/app-1"));
        assert_eq!(programs[0].dir, Path::new("/r/crates/confu-app"));
    }

    /// A program that stops before its first test counts as failed.
    #[test]
    fn a_program_says_how_many_tests_it_holds() {
        assert_eq!(held("\nrunning 226 tests\n....\n"), Some(226));
        assert_eq!(held("running 1 test\n"), Some(1));
        assert_eq!(held("dyld: no such library"), None);
    }

    #[test]
    fn a_program_that_fails_is_told_apart_from_one_that_passes() {
        let programs = vec![shell("a", "/nowhere"), shell("b", "/usr/bin/true")];
        let results = side_by_side(programs, 2);
        assert_eq!(results.len(), 2);
        assert!(results.iter().all(|r| r.held.is_none()));
    }

    #[test]
    fn the_slowest_of_the_last_run_starts_first_and_a_new_one_before_it() {
        let mut programs = ["quick", "slow", "new"].map(|name| shell(name, "/"));
        let last = times("0.4 quick\nnot a line\n37.1 slow\n");
        slowest_first(&mut programs, &last);
        assert_eq!(programs.map(|p| p.name), ["new", "slow", "quick"]);
    }
}
