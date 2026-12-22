//! A key track's notes against the sound of the pedal they key.

use super::Later;
use crate::{Engine, Patch};
use confu_sdk::{Event, EventKind, EventQueue};
use std::{format, string::String, vec, vec::Vec};

const LATE: usize = confu_dsp::oversample::LATENCY_4X;

/// A drum track (slots 0 and 1) whose notes key a ducker (slot 3) on a held
/// chord (slot 2), with a 4x oversampled pedal (slot 4) before the ducker
/// or not.
fn keyed(pedal: bool, keyed: bool) -> Patch {
    let steps = "[[0, 0, 1, 1, 0, 0.5], [4, 0, 1, 1, 0, 0.5]]";
    let key = r#"{"from": [0, "events"], "to": [3, "events"]},"#;
    let path = if pedal {
        r#"{"from": [2, "out"], "to": [4, "l"]}, {"from": [2, "out"], "to": [4, "r"]},
           {"from": [4, "l"], "to": [3, "l"]}, {"from": [4, "r"], "to": [3, "r"]}"#
    } else {
        r#"{"from": [2, "out"], "to": [3, "l"]}, {"from": [2, "out"], "to": [3, "r"]}"#
    };
    let json: String = format!(
        r#"{{"tempo": 120, "modules": [
            {{"slot": 0, "type": "confu.seq", "data": {steps}}},
            {{"slot": 1, "type": "confu.drums"}},
            {{"slot": 2, "type": "confu.osc"}},
            {{"slot": 3, "type": "confu.ducker", "params": {{"source": 1, "rate": 0, "depth": 1}}}},
            {{"slot": 4, "type": "confu.saturator", "bypass": "cut"}}],
          "cables": [{key} {{"from": [0, "events"], "to": [1, "events"]}}, {path}],
          "output": [3, "l", "r"]}}"#,
        key = if keyed { key } else { "" },
    );
    Patch::from_json(&json, &confu_modules::MODULES).unwrap()
}

/// The left output over `frames`, in blocks of `n`.
fn render(engine: &mut Engine, frames: usize, n: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
    for (l, r) in l.chunks_mut(n).zip(r.chunks_mut(n)) {
        engine.process(l, r);
    }
    l
}

fn engine(patch: &Patch) -> Engine {
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, patch);
    engine.play();
    engine
}

/// The ducker's sound after the oversampled pedal is its sound without the
/// pedal, all of it as late as the pedal makes it: the notes waited too.
#[test]
fn a_key_note_lands_on_the_sound_it_ducks() {
    const FRAMES: usize = 30_000;
    let on_time = render(&mut engine(&keyed(false, true)), FRAMES, 128);
    let free = render(&mut engine(&keyed(false, false)), FRAMES, 128);
    let ducked = |a: &[f32], b: &[f32]| a.iter().zip(b).filter(|(a, b)| a != b).count();
    assert!(ducked(&on_time, &free) > 1_000, "the notes duck it");
    for n in [128, 37, 5] {
        let late = render(&mut engine(&keyed(true, true)), FRAMES, n);
        let plain = render(&mut engine(&keyed(true, false)), FRAMES, n);
        // From 100 ms on: the ducker's own fade-in at Play is on the clock.
        for (k, ((&x, &dry), (&y, &wet))) in on_time
            .iter()
            .zip(&free)
            .zip(late[LATE..].iter().zip(&plain[LATE..]))
            .enumerate()
            .skip(4_800)
        {
            assert_eq!(dry, wet, "the dry sound, frame {k}");
            assert!((x - y).abs() < 1e-6, "frame {k}, blocks of {n}: {x} {y}");
        }
    }
}

/// A note on its way in at a live edit still ducks, on time.
#[test]
fn a_note_in_flight_stays_through_an_edit() {
    let patch = keyed(true, true);
    let whole = render(&mut engine(&patch), 4_096, 16);
    let mut edited = engine(&patch);
    // The first note is held at the edit: the wait is longer than a block.
    let mut out = render(&mut edited, 16, 16);
    edited.replace(&patch, &[(0, 0), (1, 1), (2, 2), (3, 3), (4, 4)]);
    out.extend(render(&mut edited, 4_080, 16));
    assert_eq!(out, whole);
}

/// Held events come out on their frame at any block size, in order; a
/// clear forgets them, and a new wait takes over what an old one holds.
#[test]
fn held_events_come_due_on_their_frame() {
    let note = |offset| Event::new(offset, EventKind::AllNotesOff);
    let due = |later: &mut Later, n| {
        let mut now = EventQueue::new();
        assert_eq!(later.due(n, &mut now), 0, "none lost");
        now.as_slice().iter().map(|e| e.offset).collect::<Vec<_>>()
    };
    let mut now = EventQueue::new();
    let mut later = Later::new(20);
    later.push(note(3), &mut now);
    later.push(note(15), &mut now);
    assert!(now.is_empty(), "both wait");
    assert_eq!(due(&mut later, 16), []);
    assert_eq!(due(&mut later, 16), [7], "3 + 20 is 7 into the second");
    let mut next = Later::new(20);
    next.follow(&later);
    assert_eq!(due(&mut next, 16), [3], "15 + 20 is 3 into the third");
    later.clear();
    assert_eq!(due(&mut later, 16), []);

    let mut on_time = Later::new(0);
    on_time.push(note(3), &mut now);
    assert_eq!(now.len(), 1, "no wait");
}

/// Notes a full wait loses count as the engine's lost events.
#[test]
fn notes_beyond_a_full_wait_count_as_dropped() {
    let mut engine = engine(&keyed(true, true));
    render(&mut engine, 16, 16);
    assert_eq!(engine.dropped_events(), 0);
    let slot = engine.slot_mut(3).unwrap();
    let mut now = EventQueue::new();
    for _ in 0..300 {
        slot.later
            .push(Event::new(0, EventKind::AllNotesOff), &mut now);
    }
    // The first step's note already waits among the 256.
    render(&mut engine, 16, 16);
    assert_eq!(engine.dropped_events(), 45);
}
