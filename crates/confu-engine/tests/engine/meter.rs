//! Bar lines in every signature (`project.time-signature`).

use confu_engine::protocol::{Encoder, apply};
use confu_engine::{Engine, Patch};
use confu_sdk::{Meter, PPQ, Signature};

/// Frames in an eighth at 120 BPM and 48 kHz.
const EIGHTH: usize = 12_000;

/// A patch in `meter` whose oscillator level follows an LFO that restarts
/// on the bar.
fn patch(meter: &str) -> Result<Patch, String> {
    Patch::from_json(
        &format!(
            r#"{{"tempo": 120, "meter": {meter}, "modules": [
            {{"slot": 0, "type": "confu.osc", "params": {{"level": 0.5}},
              "modulation": [{{"param": "level",
                "sources": [{{"from": [1, "out"], "amount": 0.5}}]}}]}},
            {{"slot": 1, "type": "confu.lfo", "params": {{"rate": 32, "restart": 1}},
              "data": [[0, 0, 1, 0, 0.99, -1, 0]]}}],
            "cables": [], "output": [0, "out"]}}"#
        ),
        &confu_modules::MODULES,
    )
}

fn engine(meter: &str) -> Engine {
    let patch = patch(meter).expect("a patch");
    Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch)
}

/// The eighths of the next `count` that a bar starts on, as the engine
/// reports them, checked against the level its bar LFO leaves.
fn lines(engine: &mut Engine, count: usize) -> Vec<usize> {
    let mut lines = Vec::new();
    let mut level = 0.0;
    for i in 0..count * EIGHTH / 32 {
        engine.process(&mut [0.0; 32], &mut [0.0; 32]);
        let mut shown = [[0.0; 2]; 1];
        engine.modulated(0, &mut shown);
        let line = engine.last_bar_offset(32);
        assert_eq!(
            line.is_some(),
            shown[0][1] > level,
            "block {i}: the LFO's bar"
        );
        level = shown[0][1];
        if let Some(offset) = line {
            assert_eq!((i * 32 + offset) % EIGHTH, 0);
            lines.push((i * 32 + offset) / EIGHTH);
        }
    }
    lines
}

#[test]
fn time_signature_rows_place_the_bars() {
    let mut engine = engine("[[2, 3, 4], [1, 7, 8]]");
    engine.play();
    assert_eq!(lines(&mut engine, 40), [0, 6, 12, 19, 25, 31, 38]);
}

#[test]
fn time_signature_changes_live_without_moving_the_playhead() {
    let mut engine = engine("[]");
    engine.play();
    assert_eq!(lines(&mut engine, 10), [0, 8]);
    let mut e = Encoder::default();
    e.meter(&Signature::new(5, 4).expect("5/4").into());
    apply(&mut engine, &e.bytes).expect("a record");
    assert_eq!(engine.position(), 5.0 * PPQ);
    // Bars of ten eighths from the song's start: the next is at twenty.
    let next: Vec<_> = lines(&mut engine, 25).iter().map(|n| n + 10).collect();
    assert_eq!(next, [10, 20, 30]);
}

#[test]
fn time_signature_counts_in_its_own_beats() {
    let mut engine = engine("[[1, 7, 8]]");
    engine.count_in(7);
    let mut frames = 0;
    while !engine.playing() {
        engine.process(&mut [0.0; 32], &mut [0.0; 32]);
        frames += 32;
    }
    assert_eq!(
        frames,
        7 * EIGHTH + 32,
        "seven eighths, then the first block"
    );
}

#[test]
fn time_signature_runs_are_checked_and_packed() {
    for bad in [
        "[[1, 3, 8]]",
        "[[0, 4, 4]]",
        "[[1, 4]]",
        "[[1, 4.5, 4]]",
        "4",
    ] {
        assert!(patch(bad).is_err(), "{bad}");
    }
    let written = patch("[[2, 3, 4], [1, 15, 8]]").expect("a patch");
    let runs = [(2, 3, 4), (1, 15, 8)];
    let runs = runs.map(|(bars, beats, unit)| (bars, Signature::new(beats, unit).expect("one")));
    assert_eq!(written.meter, Meter::new(runs));
    assert_eq!(patch("[]").expect("a patch").meter, Meter::default());
}
