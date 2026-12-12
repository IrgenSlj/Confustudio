//! H2: an external instrument's notes leave for a host port on the frame
//! they play, the same at every block size, and no key stays held: not
//! after a stop, not when the instrument leaves the graph, not when the
//! host falls behind.

mod support;

use confu_engine::{Engine, MidiEvent, Patch};
use support::heap_calls_in;

const SR: f32 = 48_000.0;
/// One sixteenth at 120 BPM.
const STEP: u64 = 6_000;

/// Three steps into port 3, channel 10. Rows are `[step, pitch, velocity,
/// probability, micro, length]`.
const SONG: &str = r#"{
  "tempo": 120,
  "modules": [
    {"slot": 0, "type": "confu.seq", "data": [
        [0, 0, 1, 1, 0, 0.5],
        [3, 0.25, 0.5, 1, 0.25, 2],
        [6, -1, 0.8, 1, -0.375, 1]
    ]},
    {"slot": 1, "type": "confu.midi_out", "params": {"port": 3, "channel": 10}}
  ],
  "cables": [{"from": [0, "events"], "to": [1, "events"]}]
}"#;

/// The sequencer alone: the same song with its external instrument gone.
const WITHOUT: &str = r#"{
  "tempo": 120,
  "modules": [{"slot": 0, "type": "confu.seq", "data": [[0, 0, 1, 1, 0, 0.5]]}]
}"#;

fn engine(json: &str, block: usize) -> Engine {
    let patch = Patch::from_json(json, &confu_modules::MODULES).unwrap();
    Engine::with_patch(&confu_modules::MODULES, SR, block, &patch)
}

/// Runs `frames` in blocks of `block`, draining after each as a host does.
fn run(engine: &mut Engine, frames: u64, block: usize, out: &mut Vec<MidiEvent>) {
    let mut done = 0;
    while done < frames {
        let n = block.min((frames - done) as usize);
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        engine.process(&mut l, &mut r);
        out.extend(engine.drain_midi());
        done += n as u64;
    }
}

fn on(frame: u64, key: u8, velocity: u8) -> MidiEvent {
    MidiEvent {
        frame,
        port: 2,
        bytes: [0x99, key, velocity],
    }
}

fn off(frame: u64, key: u8) -> MidiEvent {
    MidiEvent {
        frame,
        port: 2,
        bytes: [0x89, key, 64],
    }
}

/// Keys left sounding after `events`, per port and channel.
fn held(events: &[MidiEvent]) -> Vec<(u8, u8, u8)> {
    let mut held = Vec::new();
    for e in events {
        let key = (e.port, e.bytes[0] & 0x0F, e.bytes[1]);
        match e.bytes[0] & 0xF0 {
            0x90 if e.bytes[2] > 0 => held.push(key),
            0x80 | 0x90 => held.retain(|k| *k != key),
            _ => {}
        }
    }
    held
}

#[test]
fn pattern_h2_notes_leave_on_their_frames_at_any_block_size() {
    // C4 on the downbeat; D#4 a quarter step late; C3 three eighths early.
    // (Offsets exact in binary: the sequencer plays a note on the first
    // frame at or after its time.)
    let expected = [
        on(0, 60, 127),
        off(STEP / 2, 60),
        on(3 * STEP + STEP / 4, 63, 64),
        off(5 * STEP + STEP / 4, 63),
        on(6 * STEP - 3 * STEP / 8, 48, 102),
        off(7 * STEP - 3 * STEP / 8, 48),
    ];
    for block in [1, 7, 64, 128, 1000] {
        let mut e = engine(SONG, block);
        e.play();
        let mut out = Vec::new();
        run(&mut e, 12 * STEP, block, &mut out);
        assert_eq!(out, expected, "block {block}");
        assert_eq!(e.dropped_midi(), 0);
    }
}

