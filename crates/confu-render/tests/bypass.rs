//! The insert footswitch (`confu_engine::bypass`): bit-exact dry at rest,
//! late by the pedal's own latency so switching never moves the timing, a
//! click-free crossfade, tails that ring out and then stop costing CPU, and
//! renders that are bit-identical at any host block size.

mod support;

use confu_dsp::oversample::LATENCY_4X;
use confu_engine::{BypassMode, Engine, Patch};

const SR: f32 = 48_000.0;

/// `x` late by `frames`: what a pedal with that latency passes when bypassed.
fn late(x: &[f32], frames: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames];
    out.extend_from_slice(&x[..x.len() - frames]);
    out
}

fn insert(module: &str, params: &str, bypass: &str) -> Patch {
    let bypass = if bypass.is_empty() {
        String::new()
    } else {
        format!(r#", "bypass": "{bypass}""#)
    };
    Patch::from_json(
        &format!(
            r#"{{"modules": [
            {{"slot": 0, "type": "confu.osc", "params": {{"level": 0.5, "freq": 220}}}},
            {{"slot": 1, "type": "{module}", "params": {params}{bypass}}}
        ],
        "cables": [
            {{"from": [0, "out"], "to": [1, "l"]}},
            {{"from": [0, "out"], "to": [1, "r"]}}
        ],
        "output": [1, "l", "r"]}}"#
        ),
        &confu_modules::MODULES,
    )
    .unwrap()
}

