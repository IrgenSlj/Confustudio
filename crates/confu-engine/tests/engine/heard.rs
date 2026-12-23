//! What a player is heard to play, on the steps it belongs to (A3).

use confu_engine::Engine;
use confu_engine::patch::Patch;
use confu_engine::repeat::Pattern;
use confu_engine::status::{HEARD, Heard, HeardNotes};
use confu_sdk::{EventKind, NoteId, PPQ};

/// Frames of a sixteenth at 120 BPM and 48 kHz.
const STEP: u64 = 6_000;
const SEQ: usize = 0;
const SYNTH: usize = 1;

/// A sequencer that swings by `swing` beside an instrument it does not
/// play, and `more` modules, listening to the instrument.
fn listening(swing: f32, more: &str, output: &str) -> Engine {
    let patch = Patch::from_json(
        &format!(
            r#"{{"tempo":120,"modules":[
                {{"slot":0,"type":"confu.seq","params":{{"swing":{swing}}}}},
                {{"slot":1,"type":"confu.synth"}}{more}],
                "cables":[],"output":[{output}]}}"#
        ),
        &confu_modules::MODULES,
    )
    .expect("a patch");
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    engine.hear(Some((SYNTH, SEQ)));
    engine
}

/// The notes heard up to `frame`, without the steps they were held over.
fn until(engine: &mut Engine, frame: u64) -> Vec<Heard> {
    let mut found = reports(engine, frame);
    found.retain(|h| !h.passed);
    found
}

/// Renders to `frame` in blocks of 128, collecting what is heard as a host
/// does, some thirty times a second.
fn reports(engine: &mut Engine, frame: u64) -> Vec<Heard> {
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    let (mut found, mut out) = (Vec::new(), HeardNotes::default());
    while engine.frame() < frame {
        let n = (frame - engine.frame()).min(128) as usize;
        engine.process(&mut l[..n], &mut r[..n]);
        if engine.frame() % 1_600 < 128 || engine.frame() == frame {
            engine.heard(&mut out);
            assert_ne!(out.ear, 0);
            found.extend_from_slice(out.notes.as_slice());
        }
    }
    found
}

/// A note of `pitch` played along with what is heard from `from` to `to`:
/// the program latency after the engine played those frames.
fn play(engine: &mut Engine, pitch: f32, from: u64, to: u64) {
    let id = NoteId::live(pitch);
    let on = EventKind::NoteOn {
        id,
        pitch,
        velocity: 0.8,
    };
    let latency = engine.latency() as u64;
    let (from, to) = (from + latency, to + latency);
    assert!(engine.live(SYNTH, from, on));
    assert!(engine.live(SYNTH, to, EventKind::NoteOff { id, pitch }));
}

/// The tick a note plays at: its step's, swung, and its own time.
fn tick(note: &Heard, swing: f64) -> f64 {
    let lean = if note.step % 2 == 1 { swing / 2.0 } else { 0.0 };
    (f64::from(note.count) + lean + f64::from(note.time)) * PPQ / 4.0
}

#[test]
fn pattern_a3_a_press_belongs_to_its_nearest_step_once_that_step_begins() {
    let mut engine = listening(0.0, "", "1,\"out\"");
    engine.play();
    play(&mut engine, 0.0, 3 * STEP + 600, 4 * STEP);
    // Ahead of step 8, and let go before it.
    play(&mut engine, 0.5, 8 * STEP - 1_200, 8 * STEP - 300);
    let first = until(&mut engine, 8 * STEP);
    assert_eq!(first.len(), 1, "the early press waits: {first:?}");
    let note = first[0];
    assert_eq!((note.pattern, note.step, note.count), (0, 3, 3));
    assert_eq!((note.pitch, note.velocity, note.made), (0.0, 0.8, false));
    assert!((note.time - 0.1).abs() < 1e-3 && (note.length - 0.9).abs() < 1e-3);
    let second = until(&mut engine, 9 * STEP);
    assert_eq!(second.len(), 1);
    assert_eq!((second[0].step, second[0].pitch), (8, 0.5));
    assert!((second[0].time + 0.2).abs() < 1e-3);
    // The second lap of 16 steps has the same step and another count.
    play(&mut engine, 0.0, 19 * STEP, 20 * STEP);
    let lap = until(&mut engine, 21 * STEP);
    assert_eq!((lap[0].step, lap[0].count), (3, 19));
}

