//! Every saved version opens as the first version opened it: each input in
//! `tests/legacy/songs` was written by that version's own build, and its
//! expected text (version 17) by the last build of the first version. Both
//! open to the same project.

use std::path::PathBuf;

use confu_json::Value;
use confu_song::{Cue, Project, ProjectError, compile};

fn songs() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/legacy/songs")
}

fn read(path: &PathBuf) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// `(input, expected)` for every manifest entry.
fn cases() -> Vec<(String, String)> {
    let manifest = confu_json::parse(&read(&songs().join("migrations.json"))).unwrap();
    let Value::Object(entries) = manifest else {
        panic!("the manifest maps inputs to expected outputs")
    };
    entries
        .into_iter()
        .map(|(input, expected)| (input, expected.as_str().unwrap().to_owned()))
        .collect()
}

/// Opens every input saved as version `v` and compares it with the text
/// the first version wrote after migrating it, opened in turn.
fn version(v: u32) {
    let prefix = format!("v{v}-");
    let cases: Vec<_> = cases()
        .into_iter()
        .filter(|(input, _)| input.rsplit('/').next().unwrap().starts_with(&prefix))
        .collect();
    assert!(!cases.is_empty(), "no saved song of version {v}");
    for (input, expected) in cases {
        let text = read(&songs().join(&input));
        let saved_as = confu_json::parse(&text)
            .unwrap()
            .get("version")
            .and_then(Value::as_f64);
        assert_eq!(saved_as, Some(f64::from(v)), "{input}");
        let project = confu_legacy::open(&text).unwrap_or_else(|e| panic!("{input}: {e}"));
        let first = confu_legacy::open(&read(&songs().join(&expected)));
        assert_eq!(first.as_ref(), Ok(&project), "{input}");
        // The result is current: it reads back on its own and compiles.
        let saved = project.to_json();
        assert_eq!(Project::from_json(&saved).as_ref(), Ok(&project), "{input}");
        let patch = compile(&project, Cue::first(&project));
        assert!(!patch.modules.is_empty(), "{input}");
    }
}

#[test]
fn every_input_has_a_version_test() {
    for (input, _) in cases() {
        let name = input.rsplit('/').next().unwrap();
        let v: u32 = name[1..name.find('-').unwrap()].parse().unwrap();
        assert!((1..=17).contains(&v) && v != 14, "{input}");
    }
}

#[test]
fn song_migrate_v1() {
    version(1);
}

#[test]
fn song_migrate_v2() {
    version(2);
}

#[test]
fn song_migrate_v3() {
    version(3);
}

#[test]
fn song_migrate_v4() {
    version(4);
}

#[test]
fn song_migrate_v5() {
    version(5);
}

#[test]
fn song_migrate_v6() {
    version(6);
}

#[test]
fn song_migrate_v7() {
    version(7);
}

#[test]
fn song_migrate_v8() {
    version(8);
}

#[test]
fn song_migrate_v9() {
    version(9);
}

#[test]
fn song_migrate_v10() {
    version(10);
}

#[test]
fn song_migrate_v11() {
    version(11);
}

#[test]
fn song_migrate_v12() {
    version(12);
}

#[test]
fn song_migrate_v13() {
    version(13);
}

/// No build ever wrote version 14 (the sampler arrived as 15), so a file
/// claiming it is refused, as the first version refused it.
#[test]
fn song_migrate_v14() {
    let v13 = read(&songs().join("v13-rich.json"));
    let v14 = v13.replacen("\"version\":13", "\"version\":14", 1);
    assert_eq!(
        confu_legacy::open(&v14),
        Err(ProjectError::UnknownVersion("14".into()))
    );
}

#[test]
fn song_migrate_v15() {
    version(15);
}

#[test]
fn song_migrate_v16() {
    version(16);
}

#[test]
fn song_migrate_v17() {
    version(17);
}

/// The fixed routing of versions 2 to 4 has no sampler, so those files
/// cannot carry sampler sources.
#[test]
fn sampler_sources_need_version_15() {
    let v4 = read(&songs().join("v4-rich.json"));
    let with_samples = v4.replacen('{', "{\"samples\":[],", 1);
    let Err(ProjectError::Schema { message, .. }) = confu_legacy::open(&with_samples) else {
        panic!("a v4 song with samples opened")
    };
    assert_eq!(message, "sampler sources require song version 15 or later");
}
