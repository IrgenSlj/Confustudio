//! `cargo xtask check`: exactly what CI runs.

use crate::json::{self, Fields, Value};
use crate::{Result, layers, ledger, manual, mutants, output, realtime, root, run, tests, web};
use std::process::Command;

/// Licences a dependency may use (one alternative of an `OR` is enough).
const PERMISSIVE: &[&str] = &[
    "MIT",
    "MIT-0",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "Zlib",
    "0BSD",
    "BSL-1.0",
    "CC0-1.0",
    "Unlicense",
    "Unicode-3.0",
    "Unicode-DFS-2016",
];

/// The only external crates a workspace member may name, each with its
/// reason. Own, researched implementations come first: a crate joins this
/// list only where writing it is impractical, and only under a permissive
/// licence.
const ALLOWED_DEPENDENCIES: &[(&str, &str)] = &[
    (
        "libm",
        "float rounding and roots that `core` lacks in `no_std`; transcendentals use `confu_dsp::math`",
    ),
    (
        "egui",
        "the interface's layout, text shaping and tessellation (D4): a font shaper and an accessible widget toolkit are years of work",
    ),
    ("proptest", "test-only property testing with shrinking"),
    (
        "loom",
        "test-only model checking of the lock-free transfer (cfg loom)",
    ),
];

/// What one run covers. CI runs the four parts side by side, with the web
/// host's tests beside them, then holds the ledger's rows against their
/// results (`ledger judge`); together they are the whole gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    All,
    /// The guards over the source, and the tests of the crates with no part of
    /// their own.
    Tests,
    /// The interface's tests: the longest program of the gate.
    App,
    /// The render crate's tests: most of the gate's test time.
    Render,
    /// Clippy, the portable build, the mutants record, loom.
    Lints,
}

impl Part {
    pub fn named(name: &str) -> Result<Self> {
        match name {
            "tests" => Ok(Self::Tests),
            "app" => Ok(Self::App),
            "render" => Ok(Self::Render),
            "lints" => Ok(Self::Lints),
            _ => Err(format!("no part `{name}`: tests, app, render or lints")),
        }
    }

    /// The `cargo test` run of this part; the lints have none.
    fn tests(self) -> Option<Vec<&'static str>> {
        let which: &[&str] = match self {
            Self::All => &["--workspace"],
            Self::Tests => &["--workspace", "--exclude", RENDER, "--exclude", APP],
            Self::App => &["-p", APP],
            Self::Render => &["-p", RENDER],
            Self::Lints => return None,
        };
        // Documentation tests wait for the strict run: no crate has one, and
        // looking takes a second a crate.
        let flags = ["--locked", "--tests", "-q"];
        Some([&["test"], which, &flags].concat())
    }

    /// The name its results are saved under.
    fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Tests => "tests",
            Self::App => "app",
            Self::Render => "render",
            Self::Lints => "lints",
        }
    }

    fn covers(self, part: Self) -> bool {
        self == Self::All || self == part
    }
}

const APP: &str = "confu-app";
const RENDER: &str = "confu-render";

