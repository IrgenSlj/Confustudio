//! Mutation testing (G2): plants one small fault at a time in the engine
//! core and runs the tests; a fault no test notices marks code whose
//! behaviour nothing checks.
//!
//! The faults are the classic operators: a comparison loses or gains its
//! boundary or flips (`<` and `<=`, `==` and `!=`), arithmetic swaps its
//! inverse, `&&` and `||` swap, a `!` goes, a `bool` function answers a
//! constant and a function returning nothing does nothing. They are found
//! on the source text, which `rustfmt` lays out (binary operators between
//! spaces), with comments, strings and test items blanked. A mutant that
//! does not compile is unviable and costs only its build.
//!
//! Each worker owns a copy of the tracked tree and a target directory under
//! `target/mutants`, so the checkout is never touched. Suites run cheapest
//! first; a mutant that outlives every suite survives. A survivor that is
//! equivalent to the original (no test could notice it) is listed with its
//! reason in `tests/mutants/equivalent.json`.
//!
//! A function whose every mutant is caught, or listed, is recorded in
//! `tests/mutants/record.json` by a hash of its text. A run tests only the
//! functions not recorded, and `--check` fails while one is. Whether a
//! fault is caught also depends on code and tests elsewhere, so `--all`
//! runs every mutant again before a milestone closes.

use crate::json::{self, Fields, Value};
use crate::realtime::{code_only, without_tests};
use crate::{Result, output, root, sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// The engine core: what the audio thread runs every block.
const CORE: &[&str] = &[
    "crates/confu-engine/src/lib.rs",
    "crates/confu-engine/src/bypass.rs",
    "crates/confu-engine/src/guard.rs",
    "crates/confu-engine/src/latency.rs",
    "crates/confu-engine/src/live.rs",
    "crates/confu-engine/src/metronome.rs",
    "crates/confu-engine/src/midi.rs",
    "crates/confu-engine/src/modulation.rs",
    "crates/confu-engine/src/process.rs",
    "crates/confu-engine/src/receive.rs",
    "crates/confu-engine/src/repeat.rs",
    "crates/confu-engine/src/readout.rs",
    "crates/confu-engine/src/transport.rs",
    "crates/confu-sdk/src/curve.rs",
];

/// What cargo builds, then the tests to run: all when empty.
type Suite = (&'static [&'static str], &'static [&'static str]);

/// Test suites, cheapest first: the engine's own tests and the curves', the
/// renders that test the engine's behaviour and the oracle, then every
/// render and song test.
const SUITES: &[Suite] = &[
    (
        &["-p", "confu-engine", "-p", "confu-sdk", "--lib", "--tests"],
        &[],
    ),
    (
        &["-p", "confu-render", "--test", "render", "--test", "stage"],
        &[
            "engine::",
            "bypass::",
            "midi_out::",
            "pattern_b2_",
            "tempo::",
            "latency::",
            "overload::",
            "realtime::",
            "silence::",
            "golden::",
        ],
    ),
    (
        &["-p", "confu-render", "-p", "confu-song", "--lib", "--tests"],
        &[],
    ),
];

/// Tests that time the machine: workers running side by side make them
/// fail without any fault planted.
const TIMED: &[&str] = &["stays_within", "install_fits"];

const EQUIVALENT: &str = "tests/mutants/equivalent.json";
const RECORD: &str = "tests/mutants/record.json";

/// Per core file, the units (`name hash`) whose mutants were all caught.
type Record = BTreeMap<String, BTreeSet<String>>;

/// Binary operators and what each becomes.
const SWAPS: &[(&str, &str)] = &[
    (" < ", " <= "),
    (" <= ", " < "),
    (" > ", " >= "),
    (" >= ", " > "),
    (" == ", " != "),
    (" != ", " == "),
    (" + ", " - "),
    (" - ", " + "),
    (" * ", " / "),
    (" / ", " * "),
    (" % ", " / "),
    (" += ", " -= "),
    (" -= ", " += "),
    (" *= ", " /= "),
    (" /= ", " *= "),
    (" && ", " || "),
    (" || ", " && "),
];

