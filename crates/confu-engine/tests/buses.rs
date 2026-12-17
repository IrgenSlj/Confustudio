//! Program, cue and capture routing across graph installs.
use confu_engine::{Engine, Patch};
use confu_modules::MODULES;

const SET: &str = r#"{
    "modules": [
        {"slot": 0, "type": "confu.osc", "params": {"freq": 224}},
        {"slot": 1, "type": "confu.osc", "params": {"freq": 338}},
        {"slot": 2, "type": "confu.osc", "params": {"freq": 412}}
    ],
    "output": [0, "out"],
    "cue": [1, "out"],
    "record": [2, "out"]
}"#;

const FRAMES: usize = 273;
type Stereo = [[f32; FRAMES]; 2];

fn render(engine: &mut Engine) -> [Stereo; 3] {
    let mut buses = [[[0.0; FRAMES]; 2]; 3];
    let [[l, r], [cl, cr], [rl, rr]] = &mut buses;
    engine.process_buses([l, r], [cl, cr], [rl, rr]);
    buses
}

#[test]
fn sisters_stereo_routes_survive_preparation_and_share_one_frame_clock() {
    let patch = Patch::from_json(SET, &MODULES).unwrap();
    let data = patch.to_prepared(&MODULES).unwrap();
    let mut engine = Engine::new(&MODULES, 48_000.0, 128);
    engine.load_prepared(Patch::from_prepared(&data, &MODULES).unwrap());
    let buses = render(&mut engine);
    assert_eq!(engine.frame(), FRAMES as u64);
    assert_ne!(buses[0], buses[1]);
    assert_ne!(buses[0], buses[2]);

    for (actual, source) in buses
        .into_iter()
        .zip([patch.output, patch.cue, patch.record])
    {
        let mut solo = patch.clone();
        solo.output = source;
        let mut left = [0.0; FRAMES];
        let mut right = [0.0; FRAMES];
        Engine::with_patch(&MODULES, 48_000.0, 128, &solo).process(&mut left, &mut right);
        assert!(left.iter().any(|&value| value != 0.0));
        assert_eq!(actual, [left, right]);
    }
}

#[test]
fn sisters_live_cue_removal_does_not_interrupt_program() {
    let patch = Patch::from_json(SET, &MODULES).unwrap();
    let mut engine = Engine::with_patch(&MODULES, 48_000.0, 128, &patch);
    let mut reference = Engine::with_patch(&MODULES, 48_000.0, 128, &patch);
    assert_eq!(render(&mut engine), render(&mut reference));

    let mut changed = patch;
    changed.cue = None;
    changed.record = None;
    changed.carry = Some(vec![(0, 0), (1, 1), (2, 2)]);
    engine.load(&changed);
    let [program, cue, capture] = render(&mut engine);
    assert_eq!(program, render(&mut reference)[0]);
    assert_eq!(cue, [[0.0; FRAMES]; 2]);
    assert_eq!(capture, program);
    assert_eq!(engine.frame(), (2 * FRAMES) as u64);
}

#[test]
fn sisters_a_bus_cannot_name_an_absent_slot_or_port() {
    for patch in [
        SET.replace("[1, \"out\"]", "[8, \"out\"]"),
        SET.replace("[2, \"out\"]", "[2, \"missing\"]"),
    ] {
        assert!(Patch::from_json(&patch, &MODULES).is_err());
    }
}
