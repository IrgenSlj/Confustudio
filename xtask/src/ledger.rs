//! The rewrite ledger (`rewrite/ledger.json`) and state (`rewrite/state.json`).
//!
//! Every behaviour the rewrite keeps, changes, drops or adds is one row. A
//! row passes only through `ledger pass`, which runs its check first; CI
//! reruns the checks of passing rows.

use crate::json::{self, Fields, Value, object};
use crate::{Result, oracle, root, run, touched};
use std::collections::{BTreeMap, BTreeSet};
use std::process::{Command, Stdio};

pub const LEDGER: &str = "rewrite/ledger.json";
const STATE: &str = "rewrite/state.json";
const DECISIONS: [&str; 4] = ["keep", "change", "drop", "new"];

/// One behaviour of the product.
#[derive(Clone)]
pub struct Row {
    /// Stable id: `area.name`.
    pub id: String,
    /// Product area.
    pub area: String,
    /// What a player or a test observes.
    pub behaviour: String,
    /// Where the behaviour comes from.
    pub source: String,
    /// keep, change, drop or new.
    pub decision: String,
    /// Pattern ids or the spec section.
    pub spec: String,
    /// A `cargo ...` command once the check exists; prose before that.
    pub check: String,
    /// The milestone that delivers it.
    pub milestone: String,
    /// Rows that must pass first: the plan's order. Written only when set.
    pub needs: Vec<String>,
    /// Set only by `ledger pass`.
    pub passes: bool,
}

const ROW_KEYS: [&str; 8] = [
    "id",
    "area",
    "behaviour",
    "source",
    "decision",
    "spec",
    "check",
    "milestone",
];

impl Row {
    fn from_json(v: &Value) -> Result<Self> {
        let [
            id,
            area,
            behaviour,
            source,
            decision,
            spec,
            check,
            milestone,
        ] = ROW_KEYS.map(|k| v.text(k));
        Ok(Self {
            id: id?,
            area: area?,
            behaviour: behaviour?,
            source: source?,
            decision: decision?,
            spec: spec?,
            check: check?,
            milestone: milestone?,
            needs: if v.get("needs").is_some() {
                v.texts("needs")?
            } else {
                Vec::new()
            },
            passes: v.flag("passes")?,
        })
    }

    fn to_json(&self) -> Value {
        let texts = [
            &self.id,
            &self.area,
            &self.behaviour,
            &self.source,
            &self.decision,
            &self.spec,
            &self.check,
            &self.milestone,
        ];
        object(
            ROW_KEYS
                .into_iter()
                .zip(texts)
                .map(|(k, t)| (k, Value::String(t.clone())))
                .chain((!self.needs.is_empty()).then(|| {
                    let ids = self.needs.iter().cloned().map(Value::String).collect();
                    ("needs", Value::Array(ids))
                }))
                .chain([("passes", Value::Bool(self.passes))]),
        )
    }
}

/// A question for the owner, parked so work continues elsewhere.
struct Blocked {
    row: String,
    question: String,
}

struct State {
    milestone: String,
    /// Tests in the workspace; may never drop.
    tests: u64,
    blocked: Vec<Blocked>,
}

impl State {
    fn from_json(v: &Value) -> Result<Self> {
        Ok(Self {
            milestone: v.text("milestone")?,
            tests: if v.get("tests").is_some() {
                v.count("tests")?
            } else {
                0
            },
            blocked: v
                .list("blocked")?
                .iter()
                .map(|b| {
                    Ok(Blocked {
                        row: b.text("row")?,
                        question: b.text("question")?,
                    })
                })
                .collect::<Result<_>>()?,
        })
    }

    fn to_json(&self) -> Value {
        let blocked = self
            .blocked
            .iter()
            .map(|b| {
                object([
                    ("row", Value::String(b.row.clone())),
                    ("question", Value::String(b.question.clone())),
                ])
            })
            .collect();
        object([
            ("milestone", Value::String(self.milestone.clone())),
            ("tests", Value::Number(self.tests as f64)),
            ("blocked", Value::Array(blocked)),
        ])
    }
}

/// The sister products' line, run beside GB-1's milestones and counted
/// after the last, so none of them waits on it.
const SISTERS: &str = "S";

fn milestone_number(m: &str) -> Result<u8> {
    if m == SISTERS {
        return Ok(11);
    }
    m.strip_prefix('M')
        .and_then(|n| n.parse().ok())
        .filter(|n| *n <= 10)
        .ok_or_else(|| format!("bad milestone `{m}` (M0–M10, or {SISTERS})"))
}