/// One planted fault: chars `start..end` of the file become `to`.
#[derive(Clone, Debug)]
pub struct Mutant {
    file: &'static str,
    line: usize,
    /// The line, trimmed: how an equivalent names it.
    text: String,
    function: String,
    /// What the record keeps the mutant under: its function, or outside
    /// one its line, as a name and a hash of the text.
    unit: String,
    start: usize,
    end: usize,
    from: String,
    to: String,
}

impl Mutant {
    /// What the mutant does, e.g. `< → <=` or `body → true`.
    fn change(&self) -> String {
        format!("{} → {}", self.from.trim(), self.to.trim())
    }

    fn apply(&self, text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut out: String = chars[..self.start].iter().collect();
        out.push_str(&self.to);
        out.extend(&chars[self.end..]);
        out
    }
}

struct Equivalent {
    file: String,
    line: String,
    change: String,
}

impl Equivalent {
    fn matches(&self, m: &Mutant) -> bool {
        self.file == m.file && self.line == m.text && self.change == m.change()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Caught,
    Missed,
    Unviable,
    Timeout,
}

/// `mutants [--list | --check] [--all] [--jobs N] [FILE...]`.
pub fn cli(args: &[&str]) -> Result {
    let (mut list, mut check, mut all) = (false, false, false);
    let mut jobs = std::thread::available_parallelism().map_or(1, |n| n.get() / 2);
    let mut files = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match *arg {
            "--list" => list = true,
            "--check" => check = true,
            "--all" => all = true,
            "--jobs" => {
                jobs = args
                    .next()
                    .and_then(|n| n.parse().ok())
                    .ok_or("--jobs takes a number")?;
            }
            file => files.push(
                CORE.iter()
                    .copied()
                    .find(|c| c == &file)
                    .ok_or_else(|| format!("{file} is not in the engine core"))?,
            ),
        }
    }
    if check {
        return self::check();
    }
    if files.is_empty() {
        files = CORE.to_vec();
    }
    let core = core()?;
    let record = read_record()?;
    let recorded = |m: &Mutant| record.get(m.file).is_some_and(|r| r.contains(&m.unit));
    if list {
        let listed: Vec<&Mutant> = core.iter().filter(|m| files.contains(&m.file)).collect();
        for m in &listed {
            let mark = if recorded(m) { ' ' } else { '*' };
            println!("{mark} {}:{} {} {}", m.file, m.line, m.function, m.change());
        }
        let open = listed.iter().filter(|m| !recorded(m)).count();
        println!(
            "{} mutants, {open} (*) not recorded as caught",
            listed.len()
        );
        return Ok(());
    }
    run(core, record, &files, all, jobs)
}

/// Fails unless the record holds exactly the core's units and every listed
/// equivalent still names a mutant. Runs nothing.
pub fn check() -> Result {
    let core = core()?;
    let mut problems = compare(&units(&core), &read_record()?);
    problems.extend(unknown(&read_equivalents()?, &core));
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "the engine core changed since its mutants ran (G2): run `cargo xtask mutants`\n{}",
            problems.join("\n")
        ))
    }
}

fn core() -> Result<Vec<Mutant>> {
    let mut core = Vec::new();
    for file in CORE {
        let text =
            std::fs::read_to_string(root().join(file)).map_err(|e| format!("{file}: {e}"))?;
        core.extend(generate(file, &text));
    }
    Ok(core)
}

