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
