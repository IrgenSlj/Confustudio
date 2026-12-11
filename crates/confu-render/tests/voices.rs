//! B7: every polyphonic instrument takes a burst of notes far past its
//! voices without touching the heap, and reports its voices.

mod support;

use confu_engine::{Engine, Patch};
use confu_sdk::ModuleFactory;
use support::heap_calls_in;

const BLOCK: usize = 128;

#[test]
fn pattern_b7_a_64_note_burst_allocates_nothing() {
    let mut polyphonic = 0;
    for d in confu_modules::MODULES.descriptors() {
        let ports: Vec<String> = d.outputs.iter().map(|p| format!("{:?}", p.id)).collect();
        let Ok(patch) = Patch::from_json(
            &format!(
                r#"{{"modules": [{{"slot": 0, "type": "{}"}}], "output": [0, {}]}}"#,
                d.id,
                ports.join(", ")
            ),
            &confu_modules::MODULES,
        ) else {
            continue;
        };
        let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, BLOCK, &patch);
        let (idle, capacity) = engine.voices(0);
        if capacity < 2 {
            continue;
        }
        polyphonic += 1;
        assert_eq!(idle, 0, "{}", d.id);
        let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
        engine.process(&mut l, &mut r);
        let calls = heap_calls_in(|| {
            for k in 0..64 {
                assert!(engine.note(0, true, (k as f32 - 32.0) / 24.0, 1.0));
            }
            for _ in 0..8 {
                engine.process(&mut l, &mut r);
            }
        });
        assert_eq!(calls, 0, "{} touched the heap", d.id);
        assert_eq!(engine.voices(0), (capacity, capacity), "{}", d.id);
        assert!(l.iter().chain(&r).all(|x| x.is_finite()), "{}", d.id);
    }
    assert!(polyphonic >= 3, "the synth, the poly and the piano");
}
