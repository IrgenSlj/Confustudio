//! Live notes on their frames (B6), heard through a MIDI port: the port's
//! messages carry the engine frame each note reached the module on.

use confu_engine::{Engine, LIVE_EVENTS, Patch, repeat::Pattern};
use confu_sdk::{EventKind, Expr, NoteId, PPQ};

/// Slot 0 sends what it receives to host port 1, channel 1.
fn engine() -> Engine {
    let patch = Patch::from_json(
        r#"{"tempo":120,"modules":[{"slot":0,"type":"confu.midi_out"}]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch)
}

/// Renders blocks of 128 until `to`: the MIDI sent, as (frame, status, key).
fn run(engine: &mut Engine, to: u64) -> Vec<(u64, u8, u8)> {
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    let mut sent = Vec::new();
    while engine.frame() < to {
        engine.process(&mut l, &mut r);
        sent.extend(
            engine
                .drain_midi()
                .map(|m| (m.frame, m.bytes[0], m.bytes[1])),
        );
    }
    sent
}

fn id(n: u32) -> NoteId {
    NoteId(NoteId::LIVE.0 | n)
}

fn on(n: u32, pitch: f32) -> EventKind {
    EventKind::NoteOn {
        id: id(n),
        pitch,
        velocity: 1.0,
    }
}

fn off(n: u32) -> EventKind {
    EventKind::NoteOff {
        id: id(n),
        pitch: 0.0,
    }
}

const C4: u8 = 60;
const D4: u8 = 62;

#[test]
fn live_notes_play_on_their_frames() {
    let mut e = engine();
    assert!(e.live(0, 300, off(1)));
    assert!(e.live(0, 200, on(1, 0.0)));
    assert!(e.live(0, 130, on(2, 2.0 / 12.0)));
    assert_eq!(
        run(&mut e, 384),
        [(130, 0x90, D4), (200, 0x90, C4), (300, 0x80, C4)]
    );
    assert_eq!(e.late_events(), 0);
}

#[test]
fn a_press_and_release_between_two_blocks_lasts_one_frame() {
    // A tap on a pad shorter than a block: both reach the engine before
    // the block that plays them.
    let mut e = engine();
    for frame in [0, 256] {
        assert_eq!(run(&mut e, frame), []);
        assert!(e.note(0, true, 0.0, 0.8));
        assert!(e.note(0, false, 0.0, 0.0));
        assert_eq!(
            run(&mut e, frame + 128),
            [(frame, 0x90, C4), (frame + 1, 0x80, C4)]
        );
    }
}

#[test]
fn a_late_note_plays_at_the_next_block_and_keeps_its_length() {
    let mut e = engine();
    run(&mut e, 256);
    assert!(e.live(0, 10, on(1, 0.0)));
    assert!(e.live(0, 256, off(1)));
    assert_eq!(run(&mut e, 384), [(256, 0x90, C4), (257, 0x80, C4)]);
    assert_eq!(e.late_events(), 1);
}

#[test]
fn only_note_events_with_finite_starts_reach_a_slot() {
    let mut e = engine();
    let refused = [
        EventKind::AllNotesOff,
        EventKind::Set {
            param: 0,
            value: 1.0,
        },
        on(1, f32::NAN),
        EventKind::NoteOn {
            id: id(1),
            pitch: 0.0,
            velocity: f32::INFINITY,
        },
    ];
    for kind in refused {
        assert!(!e.live(0, 0, kind), "{kind:?}");
    }
    assert!(!e.live(1, 0, on(1, 0.0)), "an empty slot");
    // Velocity is clamped; a choke ends its note like a release.
    let loud = EventKind::NoteOn {
        id: id(1),
        pitch: 0.0,
        velocity: 7.0,
    };
    assert!(e.live(0, 5, loud));
    assert!(e.live(0, 9, EventKind::NoteChoke { id: id(1) }));
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    e.process(&mut l, &mut r);
    let sent: Vec<(u64, [u8; 2])> = e
        .drain_midi()
        .map(|m| (m.frame, [m.bytes[0], m.bytes[2]]))
        .collect();
    assert_eq!(sent[0], (5, [0x90, 127]));
    assert_eq!(sent[1].0, 9);
    assert_eq!(sent[1].1[0], 0x80);
}

#[test]
fn a_full_store_keeps_every_release() {
    let mut e = engine();
    // Every note waits far ahead; one more start is lost.
    for n in 0..LIVE_EVENTS as u32 {
        assert!(e.live(0, 1_000_000, on(n, 0.0)));
    }
    assert!(!e.live(0, 0, on(9_999, 0.0)));
    // A release whose start waits takes it away, which makes room.
    assert!(e.live(0, 1_000_000, off(0)));
    assert!(e.live(0, 1_000_000, on(9_999, 0.0)));
    // A note sounding now: its start went in before the store filled up.
    let mut e = engine();
    assert!(e.live(0, 0, on(7, 0.0)));
    run(&mut e, 128);
    for n in 0..LIVE_EVENTS as u32 {
        assert!(e.live(0, 1_000_000, on(100 + n, 0.5)));
    }
    assert!(e.live(0, 200, off(7)));
    assert_eq!(run(&mut e, 256), [(128, 0x80, C4)], "at the next block");
}

#[test]
fn note_repeat_retriggers_a_live_note_under_its_own_id() {
    // 120 BPM: a 1/16 line every 6000 frames. A key pressed on frame 2500
    // repeats at 6000 and 12000 and stops with its release on 13000.
    let mut e = engine();
    assert!(e.set_repeat(0, (PPQ / 4.0) as f32, Pattern::Repeat));
    e.play();
    assert!(e.live(0, 2_500, on(5, 0.0)));
    assert!(e.live(0, 13_000, off(5)));
    assert_eq!(
        run(&mut e, 30_000),
        [
            (2_500, 0x90, C4),
            (6_000, 0x80, C4),
            (6_000, 0x90, C4),
            (12_000, 0x80, C4),
            (12_000, 0x90, C4),
            (13_000, 0x80, C4),
        ]
    );
}

#[test]
fn a_reset_forgets_the_notes_repeat_holds() {
    let mut e = engine();
    assert!(e.set_repeat(0, (PPQ / 4.0) as f32, Pattern::Repeat));
    e.play();
    assert!(e.live(0, 2_500, on(5, 0.0)));
    assert_eq!(run(&mut e, 6_016).len(), 3, "the press and a retrigger");
    e.reset();
    assert!(
        run(&mut e, 30_000).iter().all(|m| m.1 != 0x90),
        "nothing retriggers"
    );
}

#[test]
fn a_waiting_note_follows_its_module_through_a_live_edit() {
    let outs = |a: u8, b: u8| {
        Patch::from_json(
            &format!(
                r#"{{"tempo":120,"modules":[
                    {{"slot":0,"type":"confu.midi_out","params":{{"port":{a}}}}},
                    {{"slot":1,"type":"confu.midi_out","params":{{"port":{b}}}}}]}}"#
            ),
            &confu_modules::MODULES,
        )
        .unwrap()
    };
    let mut e = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &outs(1, 2));
    assert!(e.live(0, 1_000, on(1, 0.0)));
    assert!(e.live(1, 1_000, on(2, 2.0 / 12.0)));
    // The two outs swap slots and the note waiting on each goes with it.
    e.replace(&outs(2, 1), &[(0, 1), (1, 0)]);
    let ports = |e: &mut Engine| {
        let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
        let mut sent = Vec::new();
        while e.frame() < 1_024 {
            e.process(&mut l, &mut r);
            sent.extend(e.drain_midi().map(|m| (m.port, m.frame, m.bytes[1])));
        }
        sent.sort_unstable();
        sent
    };
    assert_eq!(ports(&mut e), [(0, 1_000, C4), (1, 1_000, D4)]);
    // A fresh load forgets what waits; the outs that leave let go.
    assert!(e.live(0, 2_000, on(1, 0.0)));
    e.load(&outs(1, 2));
    assert_eq!(run(&mut e, 2_048), [(1_024, 0x80, D4), (1_024, 0x80, C4)]);
}

/// A pad's held note bends by its pitch alone: the sound moves, and a
/// value that is not finite, or an empty slot, is refused.
#[test]
fn a_live_note_bends_by_its_pitch() {
    let patch = Patch::from_json(
        r#"{"tempo":120,"modules":[{"slot":0,"type":"confu.synth"}],"output":[0,"out"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let played = |bend: Option<f32>| {
        let mut e = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
        assert!(e.note(0, true, 0.0, 0.8));
        let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
        e.process(&mut l, &mut r);
        if let Some(octaves) = bend {
            assert!(e.note_expr(0, 0.0, Expr::Pitch, octaves));
        }
        assert!(!e.note_expr(0, 0.0, Expr::Pitch, f32::NAN), "not finite");
        assert!(!e.note_expr(1, 0.0, Expr::Pitch, 0.5), "an empty slot");
        let mut heard = Vec::new();
        for _ in 0..40 {
            e.process(&mut l, &mut r);
            heard.extend_from_slice(&l);
        }
        heard
    };
    assert_eq!(played(None), played(Some(0.0)), "unbent, as played");
    assert_ne!(
        played(None),
        played(Some(1.0 / 12.0)),
        "a semitone moves it"
    );
}
