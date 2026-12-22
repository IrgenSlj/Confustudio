//! seq.played-hits: a step keeps its hits as they were played.

use confu_modules::seq;
use confu_song::{
    BlockId, Command, Cue, EngineOp, Hit, MAX_HITS, Project, STEPS, Step, StepEdit, Steps,
    TRACK_HITS, changes, compile, step_offset,
};

fn hit(time: f64, note: i32) -> Hit {
    Hit {
        time,
        note,
        velocity: 0.75,
        length: 0.25,
    }
}

/// The factory project, and a melodic track and a drum in it.
fn project() -> (Project, BlockId, BlockId) {
    let project = Project::legacy_factory();
    let of = |melodic: bool| {
        let mut tracks = project.tracks().iter();
        let is = |t: &&confu_song::Track| t.voice().is_none() == melodic;
        tracks.find(is).expect("a track").seq
    };
    let (lead, drum) = (of(true), of(false));
    (project, lead, drum)
}

fn set(track: BlockId, project: &Project, step: usize, value: Step) -> Command {
    Command::SetStep {
        track,
        pattern: project.patterns()[0].id,
        step,
        value: Some(value),
    }
}

fn arpeggio() -> Step {
    Step {
        hits: vec![hit(-0.5, 0), hit(0.0, 3), hit(0.0, 7), hit(1.0 / 3.0, 12)],
        ..Step::on_note(0.8, 2)
    }
}

#[test]
fn played_hits_reach_the_engine_and_leave_with_an_undo() {
    let (mut project, lead, _) = project();
    let before = compile(&project, Cue::first(&project));
    let undo = set(lead, &project, 5, arpeggio())
        .admit(&mut project)
        .expect("admitted");
    let after = compile(&project, Cue::first(&project));
    let at = seq::HITS_BASE as u32 + step_offset(project.patterns()[0].id, 5);
    let sent = |ops: Vec<EngineOp>| {
        ops.into_iter().find_map(|op| match op {
            EngineOp::Data { offset, values, .. } if offset == at => Some(values),
            _ => None,
        })
    };
    let values = sent(changes(&before, &after)).expect("its hits");
    assert_eq!(values.len(), 4 * seq::HIT_FIELDS);
    assert_eq!(values[..4], [-0.5, 0.0, 0.75, 0.25]);
    assert_eq!(values[13], 1.0, "an octave up");
    undo.apply(&mut project).expect("undone");
    let gone = compile(&project, Cue::first(&project));
    assert_eq!(gone, before);
    let cleared = sent(changes(&after, &gone)).expect("told to go");
    assert!(!cleared.len().is_multiple_of(seq::HIT_FIELDS));
}

#[test]
fn played_hits_save_only_where_a_step_keeps_them() {
    let (mut project, lead, _) = project();
    let plain = project.to_json();
    assert!(!plain.contains("hits"));
    set(lead, &project, 5, arpeggio())
        .admit(&mut project)
        .expect("admitted");
    let saved = project.to_json();
    assert!(saved.contains("[-0.5,0,0.75,0.25]"));
    assert!(saved.contains(r#""minReader":21"#), "older ones refuse it");
    assert_eq!(Project::from_json(&saved).as_ref(), Ok(&project));
    let bad = [
        "[-0.8,0,0.75,0.25]",
        "[-0.5,0,1.5,0.25]",
        "[-0.5,0,0.75,0]",
        "[-0.5,126,0.75,0.25]",
        "[-0.5,0,0.75]",
        "[0.5,0,0.75,0.25]",
    ];
    for bad in bad {
        let bad = saved.replace("[-0.5,0,0.75,0.25]", bad);
        assert!(Project::from_json(&bad).is_err(), "{bad}");
    }
}

#[test]
fn played_hits_move_with_their_step_until_it_is_told_what_to_play() {
    let (mut project, lead, drum) = project();
    let pattern = project.patterns()[0].id;
    let edit = |project: &mut Project, edit| {
        let command = Command::EditStep {
            track: lead,
            pattern,
            step: 5,
            edit,
        };
        command.admit(project).expect("admitted");
        let step = project.sequence(lead, pattern).unwrap().steps[5].clone();
        step.expect("a step")
    };
    let put = |project: &mut Project| {
        let command = set(lead, project, 5, arpeggio());
        command.admit(project).expect("admitted");
    };
    put(&mut project);
    for kept in [
        StepEdit::Note(4),
        StepEdit::Velocity(0.3),
        StepEdit::Micro(0.1),
    ] {
        assert_eq!(edit(&mut project, kept).hits, arpeggio().hits);
    }
    for told in [
        StepEdit::Ratchet(3),
        StepEdit::Length(Some(2.0)),
        StepEdit::Chord(vec![3, 7]),
        StepEdit::Played {
            note: 1,
            chord: vec![],
            velocity: 0.5,
        },
    ] {
        put(&mut project);
        assert_eq!(edit(&mut project, told).hits, []);
    }

    // On a drum they lose their notes, and two struck at once are one.
    let track = |id| project.tracks().iter().find(|t| t.seq == id).unwrap();
    let fitted = track(drum).fit(arpeggio());
    let times: Vec<(f64, i32)> = fitted.hits.iter().map(|h| (h.time, h.note)).collect();
    assert_eq!(times, [(-0.5, 0), (0.0, 0), (1.0 / 3.0, 0)]);
    let landing = set(drum, &project, 5, fitted);
    landing.admit(&mut project).expect("it lands");
    // Against what they play in place of.
    for step in [
        Step {
            ratchet: 2,
            ..arpeggio()
        },
        Step {
            length: Some(1.0),
            ..arpeggio()
        },
        Step {
            chord: vec![3],
            ..arpeggio()
        },
        Step {
            hits: vec![hit(0.1, 0), hit(0.0, 0)],
            ..arpeggio()
        },
        Step {
            hits: vec![hit(0.1, 0); 2],
            ..arpeggio()
        },
    ] {
        assert!(set(lead, &project, 5, step).apply(&mut project).is_err());
    }
}

#[test]
fn played_hits_stop_at_what_a_track_can_keep() {
    let (mut project, lead, _) = project();
    let pattern = project.patterns()[0].id;
    let full = Step {
        hits: (0..MAX_HITS).map(|i| hit(i as f64 / 128.0, 0)).collect(),
        ..Step::on_note(0.8, 0)
    };
    let mut steps = Steps::default();
    let filled = TRACK_HITS / MAX_HITS;
    assert!(filled < STEPS);
    steps[..filled].fill(Some(full.clone()));
    let fill = Command::SetSteps {
        track: lead,
        pattern,
        steps,
    };
    fill.admit(&mut project).expect("a full track");
    assert_eq!(project.hits_of(lead), TRACK_HITS);
    let before = project.clone();
    let copy = Command::AddPattern {
        pattern: project.fresh_pattern_id().expect("room"),
        name: "Copy".into(),
        copy: Some(pattern),
        at: 1,
    };
    let one = Step {
        hits: vec![hit(0.0, 0)],
        ..Step::on_note(0.8, 0)
    };
    for command in [set(lead, &project, filled, one.clone()), copy] {
        assert!(command.admit(&mut project).is_err());
        assert_eq!(project, before, "nothing changed");
    }
    // Fewer in a full step's place, and then there is room.
    for step in [0, filled] {
        let command = set(lead, &project, step, one.clone());
        command.admit(&mut project).expect("it fits");
    }
    let saved = project.to_json();
    assert_eq!(Project::from_json(&saved).as_ref(), Ok(&project));
}
