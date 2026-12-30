//! A MIDI track: its steps leave for other gear on a channel of its own, a
//! step's locks as control changes, and a drum as the key it has there.

use confu_engine::{Engine, MidiEvent};
use confu_song::{
    Block, Command, Cue, Project, Step, TopologyEdit, Track, TrackKind, add_track, compile, lane,
    starting_track,
};

const SR: f32 = 48_000.0;
/// One sixteenth at 120 BPM.
const STEP: u64 = 6_000;

fn add(project: &mut Project) -> Track {
    let (command, seq) = add_track(project, "confu.midi_out", "MIDI", lane("confu.midi_out"))
        .expect("a mixer channel is free");
    command.apply(project).unwrap();
    let mut tracks = project.tracks().iter();
    tracks.find(|t| t.seq == seq).expect("the track").clone()
}

fn channel(project: &Project, track: &Track) -> Option<f64> {
    project.param(track.target, "channel")
}

fn put(project: &mut Project, track: &Track, step: usize, value: Step) {
    let set = Command::SetStep {
        pattern: project.patterns()[0].id,
        track: track.seq,
        step,
        value: Some(value),
    };
    set.apply(project).unwrap();
}

/// What the song's first pattern sends in its first `frames`.
fn sent(project: &Project, frames: usize) -> Vec<MidiEvent> {
    let json = compile(project, Cue::first(project)).to_json();
    let patch = confu_engine::Patch::from_json(&json, &confu_modules::MODULES).unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
    engine.play();
    let mut out = Vec::new();
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    for _ in 0..frames.div_ceil(128) {
        engine.process(&mut l, &mut r);
        out.extend(engine.drain_midi());
    }
    out
}

#[test]
fn instruments_midi_out_track_a_new_one_takes_the_lowest_free_channel() {
    let mut project = Project::factory();
    let first = add(&mut project);
    let second = add(&mut project);
    let third = add(&mut project);
    let on = |p: &Project| [&first, &second, &third].map(|t| channel(p, t));
    assert_eq!(on(&project), [Some(1.0), Some(2.0), Some(3.0)]);

    // The gap one leaves is the next one's; a port of its own is no reason
    // to share a channel.
    let gone = TopologyEdit::RemoveTrack(second.seq);
    Command::Topology(gone).apply(&mut project).unwrap();
    let port = Command::SetParam {
        block: first.target,
        id: "port".into(),
        value: Some(2.0),
    };
    port.apply(&mut project).unwrap();
    let fourth = add(&mut project);
    assert_eq!(channel(&project, &fourth), Some(2.0));
}

#[test]
fn instruments_midi_out_track_sends_its_notes_and_locks() {
    let mut project = Project::factory();
    let song = project.songs()[0].id;
    Command::SetTempo { song, tempo: 120.0 }
        .apply(&mut project)
        .unwrap();
    add(&mut project);
    let gear = add(&mut project);
    put(&mut project, &gear, 2, Step::on_note(1.0, 0));
    let mut locked = Step::on_note(1.0, 7);
    locked.locks = vec![("a".into(), 100.0)];
    put(&mut project, &gear, 4, locked);

    let out = sent(&project, 6 * STEP as usize);
    // Even steps: a song's swing moves the others.
    let late = out[0].frame - 2 * STEP;
    let heard: Vec<_> = out.iter().map(|m| (m.frame - late, m.bytes)).collect();
    let gate = 3 * STEP / 4;
    assert_eq!(
        heard,
        [
            (2 * STEP, [0x91, 48, 127]),
            (2 * STEP + gate, [0x81, 48, 64]),
            (4 * STEP, [0xB1, 74, 100]),
            (4 * STEP, [0x91, 55, 127]),
            (4 * STEP + gate, [0x81, 55, 64]),
        ],
        "on channel 2, the lock ahead of its note"
    );
}

/// A drum voice on a MIDI out keeps its lane and plays the key most gear
/// has that drum on, and finds its own voice again on the way back.
#[test]
fn instruments_midi_out_track_a_drum_keeps_its_lane() {
    for (note, key) in [(0, 36), (1, 38), (2, 42), (3, 46), (4, 39)] {
        let mut project = Project::factory();
        let kind = TrackKind::Drum { note };
        let (command, seq) = add_track(&project, "confu.drums", "Drum", kind).unwrap();
        command.apply(&mut project).unwrap();
        let track = |p: &Project| p.tracks().iter().find(|t| t.seq == seq).unwrap().clone();
        let drum = track(&project);
        put(&mut project, &drum, 0, Step::new(1.0));
        let to = |p: &mut Project, module| {
            let block = drum.target;
            let set = starting_track(p, &Block::new(block, module));
            let edit = TopologyEdit::ReplaceInstrument { block, module };
            Command::Topology(edit).apply(p).unwrap();
            for command in set {
                command.apply(p).unwrap();
            }
        };
        to(&mut project, "confu.midi_out");
        assert_eq!(track(&project).kind, TrackKind::Drum { note: key });
        let saved = Project::from_json(&project.to_json());
        assert_eq!(saved.as_ref(), Ok(&project), "it is saved so");
        let out = sent(&project, STEP as usize / 4);
        assert_eq!(out[0].bytes, [0x90, key as u8, 127], "drum {note}");
        to(&mut project, "confu.kit");
        to(&mut project, "confu.midi_out");
        assert_eq!(track(&project).kind, TrackKind::Drum { note: key });
        to(&mut project, "confu.drums");
        assert_eq!(track(&project).kind, TrackKind::Drum { note });
    }
}