/// Runs the checks; `fast` skips clippy and the test suite. Lints, the
/// mutants record and loom are advice unless `strict`: until the product
/// ships, only format, build, tests and guards block a push (the nightly run
/// is strict).
pub fn all(part: Part, fast: bool, strict: bool) -> Result {
    let root = root();
    let mut advice = Vec::new();
    if part.covers(Part::Tests) {
        step("format", || {
            run(&root, "cargo", &["fmt", "--all", "--check"])
        })?;
        step("layers", layers::check)?;
        step("ledger", ledger::validate)?;
        step("manual", manual::check)?;
        step("licences", licences)?;
        step("fonts", fonts)?;
        step("ignored tests", no_ignored_tests)?;
        step("brands", brands)?;
        step("wall clock", no_wall_clock)?;
        step("deterministic DSP", deterministic_dsp)?;
        step("real-time crates", realtime::check)?;
    }
    if part.covers(Part::Lints) {
        note(&mut advice, strict, step("mutants", mutants::check))?;
        step("portable core", portable)?;
    }
    if fast {
        step("build", || {
            run(
                &root,
                "cargo",
                &["check", "--workspace", "--all-targets", "--locked"],
            )
        })?;
    } else {
        if part.covers(Part::Lints) {
            note(&mut advice, strict, step("clippy", clippy))?;
        }
        let run_tests = || match part.tests() {
            Some(args) => step("tests", || tests::run(part.name(), &args)),
            None => Ok(()),
        };
        if part == Part::All {
            // Results of an earlier run prove nothing about this one.
            let proof = root.join(ledger::PROOF);
            let _ = std::fs::remove_dir_all(&proof);
            // CI's web job, which holds the first download to its budget.
            // Its own tests time the engine, so they wait for the rest.
            let (ran, built) = std::thread::scope(|scope| {
                let built = scope.spawn(|| step("web build", web::ready));
                let ran = run_tests();
                (ran, built.join().expect("the web build does not panic"))
            });
            ran?;
            let site = built?;
            step("web tests", || web::test(&site, None))?;
            step("rows", || ledger::judge(&proof))?;
        } else {
            run_tests()?;
        }
        if strict && part.covers(Part::Tests) {
            step("documentation tests", || {
                run(
                    &root,
                    "cargo",
                    &["test", "--workspace", "--doc", "--locked", "-q"],
                )
            })?;
        }
        if part.covers(Part::Lints) {
            note(&mut advice, strict, step("loom", loom))?;
        }
    }
    for line in &advice {
        println!("check: advice: {line}");
    }
    println!("check: green");
    Ok(())
}

fn clippy() -> Result {
    let args = [
        "clippy",
        "--workspace",
        "--all-targets",
        "--locked",
        "--",
        "-D",
        "warnings",
    ];
    run(&root(), "cargo", &args)
}

/// Keeps a failed advice stage as a note unless `strict`.
fn note(advice: &mut Vec<String>, strict: bool, result: Result) -> Result {
    match result {
        Err(e) if !strict => {
            advice.push(e);
            Ok(())
        }
        other => other,
    }
}

/// Runs one stage. A stage that takes a second or more prints its time, so a
/// slow check shows where the time goes.
fn step<T>(name: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
    let start = std::time::Instant::now();
    let result = f().map_err(|e| format!("{name}: {e}"));
    let secs = start.elapsed().as_secs_f64();
    if secs >= 1.0 {
        println!("check: {name} {secs:.1} s");
    }
    result
}

struct Metadata {
    packages: Vec<Package>,
    workspace_members: Vec<String>,
}

struct Package {
    id: String,
    name: String,
    license: Option<String>,
    dependencies: Vec<Dependency>,
}

struct Dependency {
    name: String,
    /// Set for a path dependency (a workspace member).
    path: Option<String>,
}

impl Metadata {
    fn from_json(v: &Value) -> Result<Self> {
        let package = |p: &Value| -> Result<Package> {
            Ok(Package {
                id: p.text("id")?,
                name: p.text("name")?,
                license: p.maybe_text("license")?,
                dependencies: p
                    .list("dependencies")?
                    .iter()
                    .map(|d| {
                        Ok(Dependency {
                            name: d.text("name")?,
                            path: d.maybe_text("path")?,
                        })
                    })
                    .collect::<Result<_>>()?,
            })
        };
        Ok(Self {
            packages: v
                .list("packages")?
                .iter()
                .map(package)
                .collect::<Result<_>>()?,
            workspace_members: v.texts("workspace_members")?,
        })
    }
}

fn permissive(expr: &str) -> bool {
    let expr = expr.replace(['(', ')'], "");
    expr.split(" AND ").all(|part| {
        part.split(" OR ")
            .flat_map(|alt| alt.split('/'))
            .any(|alt| PERMISSIVE.contains(&alt.trim()))
    })
}

