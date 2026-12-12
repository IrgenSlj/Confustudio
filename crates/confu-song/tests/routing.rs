//! A track's routing (B6): the MIDI channel it claims and its audio input,
//! by logical number only. Undoable, saved only when set, and checked.

use confu_song::{Command, INPUTS, Input, MIDI_CHANNELS, Project, ProjectError};

#[test]
fn song_track_routing_is_undoable_saved_and_checked() {
    let mut project = Project::factory();
    let track = project.tracks()[0].seq;
    let before = project.clone();
    // Unset, a track follows the selection, takes no input, saves neither.
    assert!(
        project
            .tracks()
            .iter()
            .all(|t| t.midi_channel.is_none() && t.input.is_none())
    );
    assert!(!project.to_json().contains("midiChannel"));

    let undo = [
        Command::SetTrackMidiChannel {
            track,
            channel: Some(10),
        },
        Command::SetTrackInput {
            track,
            input: Some(Input::Stereo(1, 2)),
        },
    ]
    .map(|c| c.apply(&mut project).unwrap());
    let saved = project.to_json();
    assert!(saved.contains(r#""midiChannel":10,"input":[1,2]"#));
    assert_eq!(Project::from_json(&saved).as_ref(), Ok(&project));
    for u in undo.into_iter().rev() {
        u.apply(&mut project).unwrap();
    }
    assert_eq!(project, before);

    for channel in [0, MIDI_CHANNELS + 1] {
        let c = Command::SetTrackMidiChannel {
            track,
            channel: Some(channel),
        };
        assert!(
            matches!(c.apply(&mut project), Err(ProjectError::OutOfRange { .. })),
            "{channel}"
        );
    }
    for input in [Input::Mono(0), Input::Mono(INPUTS + 1), Input::Stereo(3, 3)] {
        let c = Command::SetTrackInput {
            track,
            input: Some(input),
        };
        assert!(
            matches!(c.apply(&mut project), Err(ProjectError::OutOfRange { .. })),
            "{input:?}"
        );
    }
    let missing = Command::SetTrackInput {
        track: u32::MAX,
        input: None,
    };
    assert!(matches!(
        missing.apply(&mut project),
        Err(ProjectError::NotFound(_))
    ));
    assert_eq!(project, before);

    // A saved pair of one input is refused, naming where.
    let doubled = saved.replace(r#""input":[1,2]"#, r#""input":[1,1]"#);
    assert!(matches!(
        Project::from_json(&doubled),
        Err(ProjectError::Schema { path, .. }) if path == "tracks.0.input"
    ));
}