/// Runs the mutants of `files` not yet recorded (`all`: every one),
/// records each unit whose mutants are all caught, and fails on a survivor
/// not listed as equivalent.
fn run(core: Vec<Mutant>, mut record: Record, files: &[&str], all: bool, jobs: usize) -> Result {
    let equivalent = read_equivalents()?;
    let mut problems = unknown(&equivalent, &core);
    // The record keeps only what the core still holds.
    let current = units(&core);
    for (file, keys) in &mut record {
        keys.retain(|k| current.get(file.as_str()).is_some_and(|u| u.contains(k)));
    }
    let recorded = |m: &Mutant| record.get(m.file).is_some_and(|r| r.contains(&m.unit));
    let mutants: Vec<Mutant> = core
        .into_iter()
        .filter(|m| files.contains(&m.file) && (all || !recorded(m)))
        .collect();
    // A unit run again earns its place again.
    let mut left: BTreeMap<(&str, String), (usize, bool)> = BTreeMap::new();
    for m in &mutants {
        if let Some(keys) = record.get_mut(m.file) {
            keys.remove(&m.unit);
        }
        left.entry((m.file, m.unit.clone())).or_insert((0, true)).0 += 1;
    }
    record.retain(|_, keys| !keys.is_empty());
    write_record(&record)?;
    if mutants.is_empty() {
        println!("every mutant of the core is recorded as caught");
        return if problems.is_empty() {
            Ok(())
        } else {
            Err(problems.join("\n"))
        };
    }
    let started = Instant::now();
    let workers = jobs.clamp(1, mutants.len());
    let trees: Vec<Tree> = std::thread::scope(|scope| {
        let prepared: Vec<_> = (0..workers)
            .map(|i| scope.spawn(move || Tree::prepare(i)))
            .collect();
        prepared
            .into_iter()
            .map(|p| p.join().unwrap_or_else(|_| Err("a worker panicked".into())))
            .collect::<Result<_>>()
    })?;
    println!(
        "{} mutants in {} units, {} workers; baseline {:?}",
        mutants.len(),
        left.len(),
        workers,
        trees[0].baseline
    );
    let next = AtomicUsize::new(0);
    let progress = Mutex::new((record, left, Vec::new()));
    std::thread::scope(|scope| {
        for tree in &trees {
            let (next, progress, mutants, equivalent) = (&next, &progress, &mutants, &equivalent);
            scope.spawn(move || {
                while let Some(m) = mutants.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let outcome = tree.test(m);
                    let missed = outcome == Outcome::Missed;
                    if missed {
                        println!(
                            "survived: {}:{} {} {}",
                            m.file,
                            m.line,
                            m.function,
                            m.change()
                        );
                    }
                    let mut p = progress.lock().unwrap();
                    let (record, left, results) = &mut *p;
                    let unit = left.get_mut(&(m.file, m.unit.clone())).expect("counted");
                    unit.0 -= 1;
                    unit.1 &= !missed || equivalent.iter().any(|e| e.matches(m));
                    if *unit == (0, true) {
                        record
                            .entry(m.file.to_string())
                            .or_default()
                            .insert(m.unit.clone());
                        if let Err(e) = write_record(record) {
                            eprintln!("{e}");
                        }
                    }
                    results.push((m.clone(), outcome));
                }
            });
        }
    });
    let (_, _, results) = progress.into_inner().unwrap();
    let count = |o: Outcome| results.iter().filter(|(_, r)| *r == o).count();
    println!(
        "caught {}, timeout {}, unviable {}, missed {} in {:?}",
        count(Outcome::Caught),
        count(Outcome::Timeout),
        count(Outcome::Unviable),
        count(Outcome::Missed),
        started.elapsed()
    );
    problems.extend(judge(&results, &equivalent));
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "mutants no test catches (G2): add a test that does, or list an equivalent one in {EQUIVALENT}\n{}",
            problems.join("\n")
        ))
    }
}

