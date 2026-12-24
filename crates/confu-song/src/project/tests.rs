//! Tests for the project model and its reader.

use super::*;
use crate::request::tests::with_stray_key;

const RICH: &str = include_str!("../../../../tests/project/rich.json");

/// C4: a project holding a key no reader reads is refused, the error
/// naming that key, so a save never loses data without saying so.
#[test]
fn pattern_c4_a_song_refuses_keys_no_reader_reads() {
    let rich = confu_json::parse(RICH).unwrap();
    Project::from_value(&rich).unwrap();
    for path in [
        "bpm",
        "songs.0.key",
        "songs.0.rows.0.repeat",
        "patterns.0.colour",
        "patterns.1.tracks.5.mute",
        "patterns.1.tracks.5.lanes",
        "patterns.1.mixes",
        "patterns.1.tracks.0.steps.3.probability",
        "tracks.0.mute",
        "routing.modulators.0.sync",
        "routing.routes.0.curve",
        "routing.sends",
        "routing.voices.0.instrument.preset",
        "routing.returns.0.level",
        "routing.master.0.preset",
        "scenes.0.name",
    ] {
        assert_eq!(
            Project::from_value(&with_stray_key(rich.clone(), path)),
            Err(schema(path.into(), "unexpected key")),
        );
    }
}

