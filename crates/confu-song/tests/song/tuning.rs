//! Microtuning: a scale file and a keyboard map tune a song or one track. It
//! is an undoable edit, saved when used, and reaches the engine as data.

use std::sync::Arc;

use confu_song::tuning::{Keys, Tuning};
use confu_song::{
    Command, Cue, EngineOp, EngineState, Patch, Project, ProjectError, SongId, Track, changes,
    compile, diff,
};

const JUST: &str = "! just.scl\n!\n5-limit just intonation\n 12\n!\n 16/15\n 9/8 whole tone\n 6/5\n 5/4\n 4/3\n 45/32\n 3/2\n 8/5\n 5/3\n 9/5\n 15/8\n 2/1\n";
const QUARTERS: &str = "\r\n2\r\n50.0\r\n100. half a tone\r\n";
/// Seven notes on the white keys, A at 440 Hz.
const WHITE: &str =
    "! white.kbm\n12\n0\n127\n60\n69\n440.0\n7\n0\nx\n1\nx\n2\n3\nx\n4\nx\n5\nx\n6\n";
const SEVEN: &str = "Seven equal steps\n7\n171.42857142857142\n342.85714285714283\n514.2857142857142\n685.7142857142857\n857.1428571428571\n1028.5714285714284\n2/1\n";

fn song(project: &Project) -> SongId {
    project.songs()[0].id
}

fn track<'a>(project: &'a Project, name: &str) -> &'a Track {
    let mut tracks = project.tracks().iter();
    tracks.find(|t| t.name == name).expect("a factory track")
}

fn compiled(project: &Project) -> Patch {
    compile(project, Cue::first(project))
}

/// How far each key of `track`'s instrument is off, in cents; none untuned.
fn off(project: &Project, name: &str) -> Option<Vec<f64>> {
    let patch = compiled(project);
    let slot = patch.slots[&track(project, name).target];
    let module = patch.modules.iter().find(|m| m.slot == slot).unwrap();
    let table = module.data.iter().find(|(at, _)| *at == confu_sdk::TUNING);
    table.map(|(_, table)| table.iter().map(|octaves| octaves * 1200.0).collect())
}

fn near(found: f64, cents: f64) {
    assert!((found - cents).abs() < 0.001, "{found} is not {cents}");
}

fn tuned(tuning: Tuning) -> Project {
    let mut project = Project::factory();
    let edit = Command::SetTuning {
        song: song(&project),
        tuning: Some(tuning.into()),
    };
    edit.apply(&mut project).unwrap();
    project
}

#[test]
fn song_microtuning_reads_ratios_and_cents() {
    let just = Tuning::read("file", JUST, None).unwrap();
    assert_eq!(just.name, "5-limit just intonation");
    let keys = off(&tuned(just), "Bass").unwrap();
    assert_eq!(keys.len(), 128);
    near(keys[60], 0.0);
    near(keys[64], -13.6863);
    near(keys[67], 1.9550);
    near(keys[52], -13.6863);
    near(keys[72], 0.0);

    let quarters = Tuning::read("Quarter tones", QUARTERS, None).unwrap();
    assert_eq!(quarters.name, "Quarter tones", "a file without a title");
    let keys = off(&tuned(quarters), "Bass").unwrap();
    near(keys[61], -50.0);
    near(keys[62], -100.0);
    near(keys[59], 50.0);
}