/// Survivors not listed as equivalent, and listed ones that were run and
/// caught.
fn judge(results: &[(Mutant, Outcome)], equivalent: &[Equivalent]) -> Vec<String> {
    let mut problems = Vec::new();
    for (m, outcome) in results {
        if *outcome == Outcome::Missed && !equivalent.iter().any(|e| e.matches(m)) {
            problems.push(format!(
                "{}:{} in {}: {} survived\n    {}",
                m.file,
                m.line,
                m.function,
                m.change(),
                m.text
            ));
        }
    }
    for e in equivalent {
        let ended = results
            .iter()
            .find(|(m, outcome)| e.matches(m) && *outcome != Outcome::Missed);
        if let Some((_, outcome)) = ended {
            // An equivalent mutant runs as long as the original: a timeout
            // is more often a loaded machine than a stale entry.
            let how = if *outcome == Outcome::Timeout {
                "timed out: rerun its file alone to tell a loaded machine from a stale entry"
            } else {
                "no longer survives"
            };
            problems.push(format!(
                "{EQUIVALENT}: {} `{}` {} {how}",
                e.file, e.line, e.change
            ));
        }
    }
    problems
}

/// Listed equivalents that are no mutant of the core.
fn unknown(equivalent: &[Equivalent], core: &[Mutant]) -> Vec<String> {
    equivalent
        .iter()
        .filter(|e| !core.iter().any(|m| e.matches(m)))
        .map(|e| {
            format!(
                "{EQUIVALENT}: {} `{}` {} is no mutant of the core",
                e.file, e.line, e.change
            )
        })
        .collect()
}

/// The units of `mutants`, per file.
fn units(mutants: &[Mutant]) -> BTreeMap<&'static str, BTreeSet<String>> {
    let mut out: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for m in mutants {
        out.entry(m.file).or_default().insert(m.unit.clone());
    }
    out
}

/// Units of the core the record lacks, and records of units it no longer
/// has.
fn compare(units: &BTreeMap<&'static str, BTreeSet<String>>, record: &Record) -> Vec<String> {
    let mut problems = Vec::new();
    for (file, keys) in units {
        for key in keys {
            if !record.get(*file).is_some_and(|r| r.contains(key)) {
                problems.push(format!("{file}: `{key}` is not recorded"));
            }
        }
    }
    for (file, keys) in record {
        for key in keys {
            if !units.get(file.as_str()).is_some_and(|u| u.contains(key)) {
                problems.push(format!("{RECORD}: {file} `{key}` is not in the core"));
            }
        }
    }
    problems
}

fn read_equivalents() -> Result<Vec<Equivalent>> {
    json::read(EQUIVALENT)?
        .as_array()
        .ok_or(format!("{EQUIVALENT}: not an array"))?
        .iter()
        .map(|e| {
            if e.text("reason")?.trim().is_empty() {
                return Err("an equivalent needs its reason".to_string());
            }
            Ok(Equivalent {
                file: e.text("file")?,
                line: e.text("line")?,
                change: e.text("change")?,
            })
        })
        .collect::<Result<Vec<_>>>()
        .map_err(|e| format!("{EQUIVALENT}: {e}"))
}

fn read_record() -> Result<Record> {
    let value = json::read(RECORD)?;
    let object = value
        .as_object()
        .ok_or(format!("{RECORD}: not an object"))?;
    object
        .iter()
        .map(|(file, keys)| {
            let keys = keys
                .as_array()
                .ok_or(format!("{RECORD}: {file} is not an array"))?
                .iter()
                .map(|k| {
                    k.as_str()
                        .map(str::to_string)
                        .ok_or(format!("{RECORD}: {file} holds a non-string"))
                })
                .collect::<Result<_>>()?;
            Ok((file.clone(), keys))
        })
        .collect()
}

fn write_record(record: &Record) -> Result {
    let value = Value::Object(
        record
            .iter()
            .map(|(file, keys)| {
                let keys = keys.iter().map(|k| Value::String(k.clone())).collect();
                (file.clone(), Value::Array(keys))
            })
            .collect(),
    );
    std::fs::write(root().join(RECORD), value.pretty() + "\n").map_err(|e| format!("{RECORD}: {e}"))
}

