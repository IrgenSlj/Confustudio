//! Modulation on the engine's clock.

use confu_engine::{Engine, Patch};
use confu_sdk::curve::{Point, cycle_at, wrap};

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

/// The level half a wave of `shape` leaves the oscillator at, `ticks` after
/// the wave started a quarter in, `period` ticks a cycle.
fn waved(shape: &[[f32; 3]], ticks: f64, period: f64) -> f32 {
    let point = |&[at, value, tension]: &[f32; 3]| Point {
        at: at.into(),
        value,
        tension,
    };
    let shape: Vec<Point> = shape.iter().map(point).collect();
    let output = cycle_at(&shape, wrap(ticks / period + 0.25, 1.0));
    let osc = confu_modules::REGISTRY.iter().find(|d| d.id == "confu.osc");
    let level = osc
        .unwrap()
        .params
        .iter()
        .find(|p| p.id == "level")
        .unwrap();
    level.from_normalized((level.to_normalized(0.5) + 0.5 * output).clamp(0.0, 1.0))
}

#[test]
fn pattern_a5_an_lfo_starts_with_the_song_a_bar_or_a_note_at_any_block_size() {
    // A period that divides neither the bar nor the steps between notes.
    let shape = [[0.0, -1.0, 0.0], [0.5, 1.0, 0.5], [0.75, 0.25, -0.25]];
    // The last evaluation is at tick 5998, in a bar of 2880 ticks from 5760;
    // the last note was the second loop's step 4.
    for (restart, from) in [(0, 0.0), (1, 5_760.0), (2, 4_800.0)] {
        let data: Vec<String> = shape.iter().flatten().map(f32::to_string).collect();
        let lfo = format!(
            r#", {{"slot": 2, "type": "confu.lfo", "params": {{"rate": 5.5, "phase": 0.25,
                "restart": {restart}}}, "data": [[0, {}]]}}"#,
            data.join(", ")
        );
        let patch = patch(FROM_LFO, &lfo, NOTES).unwrap();
        let mut engine = start(&patch);
        let whole = render(&mut engine, 96_000, 512);
        assert!((level(&engine) - waved(&shape, 5_998.0 - from, 1_320.0)).abs() < 1e-6);
        for block in [1, 31, 128] {
            let other = render(&mut start(&patch), 96_000, block);
            assert!(whole == other, "restart {restart} in blocks of {block}");
        }
    }
}

