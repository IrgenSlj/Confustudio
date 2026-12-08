//! Frozen song, patch, migration, and morph fixtures in `tests/doc/`.
//! Regenerate compiled fixtures after an intended format or behavior change
//! with `CONFU_WRITE_FIXTURES=1 cargo test -p confu-doc --test fixtures`.

use std::path::PathBuf;

use confu_doc::{ArrangementRow, Command, EngineOp, Scene, Slot, Song, Step, compile, morph};
use confu_engine::json::Value;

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

fn legacy(name: &str) -> Song {
    Song::from_json(&std::fs::read_to_string(dir().join(name)).unwrap()).unwrap()
}

/// The factory song with one of everything: locks, conditions, ratchets,
/// micro-timing, a second pattern, an arrangement, param overrides.
fn rich_song() -> Song {
    let mut song = Song::legacy_factory();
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
                ..Step::on_note(0.7, 8)
            }),
        },
        Command::SetParam {
            block: Slot::REVERB,
            id: "size".into(),
            value: None,
        },
        // Return A's tone was the delay's 4 kHz damping, which the v17
        // migration reads against the song's tempo (3/16 at 97.5 BPM).
        Command::SetParam {
            block: Slot::DELAY,
            id: "tone".into(),
            value: Some(0.3783),
        },
        Command::SetParam {
            block: Slot::DRUMS,
            id: "snare_snap".into(),
            value: Some(0.3),
        },
        Command::SetArrangement(vec![ArrangementRow::new(0, 4), ArrangementRow::new(1, 2)]),
    ];
    let scene = |pairs: &[(u32, &str, f64)]| {
        let mut s = Scene::default();
        for &(slot, id, v) in pairs {
            s.params.entry(slot).or_default().insert(id.into(), v);
        }
        Box::new(s)
    };
    let scenes = vec![
        Command::SetScene {
            index: 0,
            scene: scene(&[(Slot::BASS, "cutoff", 120.0), (Slot::DELAY, "time", 0.0)]),
        },
        Command::SetScene {
            index: 1,
            scene: scene(&[
                (Slot::BASS, "cutoff", 2_400.0),
                (Slot::MIXER, "ch3_gain", -12.0),
                (Slot::REVERB, "size", 1.0),
            ]),
        },
    ];
    Command::Batch(commands).apply(&mut song).unwrap();
    Command::Batch(scenes).apply(&mut song).unwrap();
    song
}

#[test]
fn factory_song_and_patch() {
    let song = Song::legacy_factory();
    assert_eq!(legacy("factory-song.json"), song);
    check("factory-patch.json", &compile(&song).to_json());
    // Today's factory song is that save with its kit split per drum.
    let mut split = song;
    split.split_kit();
    let factory = Song::factory();
    assert_eq!(split.topology(), factory.topology());
    assert_eq!(split.tracks(), factory.tracks());
}

#[test]
fn a_saved_piano_without_a_bridge_setting_compiles_to_the_v1_sound() {
    use confu_doc::TopologyEdit;
    use confu_engine::Patch;

    let mut song = Song::factory();
    let bass = song
        .tracks()
        .iter()
        .find(|track| track.name == "Bass")
        .unwrap();
    Command::Topology(TopologyEdit::ReplaceInstrument {
        block: bass.target,
        module: "confu.piano",
    })
    .apply(&mut song)
    .unwrap();
    let saved = song.to_json();
    assert!(!saved.contains("bridge_coupling"));
    let reloaded = Song::from_json(&saved).unwrap();
    let patch = Patch::from_json(&compile(&reloaded).to_json()).unwrap();
    let piano = patch
        .modules
        .iter()
        .find(|m| m.descriptor.id == "confu.piano")
        .unwrap();
    assert_eq!(
        piano.params[piano.descriptor.param_index("bridge_coupling").unwrap()],
        0.0
    );
}

#[test]
fn rich_song_and_patch() {
    let song = rich_song();
    assert_eq!(legacy("rich-song.json"), song);
    check("rich-patch.json", &compile(&song).to_json());
}

#[test]
fn rich_song_morph() {
    let song = rich_song();
    let rows: Vec<Value> = [0.0, 0.25, 0.5, 1.0]
        .iter()
        .map(|&x| {
            let ops = morph(&song, 0, 1, x)
                .into_iter()
                .map(|op| match op {
                    EngineOp::Param { slot, index, value } => Value::Array(vec![
                        f64::from(slot).into(),
                        f64::from(index).into(),
                        value.into(),
                    ]),
                    other => panic!("morph only sets params: {other:?}"),
                })
                .collect();
            Value::Array(vec![x.into(), Value::Array(ops)])
        })
        .collect();
    check("rich-morph.json", &Value::Array(rows).to_string());
}

#[test]
fn v1_migration() {
    let v1 = std::fs::read_to_string(dir().join("v1-song.json")).unwrap();
    let song = Song::from_json(&v1).unwrap();
    assert_eq!(legacy("v1-migrated.json"), song);
}