/// Every mutant of `text`, in file order.
pub fn generate(file: &'static str, text: &str) -> Vec<Mutant> {
    let code: Vec<char> = without_tests(&code_only(text)).chars().collect();
    let original: Vec<char> = text.chars().collect();
    assert_eq!(
        code.len(),
        original.len(),
        "{file}: blanking keeps positions"
    );
    let unit = |name: &str, chars: &[char]| {
        let text: String = chars.iter().collect();
        format!("{name} {}", &sha256::hex(text.as_bytes())[..16])
    };
    let lines = line_starts(&code);
    let mut out = Vec::new();
    // The function being read: its name, unit, and its body's braces.
    let mut function: Option<(String, String, usize, usize)> = None;
    for (n, &start) in lines.iter().enumerate() {
        let end = lines.get(n + 1).map_or(code.len(), |&next| next - 1);
        if function.as_ref().is_some_and(|f| start > f.3) {
            function = None;
        }
        let source: String = original[start..end].iter().collect();
        let at = |function: &str, unit: &str, span: (usize, usize), from: &str, to: &str| Mutant {
            file,
            line: n + 1,
            text: source.trim().to_string(),
            function: function.to_string(),
            unit: unit.to_string(),
            start: span.0,
            end: span.1,
            from: from.to_string(),
            to: to.to_string(),
        };
        let line: String = code[start..end].iter().collect();
        let trimmed = line.trim_start();
        if let Some(name) = fn_name(trimmed) {
            if let Some((open, close)) = body(&code, start) {
                let key = unit(&name, &original[start..=close]);
                let header: String = code[start..open].iter().collect();
                let inside: String = code[open + 1..close].iter().collect();
                for to in bodies(&header, &inside) {
                    out.push(at(&name, &key, (open, close + 1), "body", to));
                }
                function = Some((name, key, open, close));
            }
            continue;
        }
        if arid(trimmed) {
            continue;
        }
        let (name, key) = match &function {
            // A signature holds types, not operators.
            Some(f) if start < f.2 => continue,
            Some(f) => (f.0.clone(), f.1.clone()),
            None => (String::new(), unit("line", &original[start..end])),
        };
        let chars: Vec<char> = line.chars().collect();
        for (from, to) in SWAPS {
            let pattern: Vec<char> = from.chars().collect();
            for col in 0..chars.len().saturating_sub(pattern.len() - 1) {
                if chars[col..col + pattern.len()] == pattern[..] && !bound(&chars, col, from) {
                    let span = (start + col, start + col + pattern.len());
                    out.push(at(&name, &key, span, from, to));
                }
            }
        }
        for col in 0..chars.len() {
            if negation(&chars, col) {
                out.push(at(&name, &key, (start + col, start + col + 1), "!", ""));
            }
        }
    }
    out
}

fn line_starts(code: &[char]) -> Vec<usize> {
    std::iter::once(0)
        .chain(
            code.iter()
                .enumerate()
                .filter(|(_, c)| **c == '\n')
                .map(|(i, _)| i + 1),
        )
        .filter(|&i| i < code.len())
        .collect()
}

/// Lines whose faults are not behaviour: assertions and declarations.
fn arid(line: &str) -> bool {
    ["assert", "debug_assert", "#[", "use ", "pub use "]
        .iter()
        .any(|p| line.starts_with(p))
}

/// An operator that is not one: `+` between trait bounds, `||` opening a
/// closure, `*` and `-` that are unary.
fn bound(chars: &[char], col: usize, op: &str) -> bool {
    let line: String = chars.iter().collect();
    let before = chars[..col].iter().rev().find(|c| **c != ' ');
    match op {
        " + " => line.contains("impl ") || line.contains("dyn ") || line.contains("where"),
        " || " => {
            let word: String = chars[..col]
                .iter()
                .rev()
                .take_while(|c| c.is_alphanumeric())
                .collect();
            word == "evom" || matches!(before, Some('(' | ',' | '=' | '|') | None)
        }
        " * " | " - " => matches!(before, Some('(' | ',' | '=' | '[') | None),
        _ => false,
    }
}

/// A logical `!` before an operand: not `!=`, and not a macro's.
fn negation(chars: &[char], col: usize) -> bool {
    chars[col] == '!'
        && chars
            .get(col + 1)
            .is_some_and(|c| c.is_alphabetic() || matches!(c, '(' | '*' | '&' | '_'))
        && col
            .checked_sub(1)
            .is_none_or(|p| matches!(chars[p], ' ' | '(' | '[' | '&' | '|' | ','))
}

