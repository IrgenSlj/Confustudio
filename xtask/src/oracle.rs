//! The legacy oracle: SHA-256 of every legacy render, patch and listing
//! (`tests/oracle/manifest.json`). New code must reproduce each hash, or the
//! owner approves the difference in `tests/oracle/approved.json`.

use crate::{Result, output, read_json, root, run};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct Manifest {
    legacy_tag: String,
    legacy_commit: String,
    items: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    id: String,
    args: Vec<String>,
    /// `wav` (the CLI writes `--out`) or `stdout`.
    output: String,
    sha256: String,
}

#[derive(Deserialize)]
struct Approval {
    sha256: String,
    #[allow(dead_code)]
    reason: String,
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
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

fn compare(bin: &Path, dir: &Path, id: &str, approved: &BTreeMap<String, Approval>) -> Result {
    let manifest: Manifest = read_json("tests/oracle/manifest.json")?;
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
        let ok = got == item.sha256 || approved.get(&item.id).is_some_and(|a| a.sha256 == got);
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
    let approved: BTreeMap<String, Approval> = read_json("tests/oracle/approved.json")?;
    compare(&bin, &root(), id, &approved)
}

/// Builds the legacy CLI from its tag in `target/legacy` and reproduces
/// every hash, approvals ignored: proof the oracle is sound on this machine.
pub fn legacy() -> Result {
    let manifest: Manifest = read_json("tests/oracle/manifest.json")?;
    let root = root();
    let tree = root.join("target/legacy");
    if !tree.join("Cargo.toml").exists() {
        let tree_str = tree.to_str().ok_or("path is not UTF-8")?;
        run(
            &root,
            "git",
            &[
                "worktree",
                "add",
                "--detach",
                tree_str,
                &manifest.legacy_tag,
            ],
        )?;
    }
    let head = String::from_utf8_lossy(&output(&tree, "git", &["rev-parse", "HEAD"])?)
        .trim()
        .to_owned();
    if head != manifest.legacy_commit {
        return Err(format!(
            "{} is at {head}, expected {}",
            tree.display(),
            manifest.legacy_commit
        ));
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