#[test]
fn song_microtuning_follows_a_keyboard_map() {
    let seven = Tuning::read("", SEVEN, Some(WHITE)).unwrap();
    let keys = off(&tuned(seven.clone()), "Bass").unwrap();
    // A is 440 Hz, and C five steps of a seventh of an octave below it.
    near(keys[69], 0.0);
    near(keys[60], 900.0 - 5.0 * 1200.0 / 7.0);
    near(keys[72] - keys[60], 0.0);
    near(keys[81], 0.0);
    assert!(keys[61] > 100_000.0, "a black key has no note");

    // Outside its range a map leaves the keys alone.
    let part = WHITE.replacen("0\n127", "60\n71", 1);
    let part = Tuning::read("", SEVEN, Some(&part)).unwrap();
    assert_eq!(part.keys.range, (60, 71));
    let keys = off(&tuned(part), "Bass").unwrap();
    assert_eq!((keys[59], keys[72]), (0.0, 0.0));
    near(keys[60], 900.0 - 5.0 * 1200.0 / 7.0);

    // A key whose pitch nobody hears plays nothing.
    let wide = Tuning::read("Wide", "\n1\n6000.0\n", None).unwrap();
    let keys = off(&tuned(wide), "Bass").unwrap();
    near(keys[61], 6000.0 - 100.0);
    assert!(keys[62] > 100_000.0 && keys[58] > 100_000.0);

    // A map of no keys plays every note in turn, from its own middle.
    let line = "0\n0\n127\n69\n69\n432.0\n";
    let line = Tuning::read("", SEVEN, Some(line)).unwrap();
    let keys = off(&tuned(line), "Bass").unwrap();
    near(keys[69], 1200.0 * (432.0_f64 / 440.0).log2());
    near(keys[70] - keys[69], 1200.0 / 7.0 - 100.0);
}

#[test]
fn song_microtuning_refuses_a_broken_file() {
    let refused = |scl: &str, kbm: Option<&str>, says: &str| {
        let error = Tuning::read("x", scl, kbm).unwrap_err();
        assert!(error.contains(says), "{error}");
    };
    refused("", None, "empty");
    refused("a scale\n", None, "no notes");
    refused("a scale\n0\n", None, "1 to 1024 notes");
    refused("a scale\n2\n3/2\n", None, "2 notes promised, 1 found");
    refused("a scale\n1\n3/0\n", None, "line 3: `3/0`");
    refused("a scale\n1\n-3/2\n", None, "line 3: `-3/2`");
    refused("a scale\n1\ntwo\n", None, "line 3: `two`");
    refused("a scale\n1\n99999.0\n", None, "at most 12000 cents");
    refused("a scale\n1\nnan.\n", None, "line 3");
    refused(SEVEN, Some("12\n0\n127\n"), "ends too early");
    refused(SEVEN, Some(&WHITE.replacen("69", "70", 1)), "key 70 has");
    refused(
        SEVEN,
        Some(&WHITE.replacen("440.0", "0", 1)),
        "1 to 20000 Hz",
    );
    refused(SEVEN, Some(&WHITE.replacen("127", "128", 1)), "0 to 127");
}