/// C4: data other tools keep under `extensions` comes back out exactly
/// as it went in; anything but an object there is refused.
#[test]
fn pattern_c4_extensions_survive_a_round_trip() {
    let with = |extensions: &str| {
        let text = RICH.trim_end().strip_suffix('}').unwrap();
        confu_json::parse(&format!("{text},\"extensions\":{extensions}}}")).unwrap()
    };
    let kept = with(r#"{"other.tool":{"take":[1,{"b":null}],"z":"\u00e9"},"a":true}"#);
    let project = Project::from_value(&kept).unwrap();
    assert_eq!(project.to_value(), kept);
    assert_eq!(Project::from_json(&project.to_json()), Ok(project));
    let none = Project::from_value(&with("null")).unwrap();
    assert_eq!(none.extensions, None);
    assert_eq!(none, Project::from_json(RICH).unwrap());
    assert_eq!(
        Project::from_value(&with("[1]")),
        Err(schema("extensions".into(), "expected an object"))
    );
}

/// C6: `validate` refuses a project that breaks any invariant the
/// reader holds, so an edit can never leave it in a state that would not
/// load again.
#[test]
fn pattern_c6_validate_refuses_each_broken_invariant() {
    let good = Project::from_json(RICH).unwrap();
    good.validate().unwrap();
    fn sequence(s: &mut Project) -> &mut Sequence {
        let track = s.tracks[0].seq;
        s.patterns[0].tracks.get_mut(&track).unwrap()
    }
    type Break = fn(&mut Project);
    let broken: [(&str, Break); 22] = [
        ("tempo out of range", |s| s.songs[0].tempo = 1000.0),
        ("swing out of range", |s| s.songs[0].swing = 1.5),
        ("sequence length zero", |s| sequence(s).length = 0),
        ("velocity out of range", |s| {
            sequence(s).steps[0] = Some(Step::new(2.0));
        }),
        ("no pattern", |s| s.patterns.clear()),
        ("no song", |s| s.songs.clear()),
        ("two patterns with one ID", |s| {
            s.patterns[1].id = PatternId(0)
        }),
        ("two songs with one ID", |s| s.songs[1].id = SongId(0)),
        ("a pattern ID past the bank", |s| {
            s.patterns[1].id = PatternId(MAX_PATTERNS as u32);
        }),
        ("a pattern without a track's sequence", |s| {
            let track = s.tracks[0].seq;
            s.patterns[0].tracks.remove(&track);
        }),
        ("a sequence for a track that does not exist", |s| {
            let sequence = Sequence::default();
            s.patterns[0].tracks.insert(9999, sequence);
        }),
        ("a row playing a missing pattern", |s| {
            s.songs[0].rows[0].pattern = PatternId(9);
        }),
        ("a row of no bars", |s| s.songs[0].rows[0].bars = 0),
        ("an empty pattern name", |s| s.patterns[0].name.clear()),
        ("a curve on a param the instrument lacks", |s| {
            let curves = s.patterns[1].curves.get_mut(&s.tracks[5].target);
            let curves = curves.unwrap();
            let cutoff = curves.remove("cutoff").unwrap();
            curves.insert("nope".into(), cutoff);
        }),
        ("instrument that is not a block", |s| {
            s.tracks[0].target = 9999
        }),
        ("missing scene", |s| {
            s.scenes.pop();
        }),
        // Stored values need not lie in today's range (the engine clamps,
        // so a song outlives a narrowed range); commands check ranges.
        ("param the module does not have", |s| {
            s.params
                .entry(Slot::MASTER)
                .or_default()
                .insert("nope".into(), 0.5);
        }),
        ("param no audio value can hold", |s| {
            let p = registered("confu.master").unwrap().params[0].id;
            s.params
                .entry(Slot::MASTER)
                .or_default()
                .insert(p.into(), 1e300);
        }),
        ("an empty param map", |s| {
            s.params.insert(Slot::MASTER, BTreeMap::new());
        }),
        // Routing is a tree by construction (voice, group, master; groups
        // do not nest), so a cycle cannot be written; its references can
        // still dangle or collide.
        ("a voice routed to a group that does not exist", |s| {
            s.topology.voices[0].group = Some(9999);
        }),
        ("two blocks with one ID", |s| {
            let instrument = s.topology.voices[0].instrument.id;
            s.topology
                .master
                .push(Block::new(instrument, "confu.overdrive"));
        }),
    ];
    for (what, breaks) in broken {
        let mut project = good.clone();
        breaks(&mut project);
        assert!(project.validate().is_err(), "accepted: {what}");
    }
}

#[test]
fn factory_song_reads_back_identically() {
    let project = Project::factory();
    assert_eq!(Project::from_json(&project.to_json()), Ok(project));
}

#[test]
fn a_fitted_step_passes_the_check_of_the_track_it_lands_on() {
    let project = Project::factory();
    let mut tracks = project.tracks().to_vec();
    let melodic = |t: &&Track| matches!(t.kind, TrackKind::Melodic { .. });
    let lead = project.tracks().iter().find(melodic).unwrap();
    for low_or_high in [-5.0, 5.0] {
        let mut track = lead.clone();
        if let TrackKind::Melodic { root, .. } = &mut track.kind {
            *root = low_or_high;
        }
        tracks.push(track);
    }
    let mut steps = Vec::new();
    for source in &tracks {
        let d = source.target_descriptor();
        let locks: Vec<(String, f64)> = (d.params.iter().take(MAX_LOCKS).enumerate())
            .map(|(i, p)| {
                let v = [p.min - 1.0, p.max + 1.0, p.default][i % 3];
                (p.id.to_owned(), f64::from(v))
            })
            .collect();
        for note in [None, Some(-127), Some(-40), Some(0), Some(40), Some(127)] {
            for chord in [vec![], vec![-24, 24], vec![-12], vec![3, 7]] {
                steps.push(Step {
                    note,
                    chord,
                    locks: locks.clone(),
                    ..Step::on_note(0.8, 0)
                });
            }
        }
    }
    for target in &tracks {
        let d = target.target_descriptor();
        for step in &steps {
            let fitted = target.fit(step.clone());
            if let Err(e) = Project::check_step(target, &fitted) {
                panic!("{step:?} on {}: {e}", target.name);
            }
            for (id, v) in &fitted.locks {
                check_range(d, id, *v).unwrap();
            }
            if Project::check_step(target, step).is_ok() {
                assert_eq!((fitted.note, &fitted.chord), (step.note, &step.chord));
            }
        }
    }
}

#[test]
fn chords_round_trip_and_only_canonical_melodic_chords_pass() {
    use crate::{Command, StepEdit};
    let mut project = Project::factory();
    let bass = project
        .tracks()
        .iter()
        .position(|t| t.name == "Bass")
        .unwrap();
    let id = project.tracks()[bass].seq;
    let p1 = PatternId(0);
    let chord = |c: Vec<i32>| Command::SetStep {
        track: id,
        pattern: p1,
        step: 2,
        value: Some(Step {
            chord: c,
            ..Step::on_note(0.8, 12)
        }),
    };
    // Ascending, distinct, non-zero, within the span: accepted.
    let before = project.clone();
    let undo = chord(vec![-12, 3, 7, 10, 14]).apply(&mut project).unwrap();
    let back = Project::from_json(&project.to_json()).unwrap();
    assert_eq!(back, project);
    assert!(project.to_json().contains("\"chord\":[-12,3,7,10,14]"));
    undo.apply(&mut project).unwrap();
    assert_eq!(project, before, "undo is exact");
    // Not canonical, too many, out of span, out of MIDI, or on a drum.
    for bad in [
        vec![7, 3],
        vec![3, 3],
        vec![0, 4],
        vec![1, 2, 3, 4, 5, 6],
        vec![25],
        vec![-48],
    ] {
        assert!(chord(bad.clone()).apply(&mut project).is_err(), "{bad:?}");
    }
    let kick = Command::SetStep {
        track: project.tracks()[0].seq,
        pattern: p1,
        step: 1,
        value: Some(Step {
            chord: vec![4],
            ..Step::new(0.8)
        }),
    };
    assert!(kick.apply(&mut project).is_err());
    // The step edit sets and clears it, with an exact inverse.
    let edit = |c: Vec<i32>| Command::EditStep {
        track: id,
        pattern: p1,
        step: 0,
        edit: StepEdit::Chord(c),
    };
    let before = project.clone();
    let undo = edit(vec![4, 7]).apply(&mut project).unwrap();
    let steps = &project.sequence(id, p1).unwrap().steps;
    assert_eq!(steps[0].as_ref().unwrap().chord, [4, 7]);
    undo.apply(&mut project).unwrap();
    assert_eq!(project, before);
}

#[test]
fn only_the_current_version_is_read() {
    let current = format!("\"version\":{VERSION}");
    let v12 = Project::factory()
        .to_json()
        .replacen(&current, "\"version\":12", 1);
    assert_eq!(
        Project::from_json(&v12),
        Err(ProjectError::UnknownVersion("12".into()))
    );
}

#[test]
fn conditions_match_the_sequencer() {
    let valid: Vec<u32> = (0..100).filter(|&c| condition_is_valid(c)).collect();
    assert_eq!(&valid[..5], &[0, 1, 2, 3, 4]);
    assert!(valid.contains(&21) && valid.contains(&88) && valid.contains(&22));
    assert!(!valid.contains(&20) && !valid.contains(&23) && !valid.contains(&91));
    for c in valid {
        let engine = seq::Condition::from_code(c as f32);
        assert_eq!(engine.code() as u32, c, "engine disagrees on {c}");
    }
}

#[test]
fn errors_name_the_path() {
    let mut v = Project::factory().to_value();
    let mut at = &mut v;
    for key in ["patterns", "0", "tracks", "0", "steps", "0", "ratchet"] {
        at = match at {
            Value::Object(fields) => &mut fields.iter_mut().find(|(k, _)| k == key).unwrap().1,
            Value::Array(items) => &mut items[key.parse::<usize>().unwrap()],
            _ => unreachable!(),
        };
    }
    *at = Value::Number(12.0);
    let err = Project::from_json(&v.to_string()).unwrap_err();
    assert_eq!(
        err,
        schema(
            "patterns.0.tracks.0.steps.0".to_owned(),
            "ratchet 12 outside 1..=8"
        )
    );
}

#[test]
fn rejects_what_the_engine_cannot_load() {
    let text = Project::factory().to_json();
    let past_the_bank = format!(r#""id":{MAX_PATTERNS},"name":"P1""#);
    for (from, to) in [
        (r#""tempo":122"#, r#""tempo":1000"#),
        (r#""id":0,"name":"P1""#, past_the_bank.as_str()),
        (r#""length":16"#, r#""length":65"#),
        (r#""8":{"#, r#""8":{"nope":1,"#),
        (r#""module":"confu.drums""#, r#""module":"confu.nope""#),
        (r#""id":1,"#, r#""id":0,"#),
        (r#""kind":"drum""#, r#""kind":"flute""#),
    ] {
        assert!(text.contains(from), "{from}");
        let bad = text.replacen(from, to, 1);
        assert!(Project::from_json(&bad).is_err(), "{to} should fail");
    }
}