/// The function a line declares, if it does.
fn fn_name(line: &str) -> Option<String> {
    let rest = [
        "pub(crate) fn ",
        "pub(super) fn ",
        "pub fn ",
        "const fn ",
        "pub const fn ",
        "fn ",
    ]
    .iter()
    .find_map(|p| line.strip_prefix(p))?;
    let name: String = rest
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

/// The braces of the body of the function declared at `start`, if it
/// has one.
fn body(code: &[char], start: usize) -> Option<(usize, usize)> {
    // Outside brackets: `[f32; 4]` in a signature does not end it.
    let mut nested = 0;
    let open = (start..code.len()).find(|&i| {
        match code[i] {
            '(' | '[' => nested += 1,
            ')' | ']' => nested -= 1,
            _ => {}
        }
        nested == 0 && matches!(code[i], '{' | ';')
    })?;
    if code[open] == ';' {
        return None;
    }
    let mut depth = 0;
    let close = (open..code.len()).find(|&i| {
        match code[i] {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        depth == 0
    })?;
    Some((open, close))
}

/// What a body becomes: a `bool` function answers each constant, one
/// returning nothing does nothing (constructors aside).
fn bodies(header: &str, inside: &str) -> &'static [&'static str] {
    let header = header.split_whitespace().collect::<Vec<_>>().join(" ");
    if inside.trim().is_empty() {
        return &[];
    }
    match header.rsplit_once(") -> ").map(|(_, r)| r.trim()) {
        Some("bool") => &["{ true }", "{ false }"],
        None if !header.contains("fn new") => &["{}"],
        _ => &[],
    }
}

/// Deletes every file under `dir` that is not in `kept`.
fn prune(dir: &Path, kept: &BTreeSet<PathBuf>) -> Result<()> {
    let failed = |e: std::io::Error| format!("{}: {e}", dir.display());
    for entry in std::fs::read_dir(dir).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let path = entry.path();
        if entry.file_type().map_err(failed)?.is_dir() {
            prune(&path, kept)?;
        } else if !kept.contains(&path) {
            std::fs::remove_file(&path).map_err(failed)?;
        }
    }
    Ok(())
}

/// A worker's copy of the tree, its target directory and suite timeouts.
struct Tree {
    dir: PathBuf,
    target: PathBuf,
    baseline: Vec<Duration>,
}

impl Tree {
    /// Copies the tracked files, then runs every suite unmutated: each
    /// must pass, and its time sets the mutant's timeout.
    fn prepare(index: usize) -> Result<Self> {
        let base = root().join("target/mutants");
        let dir = base.join(format!("tree-{index}"));
        let target = base.join(format!("target-{index}"));
        let listed = output(&root(), "git", &["ls-files", "-z"])?;
        let mut kept = BTreeSet::new();
        for path in listed.split(|b| *b == 0).filter(|p| !p.is_empty()) {
            let path = std::str::from_utf8(path).map_err(|e| e.to_string())?;
            let from = root().join(path);
            if !from.is_file() {
                continue;
            }
            let to = dir.join(path);
            kept.insert(to.clone());
            let bytes = std::fs::read(&from).map_err(|e| format!("{path}: {e}"))?;
            if std::fs::read(&to).ok().as_deref() != Some(&bytes[..]) {
                std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
                std::fs::write(&to, &bytes).map_err(|e| format!("{}: {e}", to.display()))?;
            }
        }
        // A file that has moved would build beside its old self.
        prune(&dir, &kept)?;
        let mut tree = Self {
            dir,
            target,
            baseline: Vec::new(),
        };
        for suite in SUITES {
            if let Err(log) = tree.build(suite) {
                return Err(format!("the unmutated tree does not build:\n{log}"));
            }
            let started = Instant::now();
            match tree.cargo(&tree.args("test", suite), Duration::from_secs(3600)) {
                Run::Passed => tree.baseline.push(started.elapsed()),
                Run::Failed(log) => {
                    return Err(format!("the unmutated tree fails its tests:\n{log}"));
                }
                Run::TimedOut => return Err("the unmutated tree timed out".into()),
            }
        }
        Ok(tree)
    }