#[test]
fn song_microtuning_is_undoable_and_saved_only_when_used() {
    let plain = Project::factory();
    assert!(!plain.to_json().contains("\"tuning\""));
    let mut project = plain.clone();
    let id = song(&project);
    let bass = track(&project, "Bass").seq;
    let seven = Tuning::read("", SEVEN, Some(WHITE)).unwrap();
    let just = Tuning::read("", JUST, None).unwrap();
    let edits = [
        Command::SetTuning {
            song: id,
            tuning: Some(just.clone().into()),
        },
        Command::SetTrackTuning {
            track: bass,
            tuning: Some(seven.clone().into()),
        },
    ];
    let mut undo = Vec::new();
    for edit in edits {
        assert_eq!(Command::from_value(&edit.to_value()).as_ref(), Ok(&edit));
        undo.push(edit.apply(&mut project).unwrap());
    }
    assert_eq!(project.tuning(id, track(&project, "Bass")), Some(&seven));
    assert_eq!(project.tuning(id, track(&project, "Lead")), Some(&just));
    let saved = project.to_json();
    assert!(saved.starts_with(r#"{"version":32,"minReader":30,"#));
    assert_eq!(Project::from_json(&saved).as_ref(), Ok(&project));
    let wild = saved.replace(r#""middle":60"#, r#""middle":160"#);
    assert!(matches!(
        Project::from_json(&wild),
        Err(ProjectError::Schema { path, .. }) if path.ends_with(".tuning.keys.middle")
    ));

    // A copied song keeps it, and one removed gets it back on undo.
    let copy = Command::AddSong {
        song: SongId(9),
        name: "Copy".into(),
        copy: Some(id),
        at: 1,
    };
    copy.apply(&mut project).unwrap();
    let both = project.clone();
    let back = Command::RemoveSong(SongId(9)).apply(&mut project).unwrap();
    back.apply(&mut project).unwrap();
    assert_eq!(project, both);
    Command::RemoveSong(SongId(9)).apply(&mut project).unwrap();

    for edit in undo.into_iter().rev() {
        edit.apply(&mut project).unwrap();
    }
    assert_eq!(project, plain);

    let kick = Command::SetTrackTuning {
        track: track(&project, "Kick").seq,
        tuning: Some(seven.clone().into()),
    };
    assert!(kick.apply(&mut project).is_err(), "a drum has no notes");
    let unfit = Command::SetTuning {
        song: id,
        tuning: Some(Arc::new(Tuning {
            keys: Keys {
                middle: 200,
                ..Keys::default()
            },
            ..seven
        })),
    };
    assert!(unfit.apply(&mut project).is_err());
    assert_eq!(project, plain);
}

#[test]
fn song_microtuning_reaches_the_engine_without_a_new_graph() {
    let plain = Project::factory();
    let mut project = tuned(Tuning::read("", JUST, None).unwrap());
    let (before, after) = (compiled(&plain), compiled(&project));
    assert_eq!(off(&project, "Kick"), None);
    assert_eq!(off(&plain, "Bass"), None);

    let melodic = project.tracks().iter().filter(|t| t.tunes()).count();
    assert!(before.same_graph(&after));
    for (from, to) in [(&before, &after), (&after, &before)] {
        let ops = changes(from, to);
        assert_eq!(ops.len(), melodic);
        let data = |op: &EngineOp| matches!(op, EngineOp::Data { offset, .. } if *offset == confu_sdk::TUNING);
        assert!(ops.iter().all(data));
        let mut held = EngineState::of(from);
        held.apply(&ops);
        assert_eq!(diff(&held, &EngineState::of(to)), []);
    }

    // A track's own tuning wins over the song's.
    let bass = track(&project, "Bass").seq;
    let own = Command::SetTrackTuning {
        track: bass,
        tuning: Some(
            Tuning::read("", QUARTERS.replacen("", "Q", 1).as_str(), None)
                .unwrap()
                .into(),
        ),
    };
    own.apply(&mut project).unwrap();
    near(off(&project, "Bass").unwrap()[61], -50.0);
    near(off(&project, "Lead").unwrap()[64], -13.6863);
}

/// What a tuner asks: which key a pitch is, and how far off.
#[test]
fn studio_tuner_finds_the_nearest_key_of_the_scale() {
    let equal = Project::factory();
    let nearest = |project: &Project, hertz: f64| {
        project.nearest_key(song(project), track(project, "Bass"), hertz)
    };
    let (key, cents) = nearest(&equal, 440.0).unwrap();
    assert_eq!(key, 69);
    near(cents, 0.0);
    let (key, cents) = nearest(&equal, 440.0 * 2_f64.powf(-0.3 / 12.0)).unwrap();
    assert_eq!(key, 69);
    near(cents, -30.0);
    // The just third is in tune with its own scale, and low in equal steps.
    let just = tuned(Tuning::read("file", JUST, None).unwrap());
    let third = 261.625_565_300_598_6 * 1.25;
    let (key, cents) = nearest(&just, third).unwrap();
    assert_eq!(key, 64);
    near(cents, 0.0);
    near(nearest(&equal, third).unwrap().1, -13.6863);
    // A key the map leaves out is never the nearest.
    let white = tuned(Tuning::read("file", SEVEN, Some(WHITE)).unwrap());
    let keys = (200..400).filter_map(|hertz| Some(nearest(&white, f64::from(hertz))?.0));
    assert!(
        keys.into_iter()
            .all(|key| ![1, 3, 6, 8, 10].contains(&(key % 12)))
    );
    for none in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(nearest(&equal, none), None, "{none} Hz");
    }
}