/// The milestone numbered `n`.
fn milestone_name(n: u8) -> String {
    if n > 10 {
        SISTERS.to_owned()
    } else {
        format!("M{n}")
    }
}

fn load() -> Result<Vec<Row>> {
    json::read(LEDGER)?
        .list("rows")?
        .iter()
        .enumerate()
        .map(|(i, row)| Row::from_json(row).map_err(|e| format!("{LEDGER}: row {i}: {e}")))
        .collect()
}

fn save(rows: &[Row]) -> Result {
    let mut text = String::from("{\"rows\": [\n");
    for (i, row) in rows.iter().enumerate() {
        text.push_str(&row.to_json().to_string());
        text.push_str(if i + 1 < rows.len() { ",\n" } else { "\n" });
    }
    text.push_str("]}\n");
    std::fs::write(root().join(LEDGER), text).map_err(|e| format!("{LEDGER}: {e}"))
}

fn load_state() -> Result<State> {
    State::from_json(&json::read(STATE)?).map_err(|e| format!("{STATE}: {e}"))
}

fn save_state(state: &State) -> Result {
    let text = state.to_json().pretty() + "\n";
    std::fs::write(root().join(STATE), text).map_err(|e| format!("{STATE}: {e}"))
}

fn runnable(check: &str) -> Option<Vec<&str>> {
    let mut words = check.split_whitespace();
    (words.next() == Some("cargo")).then(|| words.collect())
}

/// Runs a row's check. A `cargo test` check must run a test: a filter that
/// matches none passes otherwise.
fn run_check(args: &[&str]) -> Result {
    if args.first() != Some(&"test") {
        return run(&root(), "cargo", args);
    }
    let out = Command::new("cargo")
        .args(args)
        .current_dir(root())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("cargo: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    print!("{stdout}");
    if !out.status.success() {
        return Err(format!("`cargo {}` failed", args.join(" ")));
    }
    if tests_passed(&stdout) == 0 {
        return Err(format!("`cargo {}` ran no test", args.join(" ")));
    }
    Ok(())
}

/// The tests `cargo test` reports passed, summed over its binaries.
fn tests_passed(stdout: &str) -> u64 {
    stdout
        .lines()
        .filter_map(|l| l.strip_prefix("test result: "))
        .filter_map(|l| l.split_once(". ")?.1.split_once(" passed"))
        .filter_map(|(n, _)| n.parse::<u64>().ok())
        .sum()
}

/// Checks the ledger's shape: ids, decisions, milestones, passing rows.
pub fn validate() -> Result {
    let rows = load()?;
    let mut seen = BTreeSet::new();
    let mut problems = Vec::new();
    for row in &rows {
        if !seen.insert(row.id.as_str()) {
            problems.push(format!("{}: duplicate id", row.id));
        }
        let id_ok = row.id.contains('.')
            && row
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-/@".contains(c));
        if !id_ok {
            problems.push(format!(
                "{}: id must be `area.name` in [A-Za-z0-9._-/@]",
                row.id
            ));
        }
        if !DECISIONS.contains(&row.decision.as_str()) {
            problems.push(format!("{}: decision `{}`", row.id, row.decision));
        }
        if let Err(e) = milestone_number(&row.milestone) {
            problems.push(format!("{}: {e}", row.id));
        }
        if row.passes && runnable(&row.check).is_none() {
            problems.push(format!("{}: passes without a runnable check", row.id));
        }
    }
    // The file is the plan: milestones in order, and within one, the order
    // the rows are worked in.
    for pair in rows.windows(2) {
        if milestone_number(&pair[1].milestone).ok() < milestone_number(&pair[0].milestone).ok() {
            problems.push(format!(
                "{}: {} after {}, the ledger goes in milestone order",
                pair[1].id, pair[1].milestone, pair[0].milestone
            ));
        }
    }
    problems.extend(need_problems(&rows));
    let state = load_state()?;
    milestone_number(&state.milestone)?;
    for b in &state.blocked {
        if !seen.contains(b.row.as_str()) {
            problems.push(format!(
                "state: blocked row `{}` is not in the ledger",
                b.row
            ));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!("ledger:\n  {}", problems.join("\n  ")))
    }
}

/// The needs that name no row, point at a later milestone or at the row
/// itself, close a cycle, or are failing under a passing row.
fn need_problems(rows: &[Row]) -> Vec<String> {
    let by_id: BTreeMap<&str, &Row> = rows.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut problems = Vec::new();
    for row in rows {
        for need in &row.needs {
            let Some(other) = by_id.get(need.as_str()) else {
                problems.push(format!("{}: needs `{need}`, which is not a row", row.id));
                continue;
            };
            if need == &row.id {
                problems.push(format!("{}: needs itself", row.id));
            }
            let later =
                milestone_number(&other.milestone).ok() > milestone_number(&row.milestone).ok();
            if later {
                problems.push(format!(
                    "{}: needs `{need}`, which comes later ({})",
                    row.id, other.milestone
                ));
            }
            if row.passes && !other.passes {
                problems.push(format!("{}: passes before its need `{need}`", row.id));
            }
        }
    }
    // A cycle: some rows never come free however many rows pass.
    let mut free: BTreeSet<&str> = BTreeSet::new();
    loop {
        let before = free.len();
        for row in rows {
            if row
                .needs
                .iter()
                .all(|n| free.contains(n.as_str()) || !by_id.contains_key(n.as_str()))
            {
                free.insert(&row.id);
            }
        }
        if free.len() == before {
            break;
        }
    }
    for row in rows.iter().filter(|r| !free.contains(r.id.as_str())) {
        problems.push(format!("{}: its needs form a cycle", row.id));
    }
    problems
}

/// The failing rows that can be worked on now, in ledger order, and for
/// each failing need, how many rows wait behind it
/// (most first).
fn ready<'a>(
    rows: &'a [Row],
    blocked: &BTreeSet<&str>,
    milestone: Option<&str>,
) -> (Vec<&'a Row>, Vec<(&'a str, usize)>) {
    let passing: BTreeSet<&str> = rows
        .iter()
        .filter(|r| r.passes)
        .map(|r| r.id.as_str())
        .collect();
    let mut next = Vec::new();
    let mut held: BTreeMap<&str, usize> = BTreeMap::new();
    for row in rows
        .iter()
        .filter(|r| !r.passes && !blocked.contains(r.id.as_str()))
        .filter(|r| milestone.is_none_or(|m| r.milestone == m))
    {
        let waiting: Vec<&str> = row
            .needs
            .iter()
            .map(String::as_str)
            .filter(|n| !passing.contains(n))
            .collect();
        if waiting.is_empty() {
            next.push(row);
        }
        for need in waiting {
            *held.entry(need).or_default() += 1;
        }
    }
    let mut held: Vec<_> = held.into_iter().collect();
    held.sort_by_key(|&(_, n)| std::cmp::Reverse(n));
    (next, held)
}