fn licences() -> Result {
    let json = output(
        &root(),
        "cargo",
        &["metadata", "--format-version", "1", "--locked"],
    )?;
    let meta = Metadata::from_json(&json::parse(&json)?)?;
    let unlisted: Vec<String> = meta
        .packages
        .iter()
        .filter(|p| meta.workspace_members.contains(&p.id))
        .flat_map(|p| {
            p.dependencies
                .iter()
                .filter(|d| d.path.is_none())
                .filter(|d| !ALLOWED_DEPENDENCIES.iter().any(|(name, _)| *name == d.name))
                .map(move |d| format!("{} -> {}", p.name, d.name))
        })
        .collect();
    if !unlisted.is_empty() {
        return Err(format!(
            "dependencies not in ALLOWED_DEPENDENCIES (write our own, or add one with its reason): {}",
            unlisted.join(", ")
        ));
    }
    let bad: Vec<String> = meta
        .packages
        .iter()
        .filter(|p| !meta.workspace_members.contains(&p.id))
        .filter(|p| !p.license.as_deref().is_some_and(permissive))
        .map(|p| {
            format!(
                "{} ({})",
                p.name,
                p.license.as_deref().unwrap_or("no SPDX licence")
            )
        })
        .collect();
    if bad.is_empty() {
        Ok(())
    } else {
        Err(format!("not permissive: {}", bad.join(", ")))
    }
}

/// Fails, quoting the lines, when tracked files matching `paths` contain the
/// extended regex `pattern`.
/// Every font the product ships is under the SIL Open Font License 1.1
/// with no Reserved Font Name, so subsetting and converting it stay free:
/// `assets/fonts/<Family>-….<ext>` needs `licenses/OFL-<Family>.txt`.
fn fonts() -> Result {
    let dir = root().join("assets/fonts");
    let entries = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut bad = Vec::new();
    for entry in entries {
        let name = entry.map_err(|e| e.to_string())?.file_name();
        let name = name.to_string_lossy();
        let is_font = [".ttf", ".otf", ".woff", ".woff2"]
            .iter()
            .any(|ext| name.ends_with(ext));
        if !is_font {
            continue;
        }
        let family = name.split(['-', '.']).next().unwrap_or_default();
        let licence = dir.join(format!("licenses/OFL-{family}.txt"));
        let Ok(text) = std::fs::read_to_string(&licence) else {
            bad.push(format!("{name}: no licenses/OFL-{family}.txt"));
            continue;
        };
        let Some((head, _)) = text.split_once(
            "This Font Software is licensed under the SIL Open Font License, Version 1.1.",
        ) else {
            bad.push(format!("{name}: OFL-{family}.txt is not the OFL 1.1"));
            continue;
        };
        if head.to_lowercase().contains("reserved font name") {
            bad.push(format!("{name}: OFL-{family}.txt reserves a font name"));
        }
    }
    if bad.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "each font needs the OFL 1.1 with no Reserved Font Name: {}",
            bad.join(", ")
        ))
    }
}

fn forbid(pattern: &str, paths: &[&str], why: &str) -> Result {
    let mut args = vec!["grep", "-n", "-E", pattern, "--"];
    args.extend(paths);
    let out = Command::new("git")
        .args(&args)
        .current_dir(root())
        .output()
        .map_err(|e| e.to_string())?;
    if out.stdout.is_empty() {
        Ok(())
    } else {
        Err(format!("{why}:\n{}", String::from_utf8_lossy(&out.stdout)))
    }
}

fn no_ignored_tests() -> Result {
    forbid(
        r"#\[ignore",
        &["*.rs", ":!xtask"],
        "ignored tests are not allowed",
    )
}

/// Fused multiply-add and relaxed SIMD round differently per target, so
/// native and WASM would render different bits (B8).
fn deterministic_dsp() -> Result {
    forbid(
        r"mul_add|relaxed[-_]simd|relaxed_[a-z]|\+fma",
        &["crates/*.rs", ".cargo/*", "crates/*/Cargo.toml"],
        "fused or relaxed arithmetic breaks bit-identical renders (B8)",
    )
}

