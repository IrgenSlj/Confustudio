//! The host's own input as a source in the graph.

use confu_engine::{Engine, Patch};
use confu_modules::MODULES;

/// The input on a channel at rest, which changes no sample.
const LIVE: &str = r#"{
    "modules": [{"slot": 0, "type": "confu.clubstrip"}],
    "output": [0, "l", "r"],
    "input": [0, "l", "r"]
}"#;

/// The same beside a voice that plays on its own, and without the input.
const BESIDE: &str = r#"{
    "modules": [
        {"slot": 0, "type": "confu.osc", "params": {"freq": 224}},
        {"slot": 1, "type": "confu.clubstrip"}
    ],
    "output": [0, "out"],
    "cue": [1, "l", "r"],
    "input": [1, "l", "r"],
    "carry": [[0, 0]]
}"#;
const ALONE: &str = r#"{
    "modules": [{"slot": 0, "type": "confu.osc", "params": {"freq": 224}}],
    "output": [0, "out"],
    "carry": [[0, 0]]
}"#;

fn patch(json: &str) -> Patch {
    Patch::from_json(json, &MODULES).unwrap()
}

/// What comes out, program and cue, while `side` comes in on the left and its
/// opposite on the right, `block` frames a call.
fn play(engine: &mut Engine, side: &[f32], block: usize) -> [Vec<f32>; 4] {
    let other: Vec<f32> = side.iter().map(|x| -x).collect();
    let mut out: [Vec<f32>; 4] = Default::default();
    for (l, r) in side.chunks(block).zip(other.chunks(block)) {
        let mut buses = [(); 4].map(|()| vec![0.0; l.len()]);
        let [pl, pr, cl, cr] = &mut buses;
        engine.process_live([l, r], [pl, pr], [cl, cr]);
        for (all, now) in out.iter_mut().zip(buses) {
            all.extend(now);
        }
    }
    out
}

/// A count, each sample its own number.
fn count(frames: usize) -> Vec<f32> {
    (1..=frames).map(|i| i as f32 / 65536.0).collect()
}

#[test]
fn what_comes_in_goes_out_sample_for_sample_at_any_block() {
    let side = count(4000);
    for block in [1, 97, 128, 1000] {
        let mut engine = Engine::with_patch(&MODULES, 48_000.0, 128, &patch(LIVE));
        let [l, r, ..] = play(&mut engine, &side, block);
        assert_eq!(l, side, "blocks of {block}");
        assert!(r.iter().zip(&side).all(|(r, x)| *r == -x));
        // And nothing stays when nothing comes.
        let (mut l, mut r) = ([1.0; 300], [1.0; 300]);
        engine.process(&mut l, &mut r);
        assert!(l.iter().chain(&r).all(|x| *x == 0.0));
    }
}

#[test]
fn an_input_that_joins_and_leaves_makes_no_step_and_changes_nothing_beside_it() {
    let mut alone = Engine::with_patch(&MODULES, 48_000.0, 128, &patch(ALONE));
    let mut engine = Engine::with_patch(&MODULES, 48_000.0, 128, &patch(ALONE));
    // As loud all along: whatever steps is the engine's doing.
    let steady = vec![0.5; 1280];
    let quiet = play(&mut alone, &steady, 128);
    assert_eq!(play(&mut engine, &steady, 128), quiet);

    engine.load(&patch(BESIDE));
    let with = play(&mut engine, &steady, 128);
    assert_eq!(with[..2], play(&mut alone, &steady, 128)[..2]);
    assert!(with[2][0].abs() < 0.01, "it begins at {}", with[2][0]);
    assert!(with[2].windows(2).all(|x| (x[1] - x[0]).abs() < 0.01));
    assert_eq!(with[2].last(), Some(&0.5));

    engine.load(&patch(ALONE));
    assert_eq!(
        play(&mut engine, &steady, 128)[..2],
        play(&mut alone, &steady, 128)[..2]
    );
}

#[test]
fn a_channel_that_loses_the_input_lets_it_fade() {
    let carry = |json: &str| json.replace("}],", "}], \"carry\": [[0, 0]],");
    let without = LIVE.replace(",\n    \"input\": [0, \"l\", \"r\"]", "");
    let steady = vec![0.5; 1280];
    let mut engine = Engine::with_patch(&MODULES, 48_000.0, 128, &patch(LIVE));
    play(&mut engine, &steady, 128);
    for (json, last) in [(without.as_str(), 0.0), (LIVE, 0.5)] {
        let before = engine_level(&mut engine);
        engine.load(&patch(&carry(json)));
        let out = play(&mut engine, &steady, 128);
        assert!((out[0][0] - before).abs() < 0.01, "a step to {}", out[0][0]);
        assert!(out[0].windows(2).all(|x| (x[1] - x[0]).abs() < 0.01));
        assert_eq!(out[0].last(), Some(&last));
    }
}

/// The level a steady input comes out at.
fn engine_level(engine: &mut Engine) -> f32 {
    play(engine, &[0.5; 128], 128)[0][127]
}

#[test]
fn the_input_survives_preparation_and_names_ports_that_exist() {
    let data = patch(BESIDE).to_prepared(&MODULES).unwrap();
    let read = Patch::from_prepared(&data, &MODULES).unwrap();
    let mut engine = Engine::new(&MODULES, 48_000.0, 128);
    engine.load_prepared(read);
    let side = count(512);
    assert_eq!(play(&mut engine, &side, 128)[2], side);

    for wrong in ["[3, \"l\", \"r\"]", "[0, \"send_l\"]", "[0]"] {
        let json = LIVE.replace(
            "\"input\": [0, \"l\", \"r\"]",
            &format!("\"input\": {wrong}"),
        );
        assert!(Patch::from_json(&json, &MODULES).is_err(), "{wrong}");
    }
    // One port hears the left side.
    let json = LIVE.replace("\"input\": [0, \"l\", \"r\"]", "\"input\": [0, \"l\"]");
    let mut engine = Engine::with_patch(&MODULES, 48_000.0, 128, &patch(&json));
    let [l, r, ..] = play(&mut engine, &side, 128);
    assert_eq!(l, side);
    assert!(r.iter().all(|x| *x == 0.0));
}