/// Prints the milestone, progress per milestone, the next rows and blocked questions.
pub fn status(milestone: Option<&str>) -> Result {
    if let Some(milestone) = milestone {
        milestone_number(milestone)?;
    }
    validate()?;
    let rows = load()?;
    let state = load_state()?;
    let mut per: BTreeMap<u8, (usize, usize)> = BTreeMap::new();
    for row in &rows {
        let e = per.entry(milestone_number(&row.milestone)?).or_default();
        e.1 += 1;
        e.0 += usize::from(row.passes);
    }
    println!("milestone {}", state.milestone);
    let line: Vec<String> = per
        .iter()
        .map(|(m, (p, t))| format!("{} {p}/{t}", milestone_name(*m)))
        .collect();
    println!("ledger    {}", line.join("  "));
    let blocked: BTreeSet<&str> = state.blocked.iter().map(|b| b.row.as_str()).collect();
    let (next, held) = ready(&rows, &blocked, milestone);
    println!("next");
    for row in next.iter().take(5) {
        println!("  {} {}  {}", row.milestone, row.id, row.behaviour);
    }
    if !held.is_empty() {
        println!("held");
        for (need, n) in held.iter().take(5) {
            println!("  {n} behind {need}");
        }
    }
    let mut relevant = state
        .blocked
        .iter()
        .filter(|b| {
            milestone.is_none_or(|m| rows.iter().any(|r| r.id == b.row && r.milestone == m))
                || held.iter().any(|&(need, _)| need == b.row)
        })
        .peekable();
    if relevant.peek().is_some() {
        println!("blocked");
        for b in relevant {
            println!("  {}: {}", b.row, b.question);
        }
    }
    Ok(())
}

/// Runs the rows' checks (each distinct command once) and marks them passing.
pub fn pass(ids: &[&str]) -> Result {
    let mut rows = load()?;
    let mut by_check: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for &id in ids {
        let i = rows
            .iter()
            .position(|r| r.id == id)
            .ok_or_else(|| format!("no row `{id}`"))?;
        by_check.entry(rows[i].check.clone()).or_default().push(i);
    }
    for (check, indexes) in by_check {
        let args = runnable(&check).ok_or_else(|| {
            format!(
                "`{}` has no runnable check: write its test, then set check to the cargo command",
                rows[indexes[0]].id
            )
        })?;
        run_check(&args)?;
        for i in indexes {
            rows[i].passes = true;
            println!("{} passes", rows[i].id);
        }
        save(&rows)?;
    }
    Ok(())
}

