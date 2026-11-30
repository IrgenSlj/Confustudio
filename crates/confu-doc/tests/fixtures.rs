//! Shared fixtures in `tests/doc/` pin the Rust document core and the web
//! app's TypeScript (`app/src/doc.test.ts`) to the same songs, patches and
//! migrations, until the app uses this crate directly.
//!
//! Regenerate after an intended change with
//! `CONFU_WRITE_FIXTURES=1 cargo test -p confu-doc --test fixtures`.

use std::path::PathBuf;

use confu_doc::{ArrangementRow, Command, Slot, Song, Step, compile};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/doc")
}

fn check(name: &str, actual: &str) {
    let path = dir().join(name);
    if std::env::var_os("CONFU_WRITE_FIXTURES").is_some() {
        std::fs::write(&path, format!("{actual}\n")).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e} (set CONFU_WRITE_FIXTURES=1)", path.display()));
    assert_eq!(expected.trim_end(), actual, "{name} changed");
}

/// The factory song with one of everything: locks, conditions, ratchets,
/// micro-timing, a second pattern, an arrangement, param overrides.
fn rich_song() -> Song {
    let mut song = Song::factory();
    let commands = vec![
        Command::SetTempo(97.5),
        Command::SetStep {
            track: 0,
            pattern: 1,
            step: 3,
            value: Some(Step {
                chance: 0.5,
                condition: 43,
                ratchet: 4,
                micro: -0.25,
                locks: vec![("kick_tune".into(), 70.0), ("level".into(), 0.6)],
                ..Step::new(0.9)
            }),
        },
        Command::SetStep {
            track: 5,
            pattern: 0,
            step: 1,
            value: Some(Step {
                locks: vec![("cutoff".into(), 900.0)],
                ..Step::on_row(0.7, 5)
            }),
        },
        Command::SetParam {
            slot: Slot::REVERB,
            id: "size".into(),
            value: None,
        },
        Command::SetParam {
            slot: Slot::DRUMS,
            id: "snare_snap".into(),
            value: Some(0.3),
        },
        Command::SetArrangement(vec![
            ArrangementRow {
                pattern: 0,
                bars: 4,
            },
            ArrangementRow {
                pattern: 1,
                bars: 2,
            },
        ]),
    ];
    Command::Batch(commands).apply(&mut song).unwrap();
    song
}

#[test]
fn factory_song_and_patch() {
    let song = Song::factory();
    check("factory-song.json", &song.to_json());
    check("factory-patch.json", &compile(&song).to_json());
}

#[test]
fn rich_song_and_patch() {
    let song = rich_song();
    check("rich-song.json", &song.to_json());
    check("rich-patch.json", &compile(&song).to_json());
}

#[test]
fn v1_migration() {
    let v1 = std::fs::read_to_string(dir().join("v1-song.json")).unwrap();
    let song = Song::from_json(&v1).unwrap();
    check("v1-migrated.json", &song.to_json());
}
