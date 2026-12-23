//! Project formats, 18 on (C5): each has a frozen save its own build
//! wrote, and each opens in the current format. A newer save opens when
//! its `minReader` allows, and a retired key is never written or read.

use std::path::PathBuf;

use confu_engine::{Engine, Patch};
use confu_json::Value;
use confu_song::{
    Block, Chain, Command, Cue, KeySource, MIN_READER, Project, ProjectError, RETIRED,
    TopologyEdit, VERSION, compile,
};

fn read(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/project")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The current format's save, which confu-song's `rich` test writes.
fn current() -> Project {
    Project::from_json(&read("rich.json")).unwrap()
}

/// The current save with another version and `minReader`.
fn saved_as(version: u32, min_reader: u32) -> String {
    let text = read("rich.json");
    let start = format!(r#"{{"version":{VERSION},"minReader":"#);
    let rest = text.strip_prefix(&start).expect("a save starts so");
    let rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    format!(r#"{{"version":{version},"minReader":{min_reader}{rest}"#)
}

#[test]
fn pattern_c5_every_project_format_has_a_frozen_save_that_opens() {
    for v in 18..=VERSION {
        let text = read(&format!("v{v}.json"));
        let version = confu_json::parse(&text)
            .unwrap()
            .get("version")
            .and_then(Value::as_f64);
        assert_eq!(version, Some(f64::from(v)), "v{v}.json is a v{v} save");
        let project = confu_legacy::open(&text).unwrap_or_else(|e| panic!("v{v}: {e}"));
        let saved = project.to_json();
        assert_eq!(Project::from_json(&saved).as_ref(), Ok(&project), "v{v}");
    }
}

/// v23 lets a pattern automate the mixes: a v22 save automates none, and
/// nothing else changes.
#[test]
fn perform_record_held_effects_a_v22_save_automates_no_mix() {
    let mut expected = current();
    let bank: Vec<_> = (expected.patterns().iter())
        .flat_map(|p| p.mixes.keys().map(|&track| (track, p.id)))
        .collect();
    assert_eq!(bank.len(), 2, "rich.json automates two mixes");
    for (track, pattern) in bank {
        let lanes = Vec::new();
        let clear = Command::SetLanes {
            track,
            pattern,
            lanes,
        };
        clear.apply(&mut expected).unwrap();
    }
    assert_eq!(confu_legacy::open(&read("v22.json")), Ok(expected));
}

/// v20 says what a key is: a v19 ducker's key track is one whose notes it
/// follows, and nothing else changes.
#[test]
fn mixer_sidechain_key_a_v19_key_track_is_its_notes() {
    let v19 = confu_legacy::open(&read("v19.json")).unwrap();
    // The ducker has the ID the wave takes in the later save, so the wave
    // took the next.
    let mut text = read("v22.json");
    for key in [r#""id":20,"#, r#""20":{"#, r#""from":20,"#] {
        assert_eq!(text.matches(key).count(), 1, "{key}");
        text = text.replace(key, &key.replace("20", "21"));
    }
    let mut expected = confu_legacy::open(&text).unwrap();
    let kick = expected.tracks()[0].seq;
    let insert = TopologyEdit::InsertBlock {
        chain: Chain::Master,
        index: 0,
        block: Block {
            key: Some(KeySource::Notes(kick)),
            ..v19.topology().master[0]
        },
    };
    Command::Topology(insert).apply(&mut expected).unwrap();
    assert_eq!(v19, expected);
    assert_eq!(v19.topology().master[0].module, "confu.ducker");
}

/// v19 added track routing: a v18 track follows the selection and takes
/// no input, and nothing else changes.
#[test]
fn song_track_routing_a_v18_track_follows_the_selection() {
    let v18 = confu_legacy::open(&read("v18.json")).unwrap();
    let mut expected = confu_legacy::open(&read("v22.json")).unwrap();
    let routed: Vec<_> = expected
        .tracks()
        .iter()
        .filter(|t| t.midi_channel.is_some() || t.input.is_some())
        .map(|t| t.seq)
        .collect();
    assert!(!routed.is_empty(), "v22.json routes a track");
    for track in routed {
        let clear = [
            Command::SetTrackMidiChannel {
                track,
                channel: None,
            },
            Command::SetTrackInput { track, input: None },
        ];
        for command in clear {
            command.apply(&mut expected).unwrap();
        }
    }
    assert_eq!(v18, expected);
}

#[test]
fn pattern_c5_a_newer_save_opens_only_when_its_min_reader_allows() {
    let next = VERSION + 1;
    // A later build that wrote only what this one reads.
    assert_eq!(confu_legacy::open(&saved_as(next, VERSION)), Ok(current()));
    // One that needs a later reader.
    assert_eq!(
        confu_legacy::open(&saved_as(next, next)),
        Err(ProjectError::Newer(next.to_string()))
    );
    // The promise is still checked: a key this build does not read fails.
    let unknown = saved_as(next, VERSION).replacen(
        r#""midiChannel":"#,
        r#""midiChannel2":1,"midiChannel":"#,
        1,
    );
    assert!(matches!(
        Project::from_json(&unknown),
        Err(ProjectError::Schema { message, .. }) if message == "unexpected key"
    ));
    // A current save names a reader from the first that read `minReader`
    // to itself.
    for min_reader in [MIN_READER - 1, VERSION + 1] {
        assert!(Project::from_json(&saved_as(VERSION, min_reader)).is_err());
    }
}

/// How many objects of a kind a save holds.
fn count(save: &Value, object: &str) -> usize {
    match object {
        "project" => 1,
        "track" => save.get("tracks").and_then(Value::as_array).unwrap().len(),
        other => panic!("no place for {other}"),
    }
}

/// The `i`th object of a kind in a save.
fn object_at<'a>(save: &'a mut Value, object: &str, i: usize) -> &'a mut Vec<(String, Value)> {
    let node = match object {
        "project" => save,
        _ => {
            let Value::Object(root) = save else {
                panic!("a save is an object")
            };
            let tracks = &mut root.iter_mut().find(|(k, _)| k == "tracks").unwrap().1;
            let Value::Array(tracks) = tracks else {
                panic!("tracks is an array")
            };
            &mut tracks[i]
        }
    };
    let Value::Object(fields) = node else {
        panic!("{object} is an object")
    };
    fields
}

#[test]
fn pattern_c5_retired_keys_are_never_written_and_never_read() {
    let saved = confu_json::parse(&read("rich.json")).unwrap();
    for (object, retired) in RETIRED {
        for i in 0..count(&saved, object) {
            let mut value = saved.clone();
            let fields = object_at(&mut value, object, i);
            for key in retired {
                assert!(
                    fields.iter().all(|(k, _)| k != key),
                    "{object} {i} writes retired `{key}`"
                );
            }
            fields.push((retired[0].to_owned(), Value::Number(1.0)));
            assert!(
                matches!(
                    Project::from_value(&value),
                    Err(ProjectError::Schema { message, .. }) if message == "unexpected key"
                ),
                "{object} {i} reads retired `{}`",
                retired[0]
            );
        }
    }
}

/// v22 made a track's LFOs modulators with routes. The same save plays the
/// same samples as the last build that ran them inside the instrument.
#[test]
fn pattern_a5_a_v21_songs_lfo_sounds_as_it_did() {
    let digest = |project: &Project| {
        let patch = compile(project, Cue::first(project)).to_json();
        let patch = Patch::from_json(&patch, &confu_modules::MODULES).unwrap();
        let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
        engine.play();
        let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        // Four bars at 97.5 BPM and a little more.
        for _ in 0..3_750 {
            engine.process(&mut l, &mut r);
            for x in l.iter().chain(&r) {
                hash = (hash ^ u64::from(x.to_bits())).wrapping_mul(0x0100_0000_01b3);
            }
        }
        hash
    };
    let project = confu_legacy::open(&read("v21.json")).unwrap();
    assert_eq!(digest(&project), 0x750e_068c_7f83_38f7);
}
