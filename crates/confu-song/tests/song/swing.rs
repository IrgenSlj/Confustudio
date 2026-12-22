//! Swing adds up: the song's, a group's and a track's own.

use confu_song::{Command, Cue, Project, SongId, SwingGrid, TopologyEdit, compile};

const SONG: SongId = SongId(0);

/// Each track's swing and grid as its sequencer gets them.
fn played(project: &Project) -> Vec<(f64, f64)> {
    let patch = compile(project, Cue::default());
    let seqs = patch.modules.iter().filter(|m| m.kind == "confu.seq");
    seqs.map(|m| {
        let get = |id: &str| m.params.get(id).copied().unwrap_or(0.0);
        ((get("swing") * 100.0).round() / 100.0, get("grid"))
    })
    .collect()
}

#[test]
fn swing_adds_the_songs_the_groups_and_the_tracks() {
    let mut project = Project::factory();
    let ids: Vec<_> = project.tracks().iter().map(|t| t.seq).collect();
    let strip = project.fresh_ids().next().unwrap();
    let group = TopologyEdit::GroupTracks {
        strip,
        tracks: ids[..2].to_vec(),
        name: "DRUMS".into(),
    };
    Command::Topology(group).apply(&mut project).unwrap();
    let straight = project.to_json();
    let edits = [
        Command::SetSwing {
            song: SONG,
            swing: 0.1,
        },
        Command::SetGroupSwing {
            group: strip,
            swing: 0.2,
        },
        Command::SetTrackSwing {
            track: ids[0],
            swing: 0.3,
        },
        Command::SetTrackSwing {
            track: ids[2],
            swing: 0.95,
        },
    ];
    let undo = edits.map(|e| e.admit(&mut project).unwrap());
    let now = played(&project);
    assert_eq!(now[0], (0.6, 0.0), "song, group and track");
    assert_eq!(now[1], (0.3, 0.0), "a track at zero follows its group");
    assert_eq!(now[2], (1.0, 0.0), "never past the most");
    assert_eq!(
        now[3],
        (0.1, 0.0),
        "a track without a group follows the song"
    );

    let saved = project.to_json();
    assert_eq!(Project::from_json(&saved).as_ref(), Ok(&project));
    assert!(
        saved.contains(r#""minReader":21"#),
        "older readers refuse it"
    );
    for u in undo.into_iter().rev() {
        u.apply(&mut project).unwrap();
    }
    assert_eq!(project.to_json(), straight, "undone, nothing is saved");
    assert!(straight.contains(r#""minReader":19"#));
}

#[test]
fn a_song_swings_on_steps_or_on_eighths() {
    let mut project = Project::factory();
    let before = project.to_json();
    assert!(played(&project).iter().all(|&(_, grid)| grid == 0.0));
    let edit = Command::SetSwingGrid {
        song: SONG,
        grid: SwingGrid::Eighth,
    };
    let undo = edit.admit(&mut project).unwrap();
    assert!(played(&project).iter().all(|&(_, grid)| grid == 1.0));
    let saved = project.to_json();
    assert!(saved.contains(r#""swingGrid":8"#) && saved.contains(r#""minReader":21"#));
    assert_eq!(Project::from_json(&saved).as_ref(), Ok(&project));
    undo.apply(&mut project).unwrap();
    assert_eq!(project.to_json(), before);
}

#[test]
fn swing_is_checked_and_found() {
    let mut project = Project::factory();
    let track = project.tracks()[0].seq;
    for swing in [-0.1, 1.1, f64::NAN] {
        let edit = Command::SetTrackSwing { track, swing };
        assert!(edit.apply(&mut project).is_err(), "{swing}");
    }
    let none = Command::SetGroupSwing {
        group: track,
        swing: 0.5,
    };
    assert!(none.apply(&mut project).is_err(), "a track is no group");
}
