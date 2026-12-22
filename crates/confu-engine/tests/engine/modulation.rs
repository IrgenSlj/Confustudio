//! Modulation on the engine's clock.

use confu_engine::modulation::Live;
use confu_engine::{Engine, Patch};

#[test]
fn a_note_between_evaluations_retriggers_from_its_own_tick() {
    // At 187.5 BPM a frame is 1/16 tick. The seek puts step 4 (tick 960) at
    // frame 13, between the evaluations at frames 0 and 32. The period does
    // not divide 960, so a phase counted from anywhere else differs.
    let patch = Patch::from_json(
        r#"{"tempo": 187.5, "modules": [
            {"slot": 0, "type": "confu.seq", "data": [[4, 0, 1, 1, 0, 0.5]]},
            {"slot": 1, "type": "confu.osc", "params": {"level": 0.5},
             "modulation": [{"param": "level", "lfos": [{"period": 100, "depth": 0.5,
                "retrigger": "note", "shape": [[0, -1, 0], [0.5, 1, 0]]}]}]}],
        "cables": [{"from": [0, "events"], "to": [1, "events"]}],
        "output": [1, "out"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    engine.seek(960.0 - 13.0 / 16.0);
    engine.play();
    let (mut l, mut r) = ([0.0; 64], [0.0; 64]);
    engine.process(&mut l, &mut r);
    let mut out = [[0.0; 2]; 1];
    assert_eq!(engine.modulated(1, &mut out), 1);
    let spec = patch.modules[1].modulation[0].clone();
    let param = spec.param;
    let mut live = Live::new(spec);
    live.evaluate(960.0 + 19.0 / 16.0, 960.0, 0.0, None);
    let expected = live.apply(engine.descriptor(1).unwrap(), 0.5, false);
    assert_eq!(out[0], [param as f32, expected]);
}
