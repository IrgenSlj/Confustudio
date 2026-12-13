//! The legacy oracle: SHA-256 of every legacy render, patch and listing
//! (`tests/oracle/manifest.json`). New code must reproduce each hash, or
//! the difference is recorded in `tests/oracle/approved.json`: proposed
//! with its reason, then approved with the owner's date (G1).

use crate::json::{self, Fields};
use crate::sha256::hex;
use crate::{Result, output, root, run};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

struct Manifest {
    legacy_tag: String,
    legacy_commit: String,
    items: Vec<Item>,
}

struct Item {
    id: String,
    args: Vec<String>,
    /// `wav` (the CLI writes `--out`) or `stdout`.
    output: String,
    sha256: String,
}

const MANIFEST: &str = "tests/oracle/manifest.json";
const APPROVED: &str = "tests/oracle/approved.json";

fn manifest() -> Result<Manifest> {
    let v = json::read(MANIFEST)?;
    let item = |i: &json::Value| -> Result<Item> {
        Ok(Item {
            id: i.text("id")?,
            args: i.texts("args")?,
            output: i.text("output")?,
            sha256: i.text("sha256")?,
        })
    };
    let read = || -> Result<Manifest> {
        Ok(Manifest {
            legacy_tag: v.text("legacy_tag")?,
            legacy_commit: v.text("legacy_commit")?,
            items: v.list("items")?.iter().map(item).collect::<Result<_>>()?,
        })
    };
    read().map_err(|e| format!("{MANIFEST}: {e}"))
}

/// A recorded difference: the item's hash now and the date the owner
/// approved it, none while it is only proposed.
struct Approval {
    sha256: String,
    approved: Option<String>,
}

/// The recorded differences by item id; each must give its reason.
fn approvals() -> Result<BTreeMap<String, Approval>> {
    read_approvals(&json::read(APPROVED)?).map_err(|e| format!("{APPROVED}: {e}"))
}

fn read_approvals(v: &json::Value) -> Result<BTreeMap<String, Approval>> {
    let fields = v.as_object().ok_or("not an object")?;
    fields
        .iter()
        .map(|(id, a)| {
            let reason = a.text("reason")?;
            if reason.trim().is_empty() {
                return Err(format!("{id}: no reason"));
            }
            let approval = Approval {
                sha256: a.text("sha256")?,
                approved: a.maybe_text("approved")?,
            };
            Ok((id.clone(), approval))
        })
        .collect()
}

/// The items whose difference the owner has not approved yet: each one
/// keeps `milestone M9` from passing.
pub fn proposed() -> Result<Vec<String>> {
    Ok(approvals()?
        .into_iter()
        .filter(|(_, a)| a.approved.is_none())
        .map(|(id, _)| id)
        .collect())
}

/// What an item's output is (G1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    /// The legacy hash, with no difference recorded.
    Legacy,
    /// The difference the owner approved.
    Approved,
    /// A difference recorded but not approved yet: it passes the daily
    /// checks and keeps `milestone M9` from passing.
    Proposed,
    /// Any other hash. Once a difference is recorded, the legacy hash and
    /// every earlier one are superseded, so a return to one lands here.
    Unexpected,
}

fn verdict(legacy: &str, approval: Option<&Approval>, got: &str) -> Verdict {
    match approval {
        None if got == legacy => Verdict::Legacy,
        Some(a) if got == a.sha256 && a.approved.is_some() => Verdict::Approved,
        Some(a) if got == a.sha256 => Verdict::Proposed,
        _ => Verdict::Unexpected,
    }
}

/// Runs one item with `bin` from `dir` and returns the hash of its output.
fn produce(bin: &Path, dir: &Path, item: &Item) -> Result<String> {
    let bin = bin.to_str().ok_or("binary path is not UTF-8")?;
    let mut args: Vec<&str> = item.args.iter().map(String::as_str).collect();
    match item.output.as_str() {
        "stdout" => Ok(hex(&output(dir, bin, &args)?)),
        "wav" => {
            let out_dir = root().join("target/oracle");
            std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
            let path = out_dir.join(format!("{}.wav", item.id.replace(['/', '@'], "_")));
            let path_str = path.to_str().ok_or("output path is not UTF-8")?.to_owned();
            args.extend(["--out", &path_str]);
            output(dir, bin, &args)?;
            Ok(hex(&std::fs::read(&path).map_err(|e| e.to_string())?))
        }
        other => Err(format!("{}: unknown output `{other}`", item.id)),
    }
}

