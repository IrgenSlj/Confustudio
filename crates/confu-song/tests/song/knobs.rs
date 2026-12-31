//! The knobs of MIDI gear a song has learned: each turns one control, is an
//! undoable edit, is saved when there is one, and goes with its control.

use confu_song::{
    BlockId, Command, Knob, MIN_READER, Project, ProjectError, TopologyEdit, Turned, changes,
};

const KNOB: Knob = Knob {
    channel: 1,
    controller: 74,
};

fn map(knob: Knob, block: Option<BlockId>, param: &str) -> Command {
    let param = param.into();
    let to = Some(Turned { block, param });
    Command::MapKnob { knob, to }
}

fn bass(project: &Project) -> (BlockId, BlockId) {
    let bass = project.tracks().iter().find(|t| t.name == "Bass").unwrap();
    (bass.seq, bass.target)
}

#[test]
fn midi_cc_learn_a_knob_is_undoable_saved_when_there_and_no_sound() {
    let mut plain = Project::factory();
    let (seq, voice) = bass(&plain);
    let strip = 900;
    let group = TopologyEdit::GroupTracks {
        tracks: vec![seq],
        strip,
        name: "Low".into(),
    };
    Command::Topology(group).apply(&mut plain).unwrap();
    let mut project = plain.clone();
    assert!(!plain.to_json().contains("\"knobs\""));

    let undo = map(KNOB, Some(voice), "cutoff").admit(&mut project);
    let first = Knob {
        controller: 0,
        ..KNOB
    };
    for (n, (block, param)) in [
        (None, "tempo"),
        (None, "swing"),
        (Some(seq), "swing"),
        (Some(strip), "swing"),
    ]
    .into_iter()
    .enumerate()
    {
        let knob = Knob {
            controller: n as u8,
            ..first
        };
        map(knob, block, param).admit(&mut project).expect(param);
    }
    let compiled = |p: &Project| confu_song::compile(p, confu_song::Cue::first(p));
    assert_eq!(changes(&compiled(&plain), &compiled(&project)), []);
    let saved = project.to_json();
    assert!(
        saved.starts_with(r#"{"version":31,"minReader":29,"#),
        "{}",
        &saved[..40]
    );
    assert_eq!(Project::from_json(&saved).as_ref(), Ok(&project));

    for n in 0..4 {
        let knob = Knob {
            controller: n,
            ..first
        };
        let gone = Command::MapKnob { knob, to: None };
        gone.apply(&mut project).unwrap();
    }
    undo.unwrap().apply(&mut project).unwrap();
    assert_eq!(project, plain);
    let reader = format!("\"minReader\":{MIN_READER},");
    assert!(project.to_json().contains(&reader), "older readers read it");
}

#[test]
fn midi_cc_learn_a_knob_turns_only_what_is_there() {
    let mut project = Project::factory();
    let (_, voice) = bass(&project);
    let before = project.clone();
    let knob = |channel, controller| Knob {
        channel,
        controller,
    };
    for (knob, block, param) in [
        (KNOB, Some(voice), "no such param"),
        (KNOB, Some(9999), "cutoff"),
        (KNOB, Some(voice), "swing"),
        (KNOB, None, "cutoff"),
        (knob(0, 74), Some(voice), "cutoff"),
        (knob(17, 74), Some(voice), "cutoff"),
        (knob(1, 120), Some(voice), "cutoff"),
    ] {
        let refused = map(knob, block, param).apply(&mut project);
        let invalid = matches!(refused, Err(ProjectError::Invalid(_)));
        assert!(invalid, "{knob:?} {block:?} {param}: {refused:?}");
    }
    assert_eq!(project, before);

    // One saved twice is refused, as the second would hide the first.
    map(KNOB, None, "tempo").apply(&mut project).unwrap();
    let saved = project.to_json();
    let entry = r#"{"channel":1,"controller":74,"param":"tempo"}"#;
    let twice = saved.replace(entry, &format!("{entry},{entry}"));
    assert_ne!(saved, twice);
    assert!(Project::from_json(&twice).is_err());
}

/// What a knob turned goes, so the knob is free; undo brings both back.
#[test]
fn midi_cc_learn_a_knob_goes_with_its_control() {
    let mut project = Project::factory();
    let (_, voice) = bass(&project);
    map(KNOB, Some(voice), "cutoff")
        .apply(&mut project)
        .unwrap();
    let before = project.clone();
    let swap = TopologyEdit::ReplaceInstrument {
        block: voice,
        module: "confu.strings",
    };
    let undo = Command::Topology(swap).apply(&mut project).unwrap();
    assert!(project.knobs().is_empty());
    undo.apply(&mut project).unwrap();
    assert_eq!(project, before);
}