#[test]
fn pattern_a3_a_press_ahead_of_the_downbeat_is_on_step_one() {
    // An eighth is 12,000 frames; the count-in ends at 96,000.
    let mut engine = listening(0.0, "", "1,\"out\"");
    engine.count_in(4);
    play(&mut engine, 0.0, 96_000 - 12_001, 96_000 - 12_000);
    play(&mut engine, 0.25, 96_000 - 12_000, 96_000 - 9_000);
    play(&mut engine, 0.5, 96_000 + 100, 96_000 + 3_100);
    let heard = until(&mut engine, 96_000 + 2 * STEP);
    let notes: Vec<_> = heard.iter().map(|n| (n.pitch, n.step, n.count)).collect();
    assert_eq!(notes, [(0.25, 0, 0), (0.5, 0, 0)], "the first is too early");
    assert_eq!(heard[0].time, 0.0);
    assert!((heard[0].length - 0.5).abs() < 1e-3, "{heard:?}");
}

/// Presses follow what is heard, the program latency after it plays; notes
/// the engine makes are on its clock already.
#[test]
fn pattern_b5_read_ahead_a_press_records_where_the_player_heard_it() {
    let drive = r#",{"slot":2,"type":"confu.saturator"}"#;
    let mut engine = listening(0.0, drive, "2,\"l\",\"r\"");
    let latency = engine.latency() as u64;
    assert_eq!(latency, confu_dsp::oversample::LATENCY_4X as u64);
    assert!(engine.set_repeat(SYNTH, (PPQ / 4.0) as f32, Pattern::Repeat));
    engine.play();
    play(&mut engine, 0.0, 2 * STEP, 5 * STEP - 1 - latency);
    let heard = until(&mut engine, 6 * STEP);
    let on: Vec<_> = heard.iter().map(|n| (n.count, n.made)).collect();
    assert_eq!(on, [(2, false), (3, true), (4, true)]);
    assert!(heard[0].time.abs() < 1e-3, "{}", heard[0].time);
    assert_eq!((heard[1].time, heard[2].time), (0.0, 0.0), "not moved");
    // The press sounds until the first line, a line until the next.
    let first = (STEP - latency) as f32 / STEP as f32;
    assert!((heard[0].length - first).abs() < 1e-3);
    assert_eq!(heard[1].length, 1.0);
}

