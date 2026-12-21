//! Routing through the engine's graph.

use confu_engine::{Engine, Patch};

#[test]
fn a_note_on_a_back_edge_reaches_a_block_shorter_than_its_offset() {
    // The drums run before the sequencer (a cycle, in slot order), so they
    // hear its notes a block late, at the same offset or the block's last
    // frame. At 187.5 BPM a frame is 1/16 tick: step 1 is frame 3840.
    let patch = Patch::from_json(
        r#"{"tempo": 187.5, "modules": [
            {"slot": 0, "type": "confu.drums", "params": {"drive": 0}},
            {"slot": 1, "type": "confu.seq", "data": [[1, 0, 1, 1, 0, 0.5]]}],
        "cables": [{"from": [1, "events"], "to": [0, "events"]},
                   {"from": [0, "events"], "to": [1, "events"]}],
        "output": [0, "out"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    engine.play();
    let mut out = vec![0.0; 3_830 + 100 + 4_800];
    let mut right = out.clone();
    // The step lands at offset 10 of a 100-frame block; the next is 1 frame.
    let mut at = 0;
    for n in [3_830, 100, 1, 4_799] {
        engine.process(&mut out[at..at + n], &mut right[at..at + n]);
        at += n;
    }
    assert!(out[..3_930].iter().all(|&x| x == 0.0), "early");
    assert!(
        out[3_930..].iter().any(|x| x.abs() > 0.01),
        "the kick was lost"
    );
}
