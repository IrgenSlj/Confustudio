//! The gate's test run. Cargo builds every test program in one go; then
//! several run side by side, as each spends part of its time on one core.
//! A program that passes prints one line, one that fails its whole output.

use crate::json::{self, Fields};
use crate::{Result, output, root};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Instant;

/// How many programs run at once. Most share their tests out over the cores
/// themselves, and the machine has other work.
const AT_ONCE: usize = 2;

/// The programs that time their own work: each runs alone, after the rest.
const TIMED: &str = "budget";

struct Program {
    /// Its crate and target, as `confu-app/app`.
    name: String,
    path: PathBuf,
    /// The crate's folder, where cargo would run it.
    dir: PathBuf,
}

/// Runs the programs that `cargo <args>` builds and returns how many tests
/// they hold. One that fails does not hide the results of the rest.
pub fn run(args: &[&str]) -> Result<u64> {
    let (timed, rest): (Vec<_>, Vec<_>) = (build(args)?.into_iter()).partition(|p| {
        p.path
            .file_name()
            .is_some_and(|f| f.to_string_lossy().starts_with(TIMED))
    });
    let results = [side_by_side(rest, AT_ONCE), side_by_side(timed, 1)].concat();
    let failed: Vec<&str> = (results.iter())
        .filter_map(|(name, count)| count.is_none().then_some(name.as_str()))
        .collect();
    if failed.is_empty() {
        Ok(results.iter().filter_map(|(_, count)| *count).sum())
    } else {
        Err(format!("failed in {}", failed.join(", ")))
    }
}

/// How many tests the programs that `cargo <args>` builds hold.
pub fn count(args: &[&str]) -> Result<u64> {
    let mut count = 0;
    for p in build(args)? {
        let list = output(
            &p.dir,
            &p.path.to_string_lossy(),
            &["--list", "--format", "terse"],
        )?;
        let list = String::from_utf8_lossy(&list);
        count += list.lines().filter(|l| l.ends_with(": test")).count() as u64;
    }
    Ok(count)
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
        programs.push(Program {
            name: format!("{package}/{}", message.field("target")?.text("name")?),
            path: PathBuf::from(path),
            dir,
        });
    }
    Ok(programs)
}

/// Runs `programs`, `at_once` at a time: each one's name and how many tests
/// it holds, or `None` if it failed.
fn side_by_side(programs: Vec<Program>, at_once: usize) -> Vec<(String, Option<u64>)> {
    let next = Mutex::new(programs.into_iter());
    let results = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..at_once {
            scope.spawn(|| {
                while let Some(p) = { next.lock().unwrap().next() } {
                    let count = one(&p);
                    results.lock().unwrap().push((p.name, count));
                }
            });
        }
    });
    results.into_inner().unwrap()
}

fn one(p: &Program) -> Option<u64> {
    let start = Instant::now();
    let out = Command::new(&p.path).arg("-q").current_dir(&p.dir).output();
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
    let count = held(&text).filter(|_| passed);
    match count {
        Some(0) => {}
        Some(n) => println!("tests: {} {n} in {secs:.1} s", p.name),
        None => println!("{text}\ntests: {} FAILED", p.name),
    }
    count
}

/// How many tests a program said it runs, the ignored ones included.
fn held(text: &str) -> Option<u64> {
    let line = text.lines().find_map(|l| l.strip_prefix("running "))?;
    line.split(' ').next()?.parse().ok()
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_run_takes_the_test_programs_from_cargos_messages() {
        let artifact = |name: &str, executable: &str, test: bool| {
            format!(
                r#"{{"reason":"compiler-artifact","manifest_path":"/r/crates/confu-app/Cargo.toml","target":{{"name":"{name}"}},"profile":{{"test":{test}}},"executable":{executable}}}"#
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
        let shell = |name: &str, path: &str| Program {
            name: name.into(),
            path: path.into(),
            dir: "/".into(),
        };
        let results = side_by_side(vec![shell("a", "/nowhere"), shell("b", "/usr/bin/true")], 2);
        assert_eq!(results.len(), 2);
        assert!(results.iter().all(|(_, count)| count.is_none()));
    }
}
