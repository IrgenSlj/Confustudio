//! A track's fine tuning, on the instruments that play it.

use confu_engine::{Engine, Patch};

const MELODIC: [&str; 6] = [
    "confu.synth",
    "confu.mono",
    "confu.poly",
    "confu.acid",
    "confu.piano",
    "confu.strings",
];
/// 100 cents, in octaves.
const KEY: f32 = 100.0 / 1200.0;

/// The name of its first output.
fn port(module: &str) -> &'static str {
    (confu_sdk::ModuleFactory::descriptors(&confu_modules::MODULES).iter())
        .find(|d| d.id == module)
        .unwrap_or_else(|| panic!("no {module}"))
        .outputs[0]
        .id
}

fn engine(module: &str, fine: f32) -> Engine {
    let port = port(module);
    let json = format!(
        r#"{{"tempo":120,"modules":[{{"slot":0,"type":"{module}","fine":{fine}}}],"output":[0,"{port}"]}}"#
    );
    let patch = Patch::from_json(&json, &confu_modules::MODULES)
        .unwrap_or_else(|error| panic!("{module}: {error}"));
    Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch)
}

fn play(engine: &mut Engine, blocks: usize) -> Vec<f32> {
    let mut out = Vec::new();
    for _ in 0..blocks {
        let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
        engine.process(&mut l, &mut r);
        out.extend(l);
    }
    out
}

fn loud(sound: &[f32]) -> f32 {
    sound.iter().fold(0.0, |m, x| m.max(x.abs()))
}

#[test]
fn fine_tuning_moves_every_instruments_notes() {
    for module in MELODIC {
        let mut tuned = engine(module, 100.0);
        let mut by_hand = engine(module, 0.0);
        assert!(tuned.note(0, true, 0.0, 0.8));
        assert!(by_hand.note(0, true, KEY, 0.8));
        let (tuned, by_hand) = (play(&mut tuned, 100), play(&mut by_hand, 100));
        assert!(loud(&tuned) > 0.001, "{module} plays");
        assert!(tuned == by_hand, "{module}: 100 cents up");
    }
}

#[test]
fn a_note_held_while_the_tuning_turns_still_ends() {
    for module in MELODIC {
        // The same note, held and let go, with the knob at rest and turned.
        let ended = |turns: &[f32]| {
            let mut e = engine(module, 0.0);
            assert!(e.note(0, true, 0.0, 0.8));
            let mut out = play(&mut e, 40);
            for &cents in turns {
                assert!(e.set_fine(0, cents));
                out.extend(play(&mut e, 20 / turns.len()));
            }
            if turns.is_empty() {
                out.extend(play(&mut e, 20));
            }
            assert!(e.note(0, false, 0.0, 0.0));
            out.extend(play(&mut e, 100));
            out
        };
        assert!(ended(&[]) == ended(&[10.0, -30.0]), "{module}");
    }
}

#[test]
fn a_key_struck_again_after_a_turn_leaves_nothing_sounding() {
    // Two fingers on one key, the knob turned between them.
    let mut e = engine("confu.poly", 0.0);
    assert!(e.note(0, true, 0.0, 0.8));
    play(&mut e, 20);
    assert!(e.set_fine(0, 25.0));
    assert!(e.note(0, true, 0.0, 0.8));
    play(&mut e, 20);
    assert!(e.note(0, false, 0.0, 0.0));
    play(&mut e, 4_000);
    assert_eq!(loud(&play(&mut e, 20)), 0.0);
}

#[test]
fn only_an_instrument_takes_a_tuning_and_only_within_a_key() {
    let parse = |json: &str| Patch::from_json(json, &confu_modules::MODULES).map(|_| ());
    let refused = |module: &str, fine: &str| {
        parse(&format!(
            r#"{{"tempo":120,"modules":[{{"slot":0,"type":"{module}","fine":{fine}}}]}}"#
        ))
        .is_err()
    };
    assert!(refused("confu.eq", "5"));
    assert!(!refused("confu.poly", "-100"));
    assert!(refused("confu.poly", "100.5"));
    assert!(refused("confu.poly", "\"5\""));
    let mut e = engine("confu.poly", 0.0);
    assert!(!e.set_fine(1, 5.0), "an empty slot");
    assert!(!e.set_fine(0, f32::NAN));
}

/// Every key a little further off, but for one that plays nothing.
fn keys() -> [f32; 128] {
    let mut keys = core::array::from_fn(|key| (key as f32 - 60.0) / 1200.0);
    keys[62] = 1000.0;
    keys
}

#[test]
fn song_microtuning_moves_every_instruments_keys() {
    let at = |key: f32| (key - 60.0) / 12.0;
    for module in MELODIC {
        let mut tuned = engine(module, 0.0);
        assert!(tuned.write_data(0, confu_sdk::TUNING as usize, &keys()));
        let mut by_hand = engine(module, 0.0);
        assert!(tuned.note(0, true, at(67.0), 0.8));
        assert!(by_hand.note(0, true, at(67.0) + 7.0 / 1200.0, 0.8));
        let (a, b) = (play(&mut tuned, 100), play(&mut by_hand, 100));
        assert!(loud(&a) > 0.001, "{module} plays");
        assert!(a == b, "{module}: key 67 is 7 cents up");
        // Its release finds it, though the tuning is gone by then.
        assert!(tuned.write_data(0, confu_sdk::TUNING as usize, &[0.0, 0.0]));
        assert!(tuned.note(0, false, at(67.0), 0.0));
        assert!(by_hand.note(0, false, at(67.0) + 7.0 / 1200.0, 0.0));
        assert!(play(&mut tuned, 60) == play(&mut by_hand, 60), "{module}");
    }
}

#[test]
fn song_microtuning_leaves_a_key_without_a_note_silent() {
    for module in MELODIC {
        let mut e = engine(module, 0.0);
        assert!(e.write_data(0, confu_sdk::TUNING as usize, &keys()));
        e.note(0, true, 2.0 / 12.0, 0.8);
        assert_eq!(loud(&play(&mut e, 40)), 0.0, "{module}");
        e.note(0, false, 2.0 / 12.0, 0.0);
        e.note(0, true, 0.0, 0.8);
        assert!(loud(&play(&mut e, 40)) > 0.001, "{module}");
    }
}

#[test]
fn song_microtuning_comes_with_a_patch_and_only_for_an_instrument() {
    let keys: Vec<String> = keys().iter().map(f32::to_string).collect();
    let json = format!(
        r#"{{"tempo":120,"modules":[{{"slot":0,"type":"confu.poly","data":[[{},{}]]}}],"output":[0,"{}"]}}"#,
        confu_sdk::TUNING,
        keys.join(","),
        port("confu.poly")
    );
    let patch = Patch::from_json(&json, &confu_modules::MODULES).unwrap();
    let mut loaded = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    let mut written = engine("confu.poly", 0.0);
    let keys: Vec<f32> = keys.iter().map(|k| k.parse().unwrap()).collect();
    assert!(written.write_data(0, confu_sdk::TUNING as usize, &keys));
    for e in [&mut loaded, &mut written] {
        assert!(e.note(0, true, -1.0, 0.8));
    }
    assert!(play(&mut loaded, 40) == play(&mut written, 40));

    assert!(!written.write_data(0, confu_sdk::TUNING as usize, &[0.0; 129]));
    assert!(!written.write_data(0, confu_sdk::TUNING as usize, &[f32::NAN; 128]));
    assert!(!written.write_data(1, confu_sdk::TUNING as usize, &keys));
}
