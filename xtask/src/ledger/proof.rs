//! What proves a row: the tests its `cargo test` check names, held against the
//! tests that ran. The gate saves the results of its one run in [`DIR`], and
//! `ledger judge` reads the rows' proof there, so no row's test runs twice.

use crate::{Result, web};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Where the gate saves its results: a `.txt` for each part of its run, a line
/// a test, and the web host's as `.tap`.
pub const DIR: &str = "target/gate";

/// A test target a check names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Target<'a> {
    Lib,
    Test(&'a str),
}

/// A `cargo test` check taken apart: what it builds and which tests count.
#[derive(Debug, PartialEq)]
pub struct TestCheck<'a> {
    pub release: bool,
    pub packages: Vec<&'a str>,
    /// Empty: every target of the packages.
    pub targets: Vec<Target<'a>>,
    /// Empty: every test.
    pub filters: Vec<&'a str>,
    pub exact: bool,
}

impl<'a> TestCheck<'a> {
    /// `None` for anything but `cargo test` with the flags batching knows.
    pub fn parse(args: &[&'a str]) -> Option<Self> {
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
    pub fn batch(&self) -> (bool, Vec<&'a str>, bool) {
        (self.release, self.packages.clone(), self.exact)
    }

    /// Whether a test that ran falls under this check.
    pub fn counts(&self, r: &Ran) -> bool {
        let target = self.targets.is_empty()
            || self.targets.iter().any(|t| match (t, &r.binary) {
                (Target::Lib, Binary::Lib) => true,
                (Target::Test(name), Binary::Test(b)) => name.replace('-', "_") == *b,
                _ => false,
            });
        target && (self.filters.is_empty() || self.filters.iter().any(|f| self.names(f, &r.test)))
    }

    fn names(&self, filter: &str, test: &str) -> bool {
        if self.exact {
            test == filter
        } else {
            test.contains(filter)
        }
    }

    /// Each of its filters names one of `tests`.
    pub fn all_named(&self, tests: &[&str]) -> Result {
        let gone = |f: &&&str| !tests.iter().any(|t| self.names(f, t));
        match self.filters.iter().find(gone) {
            Some(filter) => Err(format!("no test is named {filter}")),
            None => Ok(()),
        }
    }

    /// Passes when a test of its own passed for each filter and none failed.
    pub fn judge<'r>(&self, ran: impl IntoIterator<Item = &'r Ran>) -> Result {
        let mine: Vec<&Ran> = ran.into_iter().filter(|r| self.counts(r)).collect();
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
            self.all_named(&mine.iter().map(|r| r.test.as_str()).collect::<Vec<_>>())
        }
    }
}

/// One invocation for a batch: the union of its targets and filters, or
/// all of them when any check takes all.
pub fn batch_args<'a>(checks: &[&TestCheck<'a>]) -> Vec<&'a str> {
    let first = checks[0];
    let mut args = vec!["test", "--no-fail-fast", "--color", "never"];
    if first.release {
        // Optimised as the row asks, without the shipped build's
        // whole-program link (Cargo.toml, `[profile.ledger]`).
        args.extend(["--profile", "ledger"]);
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

/// The binary a test ran in.
#[derive(Debug, Clone, PartialEq)]
pub enum Binary {
    Lib,
    Main,
    Test(String),
    Doc,
}

/// A test that ran, and whether it passed.
#[derive(Debug, Clone, PartialEq)]
pub struct Ran {
    pub binary: Binary,
    pub test: String,
    pub ok: bool,
}

/// The tests in a `cargo test` log, each with the binary that ran it.
pub fn results(log: &str) -> Vec<Ran> {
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

/// A test program that ran.
pub struct Program<'a> {
    pub package: &'a str,
    pub binary: &'a Binary,
    /// What it printed.
    pub log: &'a str,
}

/// The tests in one program's own output, each with its verdict.
pub fn verdicts(log: &str) -> impl Iterator<Item = (&str, &str)> {
    log.lines().filter_map(|l| {
        let (test, verdict) = l.trim().strip_prefix("test ")?.split_once(" ... ")?;
        let verdict = verdict.split(',').next()?;
        ["ok", "FAILED", "ignored"]
            .contains(&verdict)
            .then_some((test, verdict))
    })
}

/// Saves the programs' results to `path`, a line a test: its package, its
/// binary, its verdict, its name.
pub fn save<'a>(path: &Path, programs: impl Iterator<Item = Program<'a>>) -> Result {
    let mut text = String::new();
    for p in programs {
        let binary = match p.binary {
            Binary::Lib => "lib",
            Binary::Main => "main",
            Binary::Doc => "doc",
            Binary::Test(name) => &format!("test:{name}"),
        };
        for (test, verdict) in verdicts(p.log) {
            text += &format!("{} {binary} {verdict} {test}\n", p.package);
        }
    }
    let at = |e| format!("{}: {e}", path.display());
    std::fs::create_dir_all(path.parent().unwrap_or(path)).map_err(at)?;
    std::fs::write(path, text).map_err(at)
}