/// Every rate keeps its own lines, whatever the steps' swing, down to
/// 1/32 triplets of whole chords.
#[test]
fn pattern_a3_repeats_and_arpeggios_keep_their_own_time() {
    let rates = [1.0, 2.0, 4.0, 6.0, 8.0, 12.0].map(|n| PPQ / n);
    for (rate, swing) in rates.iter().flat_map(|&r| [(r, 0.0), (r, 0.35)]) {
        for pattern in [Pattern::Repeat, Pattern::Up] {
            let mut engine = listening(swing, "", "1,\"out\"");
            assert!(engine.set_repeat(SYNTH, rate as f32, pattern));
            engine.play();
            let chord = [0.0, 0.25, 0.5];
            for pitch in chord {
                play(&mut engine, pitch, 0, 9 * STEP - 10);
            }
            let heard = until(&mut engine, 10 * STEP);
            let made: Vec<_> = heard.iter().filter(|n| n.made).collect();
            let lines = (1..).map(|n| f64::from(n) * rate);
            let lines = lines.take_while(|&at| at < 9.0 * PPQ / 4.0 - 1.0);
            let expected: Vec<(f64, f32)> = if pattern == Pattern::Repeat {
                lines.flat_map(|at| chord.map(|p| (at, p))).collect()
            } else {
                let turn = lines.enumerate();
                turn.map(|(n, at)| (at, chord[n % 3])).collect()
            };
            let mut found: Vec<(f64, f32)> = made
                .iter()
                .map(|n| (tick(n, swing.into()), n.pitch))
                .collect();
            found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
            assert_eq!(found.len(), expected.len(), "rate {rate} {pattern:?}");
            for (found, expected) in found.iter().zip(&expected) {
                assert!(
                    (found.0 - expected.0).abs() < 1e-3,
                    "{found:?} {expected:?}"
                );
                assert_eq!(found.1, expected.1, "rate {rate} {pattern:?}");
            }
            // Each sounds until the next line, the last until the release.
            let whole = (rate / (PPQ / 4.0)) as f32;
            let last = expected.last().expect("lines").0;
            for note in made {
                let at = tick(note, swing.into());
                assert!(at > last - 0.5 || (note.length - whole).abs() < 1e-5);
            }
        }
    }
}

/// The report holds sixteen notes; the rest come with the next, none lost.
#[test]
fn pattern_a3_more_notes_than_a_report_holds_come_with_the_next() {
    let mut engine = listening(0.0, "", "1,\"out\"");
    engine.play();
    for k in 0..20 {
        play(&mut engine, k as f32 / 12.0, 100, 1_100);
    }
    let (mut l, mut r) = ([0.0; 1_200], [0.0; 1_200]);
    engine.process(&mut l, &mut r);
    let mut out = HeardNotes::default();
    engine.heard(&mut out);
    assert_eq!(out.notes.as_slice().len(), HEARD);
    engine.heard(&mut out);
    let rest: Vec<f32> = out.notes.as_slice().iter().map(|n| n.pitch).collect();
    assert_eq!(rest, [16, 17, 18, 19].map(|k| k as f32 / 12.0));
}

/// The end of a take hands out what sounds, up to its end, and then the
/// engine listens no more; so does a stop, and a new song forgets it all.
#[test]
fn pattern_a3_the_end_of_a_take_hands_out_what_still_sounds() {
    for stopped in [false, true] {
        let mut engine = listening(0.0, "", "1,\"out\"");
        engine.play();
        play(&mut engine, 0.0, 2 * STEP, 20 * STEP);
        assert!(until(&mut engine, 4 * STEP).is_empty());
        if stopped {
            engine.stop();
            let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
            for _ in 0..9 {
                engine.process(&mut l, &mut r);
            }
        }
        engine.hear(None);
        let mut out = HeardNotes::default();
        engine.heard(&mut out);
        let [note] = out.notes.as_slice() else {
            panic!("{out:?}");
        };
        assert!(out.ear == 1 && note.step == 2);
        let late = engine.latency() as f32 / STEP as f32;
        assert!((note.length + late - 2.0).abs() < 1e-3, "{}", note.length);
        engine.heard(&mut out);
        assert_eq!(out, HeardNotes::default());
    }
    let mut engine = listening(0.0, "", "1,\"out\"");
    engine
        .load(&Patch::from_json(r#"{"modules":[],"cables":[]}"#, &confu_modules::MODULES).unwrap());
    let mut out = HeardNotes::default();
    engine.heard(&mut out);
    assert_eq!(out.ear, 0);
}

/// Neither the sequencer's own notes, another instrument's, nor a note
/// played while the song stands reach the report.
#[test]
fn pattern_a3_only_what_the_player_plays_in_the_song_is_heard() {
    let patch = Patch::from_json(
        r#"{"tempo":120,"modules":[
            {"slot":0,"type":"confu.seq","data":[[0,0.0,0.8,1.0,0.0,0.5,1.0,1.0]]},
            {"slot":1,"type":"confu.synth"},{"slot":2,"type":"confu.synth"}],
            "cables":[{"from":[0,"events"],"to":[1,"events"]}],"output":[1,"out"]}"#,
        &confu_modules::MODULES,
    );
    let patch = patch.expect("a patch");
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    engine.hear(Some((SYNTH, SEQ)));
    play(&mut engine, 0.0, 100, 200);
    let still = until(&mut engine, STEP);
    assert!(still.iter().all(|n| n.free), "the song stands: {still:?}");
    engine.play();
    let id = NoteId::live(0.5);
    let on = EventKind::NoteOn {
        id,
        pitch: 0.5,
        velocity: 0.8,
    };
    let from = engine.frame();
    assert!(engine.live(2, from + 100, on));
    assert!(until(&mut engine, from + 3 * STEP).is_empty());
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    engine.stop();
    engine.play();
    engine.process(&mut l, &mut r);
    assert!(l.iter().any(|x| *x != 0.0), "the sequencer plays");
}