/// Which passing rows `verify` reruns, so CI can run the slow release
/// builds in a job of their own, and the phone engine's journeys on the
/// one runner that has it. `All` is every part but the phone's, which
/// needs the macOS browser's driver switched on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    All,
    Debug,
    Release,
    Phone,
}

impl Part {
    fn takes(self, check: &str) -> bool {
        let release = check.split_whitespace().any(|w| w == "--release")
            || check.starts_with("cargo xtask oracle");
        let phone = check == "cargo xtask web browser phone";
        match self {
            Part::All => !phone,
            Part::Debug => !release && !phone,
            Part::Release => release,
            Part::Phone => phone,
        }
    }
}

/// The workspace packages a check builds; `None`: any of them (the gate,
/// layers, loom and the like).
fn builds(check: &str) -> Option<Vec<&str>> {
    let args = runnable(check)?;
    if let Some(t) = TestCheck::parse(&args) {
        return Some(t.packages);
    }
    match args.as_slice() {
        ["xtask", "oracle", "diff", ..] => Some(vec!["confu-cli"]),
        // It builds the legacy tag: only a change outside the crates reaches it.
        ["xtask", "oracle", "legacy", ..] => Some(Vec::new()),
        ["xtask", "web", ..] => Some(vec!["confu-web", "confu-app"]),
        _ => None,
    }
}

/// `ledger verify [debug | release | phone] [--since REV]`.
pub fn verify_cli(args: &[&str]) -> Result {
    let (part, rest) = match args.split_first() {
        Some((&"debug", rest)) => (Part::Debug, rest),
        Some((&"release", rest)) => (Part::Release, rest),
        Some((&"phone", rest)) => (Part::Phone, rest),
        _ => (Part::All, args),
    };
    let scope = match rest {
        [] => touched::Scope::All("no --since".into()),
        ["--since", rev] => touched::since(rev)?,
        _ => return Err("usage: ledger verify [debug | release | phone] [--since REV]".into()),
    };
    verify(part, &scope, rev_rows(rest)?)
}

/// The ids of rows whose line differs from the ledger at `--since REV`.
fn rev_rows(rest: &[&str]) -> Result<BTreeSet<String>> {
    let ["--since", rev] = rest else {
        return Ok(BTreeSet::new());
    };
    let Ok(old) = crate::output(&root(), "git", &["show", &format!("{rev}:{LEDGER}")]) else {
        return Ok(BTreeSet::new());
    };
    let old: Vec<String> = json::parse(&old)?
        .list("rows")?
        .iter()
        .map(|r| r.to_string())
        .collect();
    json::read(LEDGER)?
        .list("rows")?
        .iter()
        .filter(|r| !old.contains(&r.to_string()))
        .map(|r| r.text("id"))
        .collect()
}

/// Reruns the passing rows' checks that `scope` reaches, and the rows in
/// `changed`. `cargo test` checks that build the same packages run as one
/// invocation, and each still needs a passing test of its own targets and
/// filters; any other check runs alone.
fn verify(part: Part, scope: &touched::Scope, changed: BTreeSet<String>) -> Result {
    if let touched::Scope::All(why) = scope {
        println!("every passing row: {why}");
    }
    let rows = load()?;
    let mut by_check: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let picked = |r: &&Row| {
        r.passes
            && part.takes(&r.check)
            && (changed.contains(&r.id) || scope.reaches(builds(&r.check).as_deref()))
    };
    for row in rows.iter().filter(picked) {
        by_check
            .entry(row.check.as_str())
            .or_default()
            .push(&row.id);
    }
    let mut batches: BTreeMap<_, Vec<(&str, TestCheck)>> = BTreeMap::new();
    let mut alone = Vec::new();
    for &check in by_check.keys() {
        let args = runnable(check).ok_or_else(|| format!("`{check}` is not runnable"))?;
        match TestCheck::parse(&args) {
            Some(t) => batches.entry(t.batch()).or_default().push((check, t)),
            None => alone.push((check, args)),
        }
    }
    let mut failed = Vec::new();
    let why = |check: &str, e: String| format!("{} ({e})", by_check[check].join(", "));
    for batch in batches.values() {
        let checks: Vec<&TestCheck> = batch.iter().map(|(_, t)| t).collect();
        let args = batch_args(&checks);
        println!("cargo {}", args.join(" "));
        let (ok, log) = capture(&args)?;
        print!("{log}");
        let ran = results(&log);
        for (check, t) in batch {
            if let Err(e) = t.judge(&ran) {
                failed.push(why(check, e));
            }
        }
        let strays: Vec<&str> = ran
            .iter()
            .filter(|r| !r.ok && !checks.iter().any(|t| t.counts(r)))
            .map(|r| r.test.as_str())
            .collect();
        if !strays.is_empty() {
            failed.push(format!(
                "tests outside the rows' filters fail: {}",
                strays.join(", ")
            ));
        } else if !ok && batch.iter().all(|(_, t)| t.judge(&ran).is_ok()) {
            failed.push(format!("`cargo {}` failed", args.join(" ")));
        }
    }
    for (check, args) in alone {
        if let Err(e) = run_check(&args) {
            failed.push(why(check, e));
        }
    }
    println!(
        "{} checks in {} runs for {} passing rows",
        by_check.len(),
        batches.len() + by_check.len() - batches.values().map(Vec::len).sum::<usize>(),
        by_check.values().map(Vec::len).sum::<usize>()
    );
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("passing rows now fail:\n  {}", failed.join("\n  ")))
    }
}

