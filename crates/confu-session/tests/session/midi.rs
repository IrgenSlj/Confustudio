//! MIDI receive (B6), end to end from a song: a key on a channel a track
//! claims plays that track's instrument, a key on any other channel plays
//! the selected track's, and a drum track plays its own voice on every key,
//! each exactly as if the note went to the instrument itself.

use confu_engine::{Engine, Patch};
use confu_sdk::{EventKind, NoteId};
use confu_song::{Command, Cue, Project, TrackKind};

const FRAMES: usize = 24_000;

fn compile(project: &Project) -> confu_song::Patch {
    confu_song::compile(project, Cue::first(project))
}

fn engine(project: &Project) -> Engine {
    let json = compile(project).to_json();
    let patch = Patch::from_json(&json, &confu_modules::MODULES).unwrap();
    Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch)
}

fn render(engine: &mut Engine) -> (Vec<f32>, Vec<f32>) {
    let mut out = (vec![0.0; FRAMES], vec![0.0; FRAMES]);
    engine.process(&mut out.0, &mut out.1);
    out
}

/// The instrument slot of the track with sequencer `seq`.
fn slot(project: &Project, seq: u32) -> usize {
    let patch = compile(project);
    let route = patch.midi.iter().find(|r| r.track == seq).unwrap();
    route.slot as usize
}

/// Starts a note on `slot` at `frame` without MIDI, as a pad would.
fn direct(engine: &mut Engine, slot: usize, frame: u64, pitch: f32, velocity: f32) {
    let id = NoteId::live(pitch);
    let on = EventKind::NoteOn {
        id,
        pitch,
        velocity,
    };
    assert!(engine.live(slot, frame, on));
}

#[test]
fn audio_host_midi_receive() {
    let mut project = Project::factory();
    let tracks = project.tracks();
    let drum = tracks
        .iter()
        .find(|t| matches!(t.kind, TrackKind::Drum { note: 0 }))
        .expect("a kick track");
    let kick = (drum.seq, drum.voice().unwrap() as f32);
    let melodic: Vec<u32> = tracks
        .iter()
        .filter(|t| matches!(t.kind, TrackKind::Melodic { .. }))
        .map(|t| t.seq)
        .collect();
    let [claims, selected, ..] = melodic[..] else {
        panic!("two melodic tracks")
    };
    let before = compile(&project);
    Command::SetTrackMidiChannel {
        track: claims,
        channel: Some(2),
    }
    .apply(&mut project)
    .unwrap();
    // A claim reaches a running engine as a live edit: routes travel with
    // the graph.
    assert!(!before.same_graph(&compile(&project)));

    // A key on channel 2 plays the track that claims it; one on channel 1
    // the selected track, as the port is omni.
    let mut midi = engine(&project);
    midi.select_track(Some(selected));
    midi.receive_midi(0, 300, &[0x91, 62, 127]);
    midi.receive_midi(0, 1_000, &[0x90, 60, 127]);
    let mut pads = engine(&project);
    direct(&mut pads, slot(&project, claims), 300, 2.0 / 12.0, 1.0);
    direct(&mut pads, slot(&project, selected), 1_000, 0.0, 1.0);
    let heard = render(&mut midi);
    assert!(heard.0.iter().any(|&s| s.abs() > 1e-3), "the keys sound");
    assert_eq!(heard, render(&mut pads));

    // Selected, a drum track plays its voice whatever the key.
    let mut midi = engine(&project);
    midi.select_track(Some(kick.0));
    midi.receive_midi(0, 500, &[0x90, 77, 127]);
    let mut pads = engine(&project);
    direct(&mut pads, slot(&project, kick.0), 500, kick.1, 1.0);
    let heard = render(&mut midi);
    assert!(heard.0.iter().any(|&s| s.abs() > 1e-3), "the kick sounds");
    assert_eq!(heard, render(&mut pads));
    assert_eq!(midi.midi_lost(), 0);
}

/// seq.kit-on-one-track: note 36, the first of a pad box, plays a kit's
/// first pad and the next notes the next pads.
#[test]
fn seq_kit_on_one_track_a_pad_box_plays_from_its_first_pad() {
    let mut project = Project::factory();
    let is = |t: &&confu_song::Track| matches!(t.kind, TrackKind::Drum { note: 0 });
    let track = project.tracks().iter().find(is).expect("a kick track").seq;
    let kind = TrackKind::Kit;
    let edit = confu_song::TopologyEdit::ReplaceTrackMachine { track, kind };
    Command::Topology(edit).apply(&mut project).unwrap();
    let mut midi = engine(&project);
    midi.select_track(Some(track));
    let mut pads = engine(&project);
    for (frame, note) in [(300, 36), (9_000, 38)] {
        midi.receive_midi(0, frame, &[0x90, note, 127]);
        let pitch = f32::from(note - 36) / 12.0;
        direct(&mut pads, slot(&project, track), frame, pitch, 1.0);
    }
    let heard = render(&mut midi);
    assert!(heard.0.iter().any(|&s| s.abs() > 1e-3), "the pads sound");
    assert_eq!(heard, render(&mut pads));
}