/// A new graph moves what it listens to with its modules, note and all.
#[test]
fn pattern_a3_a_new_graph_keeps_the_ear_on_its_modules() {
    let mut engine = listening(0.0, "", "1,\"out\"");
    engine.play();
    play(&mut engine, 0.0, 2 * STEP, 5 * STEP);
    assert!(until(&mut engine, 3 * STEP).is_empty());
    let moved = r#"{"tempo":120,"modules":[{"slot":3,"type":"confu.seq"},
        {"slot":2,"type":"confu.synth"}],"cables":[],"output":[2,"out"]}"#;
    let patch = Patch::from_json(moved, &confu_modules::MODULES).expect("a patch");
    engine.replace(&patch, &[(SEQ, 3), (SYNTH, 2)]);
    let id = NoteId::live(0.0);
    let off = EventKind::NoteOff { id, pitch: 0.0 };
    assert!(engine.live(2, 5 * STEP, off));
    let heard = until(&mut engine, 6 * STEP);
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert_eq!(heard[0].step, 2);
    let gone = r#"{"tempo":120,"modules":[],"cables":[]}"#;
    let patch = Patch::from_json(gone, &confu_modules::MODULES).expect("a patch");
    engine.replace(&patch, &[]);
    let mut out = HeardNotes::default();
    engine.heard(&mut out);
    assert_eq!(out.ear, 0, "its modules left");
}

/// A key let go between two lines ends its repeat there, not on a line.
#[test]
fn pattern_a3_a_repeat_ends_where_its_key_lets_go() {
    let mut engine = listening(0.0, "", "1,\"out\"");
    assert!(engine.set_repeat(SYNTH, PPQ as f32, Pattern::Repeat));
    engine.play();
    play(&mut engine, 0.0, 0, 7 * STEP);
    let heard = until(&mut engine, 9 * STEP);
    let [press, line] = heard.as_slice() else {
        panic!("{heard:?}");
    };
    assert_eq!((press.count, line.count, line.time), (0, 4, 0.0));
    let late = engine.latency() as f32 / STEP as f32;
    assert!((line.length - late - 3.0).abs() < 1e-3, "{}", line.length);
}