fn dry() -> Patch {
    Patch::from_json(
        r#"{"modules": [{"slot": 0, "type": "confu.osc", "params": {"level": 0.5, "freq": 220}}],
        "output": [0, "out"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap()
}

fn render(engine: &mut Engine, frames: usize, block: usize) -> Vec<f32> {
    let mut left = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    for (l, r) in left.chunks_mut(block).zip(right.chunks_mut(block)) {
        engine.process(l, r);
    }
    left
}

/// Largest step between neighbouring samples: a click shows as a jump.
fn max_step(x: &[f32]) -> f32 {
    x.windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn a_bypassed_insert_passes_the_dry_signal_bit_exactly() {
    let reference = render(
        &mut Engine::with_patch(&confu_modules::MODULES, SR, 128, &dry()),
        48_000,
        128,
    );
    for mode in ["cut", "trails"] {
        let mut e = Engine::with_patch(
            &confu_modules::MODULES,
            SR,
            128,
            &insert("confu.overdrive", r#"{"drive": 1}"#, mode),
        );
        assert_eq!(
            render(&mut e, 48_000, 128),
            late(&reference, LATENCY_4X),
            "{mode}"
        );
    }
}

#[test]
fn the_footswitch_crossfades_without_a_click_and_settles_on_the_dry_signal() {
    let patch = insert("confu.distortion", r#"{"dist": 1, "level": 0.5}"#, "");
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
    let steady = render(&mut e, 24_000, 128);
    assert!(e.set_bypass(1, BypassMode::Cut));
    let switch = render(&mut e, 4_800, 128);
    // No step larger than the louder of the two signals already makes.
    let mut d = Engine::with_patch(&confu_modules::MODULES, SR, 128, &dry());
    let dry_signal = late(&render(&mut d, 28_800, 128), LATENCY_4X);
    let limit = max_step(&steady).max(max_step(&dry_signal));
    assert!(
        max_step(&switch) <= limit * 1.01,
        "{} > {limit}",
        max_step(&switch)
    );
    // 10 ms later it is the dry signal, exactly.
    assert_eq!(switch[960..], dry_signal[24_960..28_800]);
}

#[test]
fn a_pedal_saved_bypassed_switches_on_as_one_bypassed_while_playing() {
    for (name, mode) in [("cut", BypassMode::Cut), ("trails", BypassMode::Trails)] {
        let params = r#"{"dist": 1, "level": 0.5}"#;
        let saved = insert("confu.distortion", params, name);
        let mut loaded = Engine::with_patch(&confu_modules::MODULES, SR, 128, &saved);
        let playing = insert("confu.distortion", params, "");
        let mut pressed = Engine::with_patch(&confu_modules::MODULES, SR, 128, &playing);
        assert!(pressed.set_bypass(1, mode));
        // Long enough for the pressed pedal to fade and its tail to stop.
        let (a, b) = (
            render(&mut loaded, 24_000, 128),
            render(&mut pressed, 24_000, 128),
        );
        assert_eq!(a[12_000..], b[12_000..], "{name}: both pass the dry signal");
        assert!(loaded.set_bypass(1, BypassMode::Active));
        assert!(pressed.set_bypass(1, BypassMode::Active));
        let (a, b) = (
            render(&mut loaded, 4_800, 128),
            render(&mut pressed, 4_800, 128),
        );
        assert_eq!(a, b, "{name}: both fade the effect in the same way");
    }
}

#[test]
fn trails_ring_out_then_the_slot_passes_through_exactly() {
    let patch = insert(
        "confu.delay",
        r#"{"time": 0.25, "feedback": 0.5, "mix": 0.5}"#,
        "",
    );
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
    render(&mut e, 48_000, 128);
    assert!(e.set_bypass(1, BypassMode::Trails));
    let after = render(&mut e, 48_000 * 8, 128);
    let mut d = Engine::with_patch(&confu_modules::MODULES, SR, 128, &dry());
    let dry_signal = render(&mut d, 48_000 * 9, 128);
    let dry_after = &dry_signal[48_000..];
    // The echoes keep sounding over the dry signal for a while…
    let tail: f32 = after[4_800..24_000]
        .iter()
        .zip(&dry_after[4_800..24_000])
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(tail > 0.01, "no tail: {tail}");
    // …and once they have died away the slot is the dry signal, exactly.
    assert_eq!(after[48_000 * 7..], dry_after[48_000 * 7..]);
}

#[test]
fn turning_trails_off_fades_a_running_tail_to_exact_dry() {
    let patch = insert(
        "confu.delay",
        r#"{"time":1,"feedback":0.5,"mix":1,"dry":0}"#,
        "",
    );
    let switch = |cut, block| {
        let mut engine = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
        render(&mut engine, 48_000, block);
        engine.set_bypass(1, BypassMode::Trails);
        render(&mut engine, 1_000, block);
        if cut {
            // The pedalboard changes the policy via a carried graph edit.
            let mut next = patch.clone();
            next.carry = Some(vec![(0, 0), (1, 1)]);
            next.modules[1].bypass = BypassMode::Cut;
            engine.load_prepared(
                Patch::from_prepared(
                    &next.to_prepared(&confu_modules::MODULES).unwrap(),
                    &confu_modules::MODULES,
                )
                .unwrap(),
            );
        }
        render(&mut engine, 2_400, block)
    };
    let dry = render(
        &mut Engine::with_patch(&confu_modules::MODULES, SR, 128, &dry()),
        51_400,
        128,
    );
    let dry = &dry[49_000..];
    let ringing = switch(false, 128);
    let cut = switch(true, 128);
    let wet = (ringing[0] - dry[0]).abs();
    assert!(wet > 0.01, "the test needs a ringing tail at the switch");
    assert!((cut[0] - ringing[0]).abs() < wet * 0.003);
    assert_eq!(&cut[480..], &dry[480..]);
    assert_eq!(cut, switch(true, 37));
}

#[test]
fn turning_trails_on_during_a_cut_fade_keeps_the_wet_gain_continuous() {
    let patch = insert(
        "confu.delay",
        r#"{"time":1,"feedback":0.5,"mix":1,"dry":0}"#,
        "",
    );
    let run = |trails, block| {
        let mut engine = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
        render(&mut engine, 48_000, block);
        engine.set_bypass(1, BypassMode::Cut);
        render(&mut engine, 240, block);
        if trails {
            engine.set_bypass(1, BypassMode::Trails);
        }
        render(&mut engine, 2_400, block)
    };
    let wet = render(
        &mut Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch),
        48_241,
        128,
    )[48_240];
    assert!(wet.abs() > 0.01);
    let continuing_cut = run(false, 128);
    let trails = run(true, 128);
    assert!((trails[0] - continuing_cut[0]).abs() < wet.abs() * 0.003);
    assert_eq!(trails, run(true, 37));
}

#[test]
fn footswitch_renders_are_bit_identical_at_any_block_size() {
    let patch = insert(
        "confu.delay",
        r#"{"time": 0.125, "feedback": 0.4, "mix": 0.5}"#,
        "",
    );
    let run = |block: usize| {
        let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
        let mut out = render(&mut e, 48_000, block);
        e.set_bypass(1, BypassMode::Trails);
        out.extend(render(&mut e, 48_000 * 3, block));
        e.set_bypass(1, BypassMode::Active);
        out.extend(render(&mut e, 24_000, block));
        e.set_bypass(1, BypassMode::Cut);
        out.extend(render(&mut e, 24_000, block));
        out
    };
    let reference = run(128);
    for block in [64, 100, 480] {
        assert!(run(block) == reference, "block {block}");
    }
}

#[test]
fn a_reset_ends_a_footswitch_fade_where_it_leads() {
    for (mode, settled) in [
        (BypassMode::Cut, "cut"),
        (BypassMode::Trails, "trails"),
        (BypassMode::Active, ""),
    ] {
        let from = if settled.is_empty() { "cut" } else { "" };
        let mut engine = Engine::with_patch(
            &confu_modules::MODULES,
            SR,
            128,
            &insert("confu.delay", "{}", from),
        );
        render(&mut engine, 4_800, 128);
        assert!(engine.set_bypass(1, mode));
        // Mid-fade: 128 of 480 frames.
        render(&mut engine, 128, 128);
        engine.reset();
        let mut fresh = Engine::with_patch(
            &confu_modules::MODULES,
            SR,
            128,
            &insert("confu.delay", "{}", settled),
        );
        let (a, b) = (
            render(&mut engine, 9_600, 128),
            render(&mut fresh, 9_600, 128),
        );
        assert!(
            a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()),
            "{mode:?}: a reset mid-fade renders as a load settled there"
        );
    }
}

#[test]
fn only_effects_take_a_bypass() {
    let err = Patch::from_json(
        r#"{"modules": [{"slot": 0, "type": "confu.osc", "bypass": "cut"}], "output": [0, "out"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap_err();
    assert!(err.contains("only effects"), "{err}");
}