    /// Plants `m`, builds and runs the suites in turn, and restores the file.
    fn test(&self, m: &Mutant) -> Outcome {
        let path = self.dir.join(m.file);
        let original = std::fs::read_to_string(&path).expect("the tree holds the file");
        std::fs::write(&path, m.apply(&original)).expect("the tree is writable");
        let mut outcome = Outcome::Missed;
        for (suite, base) in SUITES.iter().zip(&self.baseline) {
            if self.build(suite).is_err() {
                outcome = Outcome::Unviable;
                break;
            }
            // A fault that loops forever ends at a few times the clean run.
            let limit = *base * 4 + Duration::from_secs(20);
            match self.cargo(&self.args("test", suite), limit) {
                Run::Passed => continue,
                Run::Failed(_) => outcome = Outcome::Caught,
                Run::TimedOut => outcome = Outcome::Timeout,
            }
            break;
        }
        std::fs::write(&path, original).expect("the tree is writable");
        outcome
    }

    fn build(&self, suite: &Suite) -> std::result::Result<(), String> {
        match self.cargo(&self.args("build", suite), Duration::from_secs(1800)) {
            Run::Passed => Ok(()),
            Run::Failed(log) => Err(log),
            Run::TimedOut => Err("the build timed out".into()),
        }
    }

    /// `cargo test` arguments: `build` compiles the suite's tests only,
    /// `test` runs them, doctests and timed tests left out.
    fn args(&self, phase: &str, (built, tests): &Suite) -> Vec<String> {
        let mut args: Vec<String> = ["test", "--locked", "-q"].map(String::from).to_vec();
        args.extend(built.iter().map(|s| (*s).to_string()));
        if phase == "build" {
            args.push("--no-run".into());
        } else {
            args.push("--".into());
            args.extend(tests.iter().map(|t| (*t).to_string()));
            for t in TIMED {
                args.extend(["--skip".into(), (*t).to_string()]);
            }
        }
        args
    }

    fn cargo(&self, args: &[String], limit: Duration) -> Run {
        use std::os::unix::process::CommandExt;
        let log = self.target.with_extension("log");
        let file = std::fs::File::create(&log).expect("the log is writable");
        let mut child = Command::new("cargo")
            .args(args)
            .current_dir(&self.dir)
            .env("CARGO_TARGET_DIR", &self.target)
            .stdin(Stdio::null())
            .stdout(file.try_clone().expect("the log clones"))
            .stderr(file)
            .process_group(0)
            .spawn()
            .expect("cargo runs");
        let started = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().expect("cargo is waitable") {
                break Some(status);
            }
            if started.elapsed() > limit {
                // The test binary is cargo's child: end the whole group.
                let _ = Command::new("kill")
                    .args(["-9", &format!("-{}", child.id())])
                    .status();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        match status {
            Some(s) if s.success() => Run::Passed,
            Some(_) => Run::Failed(std::fs::read_to_string(&log).unwrap_or_default()),
            None => Run::TimedOut,
        }
    }
}

enum Run {
    Passed,
    Failed(String),
    TimedOut,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes(text: &str) -> Vec<String> {
        generate("x.rs", text)
            .iter()
            .map(|m| format!("{} {}", m.line, m.change()))
            .collect()
    }

    #[test]
    fn operators_flip_and_lose_their_boundary() {
        let text =
            "fn f(a: u32, b: u32) -> u32 {\n    if a < b && !done(a) { a + b } else { a * b }\n}\n";
        assert_eq!(
            changes(text),
            ["2 < → <=", "2 + → -", "2 * → /", "2 && → ||", "2 ! → "]
        );
    }