/// A held key tells each step it is held at least half through, swung or
/// straight, as it goes and before the note itself; round the pattern it
/// stops at its own step.
#[test]
fn perform_record_button_a_held_key_tells_the_steps_it_passes() {
    for swing in [0.0, 0.6] {
        let mut engine = listening(swing, "", "1,\"out\"");
        engine.play();
        // Past half of step 7, not half of step 12.
        play(&mut engine, 0.0, 4 * STEP, 7 * STEP + 5 * STEP / 6);
        play(&mut engine, 0.5, 9 * STEP, 12 * STEP + STEP / 3);
        play(&mut engine, 1.0, 14 * STEP, 40 * STEP);
        let early = reports(&mut engine, 6 * STEP + 5 * STEP / 6 + 2_000);
        let places = |found: &[Heard], pitch| -> Vec<_> {
            let of = found.iter().filter(|h| h.pitch == pitch);
            of.map(|h| (h.passed, h.count)).collect()
        };
        assert_eq!(places(&early, 0.0), [(true, 5), (true, 6)], "as it goes");
        let rest = reports(&mut engine, 42 * STEP);
        assert_eq!(places(&rest, 0.0), [(true, 7), (false, 4)]);
        assert_eq!(places(&rest, 0.5), [(true, 10), (true, 11), (false, 9)]);
        let round: Vec<_> = (15..30).map(|k| (true, k)).collect();
        assert_eq!(places(&rest, 1.0)[..15], round, "up to its own step");
        assert_eq!(places(&rest, 1.0)[15..], [(false, 14)]);
        let step = rest.iter().find(|h| h.count == 17).expect("passed");
        assert_eq!((step.pattern, step.step), (0, 1));
    }
}

/// While the song stands notes come by their time alone, in sixteenths at
/// the tempo they were played; one held while it starts stays such a note.
/// A new ear bears a new number.
#[test]
fn perform_capture_notes_played_while_the_song_stands_keep_their_time() {
    let mut engine = listening(0.0, "", "1,\"out\"");
    play(&mut engine, 0.0, 1_000, 1_000 + STEP);
    play(&mut engine, 0.5, 1_000 + 5 * STEP / 2, 1_000 + 3 * STEP);
    let from = 1_000 + 4 * STEP;
    play(&mut engine, 1.0, from, from + 4 * STEP);
    let mut heard = until(&mut engine, from + STEP);
    engine.play();
    heard.extend(until(&mut engine, from + 5 * STEP));
    assert!(heard.iter().all(|n| n.free && !n.made && n.velocity == 0.8));
    let at = |n: &Heard| f64::from(n.count) + f64::from(n.time);
    let notes: Vec<_> = heard
        .iter()
        .map(|n| [at(n) - at(&heard[0]), n.length.into()].map(|x| (x * 1e3).round() / 1e3))
        .collect();
    assert_eq!(notes, [[0.0, 1.0], [2.5, 0.5], [4.0, 4.0]]);
    engine.hear(Some((SYNTH, SEQ)));
    let mut out = HeardNotes::default();
    engine.heard(&mut out);
    assert_eq!(out.ear, 2);
}

/// Repeats made while the song stands belong to no step, and those that go
/// on once it plays to theirs; a repeat on another instrument is not heard.
#[test]
fn pattern_a3_repeats_made_while_the_song_stands_take_no_step() {
    let mut engine = listening(0.0, "", "1,\"out\"");
    assert!(engine.set_repeat(SYNTH, (PPQ / 4.0) as f32, Pattern::Repeat));
    play(&mut engine, 0.0, 100, 9 * STEP);
    let still = until(&mut engine, 4 * STEP);
    let made: Vec<_> = still.iter().filter(|n| n.made).collect();
    assert!(!made.is_empty(), "{still:?}");
    assert!(still.iter().all(|n| n.free), "{still:?}");
    engine.play();
    let on = until(&mut engine, 12 * STEP);
    let placed: Vec<_> = on.iter().filter(|n| !n.free).collect();
    assert!(!placed.is_empty(), "{on:?}");
    assert!(placed.iter().all(|n| n.made && n.time == 0.0), "{placed:?}");

    let mut engine = listening(0.0, r#",{"slot":2,"type":"confu.synth"}"#, "1,\"out\"");
    assert!(engine.set_repeat(2, (PPQ / 4.0) as f32, Pattern::Repeat));
    engine.play();
    let on = EventKind::NoteOn {
        id: NoteId::live(0.5),
        pitch: 0.5,
        velocity: 0.8,
    };
    assert!(engine.live(2, 100, on));
    assert!(until(&mut engine, 4 * STEP).is_empty());
}
