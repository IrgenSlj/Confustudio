//! The legacy oracle: SHA-256 of every legacy render, patch and listing
//! (`tests/oracle/manifest.json`). New code must reproduce each hash, or the
//! owner approves the difference in `tests/oracle/approved.json`.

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

/// Approved hashes by item id; each approval must give its reason.
fn approved() -> Result<BTreeMap<String, String>> {
    let v = json::read(APPROVED)?;
    let fields = v.as_object().ok_or(format!("{APPROVED}: not an object"))?;
    fields
        .iter()
        .map(|(id, a)| {
            let reason = a.text("reason")?;
            if reason.trim().is_empty() {
                return Err(format!("{id}: no reason"));
            }
            Ok((id.clone(), a.text("sha256")?))
        })
        .collect::<Result<_>>()
        .map_err(|e| format!("{APPROVED}: {e}"))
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

fn compare(bin: &Path, dir: &Path, id: &str, approved: &BTreeMap<String, String>) -> Result {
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
        let ok = got == item.sha256 || approved.get(&item.id).is_some_and(|a| *a == got);
        println!("{} {}", if ok { "same" } else { "DIFF" }, item.id);
        if !ok {
            failed.push(item.id.clone());
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} of {} differ: {}",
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
    let approved = approved()?;
    compare(&bin, &root(), id, &approved)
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
