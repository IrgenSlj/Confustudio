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
    live.evaluate(960.0 + 19.0 / 16.0, 960.0, 0.0, None, |_| 0.0);
    let expected = live.apply(engine.descriptor(1).unwrap(), 0.5, false);
    assert_eq!(out[0], [param as f32, expected]);
}

/// A sequencer into an oscillator whose level `modulation` moves, with the
/// `extra` modules and cables beside them, at 187.5 BPM: 16 frames a tick.
fn patch(modulation: &str, extra: &str, cables: &str) -> Result<Patch, String> {
    Patch::from_json(
        &format!(
            r#"{{"tempo": 187.5, "meter": [[1, 3, 4]], "modules": [
                {{"slot": 0, "type": "confu.seq",
                  "data": [[1, 0, 1, 1, 0, 0.5], [4, 0, 1, 1, 0, 0.5]]}},
                {{"slot": 1, "type": "confu.osc", "params": {{"level": 0.5}},
                  "modulation": [{modulation}]}}{extra}],
            "cables": [{{"from": [0, "events"], "to": [1, "events"]}}{cables}],
            "output": [1, "out"]}}"#
        ),
        &confu_modules::MODULES,
    )
}

const FROM_LFO: &str = r#"{"param": "level", "sources": [{"from": [2, "out"], "amount": 0.5}]}"#;
const NOTES: &str = r#", {"from": [0, "events"], "to": [2, "events"]},
    {"from": [1, "notes"], "to": [2, "notes"]}"#;

fn lfo(params: &str) -> String {
    format!(r#", {{"slot": 2, "type": "confu.lfo", "params": {{{params}}}}}"#)
}

fn start(patch: &Patch) -> Engine {
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 512, patch);
    engine.play();
    engine
}

/// `frames` more of `engine`, `block` at a time.
fn render(engine: &mut Engine, frames: usize, block: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    for (l, r) in out.chunks_mut(block).zip(right.chunks_mut(block)) {
        engine.process(l, r);
    }
    out
}

/// The level the oscillator last saw.
fn level(engine: &Engine) -> f32 {
    let mut out = [[0.0; 2]; 1];
    assert_eq!(engine.modulated(1, &mut out), 1);
    out[0][1]
}

#[test]
fn pattern_a5_an_lfo_beside_a_module_moves_it_as_one_inside_did() {
    // A period that divides neither the bar nor the steps between notes.
    let shape = "[0, -1, 0], [0.5, 1, 0.5], [0.75, 0.25, -0.25]";
    for restart in [0, 1, 2] {
        let name = ["free", "bar", "note"][restart];
        let inside = patch(
            &format!(
                r#"{{"param": "level", "lfos": [{{"period": 1320, "depth": 0.5, "phase": 0.25,
                    "retrigger": "{name}", "shape": [{shape}]}}]}}"#
            ),
            "",
            "",
        );
        let beside = patch(
            FROM_LFO,
            &format!(
                r#", {{"slot": 2, "type": "confu.lfo", "params": {{"rate": 5.5, "phase": 0.25,
                    "restart": {restart}}},
                    "data": [[0, 0, -1, 0, 0.5, 1, 0.5, 0.75, 0.25, -0.25]]}}"#
            ),
            NOTES,
        );
        let old = render(&mut start(&inside.unwrap()), 96_000, 128);
        assert!(old.iter().any(|&x| x != 0.0));
        let beside = beside.unwrap();
        for block in [1, 31, 128, 512] {
            let new = render(&mut start(&beside), 96_000, block);
            assert!(old == new, "{name} in blocks of {block}");
        }
    }
}

#[test]
fn pattern_a5_a_chain_of_modulators_renders_the_same_at_any_block_size() {
    // One wave sweeps the speed of another, which moves the level.
    let extra = r#",
        {"slot": 2, "type": "confu.lfo", "params": {"sync": 0, "hz": 7, "slew": 5},
         "modulation": [{"param": "hz", "sources": [{"from": [3, "out"], "amount": 0.4}]}]},
        {"slot": 3, "type": "confu.lfo", "params": {"rate": 3, "restart": 2, "fade": 4}}"#;
    let cables = r#", {"from": [0, "events"], "to": [3, "events"]}"#;
    let patch = patch(FROM_LFO, extra, cables).unwrap();
    let whole = render(&mut start(&patch), 48_000, 512);
    for block in [1, 33, 100, 128] {
        assert!(
            whole == render(&mut start(&patch), 48_000, block),
            "{block}"
        );
    }
}

#[test]
fn pattern_a5_without_its_modulation_a_param_is_exactly_its_own_again() {
    let with = patch(FROM_LFO, &lfo(r#""rate": 4"#), "").unwrap();
    let mut without = patch("", &lfo(r#""rate": 4"#), "").unwrap();
    without.carry = Some(vec![(0, 0), (1, 1), (2, 2)]);
    let mut engine = start(&with);
    render(&mut engine, 5_000, 128);
    assert_ne!(level(&engine), 0.5);
    engine.load(&without);
    render(&mut engine, 4_800, 128);
    assert_eq!(engine.modulated(1, &mut [[0.0; 2]; 1]), 0);
    // Settled, it plays what it would have played had nothing moved it.
    let mut plain = start(&patch("", "", "").unwrap());
    render(&mut plain, 9_800, 128);
    assert!(render(&mut engine, 4_800, 128) == render(&mut plain, 4_800, 128));
}

#[test]
fn pattern_a5_a_pad_restarts_the_wave_beside_its_instrument() {
    let beside = patch(FROM_LFO, &lfo(r#""rate": 7, "restart": 2"#), NOTES).unwrap();
    let mut engine = start(&beside);
    render(&mut engine, 9_600, 128);
    let before = level(&engine);
    assert!(engine.note(1, true, 0.0, 1.0));
    render(&mut engine, 1, 1);
    // The triangle starts at nothing.
    assert_ne!(before, 0.5);
    assert_eq!(level(&engine), 0.5);
}

#[test]
fn pattern_a5_a_patch_refuses_loops_and_ports_of_the_wrong_kind() {
    let refused =
        |modulation: &str, extra: &str, cables: &str| patch(modulation, extra, cables).unwrap_err();
    // Two waves that move each other, and one that moves itself.
    let moved = |slot: usize, by: usize| {
        format!(
            r#", {{"slot": {slot}, "type": "confu.lfo", "modulation": [{{"param": "hz",
                "sources": [{{"from": [{by}, "out"], "amount": 1}}]}}]}}"#
        )
    };
    let pair = moved(2, 3) + &moved(3, 2);
    assert!(refused("", &pair, "").contains("loop"));
    assert!(refused("", &moved(2, 2), "").contains("loop"));
    // A sound cannot move a param, nor a wave be heard.
    let sound = r#"{"param": "level", "sources": [{"from": [1, "out"], "amount": 1}]}"#;
    assert!(refused(sound, "", "").contains("no control output"));
    let heard = r#", {"from": [2, "out"], "to": [3, "l"]}"#;
    let limiter = lfo("") + r#", {"slot": 3, "type": "confu.limiter"}"#;
    assert!(refused("", &limiter, heard).contains("carries no sound"));
    // Nor a slot that is not there.
    assert!(refused(FROM_LFO, "", "").contains("no module in slot 2"));
    // A chain is no loop.
    let last = r#", {"slot": 3, "type": "confu.lfo"}"#;
    assert!(patch(FROM_LFO, &(moved(2, 3) + last), NOTES).is_ok());
}
