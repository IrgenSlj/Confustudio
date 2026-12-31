use super::*;
use confu_song::{PatternId, Steps};

/// Today's factory project as the last single-song format saved it.
const V17: &str = include_str!("../../../../tests/legacy/songs/v17-factory.json");
const P1: PatternId = PatternId(0);

fn steps(project: &Project, name: &str) -> Steps {
    let track = project.tracks().iter().find(|t| t.name == name).unwrap();
    project.sequence(track.seq, P1).unwrap().steps.clone()
}

#[test]
fn a_v1_song_becomes_pattern_1() {
    let text = r#"{"version":1,"tempo":99,"swing":0.1,
        "drums":[{"name":"Kick","note":0,"steps":[1,0,0.4,0,0,0,0,0,0,0,0,0,0,0,0,0]}],
        "bass":{"steps":[3,null,null,null,null,null,null,null,null,null,null,null,null,null,null,null]},
        "lead":{"steps":[null,null,null,null,null,null,null,null,null,null,null,null,null,null,null,null]},
        "params":{}}"#;
    let project = crate::open(text).unwrap();
    assert_eq!(project.songs()[0].tempo, 99.0);
    assert_eq!(project.patterns().len(), 1);
    let kick = steps(&project, "Kick");
    assert_eq!(kick[0].as_ref().map(|s| s.velocity), Some(1.0));
    assert_eq!(kick[1], None);
    assert_eq!(kick[2].as_ref().map(|s| s.velocity), Some(0.4));
    // Row 3 of the minor scale: 5 semitones above the root.
    let bass = steps(&project, "Bass");
    assert_eq!(bass[0].as_ref().and_then(|s| s.note), Some(5));
    // A voice v1 did not save is cleared, not left with the factory groove.
    assert!(steps(&project, "Snare").is_empty());
    assert!(project.params().is_empty());
}

#[test]
fn a_v2_song_gains_an_empty_arrangement() {
    let mut v = confu_json::parse(include_str!(
        "../../../../tests/legacy/doc/factory-song.json"
    ))
    .unwrap();
    let Value::Object(fields) = &mut v else {
        unreachable!()
    };
    fields.retain(|(k, _)| k != "arrangement");
    fields.retain(|(k, _)| k != "scenes");
    fields[0].1 = Value::Number(2.0);
    assert_eq!(
        Project::from_value(&migrate(&v).unwrap()),
        Ok(Project::legacy_factory())
    );
}

