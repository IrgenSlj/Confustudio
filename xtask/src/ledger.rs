//! The rewrite ledger (`rewrite/ledger.json`) and state (`rewrite/state.json`).
//!
//! Every behaviour the rewrite keeps, changes, drops or adds is one row. A
//! row passes only through `ledger pass`, which runs its check first; CI
//! reruns the checks of passing rows.

use crate::json::{self, Fields, Value, object};
use crate::{Result, oracle, root, run};
use std::collections::{BTreeMap, BTreeSet};
use std::process::{Command, Stdio};

const LEDGER: &str = "rewrite/ledger.json";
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

fn milestone_number(m: &str) -> Result<u8> {
    m.strip_prefix('M')
        .and_then(|n| n.parse().ok())
        .filter(|n| *n <= 10)
        .ok_or_else(|| format!("bad milestone `{m}` (M0–M10)"))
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

/// Prints the milestone, progress per milestone, the next rows and blocked questions.
pub fn status() -> Result {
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
        .map(|(m, (p, t))| format!("M{m} {p}/{t}"))
        .collect();
    println!("ledger    {}", line.join("  "));
    let blocked: BTreeSet<&str> = state.blocked.iter().map(|b| b.row.as_str()).collect();
    let mut next: Vec<&Row> = rows
        .iter()
        .filter(|r| !r.passes && !blocked.contains(r.id.as_str()))
        .collect();
    next.sort_by_key(|r| milestone_number(&r.milestone).unwrap_or(9));
    println!("next");
    for row in next.iter().take(5) {
        println!("  {} {}  {}", row.milestone, row.id, row.behaviour);
    }
    if !state.blocked.is_empty() {
        println!("blocked");
        for b in &state.blocked {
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

/// Reruns every passing row's check (each distinct command once).
pub fn verify() -> Result {
    let rows = load()?;
    let mut by_check: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for row in rows.iter().filter(|r| r.passes) {
        by_check
            .entry(row.check.as_str())
            .or_default()
            .push(&row.id);
    }
    let mut failed = Vec::new();
    for (check, ids) in &by_check {
        let args = runnable(check).ok_or_else(|| format!("`{check}` is not runnable"))?;
        if let Err(e) = run_check(&args) {
            failed.push(format!("{} ({e})", ids.join(", ")));
        }
    }
    println!(
        "{} checks for {} passing rows",
        by_check.len(),
        rows.iter().filter(|r| r.passes).count()
    );
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("passing rows now fail:\n  {}", failed.join("\n  ")))
    }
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
