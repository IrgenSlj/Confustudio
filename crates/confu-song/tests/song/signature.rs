//! Time signatures (`project.time-signature`): a song's, and a row's own.

use confu_sdk::{Meter, Signature};

use confu_song::{Command, Cue, EngineOp, PatternId, Project, Row, SongId, changes, compile};

const SONG: SongId = SongId(0);

fn of(beats: u8, unit: u8) -> Signature {
    Signature::new(beats, unit).expect("a signature")
}

/// Pattern 0 for two bars, pattern 1 for one in 7/8, pattern 0 again.
fn rows() -> Command {
    let row = |pattern, bars, signature| Row {
        pattern: PatternId(pattern),
        bars,
        signature,
    };
    Command::SetRows {
        song: SONG,
        rows: vec![row(0, 2, None), row(1, 1, Some(of(7, 8))), row(0, 1, None)],
    }
}

/// The factory song with a second pattern.
fn project() -> Project {
    let mut project = Project::factory();
    let add = Command::AddPattern {
        pattern: PatternId(1),
        name: "B".into(),
        copy: None,
        at: 1,
    };
    add.apply(&mut project).expect("a pattern");
    project
}

fn set(signature: Signature) -> Command {
    Command::SetSignature {
        song: SONG,
        signature,
    }
}

/// The rows as the first sequencer gets them.
fn played(project: &Project) -> Vec<Vec<f64>> {
    let patch = compile(project, Cue::arrangement(project));
    let seq = patch.modules.iter().find(|m| m.kind == "confu.seq");
    let data = &seq.expect("a sequencer").data;
    let rows = data
        .iter()
        .filter(|(at, _)| (confu_song::row_offset(0)..confu_song::row_offset(64)).contains(at));
    rows.map(|(_, values)| values.clone()).collect()
}

#[test]
fn time_signature_of_a_song_and_its_rows_reaches_the_engine() {
    let mut project = project();
    let [zero, one] = [project.patterns()[0].id, project.patterns()[1].id];
    assert_eq!((zero, one), (PatternId(0), PatternId(1)));
    let before = compile(&project, Cue::first(&project));
    assert_eq!(before.meter, Meter::default());
    assert!(!before.to_json().contains("meter"), "4/4 is left unsaid");

    set(of(3, 4)).apply(&mut project).expect("a song");
    let after = compile(&project, Cue::first(&project));
    assert_eq!(after.meter, of(3, 4).into());
    assert_eq!(
        changes(&before, &after)[0],
        EngineOp::Meter(Box::new(of(3, 4).into())),
        "a running engine hears of it"
    );

    rows().apply(&mut project).expect("rows");
    assert_eq!(
        played(&project),
        [
            vec![0.0, 2.0, 6.0],
            vec![1.0, 1.0, 7.0],
            vec![0.0, 1.0, 6.0]
        ]
    );
    let song = compile(&project, Cue::arrangement(&project)).meter;
    let runs = [(2, of(3, 4)), (1, of(7, 8)), (1, of(3, 4))];
    assert_eq!(song, Meter::new(runs));
    // Outside song mode the cued pattern plays in the signature of its row.
    let cue = |pattern| Cue {
        pattern,
        ..Cue::first(&project)
    };
    assert_eq!(cue(one).meter(&project), of(7, 8).into());
    assert_eq!(cue(zero).meter(&project), of(3, 4).into());
}

#[test]
fn time_signature_saves_only_when_it_is_not_four_four() {
    let mut project = project();
    let plain = project.to_json();
    assert!(!plain.contains("signature"));
    let undo = [set(of(12, 8)), rows()].map(|c| c.admit(&mut project).expect("admitted"));
    let saved = project.to_json();
    assert!(saved.contains(r#""signature":"12/8""#) && saved.contains(r#""signature":"7/8""#));
    assert!(
        saved.contains(r#""minReader":21"#),
        "older readers refuse it"
    );
    assert_eq!(Project::from_json(&saved).as_ref(), Ok(&project));
    for bad in ["3/8", "8/4", "4", "04/4"] {
        let bad = saved.replace("12/8", bad);
        assert!(Project::from_json(&bad).is_err());
    }
    // A copy keeps it, and removing a song gives it back on undo.
    let copy = Command::AddSong {
        song: SongId(1),
        name: "B".into(),
        copy: Some(SONG),
        at: 1,
    };
    copy.apply(&mut project).expect("a song");
    assert_eq!(project.songs()[1].signature, of(12, 8));
    let both = project.to_json();
    let back = Command::RemoveSong(SongId(1))
        .apply(&mut project)
        .expect("removed");
    assert_eq!(project.to_json(), saved);
    back.apply(&mut project).expect("put back");
    assert_eq!(project.to_json(), both);
    Command::RemoveSong(SongId(1))
        .apply(&mut project)
        .expect("removed");
    for undo in undo.into_iter().rev() {
        undo.apply(&mut project).expect("undone");
    }
    assert_eq!(project.to_json(), plain);
}