#[test]
fn a_v7_master_becomes_the_bus_and_its_ceiling_moves_to_a_new_limiter() {
    // The factory song as v7 wrote it: `limiter` named the confu.master
    // block, which held the ceiling (here also in scene 2).
    let project = crate::open(V17).unwrap();
    let mut v = confu_json::parse(V17).unwrap();
    let Value::Object(fields) = &mut v else {
        unreachable!()
    };
    let mut bus = 0;
    for (key, value) in fields.iter_mut() {
        match key.as_str() {
            "version" => *value = Value::Number(7.0),
            "routing" => {
                let Value::Object(routing) = value else {
                    unreachable!()
                };
                routing.retain(|(k, _)| k != "limiter");
                for (k, id) in routing.iter_mut() {
                    if k == "bus" {
                        k.clear();
                        k.push_str("limiter");
                        bus = id.as_f64().unwrap() as u32;
                    }
                }
            }
            _ => {}
        }
    }
    let text = v.to_string().replace(
        &alloc::format!(r#""{bus}":{{"gain":6}}"#),
        &alloc::format!(r#""{bus}":{{"gain":6,"ceiling":-3}}"#),
    );
    let text = text.replacen(
        r#"{"params":{}}"#,
        &alloc::format!(r#"{{"params":{{"{bus}":{{"ceiling":-6}}}}}}"#),
        2,
    );
    assert!(text.contains(r#""ceiling":-3"#) && text.contains(r#""ceiling":-6"#));

    let migrated = crate::open(&text).unwrap();
    let routing = migrated.topology();
    assert_eq!(routing.bus, bus);
    let max = project
        .topology()
        .blocks()
        .filter(|b| b.module != "confu.limiter")
        .map(|b| b.id)
        .chain(project.tracks().iter().map(|t| t.seq))
        .max()
        .unwrap();
    assert_eq!(routing.limiter, max + 1);
    assert_eq!(migrated.param(routing.limiter, "ceiling"), Some(-3.0));
    assert_eq!(migrated.param(bus, "ceiling"), None);
    assert_eq!(migrated.param(bus, "gain"), Some(6.0));
    assert_eq!(
        migrated.scenes()[1]
            .params
            .get(&routing.limiter)
            .and_then(|p| p.get("ceiling")),
        Some(&-6.0)
    );
    assert!(!migrated.scenes()[1].params.contains_key(&bus));
}

#[test]
fn a_melodic_step_holds_any_note_and_v11_rows_become_notes() {
    use confu_song::Command;
    let mut project = Project::factory();
    let bass = project
        .tracks()
        .iter()
        .find(|t| t.name == "Bass")
        .unwrap()
        .seq;
    // C sharp is off the minor scale and two octaves up: both fine now.
    Command::SetStep {
        track: bass,
        pattern: P1,
        step: 3,
        value: Some(Step::on_note(0.9, 25)),
    }
    .apply(&mut project)
    .unwrap();
    let back = crate::open(&project.to_json()).unwrap();
    assert_eq!(back, project);
    let lane = back.tracks().iter().find(|t| t.seq == bass).unwrap();
    let played = steps(&back, "Bass");
    let step = played[3].as_ref().unwrap();
    let TrackKind::Melodic { root, .. } = lane.kind else {
        unreachable!()
    };
    assert_eq!(lane.pitch(step), root + 25.0 / 12.0);
    // Out of the MIDI range is refused.
    assert!(
        Command::SetStep {
            track: bass,
            pattern: P1,
            step: 4,
            value: Some(Step::on_note(0.9, 120))
        }
        .apply(&mut project)
        .is_err()
    );
    // A v11 save: row 3 of the minor scale is 5 semitones up. The first
    // step holding a note is the bass's first.
    let v11 = V17
        .replacen("\"version\":17", "\"version\":11", 1)
        .replacen("\"locks\":{},\"note\":0}", "\"locks\":{},\"row\":3}", 1);
    let old = crate::open(&v11).unwrap();
    assert_eq!(steps(&old, "Bass")[0].as_ref().unwrap().note, Some(5));
}

#[test]
fn a_v15_eq_turns_its_inner_bands_off_in_params_and_scenes() {
    let json = V17;
    assert!(json.contains("\"effects\":[]"));
    let on: String = ["b1_on", "b2_on", "b4_on", "b5_on", "b6_on", "b7_on"]
        .iter()
        .map(|k| format!("\"{k}\":1"))
        .collect::<Vec<_>>()
        .join(",");
    let v15 = json
        .replacen("\"version\":17", "\"version\":15", 1)
        .replacen(
            "\"effects\":[]",
            "\"effects\":[{\"id\":900,\"module\":\"confu.eq\"}]",
            1,
        )
        .replacen(
            "\"params\":{",
            &format!("\"params\":{{\"900\":{{{on}}},"),
            1,
        );
    let saved = crate::open(&v15).unwrap().to_json();
    for (band, kept) in [
        ("b1_on", true),
        ("b2_on", false),
        ("b4_on", false),
        ("b5_on", false),
        ("b6_on", true),
        ("b7_on", false),
    ] {
        assert_eq!(saved.contains(&format!("\"{band}\":1")), kept, "{band}");
    }
    // A current save is read as it is.
    let current = saved.replace("\"b6_on\":1", "\"b6_on\":1,\"b2_on\":1");
    assert!(
        crate::open(&current)
            .unwrap()
            .to_json()
            .contains("\"b2_on\":1")
    );
}

/// V17 with `arrangement` as its rows, and the bass given a lane and
/// an LFO.
fn v17(arrangement: &str) -> String {
    let mut text = V17.replacen("\"arrangement\":[]", arrangement, 1);
    let bass = text.find("\"name\":\"Bass\"").unwrap();
    let at = bass + text[bass..].find("\"length\":16,").unwrap();
    text.insert_str(
        at,
        r#""automation":{"lanes":[{"param":"cutoff","points":[[0,0.5,0]]}],
            "lfos":[{"param":"cutoff","rate":16,"depth":0.5,"shape":[[0,1,0]]}]},"#,
    );
    text
}

/// C11: a v17 song becomes a project of one song. Patterns keep their
/// numbers, each takes every track's length and lanes, and a row that
/// sent tracks to other patterns plays a pattern of that combination.
#[test]
fn pattern_c11_a_v17_song_becomes_a_project() {
    let text = v17(r#""arrangement":[{"pattern":0,"bars":4},
            {"pattern":1,"bars":2,"lanes":{"5":0}},
            {"pattern":1,"bars":1,"lanes":{"5":0,"6":1}},
            {"pattern":0,"bars":2,"lanes":{"5":0}}]"#);
    let project = crate::open(&text).unwrap();
    let names: Vec<_> = project.patterns().iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["P1", "P2", "Row 2"]);
    let song = &project.songs()[0];
    assert_eq!(
        (song.name.as_str(), song.tempo, song.swing),
        ("Song 1", 122.0, 0.2)
    );
    let rows: Vec<_> = song.rows.iter().map(|r| (r.pattern.0, r.bars)).collect();
    assert_eq!(rows, [(0, 4), (2, 2), (2, 1), (0, 2)]);

    let row = PatternId(2);
    for track in project.tracks() {
        let from = if track.name == "Bass" {
            P1
        } else {
            PatternId(1)
        };
        let played = project.sequence(track.seq, row).unwrap();
        assert_eq!(*played, *project.sequence(track.seq, from).unwrap());
    }
    let bass = project.tracks().iter().find(|t| t.name == "Bass").unwrap();
    for pattern in project.patterns() {
        let drawn = pattern.curve(bass.target, "cutoff").map(|d| d.points.len());
        assert_eq!(drawn, Some(1), "{}", pattern.name);
    }
    let [wave] = &project.topology().modulators[..] else {
        panic!("one LFO")
    };
    assert_eq!(wave.track, bass.seq);
    assert_eq!(crate::open(&project.to_json()), Ok(project));
}

/// C11: a row naming a track or a pattern the song cannot have, a song
/// of too many rows, or one whose rows overflow the bank, is refused.
#[test]
fn pattern_c11_a_v17_song_the_bank_cannot_hold_is_refused() {
    let unknown = v17(r#""arrangement":[{"pattern":1,"bars":2,"lanes":{"9":0}}]"#);
    assert!(crate::open(&unknown).is_err());
    let past = v17(r#""arrangement":[{"pattern":16,"bars":2}]"#);
    assert!(crate::open(&past).is_err());
    let past = v17(r#""arrangement":[{"pattern":1,"bars":2,"lanes":{"5":16}}]"#);
    assert!(crate::open(&past).is_err());
    let fits = v17(r#""arrangement":[{"pattern":15,"bars":2},{"pattern":1,"bars":2}]"#);
    assert_eq!(crate::open(&fits).unwrap().patterns().len(), 16);
    // Every row a new combination: 16 patterns, then one per row.
    let rows = |n: usize| {
        let rows: Vec<_> = (0..n)
            .map(|r| format!(r#"{{"pattern":15,"bars":1,"lanes":{{"5":{}}}}}"#, r % 15))
            .collect();
        v17(&format!(r#""arrangement":[{}]"#, rows.join(",")))
    };
    assert_eq!(crate::open(&rows(15)).unwrap().patterns().len(), 31);
    assert!(crate::open(&rows(SONG_ROWS + 1)).is_err());
    // Two tracks apart in every row: the bank fills at 16 + 48.
    let apart = |n: usize| {
        let rows: Vec<_> = (0..n)
            .map(|r| {
                let lanes = format!(r#"{{"5":{},"6":{}}}"#, r % 15, r / 15);
                format!(r#"{{"pattern":15,"bars":1,"lanes":{lanes}}}"#)
            })
            .collect();
        v17(&format!(r#""arrangement":[{}]"#, rows.join(",")))
    };
    let full = MAX_PATTERNS - 16;
    assert_eq!(
        crate::open(&apart(full)).unwrap().patterns().len(),
        MAX_PATTERNS
    );
    assert!(crate::open(&apart(full + 1)).is_err());
}

/// The frozen v17 factory that v1 saves fill in is the legacy factory.
#[test]
fn the_frozen_factory_is_the_legacy_factory() {
    assert_eq!(crate::open(FACTORY_V17), Ok(Project::legacy_factory()));
}

#[test]
fn unknown_versions_are_refused() {
    assert_eq!(
        crate::open(r#"{"version":14}"#),
        Err(ProjectError::UnknownVersion("14".to_owned()))
    );
    assert!(crate::open(r#"{"tempo":120}"#).is_err());
}