#[test]
fn a_note_between_evaluations_retriggers_from_its_own_tick() {
    // The seek puts step 4 (tick 960) at frame 13, between the evaluations
    // at frames 0 and 32. The period does not divide 960, so a phase counted
    // from anywhere else differs.
    let lfo = lfo(r#""rate": 0.4375, "phase": 0.25, "restart": 2"#);
    let patch = patch(FROM_LFO, &lfo, NOTES).unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    engine.seek(960.0 - 13.0 / 16.0);
    engine.play();
    render(&mut engine, 64, 64);
    let triangle = [[0.0, 0.0, 0.0], [0.25, 1.0, 0.0], [0.75, -1.0, 0.0]];
    let expected = waved(&triangle, 19.0 / 16.0, 105.0);
    assert!((level(&engine) - expected).abs() < 1e-6);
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
    // Control feeds a control input, and a sound does not.
    let decks =
        lfo("") + r#", {"slot": 3, "type": "confu.deck"}, {"slot": 4, "type": "confu.deck"}"#;
    let cable = |from: &str| format!(r#", {{"from": [3, "{from}"], "to": [4, "beat"]}}"#);
    assert!(patch("", &decks, &cable("beat")).is_ok());
    assert!(refused("", &decks, &cable("l")).contains("carries no sound"));
    // Nor a slot that is not there.
    assert!(refused(FROM_LFO, "", "").contains("no module in slot 2"));
    // A chain is no loop.
    let last = r#", {"slot": 3, "type": "confu.lfo"}"#;
    assert!(patch(FROM_LFO, &(moved(2, 3) + last), NOTES).is_ok());
}

/// A synth asleep, a lane, a wave and a step lock: a push adds to each and
/// letting go leaves the sound as if it never was.
#[test]
fn perform_stick_routes_a_push_adds_to_a_param_and_leaves_its_exact_value() {
    let level_of = |engine: &mut Engine| {
        render(engine, 64, 64);
        level(engine)
    };
    let osc = confu_modules::REGISTRY.iter().find(|d| d.id == "confu.osc");
    let osc = osc.unwrap();
    let k = osc.param_index("level").unwrap();
    let moved = |from: f32, by: f32| {
        let p = &osc.params[k];
        p.clamp(p.from_normalized((p.to_normalized(from) + by).clamp(0.0, 1.0)))
    };
    // A wave that stands still, half up.
    let still = r#", {"slot": 2, "type": "confu.lfo", "data": [[0, 0, 0.5, 0]]}"#;
    let patch = patch(FROM_LFO, still, "").unwrap();
    let mut engine = start(&patch);
    let rest = level_of(&mut engine);
    assert_eq!(rest, moved(0.5, 0.25));
    assert!(engine.push_param(1, k, -0.5));
    assert!((level_of(&mut engine) - moved(0.5, -0.25)).abs() < 1e-6);
    // Through a live edit the hand is still on it.
    engine.replace(&patch, &[(0, 0), (1, 1), (2, 2)]);
    assert!((level_of(&mut engine) - moved(0.5, -0.25)).abs() < 1e-6);
    assert!(engine.push_param(1, k, 0.0));
    assert_eq!(level_of(&mut engine), rest);
    assert!(
        !engine.push_param(1, osc.params.len(), 0.5),
        "no such param"
    );
    assert!(!engine.push_param(9, 0, 0.5), "no such slot");
}

#[test]
fn perform_stick_routes_a_push_on_a_plain_param_sounds_as_its_value_would() {
    sounds_as_its_value(&patch("", "", "").unwrap());
    // Beside a param that is modulated too.
    sounds_as_its_value(&patch(FROM_LFO, &lfo(""), "").unwrap());
}

fn sounds_as_its_value(patch: &Patch) {
    let osc = patch.modules[1].descriptor;
    let k = osc.param_index("freq").unwrap();
    let p = &osc.params[k];
    let play = |set: &dyn Fn(&mut Engine), rest: &dyn Fn(&mut Engine)| {
        let mut engine = start(patch);
        set(&mut engine);
        let mut out = render(&mut engine, 24_000, 128);
        rest(&mut engine);
        out.extend(render(&mut engine, 24_000, 128));
        out
    };
    let to = p.from_normalized(p.to_normalized(p.default) + 0.25);
    let set = play(&|e| assert!(e.set_param(1, k, to)), &|e| {
        assert!(e.set_param(1, k, p.default))
    });
    let pushed = play(&|e| assert!(e.push_param(1, k, 0.25)), &|e| {
        assert!(e.push_param(1, k, 0.0))
    });
    assert!(set == pushed);
    assert!(set != play(&|_| {}, &|_| {}));
}

/// A hand that holds a param wins over the host's value, a step's lock and a
/// lane; a modulator still moves it, and letting go brings back what the
/// host set last.
#[test]
fn perform_scene_locks_beat_step_locks_a_held_param_wins_until_let_go() {
    let osc = confu_modules::REGISTRY.iter().find(|d| d.id == "confu.osc");
    let k = osc.unwrap().param_index("level").unwrap();
    let own = |engine: &Engine| engine.params(1).unwrap()[k];
    let mut engine = start(&patch("", "", "").unwrap());
    let rest = own(&engine);
    assert!(engine.hold_param(1, k, Some(0.25)));
    assert!(engine.hold_param(1, k, Some(0.75)));
    assert_eq!(own(&engine), 0.75);
    // The host's value goes beneath the hand.
    assert!(engine.set_param(1, k, 0.125));
    render(&mut engine, 256, 64);
    assert_eq!(own(&engine), 0.75);
    assert!(engine.hold_param(1, k, None) && engine.hold_param(1, k, None));
    assert_eq!(own(&engine), 0.125);
    assert!(rest != 0.125);
    assert!(!engine.hold_param(1, k, Some(f32::NAN)), "no number");
    assert!(!engine.hold_param(1, 99, Some(0.5)), "no such param");
    assert!(!engine.hold_param(9, k, Some(0.5)), "no such slot");

    // Over a lane that keeps the level at a tenth, through a live edit.
    let lane = r#"{"param": "level", "seq": 0,
        "lanes": [{"pattern": 0, "points": [[0, 0.1, 0]]}]}"#;
    let patch = patch(lane, "", "").unwrap();
    let mut engine = start(&patch);
    render(&mut engine, 64, 64);
    let drawn = level(&engine);
    assert!(engine.hold_param(1, k, Some(0.75)));
    render(&mut engine, 64, 64);
    assert_eq!(level(&engine), 0.75);
    engine.replace(&patch, &[(0, 0), (1, 1)]);
    render(&mut engine, 64, 64);
    assert_eq!(level(&engine), 0.75);
    assert!(engine.hold_param(1, k, None));
    render(&mut engine, 64, 64);
    assert_eq!(level(&engine), drawn);
    assert!(drawn < 0.5);
}

/// The player's hand on a control keeps its lane waiting: the param plays
/// what the host sets and what else moves it, through a live edit too, and
/// taking the hand off brings the lane back where it is by then.
#[test]
fn automation_hand_on_a_control_keeps_its_lane_waiting() {
    let osc = confu_modules::REGISTRY.iter().find(|d| d.id == "confu.osc");
    let osc = osc.unwrap();
    let k = osc.param_index("level").unwrap();
    // A lane that climbs over the pattern's 1,920 ticks, under a wave that
    // stands still, a quarter up.
    let moved = |seq: &str| {
        format!(
            r#"{{"param": "level"{seq},
                "sources": [{{"from": [2, "out"], "amount": 0.5}}]}}"#
        )
    };
    let lane = r#", "seq": 0, "lanes": [{"pattern": 0,
        "points": [[0, 0.1, 0], [1920, 0.4, 0]]}]"#;
    let still = r#", {"slot": 2, "type": "confu.lfo", "data": [[0, 0, 0.25, 0]]}"#;
    let drawn = patch(&moved(lane), still, "").unwrap();
    let plain = patch(&moved(""), still, "").unwrap();
    let mut engine = start(&drawn);
    let mut reference = start(&drawn);
    let mut knob = start(&plain);
    let mut all = |engine: &mut Engine, hand: bool| {
        for e in [&mut *engine, &mut reference, &mut knob] {
            render(e, 6_400, 128);
        }
        let by = if hand { &knob } else { &reference };
        assert_eq!(level(engine), level(by));
        (level(&reference), level(&knob))
    };
    let (lane, own) = all(&mut engine, false);
    assert_ne!(lane, own);
    // The hand: what the knob says, the wave still on top.
    assert!(engine.hand_param(1, k, true));
    all(&mut engine, true);
    // It stays with the module through a live edit.
    engine.replace(&drawn, &[(0, 0), (1, 1), (2, 2)]);
    all(&mut engine, true);
    // Off again, the lane is where it would have been.
    assert!(engine.hand_param(1, k, false));
    let (later, own) = all(&mut engine, false);
    assert!(later > lane, "the lane went on beneath the hand");
    assert!(!engine.hand_param(1, osc.params.len(), true), "no param");
    assert!(!engine.hand_param(9, 0, true), "no slot");
    // A step's lock plays over the hand too, and leaves it on: step 1 locks
    // the level till step 4 plays.
    let mut both = [start(&drawn), start(&drawn)];
    for e in &mut both {
        let step = [0.0, 1.0, 1.0, 0.0, 0.5, 0.0, 1.0, k as f32, 0.25];
        assert!(e.write_data(0, 1, &step));
    }
    assert!(both[0].hand_param(1, k, true));
    let mut levels = |frames| {
        let [handed, plain] = &mut both;
        [handed, plain].map(|e| {
            render(e, frames, 128);
            level(e)
        })
    };
    let [handed, plain] = levels(6_400);
    assert_eq!(handed, plain, "the lock");
    let [handed, plain] = levels(12_800);
    assert_eq!(handed, own);
    assert_ne!(plain, own);
}

