//! A kit on one track: a step's notes are pads, each a sound of its own.

use confu_song::{
    BlockId, Command, Hit, PatternId, Project, ProjectError, Step, TopologyEdit, TrackKind,
};

const P1: PatternId = PatternId(0);

fn machine(track: BlockId, kind: TrackKind) -> Command {
    Command::Topology(TopologyEdit::ReplaceTrackMachine { track, kind })
}

fn step(track: BlockId, step: usize, value: Step) -> Command {
    Command::SetStep {
        track,
        pattern: P1,
        step,
        value: Some(value),
    }
}

/// The factory song with a kit in place of its lead, and that track.
fn song() -> (Project, BlockId) {
    let mut project = Project::factory();
    let lead = project.tracks().last().unwrap().seq;
    machine(lead, TrackKind::Kit).apply(&mut project).unwrap();
    (project, lead)
}

/// Its notes are the sampler's pads, and a step holds several.
#[test]
fn seq_kit_on_one_track_steps_hold_pads() {
    let (mut project, kit) = song();
    let track = project.tracks().last().unwrap().clone();
    assert_eq!(track.target_descriptor().id, "confu.drums");
    let beat = Step {
        chord: vec![2, 24],
        ..Step::on_note(0.9, 0)
    };
    step(kit, 0, beat.clone()).apply(&mut project).unwrap();
    assert_eq!(track.pitch(&Step::on_note(0.9, 3)), 0.25, "three semitones");
    let hits = |note| Step {
        hits: vec![Hit {
            time: 0.0,
            note,
            velocity: 1.0,
            length: 0.5,
        }],
        ..Step::on_note(0.9, 60)
    };
    step(kit, 1, hits(3)).apply(&mut project).unwrap();
    for wrong in [
        Step::on_note(0.9, -1),
        Step::on_note(0.9, 64),
        Step {
            note: Some(40),
            ..beat
        },
        hits(4),
    ] {
        let why = step(kit, 2, wrong).apply(&mut project).unwrap_err();
        assert!(matches!(why, ProjectError::Invalid(_)), "{why:?}");
    }
    let text = project.to_json();
    assert_eq!(Project::from_json(&text).as_ref(), Ok(&project));
    assert!(text.contains(r#""minReader":26"#), "older builds refuse it");
}

/// A one-drum track made a kit keeps playing its drum, from that drum's
/// pad, and undo brings the drum back.
#[test]
fn seq_kit_on_one_track_a_drum_becomes_its_pad() {
    let mut project = Project::factory();
    let hat = (project.tracks().iter())
        .find(|t| t.kind == TrackKind::Drum { note: 2 })
        .expect("a hat")
        .clone();
    if project
        .tracks()
        .iter()
        .filter(|t| t.target == hat.target)
        .count()
        > 1
    {
        let ids: Vec<_> = project.fresh_ids().take(1).collect();
        let split = TopologyEdit::SplitTrack {
            track: hat.seq,
            instrument: ids[0],
            channel: project.free_channel().unwrap(),
        };
        Command::Topology(split).apply(&mut project).unwrap();
    }
    let before = project.clone();
    let played = |project: &Project| -> Vec<f64> {
        let track = project.tracks().iter().find(|t| t.seq == hat.seq).unwrap();
        let steps = &project.sequence(hat.seq, P1).unwrap().steps;
        steps.iter().flatten().map(|s| track.pitch(s)).collect()
    };
    let undo = machine(hat.seq, TrackKind::Kit)
        .apply(&mut project)
        .unwrap();
    assert!(!played(&project).is_empty());
    assert_eq!(played(&project), played(&before));
    undo.apply(&mut project).unwrap();
    assert_eq!(project, before);
}

/// Notes that have no pad move by octaves onto one, and a sampler stays the
/// sampler it is.
#[test]
fn seq_kit_on_one_track_keeps_a_samplers_sound() {
    let mut project = Project::factory();
    let bass = project
        .tracks()
        .iter()
        .find(|t| t.name == "Bass")
        .unwrap()
        .clone();
    let swap = TopologyEdit::ReplaceInstrument {
        block: bass.target,
        module: "confu.sampler",
    };
    Command::Topology(swap).apply(&mut project).unwrap();
    step(bass.seq, 0, Step::on_note(0.9, -5))
        .apply(&mut project)
        .unwrap();
    machine(bass.seq, TrackKind::Kit)
        .apply(&mut project)
        .unwrap();
    let track = project.tracks().iter().find(|t| t.seq == bass.seq).unwrap();
    assert_eq!(track.target_descriptor().id, "confu.sampler");
    let steps = &project.sequence(bass.seq, P1).unwrap().steps;
    assert_eq!(steps[0].as_ref().unwrap().note, Some(7));
}
