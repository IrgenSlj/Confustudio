//! What a push touched, so CI reruns only the ledger rows it can reach
//! (`ledger verify --since REV`). The nightly run reruns every row.

use crate::ledger::LEDGER;
use crate::{Result, layers, output, root};
use std::collections::BTreeSet;

/// Files no row's check reads: a change to one reruns nothing. The ledger
/// is one: `ledger verify` reruns the rows whose line changed. So are the
/// docs but those below; the gate, which runs on every push, reads them.
const QUIET: &[&str] = &[
    "AGENTS.md",
    "CLAUDE.md",
    "CONTRIBUTING.md",
    "README.md",
    "rewrite/state.json",
];

/// Files outside the crates that a crate reads.
const READ_BY: &[(&str, &str)] = &[
    // The command reference, checked against the registry.
    ("docs/COMMANDS.md", "confu-song"),
    // The manual, whose sections the strings table links to.
    ("docs/MANUAL.md", "confu-widgets"),
    ("docs/MANUAL-INSTRUMENTS.md", "confu-widgets"),
    ("docs/MANUAL-REFERENCE.md", "confu-widgets"),
    // What the renders are measured against.
    ("tests/precision/record.tsv", "confu-render"),
];

/// Which rows a change reaches.
#[derive(Debug, PartialEq)]
pub enum Scope {
    /// Every row, and why.
    All(String),
    /// The workspace packages the change builds into.
    Some(BTreeSet<String>),
}

impl Scope {
    /// Whether a row whose check builds `builds` (`None`: any package) reruns.
    pub fn reaches(&self, builds: Option<&[&str]>) -> bool {
        match self {
            Scope::All(_) => true,
            Scope::Some(packages) => match builds {
                None => !packages.is_empty(),
                Some(names) => names.iter().any(|n| packages.contains(*n)),
            },
        }
    }
}

/// A package: its name, folder (relative to the root) and every workspace
/// crate it depends on, dev ones included, since tests build them.
pub struct Package {
    pub name: String,
    pub dir: String,
    pub deps: Vec<String>,
}

/// The scope of the change from `since` to the checkout.
pub fn since(rev: &str) -> Result<Scope> {
    if rev.bytes().all(|b| b == b'0') {
        return Ok(Scope::All("no earlier commit".into()));
    }
    let commit = format!("{rev}^{{commit}}");
    if output(&root(), "git", &["cat-file", "-e", &commit]).is_err() {
        return Ok(Scope::All(format!("{rev} is not in this checkout")));
    }
    let diff = output(&root(), "git", &["diff", "--name-only", rev, "HEAD"])?;
    let diff = String::from_utf8_lossy(&diff);
    let changed: Vec<&str> = diff.lines().collect();
    Ok(scope(&changed, &layers::workspace()?))
}

/// The pure part of [`since`].
fn scope(changed: &[&str], packages: &[Package]) -> Scope {
    let mut reached = BTreeSet::new();
    for &path in changed {
        if let Some(&(_, name)) = READ_BY.iter().find(|(p, _)| *p == path) {
            reached.insert(name.to_string());
            continue;
        }
        let doc = path.starts_with("docs/") && path.ends_with(".md");
        if doc || path == LEDGER || QUIET.contains(&path) {
            continue;
        }
        let owner = packages.iter().find(|p| {
            path.strip_prefix(p.dir.as_str())
                .is_some_and(|r| r.starts_with('/'))
        });
        match owner {
            Some(p) if p.name != "xtask" => {
                reached.insert(p.name.clone());
            }
            _ => return Scope::All(format!("{path} changed")),
        }
    }
    // Whatever depends on a changed crate builds it.
    loop {
        let before = reached.len();
        for p in packages {
            if p.deps.iter().any(|d| reached.contains(d)) {
                reached.insert(p.name.clone());
            }
        }
        if reached.len() == before {
            break;
        }
    }
    Scope::Some(reached)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packages() -> Vec<Package> {
        let p = |name: &str, deps: &[&str]| Package {
            name: name.into(),
            dir: format!("crates/{name}"),
            deps: deps.iter().map(|d| (*d).into()).collect(),
        };
        let mut all = vec![p("dsp", &[]), p("engine", &["dsp"]), p("app", &["engine"])];
        all.push(Package {
            name: "xtask".into(),
            dir: "xtask".into(),
            deps: Vec::new(),
        });
        all
    }

    fn some(names: &[&str]) -> Scope {
        Scope::Some(names.iter().map(|n| (*n).into()).collect())
    }

    #[test]
    fn a_change_reaches_its_crate_and_the_crates_above_it() {
        let all = packages();
        let leaf = scope(&["crates/app/src/side.rs"], &all);
        assert_eq!(leaf, some(&["app"]));
        assert!(leaf.reaches(Some(&["app", "web"])) && !leaf.reaches(Some(&["engine"])));
        assert!(leaf.reaches(None), "a check that builds everything reruns");
        let low = scope(&["crates/dsp/src/lib.rs"], &all);
        assert_eq!(low, some(&["app", "dsp", "engine"]));
    }

    #[test]
    fn quiet_files_rerun_nothing_and_a_doc_its_reader() {
        let quiet = [
            "AGENTS.md",
            LEDGER,
            "rewrite/state.json",
            "docs/PLATFORM.md",
        ];
        let s = scope(&quiet, &packages());
        assert_eq!(s, some(&[]));
        assert!(!s.reaches(None) && !s.reaches(Some(&["app"])));
        let manual = scope(&["docs/MANUAL.md"], &packages());
        assert_eq!(manual, some(&["confu-widgets"]));
        assert!(manual.reaches(None), "the gate's rows read the manual");
    }

    #[test]
    fn anything_else_reruns_every_row() {
        for path in [
            "docs/images/a.png",
            "tests/oracle/x",
            "Cargo.lock",
            "xtask/src/ledger.rs",
        ] {
            assert!(
                matches!(scope(&[path], &packages()), Scope::All(_)),
                "{path}"
            );
        }
        let prefix = Package {
            name: "app2".into(),
            dir: "crates/app2".into(),
            deps: Vec::new(),
        };
        assert!(
            matches!(scope(&["crates/app2x/a.rs"], &[prefix]), Scope::All(_)),
            "a folder is matched whole"
        );
    }
}