/// A test target a check names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Target<'a> {
    Lib,
    Test(&'a str),
}

/// A `cargo test` check taken apart: what it builds and which tests count.
#[derive(Debug, PartialEq)]
struct TestCheck<'a> {
    release: bool,
    packages: Vec<&'a str>,
    /// Empty: every target of the packages.
    targets: Vec<Target<'a>>,
    /// Empty: every test.
    filters: Vec<&'a str>,
    exact: bool,
}

impl<'a> TestCheck<'a> {
    /// `None` for anything but `cargo test` with the flags batching knows.
    fn parse(args: &[&'a str]) -> Option<Self> {
        let (&"test", rest) = args.split_first()? else {
            return None;
        };
        let mut t = Self {
            release: false,
            packages: Vec::new(),
            targets: Vec::new(),
            filters: Vec::new(),
            exact: false,
        };
        let mut words = rest.iter().copied();
        let mut harness = false;
        while let Some(w) = words.next() {
            match (harness, w) {
                (false, "--") => harness = true,
                (false, "--release") => t.release = true,
                (false, "-p") => t.packages.push(words.next()?),
                (false, "--test") => t.targets.push(Target::Test(words.next()?)),
                (false, "--lib") => t.targets.push(Target::Lib),
                (true, "--exact") => t.exact = true,
                (_, flag) if flag.starts_with('-') => return None,
                (_, filter) => t.filters.push(filter),
            }
        }
        t.packages.sort_unstable();
        (!t.packages.is_empty()).then_some(t)
    }

    /// Checks with the same key share one invocation.
    fn batch(&self) -> (bool, Vec<&'a str>, bool) {
        (self.release, self.packages.clone(), self.exact)
    }

    /// Whether a test that ran falls under this check.
    fn counts(&self, r: &Ran) -> bool {
        let target = self.targets.is_empty()
            || self.targets.iter().any(|t| match (t, &r.binary) {
                (Target::Lib, Binary::Lib) => true,
                (Target::Test(name), Binary::Test(b)) => name.replace('-', "_") == *b,
                _ => false,
            });
        let filter = self.filters.is_empty()
            || self.filters.iter().any(|f| {
                if self.exact {
                    r.test == *f
                } else {
                    r.test.contains(f)
                }
            });
        target && filter
    }

    /// Passes when a test of its own passed and none failed.
    fn judge(&self, ran: &[Ran]) -> Result {
        let mine: Vec<&Ran> = ran.iter().filter(|r| self.counts(r)).collect();
        let failing: Vec<&str> = mine
            .iter()
            .filter(|r| !r.ok)
            .map(|r| r.test.as_str())
            .collect();
        if !failing.is_empty() {
            Err(format!("failing: {}", failing.join(", ")))
        } else if mine.is_empty() {
            Err("ran no test".into())
        } else {
            Ok(())
        }
    }
}

/// One invocation for a batch: the union of its targets and filters, or
/// all of them when any check takes all.
fn batch_args<'a>(checks: &[&TestCheck<'a>]) -> Vec<&'a str> {
    let first = checks[0];
    let mut args = vec!["test", "--no-fail-fast", "--color", "never"];
    if first.release {
        args.push("--release");
    }
    for p in &first.packages {
        args.extend(["-p", p]);
    }
    if checks.iter().all(|c| !c.targets.is_empty()) {
        let targets: BTreeSet<Target> = checks
            .iter()
            .flat_map(|c| c.targets.iter().copied())
            .collect();
        for t in targets {
            match t {
                Target::Lib => args.push("--lib"),
                Target::Test(name) => args.extend(["--test", name]),
            }
        }
    }
    args.push("--");
    if first.exact {
        args.push("--exact");
    }
    if checks.iter().all(|c| !c.filters.is_empty()) {
        let filters: BTreeSet<&str> = checks
            .iter()
            .flat_map(|c| c.filters.iter().copied())
            .collect();
        args.extend(filters);
    }
    args
}

