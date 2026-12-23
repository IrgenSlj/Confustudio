//! The first version's frozen song and patch fixtures (`tests/legacy/doc`):
//! its saves open to the songs it built, those compile to its patches, and
//! scene morphs send its values.
//!
//! The saves never change. The patches carry what the engine has since
//! grown (MIDI routes, the pattern bank's layout); after a deliberate change
//! to the patch, rewrite them with
//! `CONFU_BLESS=1 cargo test -p confu-legacy --test legacy fixtures::` and check the
//! diff touches nothing the first version played.

use std::path::PathBuf;

use confu_json::Value;
use confu_song::{
    Command, Cue, Patch, PatternId, Project, Row, Scene, Slot, SongId, Step, compile, morph,
    slot_of,
};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/legacy/doc")
}

fn read(name: &str) -> String {
    let path = dir().join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn check(name: &str, actual: &str) {
    if std::env::var_os("CONFU_BLESS").is_some() {
        std::fs::write(dir().join(name), format!("{actual}\n")).unwrap();
    }
    assert_eq!(read(name).trim_end(), actual, "{name} changed");
}

fn legacy(name: &str) -> Project {
    confu_legacy::open(&read(name)).unwrap()
}

/// The patch the project's first song compiles to.
fn patch(project: &Project) -> Patch {
    compile(project, Cue::first(project))
}

/// The factory song with one of everything: locks, conditions, ratchets,
/// micro-timing, a second pattern, an arrangement, param overrides.
fn rich_song() -> Project {
    let mut project = Project::legacy_factory();
    let (p1, p2) = (PatternId(0), PatternId(1));
    let commands = vec![
        Command::SetTempo {
            song: SongId(0),
            tempo: 97.5,
        },
        Command::AddPattern {
            pattern: p2,
            name: "P2".into(),
            copy: None,
            at: 1,
        },
        Command::SetStep {
            track: 0,
            pattern: p2,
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
            pattern: p1,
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
        Command::SetParam {
            block: Slot::DRUMS,
            id: "snare_snap".into(),
            value: Some(0.3),
        },
        Command::SetRows {
            song: SongId(0),
            rows: vec![
                Row {
                    pattern: p1,
                    bars: 4,
                    signature: None,
                },
                Row {
                    pattern: p2,
                    bars: 2,
                    signature: None,
                },
            ],
        },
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
    Command::Batch(commands).apply(&mut project).unwrap();
    Command::Batch(scenes).apply(&mut project).unwrap();
    project
}

#[test]
fn factory_song_and_patch() {
    let project = Project::legacy_factory();
    assert_eq!(legacy("factory-song.json"), project);
    check("factory-patch.json", &patch(&project).to_json());
    // Today's factory song is that save with its kit split per drum.
    let mut split = project;
    split.split_kit();
    let factory = Project::factory();
    assert_eq!(split.topology(), factory.topology());
    assert_eq!(split.tracks(), factory.tracks());
}

#[test]
fn a_saved_piano_without_a_bridge_setting_compiles_to_the_v1_sound() {
    use confu_engine::Patch;
    use confu_song::TopologyEdit;

    let mut project = Project::factory();
    let bass = project
        .tracks()
        .iter()
        .find(|track| track.name == "Bass")
        .unwrap();
    Command::Topology(TopologyEdit::ReplaceInstrument {
        block: bass.target,
        module: "confu.piano",
    })
    .apply(&mut project)
    .unwrap();
    let saved = project.to_json();
    assert!(!saved.contains("bridge_coupling"));
    let reloaded = Project::from_json(&saved).unwrap();
    let patch = Patch::from_json(&patch(&reloaded).to_json(), &confu_modules::MODULES).unwrap();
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
    let project = rich_song();
    assert_eq!(legacy("rich-song.json"), project);
    check("rich-patch.json", &patch(&project).to_json());
}

#[test]
fn rich_song_morph() {
    let project = rich_song();
    let ends = project.ends();
    let held = morph(&project, ends, 0.5);
    let rows: Vec<Value> = [0.0, 0.25, 0.5, 1.0]
        .iter()
        .map(|&x| {
            let moved = morph(&project, ends, x);
            let ops = (held.iter())
                .map(|&(block, id, _)| {
                    let d = project.block_descriptor(block).unwrap();
                    let index = d.param_index(id).unwrap();
                    let p = &d.params[index];
                    // The legacy app sent the song's own value at an end
                    // that holds none; now the fader leaves the param alone.
                    let own = || {
                        let own = project.param(block, id);
                        let own = own.unwrap_or_else(|| project.parameter_default(block, p));
                        p.from_normalized(p.to_normalized(own as f32))
                    };
                    let at = moved.iter().find(|m| (m.0, m.1) == (block, id));
                    Value::Array(vec![
                        f64::from(slot_of(&project, block).unwrap()).into(),
                        (index as f64).into(),
                        f64::from(at.map_or_else(own, |m| m.2)).into(),
                    ])
                })
                .collect();
            Value::Array(vec![f64::from(x).into(), Value::Array(ops)])
        })
        .collect();
    check("rich-morph.json", &Value::Array(rows).to_string());
}

#[test]
fn v1_migration() {
    assert_eq!(legacy("v1-migrated.json"), legacy("v1-song.json"));
}