#[test]
fn pattern_h2_no_key_stays_held() {
    // Stopped mid-note: the key is released on the next block.
    let mut e = engine(SONG, 128);
    e.play();
    let mut out = Vec::new();
    run(&mut e, 4 * STEP, 128, &mut out);
    assert_eq!(held(&out), [(2, 9, 63)], "D#4 is sounding");
    e.stop();
    let at = e.frame();
    run(&mut e, 128, 128, &mut out);
    assert_eq!(held(&out), []);
    assert_eq!(out.last(), Some(&off(at, 63)));

    // A live note, then the instrument leaves the graph while it is held.
    e.note(1, true, 0.5, 1.0);
    let at = e.frame();
    run(&mut e, 128, 128, &mut out);
    assert_eq!(out.last(), Some(&on(at, 66, 127)));
    let without = Patch::from_json(WITHOUT, &confu_modules::MODULES).unwrap();
    e.replace(&without, &[(0, 0)]);
    let at = e.frame();
    out.extend(e.drain_midi());
    assert_eq!(out.last(), Some(&off(at, 66)));
    assert_eq!(held(&out), []);

    // A reset clears every module: held keys are released on the next block.
    let mut e = engine(SONG, 128);
    e.play();
    let mut out = Vec::new();
    run(&mut e, 4 * STEP, 128, &mut out);
    e.reset();
    let at = e.frame();
    run(&mut e, 128, 128, &mut out);
    assert_eq!(out.last(), Some(&off(at, 63)));
    assert_eq!(held(&out), []);

    // A host that lets go of its devices releases what is held.
    let mut e = engine(SONG, 128);
    e.play();
    let mut out = Vec::new();
    run(&mut e, 4 * STEP, 128, &mut out);
    e.release_midi();
    let at = e.frame();
    out.extend(e.drain_midi());
    assert_eq!(out.last(), Some(&off(at, 63)));
    assert_eq!(held(&out), []);
}

#[test]
fn pattern_h2_a_host_that_falls_behind_loses_starts_never_a_release() {
    let mut e = engine(SONG, 128);
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    let pitch = |k: usize| (k as f32 - 15.0) / 12.0;
    // Thirty keys down and up, block after block, with nobody draining:
    // far past the queue.
    for _ in 0..100 {
        for k in 0..30 {
            e.note(1, true, pitch(k), 1.0);
        }
        e.process(&mut l, &mut r);
        for k in 0..30 {
            e.note(1, false, pitch(k), 0.0);
        }
        e.process(&mut l, &mut r);
    }
    // The last round's keys are down when the queue is long full.
    for k in 0..30 {
        e.note(1, true, pitch(k), 1.0);
    }
    e.process(&mut l, &mut r);
    for k in 0..30 {
        e.note(1, false, pitch(k), 0.0);
    }
    e.process(&mut l, &mut r);
    assert!(e.dropped_midi() > 0);
    assert_eq!(e.counters().dropped_midi, e.dropped_midi());
    let mut out: Vec<MidiEvent> = e.drain_midi().collect();
    assert_eq!(out.len(), confu_engine::MIDI_QUEUE);
    // The host catches up: the owed releases follow on the next block.
    run(&mut e, 128, 128, &mut out);
    assert_eq!(held(&out), []);
    assert!(out.windows(2).all(|w| w[0].frame <= w[1].frame));
}

#[test]
fn pattern_h2_sending_touches_no_heap() {
    let mut e = engine(SONG, 128);
    e.play();
    // Warm up, then count a stretch with notes on and off.
    let mut warm = Vec::new();
    run(&mut e, STEP, 128, &mut warm);
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    let mut sent = 0;
    let calls = heap_calls_in(|| {
        for _ in 0..(8 * STEP / 128) {
            e.process(&mut l, &mut r);
            sent += e.drain_midi().count();
        }
    });
    assert_eq!(calls, 0);
    assert_eq!(sent, 4, "two notes on and off");
}
