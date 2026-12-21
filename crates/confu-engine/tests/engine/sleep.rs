//! Sleeping slots: idle work skipped, never heard.

use confu_engine::{Activity, Engine, Patch};

#[test]
fn a_param_change_wakes_a_sleeping_slot_to_hear_it() {
    // A silent oscillator into an overdrive, rendered with sleep on and off.
    let patch = Patch::from_json(
        r#"{"modules": [
            {"slot": 0, "type": "confu.osc", "params": {"freq": 220, "level": 0}},
            {"slot": 1, "type": "confu.overdrive"}],
        "cables": [{"from": [0, "out"], "to": [1, "l"]}, {"from": [0, "out"], "to": [1, "r"]}],
        "output": [1, "l", "r"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engines = [true, false].map(|sleeping| {
        let mut e = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
        e.set_sleeping(sleeping);
        e
    });
    let render = |engines: &mut [Engine; 2], blocks: usize| {
        for k in 0..blocks {
            let mut out = [[0.0_f32; 256]; 2];
            for (e, o) in engines.iter_mut().zip(&mut out) {
                let (l, r) = o.split_at_mut(128);
                e.process(l, r);
            }
            assert_eq!(
                out[0].map(f32::to_bits),
                out[1].map(f32::to_bits),
                "block {k}"
            );
        }
    };
    render(&mut engines, 100);
    assert_eq!(engines[0].activity(1), Some(Activity::Asleep));
    // Turned while asleep, then heard once the oscillator sounds.
    let d = engines[0].descriptor(1).unwrap();
    let drive = d.param_index("drive").unwrap();
    let level = engines[0]
        .descriptor(0)
        .unwrap()
        .param_index("level")
        .unwrap();
    for e in &mut engines {
        assert!(e.set_param(1, drive, d.params[drive].max));
    }
    render(&mut engines, 200);
    for e in &mut engines {
        assert!(e.set_param(0, level, 0.5));
    }
    render(&mut engines, 50);
}