fn compare(bin: &Path, dir: &Path, id: &str, approvals: &BTreeMap<String, Approval>) -> Result {
    let manifest = manifest()?;
    let items: Vec<&Item> = manifest
        .items
        .iter()
        .filter(|i| id == "all" || i.id == id)
        .collect();
    if items.is_empty() {
        return Err(format!("no oracle item `{id}`"));
    }
    let mut failed = Vec::new();
    for item in &items {
        let got = produce(bin, dir, item)?;
        let approval = approvals.get(&item.id);
        let verdict = verdict(&item.sha256, approval, &got);
        match verdict {
            Verdict::Unexpected if got == item.sha256 => {
                println!("UNEXPECTED {}: back to the superseded legacy hash", item.id);
            }
            Verdict::Unexpected => println!("UNEXPECTED {} {got}", item.id),
            _ => println!("{} {}", format!("{verdict:?}").to_lowercase(), item.id),
        }
        if verdict == Verdict::Unexpected {
            failed.push(item.id.clone());
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} of {} unexpected: {}; a new difference goes in {APPROVED} as proposed, with its reason",
            failed.len(),
            items.len(),
            failed.join(", ")
        ))
    }
}

/// Compares the current CLI (or `bin`) with the legacy hashes.
pub fn diff(id: &str, bin: Option<PathBuf>) -> Result {
    let bin = match bin {
        Some(bin) => bin,
        None => {
            let root = root();
            if !root.join("crates/confu-cli/Cargo.toml").exists() {
                return Err("confu-cli is not ported yet".into());
            }
            run(
                &root,
                "cargo",
                &["build", "--release", "--locked", "-p", "confu-cli"],
            )?;
            root.join("target/release/confu")
        }
    };
    compare(&bin, &root(), id, &approvals()?)
}

/// Builds the legacy CLI from its tag in `target/legacy` and reproduces
/// every hash, approvals ignored: proof the oracle is sound on this machine.
pub fn legacy() -> Result {
    let manifest = manifest()?;
    let root = root();
    let tree = root.join("target/legacy");
    let commit = String::from_utf8_lossy(&output(
        &root,
        "git",
        &["rev-parse", &format!("{}^{{commit}}", manifest.legacy_tag)],
    )?)
    .trim()
    .to_owned();
    if commit != manifest.legacy_commit {
        return Err(format!(
            "{} is at {commit}, expected {}",
            manifest.legacy_tag, manifest.legacy_commit
        ));
    }
    // A plain export, not a worktree: CI restores `target/legacy/target`
    // from its cache, and the stamp says which commit the files are from.
    let stamp = tree.join(".oracle-commit");
    if std::fs::read_to_string(&stamp).ok().as_deref() != Some(commit.as_str()) {
        extract(&root, &commit, &tree)?;
        std::fs::write(&stamp, &commit).map_err(|e| e.to_string())?;
    }
    run(
        &tree,
        "cargo",
        &["build", "--release", "--locked", "-p", "confu-cli"],
    )?;
    compare(
        &tree.join("target/release/confu"),
        &tree,
        "all",
        &BTreeMap::new(),
    )
}

/// Writes the files of `commit` into `dir` (`git archive | tar -x`).
fn extract(root: &std::path::Path, commit: &str, dir: &std::path::Path) -> Result {
    use std::process::{Command, Stdio};
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut archive = Command::new("git")
        .args(["archive", "--format=tar", commit])
        .current_dir(root)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let stdout = archive.stdout.take().ok_or("git archive has no output")?;
    let untar = Command::new("tar")
        .args(["-x", "-f", "-"])
        .current_dir(dir)
        .stdin(stdout)
        .status()
        .map_err(|e| e.to_string())?;
    let archived = archive.wait().map_err(|e| e.to_string())?;
    if archived.success() && untar.success() {
        Ok(())
    } else {
        Err(format!("could not export {commit} to {}", dir.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oracle_verdicts() {
        let recorded = read_approvals(
            &json::parse(
                br#"{"a": {"sha256": "A2", "reason": "r", "approved": "2026-12-11"},
                     "b": {"sha256": "B2", "reason": "r"}}"#,
            )
            .unwrap(),
        )
        .unwrap();
        let of = |id: &str, legacy: &str, got: &str| verdict(legacy, recorded.get(id), got);
        assert_eq!(of("c", "C1", "C1"), Verdict::Legacy);
        assert_eq!(of("c", "C1", "C2"), Verdict::Unexpected);
        assert_eq!(of("a", "A1", "A2"), Verdict::Approved);
        assert_eq!(of("b", "B1", "B2"), Verdict::Proposed);
        // Superseded: the legacy hash, or any earlier difference.
        assert_eq!(of("a", "A1", "A1"), Verdict::Unexpected);
        assert_eq!(of("b", "B1", "B1"), Verdict::Unexpected);
        assert_eq!(of("a", "A1", "A0"), Verdict::Unexpected);
        // Every difference gives its reason.
        let bare = json::parse(br#"{"a": {"sha256": "A2", "reason": " "}}"#).unwrap();
        assert!(read_approvals(&bare).is_err());
        // The repository's own file reads.
        approvals().unwrap();
    }
}
