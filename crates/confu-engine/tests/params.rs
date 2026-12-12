//! Param changes through the engine: immediate, scheduled and their mix.

use confu_engine::{Engine, Patch};

fn two_oscillators() -> Engine {
    let patch = Patch::from_json(
        r#"{"modules":[{"slot":0,"type":"confu.osc"},{"slot":1,"type":"confu.osc"}]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch)
}

#[test]
fn an_immediate_param_cancels_only_its_own_pending_changes() {
    let mut engine = two_oscillators();
    let d = engine.descriptor(0).unwrap();
    let (freq, level) = (
        d.param_index("freq").unwrap(),
        d.param_index("level").unwrap(),
    );
    engine.play();
    assert!(engine.schedule(0, freq, 110.0, 2.0));
    assert!(engine.schedule(0, level, 0.5, 2.0));
    assert!(engine.schedule(1, freq, 220.0, 2.0));
    assert!(engine.set_param(0, freq, 330.0));
    let (mut l, mut r) = ([0.0; 4096], [0.0; 4096]);
    engine.process(&mut l, &mut r);
    assert_eq!(engine.params(0).unwrap()[freq], 330.0);
    assert_eq!(engine.params(0).unwrap()[level], 0.5, "another param");
    assert_eq!(engine.params(1).unwrap()[freq], 220.0, "another slot");
}

#[test]
fn the_schedule_refuses_unknown_params_and_holds_a_fixed_number_of_changes() {
    let mut engine = two_oscillators();
    let count = engine.descriptor(0).unwrap().params.len();
    assert!(!engine.schedule(0, count, 1.0, 2.0));
    assert!(engine.schedule(0, count - 1, 1.0, 2.0));
    for k in 1..confu_engine::MAX_SCHEDULED {
        assert!(engine.schedule(0, 0, 100.0, 2.0 + k as f64), "change {k}");
    }
    assert!(!engine.schedule(0, 0, 100.0, 1.0e6), "full");
    assert!(engine.schedule(0, 0, 200.0, 3.0), "replacing needs no room");
}
