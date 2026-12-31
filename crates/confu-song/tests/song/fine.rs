//! A track's fine tuning: an undoable edit in cents that stays with the
//! track, reaches the engine without a new graph, and is saved when used.

use confu_song::{
    BlockId, Command, Cue, EngineOp, EngineState, MIN_READER, Patch, Project, ProjectError,
    TopologyEdit, Track, changes, compile, diff,
};

fn track<'a>(project: &'a Project, name: &str) -> &'a Track {
    let mut tracks = project.tracks().iter();
    tracks.find(|t| t.name == name).expect("a factory track")
}

fn fine(track: BlockId, cents: f64) -> Command {
    Command::SetTrackFine { track, cents }
}

fn compiled(project: &Project) -> Patch {
    compile(project, Cue::first(project))
}

/// The slots that are tuned, and by how much.
fn tuned(patch: &Patch) -> Vec<(u32, f64)> {
    let modules = patch.modules.iter().filter(|m| m.fine != 0.0);
    modules.map(|m| (m.slot, m.fine)).collect()
}

#[test]
fn a_tracks_tuning_is_undoable_and_saved_only_when_used() {
    let plain = Project::factory();
    let mut project = plain.clone();
    let bass = track(&project, "Bass").seq;
    assert!(!plain.to_json().contains("\"fine\""));

    let undo = fine(bass, -12.5).apply(&mut project).unwrap();
    let saved = project.to_json();
    assert!(
        saved.starts_with(r#"{"version":32,"minReader":28,"#),
        "{}",
        &saved[..40]
    );
    assert!(saved.contains(r#""fine":-12.5"#));
    assert_eq!(Project::from_json(&saved).as_ref(), Ok(&project));
    undo.apply(&mut project).unwrap();
    // Only a song tuned past a quarter tone asks for a reader that knows it.
    for (cents, reader) in [(50.0, 28), (-50.5, 32), (100.0, 32)] {
        let undo = fine(bass, cents).apply(&mut project).unwrap();
        let saved = project.to_json();
        let start = format!(r#"{{"version":32,"minReader":{reader},"#);
        assert!(saved.starts_with(&start), "{cents}: {}", &saved[..40]);
        assert_eq!(Project::from_json(&saved).as_ref(), Ok(&project));
        undo.apply(&mut project).unwrap();
    }
    assert_eq!(project, plain);
    let reader = format!("\"minReader\":{MIN_READER},");
    assert!(project.to_json().contains(&reader), "older readers read it");

    for cents in [100.5, -101.0, f64::NAN] {
        let refused = fine(bass, cents).apply(&mut project);
        assert!(
            matches!(refused, Err(ProjectError::OutOfRange { .. })),
            "{cents}"
        );
    }
    let wild = saved.replace(r#""fine":-12.5"#, r#""fine":160"#);
    assert!(matches!(
        Project::from_json(&wild),
        Err(ProjectError::Schema { path, .. }) if path.ends_with(".fine")
    ));
    let kick = track(&project, "Kick").seq;
    assert!(
        fine(kick, 5.0).apply(&mut project).is_err(),
        "a drum has no notes"
    );
    assert_eq!(project, plain);
}

#[test]
fn a_tuning_reaches_the_instrument_and_outlives_it() {
    let mut project = Project::factory();
    let bass = track(&project, "Bass").clone();
    let before = compiled(&project);
    assert_eq!(tuned(&before), []);
    fine(bass.seq, 30.0).apply(&mut project).unwrap();
    let after = compiled(&project);
    let slot = after.slots[&bass.target];
    assert_eq!(tuned(&after), [(slot, 30.0)]);

    // A turn of the knob is one record, not a new graph.
    assert!(before.same_graph(&after));
    assert_eq!(
        changes(&before, &after),
        [EngineOp::Fine { slot, cents: 30.0 }]
    );
    assert_eq!(
        changes(&after, &before),
        [EngineOp::Fine { slot, cents: 0.0 }]
    );
    let mut held = EngineState::of(&before);
    held.apply(&changes(&before, &after));
    assert_eq!(diff(&held, &EngineState::of(&after)), []);

    // Another instrument on the track plays at the same tuning.
    let swap = TopologyEdit::ReplaceInstrument {
        block: bass.target,
        module: "confu.strings",
    };
    Command::Topology(swap).apply(&mut project).unwrap();
    assert_eq!(track(&project, "Bass").fine, 30.0);
    assert_eq!(tuned(&compiled(&project)), [(slot, 30.0)]);
}