/// Runs cargo with its output and the tests' in one stream, in order.
fn capture(args: &[&str]) -> Result<(bool, String)> {
    let (mut reader, writer) = std::io::pipe().map_err(|e| e.to_string())?;
    let mut child = Command::new("cargo")
        .args(args)
        .current_dir(root())
        .stdout(writer.try_clone().map_err(|e| e.to_string())?)
        .stderr(writer)
        .spawn()
        .map_err(|e| format!("cargo: {e}"))?;
    let mut log = String::new();
    std::io::Read::read_to_string(&mut reader, &mut log).map_err(|e| e.to_string())?;
    let status = child.wait().map_err(|e| e.to_string())?;
    Ok((status.success(), log))
}

/// The binary a test ran in.
#[derive(Debug, Clone, PartialEq)]
enum Binary {
    Lib,
    Main,
    Test(String),
    Doc,
}

/// A test that ran, and whether it passed.
#[derive(Debug, PartialEq)]
struct Ran {
    binary: Binary,
    test: String,
    ok: bool,
}

/// The tests in a `cargo test` log, each with the binary that ran it.
fn results(log: &str) -> Vec<Ran> {
    let mut binary = None;
    let mut ran = Vec::new();
    for line in log.lines() {
        let line = line.trim();
        if let Some(what) = line.strip_prefix("Running ") {
            binary = Some(if what.starts_with("unittests src/lib.rs") {
                Binary::Lib
            } else if what.starts_with("unittests ") {
                Binary::Main
            } else {
                let file = what.rsplit(['/', '\\']).next().unwrap_or("");
                let name = file
                    .trim_end_matches(')')
                    .rsplit_once('-')
                    .map_or(file, |(n, _)| n);
                Binary::Test(name.to_string())
            });
        } else if line.starts_with("Doc-tests ") {
            binary = Some(Binary::Doc);
        } else if let Some((test, verdict)) = line
            .strip_prefix("test ")
            .and_then(|l| l.rsplit_once(" ... "))
        {
            let ok = match verdict {
                "ok" => true,
                "FAILED" => false,
                _ => continue,
            };
            if let Some(binary) = binary.clone() {
                ran.push(Ran {
                    binary,
                    test: test.to_string(),
                    ok,
                });
            }
        }
    }
    ran
}

/// Fails unless every row up to `m` passes; when the current milestone is
/// complete, the state moves to the next one.
pub fn milestone(m: &str) -> Result {
    let n = milestone_number(m)?;
    let mut state = load_state()?;
    let mut open = unfinished(&load()?, &state.blocked, &oracle::proposed()?, n)?;
    if !open.is_empty() {
        let more = if open.len() > 20 {
            format!("\n  … {} more", open.len() - 20)
        } else {
            String::new()
        };
        open.truncate(20);
        return Err(format!("{m} is not done:\n  {}{more}", open.join("\n  ")));
    }
    if state.milestone == m && n < 10 {
        state.milestone = format!("M{}", n + 1);
        save_state(&state)?;
    }
    println!("{m} done; milestone {}", state.milestone);
    Ok(())
}

/// The milestone at which every oracle difference must be approved.
const PARITY: u8 = 9;

/// The failing rows up to milestone `n`, then the owner questions parked on
/// any row up to it, then, from parity on, the oracle's proposed items.
fn unfinished(
    rows: &[Row],
    blocked: &[Blocked],
    proposed: &[String],
    n: u8,
) -> Result<Vec<String>> {
    let mut open = Vec::new();
    let mut within = BTreeMap::new();
    for row in rows {
        if milestone_number(&row.milestone)? <= n {
            within.insert(row.id.as_str(), row.milestone.as_str());
            if !row.passes {
                open.push(format!("{} {}", row.milestone, row.id));
            }
        }
    }
    for b in blocked {
        if let Some(m) = within.get(b.row.as_str()) {
            open.push(format!("{m} {} waits for the owner: {}", b.row, b.question));
        }
    }
    if n >= PARITY {
        for id in proposed {
            open.push(format!(
                "oracle {id} is proposed: it waits for the owner's approval"
            ));
        }
    }
    Ok(open)
}