/// The results the gate saved.
#[derive(Default)]
pub struct Proof {
    ran: BTreeMap<String, Vec<Ran>>,
    /// The tests a debug build leaves out.
    ignored: BTreeMap<String, Vec<Ran>>,
    /// The web host's tests, or `None` when they did not run.
    tap: Option<String>,
}

impl Proof {
    fn add(&mut self, line: &str) -> Option<()> {
        let mut words = line.splitn(4, ' ');
        let package = words.next()?.to_string();
        let binary = match words.next()? {
            "lib" => Binary::Lib,
            "main" => Binary::Main,
            "doc" => Binary::Doc,
            test => Binary::Test(test.strip_prefix("test:")?.to_string()),
        };
        let (list, ok) = match words.next()? {
            "ignored" => (&mut self.ignored, true),
            verdict => (&mut self.ran, verdict == "ok"),
        };
        let test = words.next()?.to_string();
        list.entry(package)
            .or_default()
            .push(Ran { binary, test, ok });
        Some(())
    }

    /// Whether the row with the check `cargo <args>` holds; `None` when
    /// something else proves it.
    pub fn judge(&self, args: &[&str]) -> Option<Result> {
        if let ["xtask", "web", "test", row] = args {
            let named = self.tap.as_deref().map_or(0, |tap| web::passed(tap, row));
            let none = || format!("no host test is named by `{row}`");
            return Some((named > 0).then_some(()).ok_or_else(none));
        }
        let check = TestCheck::parse(args)?;
        let of = |list: &'_ BTreeMap<String, Vec<Ran>>| -> Vec<Ran> {
            let lists = check.packages.iter().filter_map(|p| list.get(*p));
            lists.flatten().cloned().collect()
        };
        let mut ran = of(&self.ran);
        if check.release {
            ran.extend(of(&self.ignored));
        }
        Some(check.judge(&ran))
    }

    /// How many tests the programs hold, the ignored ones included.
    pub fn count(&self) -> u64 {
        let lists = self.ran.values().chain(self.ignored.values());
        lists.map(|l| l.len() as u64).sum()
    }
}

/// Reads every result in `dir`.
pub fn read(dir: &Path) -> Result<Proof> {
    let at = |e| format!("{}: {e}", dir.display());
    let mut proof = Proof::default();
    for entry in std::fs::read_dir(dir).map_err(at)? {
        let path = entry.map_err(at)?.path();
        let text = std::fs::read_to_string(&path).map_err(at)?;
        match path.extension().and_then(|e| e.to_str()) {
            Some("tap") => proof.tap = Some(text),
            Some("txt") => {
                for line in text.lines() {
                    let bad = || format!("{}: `{line}`", path.display());
                    proof.add(line).ok_or_else(bad)?;
                }
            }
            _ => {}
        }
    }
    Ok(proof)
}