#[test]
fn automation_points_hold_or_let_go_between_the_lines() {
    let bare = patch("", "", "").unwrap();
    let patch = |points: &str| {
        let lane = format!(
            r#"{{"param": "level", "seq": 0,
                "lanes": [{{"pattern": 0, "points": [{points}]}}]}}"#
        );
        patch(&lane, "", "").unwrap()
    };
    let osc = confu_modules::REGISTRY.iter().find(|d| d.id == "confu.osc");
    let params = osc.unwrap().params;
    let of = params.iter().find(|p| p.id == "level").unwrap();
    // Nothing till step 1, a hold to step 2, a line to step 3, then nothing.
    // A step is 240 ticks of 16 frames.
    let song = patch("[0, 0, 3], [1, 0.25, 2], [2, 0.75, 0], [3, 0, 3]");
    let mut engine = start(&song);
    let mut at = 0;
    for (step, expected) in [
        (0.5, None),
        (1.5, Some(0.25)),
        (1.99, Some(0.25)),
        // A line toward a point that lets go has nowhere to go: it holds.
        (2.5, Some(0.75)),
        (3.5, None),
        (7.0, None),
    ] {
        let to = (step * 3_840.0) as usize;
        render(&mut engine, to - at, 128);
        at = to;
        let expected = expected.map_or(0.5, |travel| of.from_normalized(travel));
        assert_eq!(level(&engine), expected, "at step {step}");
    }
    let whole = render(&mut start(&song), 48_000, 512);
    for block in [1, 31, 128] {
        let other = render(&mut start(&song), 48_000, block);
        assert!(whole == other, "blocks of {block}");
    }
    // The knob's own value, bit for bit, where nothing is drawn at all.
    let none = render(&mut start(&patch("[0, 0, 3]")), 48_000, 128);
    assert!(none == render(&mut start(&bare), 48_000, 128));
}