/// Greps tracked files for the local brand list (`lab/research/brands.txt`,
/// one extended regex per line). The list stays out of the repository.
fn brands() -> Result {
    let list = root().join("lab/research/brands.txt");
    if !list.exists() {
        println!("brands: skipped (no local list)");
        return Ok(());
    }
    let list = list.to_str().ok_or("path is not UTF-8")?.to_owned();
    let out = Command::new("git")
        .args(["grep", "-I", "-n", "-w", "-E", "-f", &list])
        .current_dir(root())
        .output()
        .map_err(|e| e.to_string())?;
    if out.stdout.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "brand names in tracked files:\n{}",
            String::from_utf8_lossy(&out.stdout)
        ))
    }
}

/// Layers 0–5 build for wasm32 (portable core).
fn portable() -> Result {
    let crates = layers::portable()?;
    if crates.is_empty() {
        return Ok(());
    }
    let mut args = vec!["check", "--locked", "--target", "wasm32-unknown-unknown"];
    for name in &crates {
        args.extend(["-p", name.as_str()]);
    }
    run(&root(), "cargo", &args)
}

/// Files allowed to read the wall clock: animation, tooling (the browser
/// journeys' timeouts and timings), CPU measurement (the browser worklet times its
/// blocks, B10, the page its frames and its events' stamps, G3, and the
/// edit-time and wave budgets, F4, and a cancelled job's, E3)
/// and the control host, which dates jobs and waits for the person's window;
/// none places a sound.
const WALL_CLOCK_ALLOWED: &[&str] = &[
    ":!crates/confu-web/js/worklet.js",
    ":!crates/confu-web/js/stopwatch.js",
    ":!xtask",
    ":!crates/confu-cli/src/serve.rs",
    ":!crates/confu-cli/src/live.js",
    ":!crates/confu-cli/tests/budget.rs",
    ":!crates/confu-render/tests/cpu.rs",
    ":!crates/confu-app/tests/budget.rs",
    ":!crates/confu-media/tests/budget.rs",
    ":!crates/confu-widgets/tests/budget.rs",
    ":!crates/confu-web/js/test/budget.test.js",
    ":!crates/confu-web/js/test/browser.js",
    ":!crates/confu-web/js/test/heard.js",
    ":!crates/confu-web/js/test/live.js",
    ":!crates/confu-render/tests/stage.rs",
    ":!crates/confu-render/examples",
];

/// The engine frame is the only time (A1); the wall clock drives animation.
fn no_wall_clock() -> Result {
    let mut paths = vec!["*.rs", "*.ts", "*.js"];
    paths.extend(WALL_CLOCK_ALLOWED);
    forbid(
        r"(Instant|SystemTime)::now|performance\.now|Date\.now",
        &paths,
        "wall-clock reads outside animation (A1)",
    )
}

/// Tests the real-time primitives, then model-checks them.
pub fn rt() -> Result {
    run(
        &root(),
        "cargo",
        &["test", "--locked", "--release", "-p", "confu-rt"],
    )?;
    loom()
}

/// Model-checks the real-time primitives under every interleaving.
fn loom() -> Result {
    let status = Command::new("cargo")
        .args([
            "test",
            "--locked",
            "--release",
            "-p",
            "confu-rt",
            "--test",
            "loom",
        ])
        .args(["--target-dir", "target/loom"])
        .env("RUSTFLAGS", "--cfg loom")
        .current_dir(root())
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("loom found an interleaving that fails".into())
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// CI's parts leave no crate's tests out.
    #[test]
    fn the_parts_run_every_test_between_them() {
        let run = |part: &str| Part::named(part).unwrap().tests();
        let rest = run("tests").unwrap();
        assert_eq!(rest[1..4], ["--workspace", "--exclude", RENDER]);
        assert_eq!(rest[4..6], ["--exclude", APP]);
        assert_eq!(run("app").unwrap()[1..3], ["-p", APP]);
        assert_eq!(run("render").unwrap()[1..3], ["-p", RENDER]);
        assert_eq!(run("lints"), None);
        assert_eq!(Part::All.tests().unwrap()[1], "--workspace");
        assert!(Part::named("all").is_err());
    }
}
