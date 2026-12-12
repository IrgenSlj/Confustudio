//! Note repeat as the host drives it.

use confu_engine::{Engine, Patch, repeat::Pattern};

#[test]
fn only_repeats_that_overflow_the_block_queue_count_as_dropped() {
    let patch = Patch::from_json(
        r#"{"tempo":120,"modules":[{"slot":0,"type":"confu.synth"}],"output":[0,"out"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    assert!(engine.set_repeat(0, (confu_sdk::PPQ / 4.0) as f32, Pattern::Repeat));
    engine.note(0, true, 0.0, 0.8);
    for _ in 0..400 {
        engine.process(&mut l, &mut r);
    }
    assert_eq!(engine.dropped_events(), 0);
    // Sixteen notes on a grid of half a tick: ten lines of 32 events in a
    // block of 128 frames, past the queue's 256.
    assert!(engine.set_repeat(0, 0.5, Pattern::Repeat));
    for k in 0..16 {
        engine.note(0, true, k as f32 / 12.0, 0.8);
    }
    for _ in 0..4 {
        engine.process(&mut l, &mut r);
    }
    assert!(engine.dropped_events() > 0);
}

#[test]
fn repeat_hits_are_logged_on_the_frames_they_sound() {
    // 120 BPM at 48 kHz: a 1/16 line every 6000 frames from frame 0, which
    // falls inside the 128-frame blocks, not on their edges.
    let patch = Patch::from_json(
        r#"{"tempo":120,"modules":[{"slot":0,"type":"confu.seq"},
            {"slot":1,"type":"confu.synth"}],"cables":[]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    assert!(engine.set_repeat(1, (confu_sdk::PPQ / 4.0) as f32, Pattern::Repeat));
    engine.play();
    engine.note(1, true, 0.0, 0.8);
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    while engine.frame() < 6_000 * 5 + 128 {
        engine.process(&mut l, &mut r);
    }
    let mut out = [confu_engine::RecordedHit::default(); 8];
    let n = engine.repeat_hits(1, 0, 0, &mut out);
    let frames: Vec<u64> = out[..n].iter().map(|h| h.hit.frame).collect();
    assert_eq!(frames, [6_000, 12_000, 18_000, 24_000, 30_000]);
}