/// Rewrites the ledger in its canonical one-row-per-line form.
pub fn normalize() -> Result {
    save(&load()?)
}

/// Fails when the workspace has fewer tests than recorded; records a rise.
pub fn ratchet_tests(count: u64) -> Result {
    let mut state = load_state()?;
    if count < state.tests {
        return Err(format!(
            "{count} tests, fewer than the {} recorded in {STATE}",
            state.tests
        ));
    }
    if count > state.tests {
        state.tests = count;
        save_state(&state)?;
        println!("tests: {count} (recorded)");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ledger_and_state_files_read_and_write_back_unchanged() {
        let text = |path| std::fs::read_to_string(root().join(path)).unwrap();
        let state = load_state().unwrap();
        assert_eq!(state.to_json().pretty() + "\n", text(STATE));
        let rows = load().unwrap();
        let written: Vec<String> = rows.iter().map(|r| r.to_json().to_string()).collect();
        assert_eq!(
            format!("{{\"rows\": [\n{}\n]}}\n", written.join(",\n")),
            text(LEDGER)
        );
    }

    #[test]
    fn core_ledger_check_runs_a_test() {
        let ran = "running 2 tests\ntest a ... ok\ntest b ... ok\n\n\
                   test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out; finished in 0.01s\n\
                   running 0 tests\n\n\
                   test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
        assert_eq!(tests_passed(ran), 2);
        let none = "running 0 tests\n\n\
                    test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 12 filtered out; finished in 0.00s\n";
        assert_eq!(tests_passed(none), 0);
        assert_eq!(tests_passed(""), 0);
        let err = run_check(&[
            "test",
            "-p",
            "xtask",
            "--",
            "--exact",
            "no_test_has_this_name",
        ])
        .unwrap_err();
        assert!(err.ends_with("ran no test"), "{err}");
    }

    #[test]
    fn the_sister_line_follows_every_milestone() {
        assert_eq!(milestone_number(SISTERS).ok(), Some(11));
        assert!(milestone_number("M11").is_err());
        assert_eq!(milestone_name(11), SISTERS);
        assert_eq!(milestone_name(10), "M10");
    }

    #[test]
    fn core_milestone_waits_for_owner() {
        let row = |id: &str, milestone: &str| Row {
            id: id.into(),
            area: "core".into(),
            behaviour: String::new(),
            source: String::new(),
            decision: "new".into(),
            spec: String::new(),
            check: String::new(),
            milestone: milestone.into(),
            needs: Vec::new(),
            passes: true,
        };
        let rows = [
            row("core.a", "M3"),
            row("core.b", "M4"),
            row("core.c", "M5"),
        ];
        let ask = |row: &str| Blocked {
            row: row.into(),
            question: "OK?".into(),
        };
        assert!(unfinished(&rows, &[], &[], 4).unwrap().is_empty());
        assert!(
            unfinished(&rows, &[ask("core.c")], &[], 4)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            unfinished(&rows, &[ask("core.b"), ask("core.c")], &[], 4).unwrap(),
            ["M4 core.b waits for the owner: OK?"]
        );
        assert_eq!(
            unfinished(&rows, &[ask("core.c")], &[], 5).unwrap().len(),
            1
        );
    }

    #[test]
    fn core_ledger_needs_order() {
        let row = |id: &str, milestone: &str, needs: &[&str], passes: bool| Row {
            id: id.into(),
            area: "core".into(),
            behaviour: String::new(),
            source: String::new(),
            decision: "new".into(),
            spec: String::new(),
            check: "cargo test".into(),
            milestone: milestone.into(),
            needs: needs.iter().map(|n| n.to_string()).collect(),
            passes,
        };
        let rows = [
            row("core.panel", "M5", &[], false),
            row("core.drawer", "M5", &["core.panel"], false),
            row("core.tabs", "M5", &["core.drawer"], false),
            row("core.knob", "M5", &[], false),
            row("core.mode", "M6", &["core.panel"], false),
        ];
        assert!(need_problems(&rows).is_empty());
        let (next, held) = ready(&rows, &BTreeSet::new(), None);
        let ids: Vec<&str> = next.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["core.panel", "core.knob"]);
        assert_eq!(held, [("core.panel", 2), ("core.drawer", 1)]);

        let broken = [
            row("core.a", "M5", &["core.b"], true),
            row("core.b", "M6", &["core.a"], false),
            row("core.c", "M5", &["core.gone", "core.c"], false),
        ];
        let problems = need_problems(&broken);
        for expected in [
            "core.a: needs `core.b`, which comes later (M6)",
            "core.a: passes before its need `core.b`",
            "core.c: needs `core.gone`, which is not a row",
            "core.c: needs itself",
            "core.a: its needs form a cycle",
            "core.b: its needs form a cycle",
        ] {
            assert!(
                problems.iter().any(|p| p == expected),
                "{expected}: {problems:?}"
            );
        }
    }

    #[test]
    fn ledger_verify_splits_release_rows_from_the_rest() {
        let release = "cargo test --release -p confu-render --test golden";
        let oracle = "cargo xtask oracle legacy";
        let debug = "cargo test -p confu-app keys";
        for check in [release, oracle, debug] {
            assert!(Part::All.takes(check));
            assert_ne!(Part::Debug.takes(check), Part::Release.takes(check));
        }
        assert!(Part::Release.takes(release) && Part::Release.takes(oracle));
        assert!(Part::Debug.takes(debug));
        let phone = "cargo xtask web browser phone";
        assert!(Part::Phone.takes(phone) && !Part::Phone.takes(debug));
        for part in [Part::All, Part::Debug, Part::Release] {
            assert!(!part.takes(phone));
        }
    }

    #[test]
    fn core_ledger_verify_batches_checks() {
        let parse = |c: &'static str| {
            let words: Vec<&str> = c.split_whitespace().collect();
            TestCheck::parse(&words)
        };
        let golden =
            parse("test --release -p confu-render --test golden --test dsp_metrics").unwrap();
        let latency = parse("test --release -p confu-render --test latency whole_samples").unwrap();
        assert_eq!(golden.batch(), latency.batch());
        assert_eq!(parse("test -p a -- --test-threads 1"), None);
        assert_eq!(parse("xtask web"), None);
        let exact = parse("test -p b -p a -- --exact m::t").unwrap();
        assert_eq!(
            (exact.packages.clone(), exact.exact),
            (vec!["a", "b"], true)
        );
        assert_eq!(
            batch_args(&[&golden, &latency]).join(" "),
            "test --no-fail-fast --color never --release -p confu-render \
             --test dsp_metrics --test golden --test latency --"
        );
        let lib = parse("test -p a --lib one").unwrap();
        let two = parse("test -p a two").unwrap();
        assert_eq!(
            batch_args(&[&lib, &two]).join(" "),
            "test --no-fail-fast --color never -p a -- one two"
        );

        let log = "   Compiling confu-render v0.1.0\n\
                   \x20    Running tests/golden.rs (target/release/deps/golden-0a1b)\n\
                   running 2 tests\n\
                   test golden_kick ... ok\n\
                   test golden_snare ... FAILED\n\
                   \x20    Running tests/latency.rs (target/release/deps/latency-9f)\n\
                   test engine_latency_whole_samples ... ok\n\
                   test engine_latency_other ... ignored\n\
                   \x20    Running unittests src/lib.rs (target/release/deps/confu_render-77)\n\
                   test tests::whole_samples_too ... ok\n\
                   \x20  Doc-tests confu_render\n\
                   test src/lib.rs - f (line 3) ... ok\n";
        let ran = results(log);
        assert_eq!(ran.len(), 5);
        assert_eq!(
            ran[1],
            Ran {
                binary: Binary::Test("golden".into()),
                test: "golden_snare".into(),
                ok: false
            }
        );
        assert_eq!(ran[3].binary, Binary::Lib);
        assert_eq!(ran[4].binary, Binary::Doc);
        assert_eq!(golden.judge(&ran).unwrap_err(), "failing: golden_snare");
        assert!(latency.judge(&ran).is_ok());
        // A filter counts only in the check's own targets.
        let only = parse("test --release -p confu-render --test pitch whole_samples").unwrap();
        assert_eq!(only.judge(&ran).unwrap_err(), "ran no test");
        let all = parse("test --release -p confu-render whole_samples").unwrap();
        assert!(all.judge(&ran).is_ok());
    }

    #[test]
    fn oracle_verdicts_proposed_fails_parity() {
        let proposed = ["render/a".to_string()];
        assert!(
            unfinished(&[], &[], &proposed, PARITY - 1)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            unfinished(&[], &[], &proposed, PARITY).unwrap(),
            ["oracle render/a is proposed: it waits for the owner's approval"]
        );
    }
}