    #[test]
    fn generics_closures_bounds_and_tests_are_not_operators() {
        let text = "fn f<T: Into<u8> + Copy>(v: Vec<u8>) -> impl Fn() + Copy {\n    \
                    let g = move || -1;\n    let s = \"a < b\"; // a - b\n    vec![*v.first()?]\n}\n\
                    #[cfg(test)]\nmod tests { fn t() { 1 + 1 } }\n";
        assert_eq!(changes(text), Vec::<String>::new());
    }

    #[test]
    fn a_function_stays_recorded_until_its_text_changes() {
        let a = "fn f(\n    a: [u32; 2 * 2],\n) -> u32 {\n    a[0] + 1\n}\n\
                 fn g(a: u32) -> u32 {\n    a * 2 // twice\n}\nconst K: u32 = 2 + 3;\n";
        let units = |t: &str| -> Vec<String> {
            generate("x.rs", t).iter().map(|m| m.unit.clone()).collect()
        };
        let before = units(a);
        assert_eq!(changes(a), ["4 + → -", "7 * → /", "9 + → -"]);
        assert!(before[0].starts_with("f ") && before[1].starts_with("g "));
        assert!(before[2].starts_with("line "));
        let after = units(&a.replace("twice", "double"));
        assert_eq!(before[0], after[0]);
        assert_ne!(before[1], after[1], "a comment is the function's text");
        assert_eq!(before[2], after[2]);
    }

    #[test]
    fn the_record_must_hold_exactly_the_units_of_the_core() {
        let unit = |k: &str| BTreeSet::from([k.to_string()]);
        let core = BTreeMap::from([("a.rs", unit("f 1"))]);
        let record = Record::from([("a.rs".to_string(), unit("f 1"))]);
        assert!(compare(&core, &record).is_empty());
        let changed = Record::from([("a.rs".to_string(), unit("f 0"))]);
        assert_eq!(
            compare(&core, &changed),
            [
                "a.rs: `f 1` is not recorded",
                "tests/mutants/record.json: a.rs `f 0` is not in the core"
            ]
        );
    }

    #[test]
    fn a_copy_drops_the_files_that_left_the_tree() {
        let dir = root().join(format!("target/mutants-prune-{}", std::process::id()));
        let [now, before] = ["tests/app/main.rs", "tests/app.rs"].map(|f| dir.join(f));
        std::fs::create_dir_all(now.parent().unwrap()).unwrap();
        for file in [&now, &before] {
            std::fs::write(file, "").unwrap();
        }
        prune(&dir, &BTreeSet::from([now.clone()])).unwrap();
        let left = (now.is_file(), before.is_file());
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(left, (true, false));
    }

    #[test]
    fn an_equivalent_that_ends_is_judged_by_how() {
        let m = &generate("x.rs", "fn f(a: u32) -> u32 {\n    a + 1\n}\n")[0];
        let listed = [Equivalent {
            file: "x.rs".into(),
            line: "a + 1".into(),
            change: "+ → -".into(),
        }];
        let judged = |o: Outcome| judge(&[(m.clone(), o)], &listed);
        assert!(judged(Outcome::Missed).is_empty());
        assert!(judged(Outcome::Caught)[0].ends_with("no longer survives"));
        assert!(judged(Outcome::Timeout)[0].contains("rerun its file alone"));
    }

    #[test]
    fn bool_and_unit_functions_lose_their_bodies() {
        let text = "pub fn on(&self) -> bool {\n    self.x > 0\n}\nfn reset(&mut self) {\n    self.x = 0;\n}\nfn new() {\n    x();\n}\n";
        assert_eq!(
            changes(text),
            [
                "1 body → { true }",
                "1 body → { false }",
                "2 > → >=",
                "4 body → {}"
            ]
        );
        let m = &generate("x.rs", text)[3];
        assert_eq!(
            m.apply(text),
            "pub fn on(&self) -> bool {\n    self.x > 0\n}\nfn reset(&mut self) {}\nfn new() {\n    x();\n}\n"
        );
    }
}
