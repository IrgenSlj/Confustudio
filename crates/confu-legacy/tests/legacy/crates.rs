//! The document crates (C1): song, session, control and legacy are
//! `no_std`, none depends on the engine, and only `confu-legacy` knows an
//! older format.

use std::path::PathBuf;

use confu_song::{Project, ProjectError};

const CRATES: &[&str] = &["song", "session", "control", "legacy"];

fn crate_file(name: &str, file: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(format!("confu-{name}"))
        .join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The names under a manifest's `[dependencies]`, not its dev ones.
fn dependencies(manifest: &str) -> Vec<String> {
    manifest
        .lines()
        .skip_while(|line| line.trim() != "[dependencies]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split(['.', '=', ' ']).next())
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect()
}

#[test]
fn pattern_c1_the_document_crates_are_no_std_and_engine_free() {
    for name in CRATES {
        let lib = crate_file(name, "src/lib.rs");
        assert!(
            lib.lines().any(|line| line == "#![no_std]"),
            "confu-{name} is no_std"
        );
        let deps = dependencies(&crate_file(name, "Cargo.toml"));
        assert!(!deps.is_empty(), "confu-{name} lists its dependencies");
        for dep in &deps {
            assert!(
                dep != "confu-engine" && (dep.starts_with("confu-") || dep == "libm"),
                "confu-{name} depends on {dep}"
            );
        }
    }
}

#[test]
fn pattern_c1_only_legacy_reads_an_older_format() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/project/v18.json");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(matches!(
        Project::from_json(&text),
        Err(ProjectError::UnknownVersion(v)) if v == "18"
    ));
    let opened = confu_legacy::open(&text).expect("legacy opens it");
    assert_eq!(Project::from_json(&opened.to_json()), Ok(opened));
}
