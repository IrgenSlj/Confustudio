//! The insert footswitch (`confu_engine::bypass`): bit-exact dry at rest, a
//! click-free crossfade, tails that ring out and then stop costing CPU, and
//! renders that are bit-identical at any host block size.

use confu_engine::{BypassMode, Engine, Patch};

const SR: f32 = 48_000.0;

fn insert(module: &str, params: &str, bypass: &str) -> Patch {
    let bypass = if bypass.is_empty() {
        String::new()
    } else {
        format!(r#", "bypass": "{bypass}""#)
    };
    Patch::from_json(&format!(
        r#"{{"modules": [
            {{"slot": 0, "type": "confu.osc", "params": {{"level": 0.5, "freq": 220}}}},
            {{"slot": 1, "type": "{module}", "params": {params}{bypass}}}
        ],
        "cables": [
            {{"from": [0, "out"], "to": [1, "l"]}},
            {{"from": [0, "out"], "to": [1, "r"]}}
        ],
        "output": [1, "l", "r"]}}"#
    ))
    .unwrap()
}

fn dry() -> Patch {
    Patch::from_json(
        r#"{"modules": [{"slot": 0, "type": "confu.osc", "params": {"level": 0.5, "freq": 220}}],
        "output": [0, "out"]}"#,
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
    let reference = render(&mut Engine::with_patch(SR, 128, &dry()), 48_000, 128);
    for mode in ["cut", "trails"] {
        let mut e =
            Engine::with_patch(SR, 128, &insert("confu.overdrive", r#"{"drive": 1}"#, mode));
        assert_eq!(render(&mut e, 48_000, 128), reference, "{mode}");
    }
}

#[test]
fn the_footswitch_crossfades_without_a_click_and_settles_on_the_dry_signal() {
    let patch = insert("confu.distortion", r#"{"dist": 1, "level": 0.5}"#, "");
    let mut e = Engine::with_patch(SR, 128, &patch);
    let steady = render(&mut e, 24_000, 128);
    assert!(e.set_bypass(1, BypassMode::Cut));
    let switch = render(&mut e, 4_800, 128);
    // No step larger than the louder of the two signals already makes.
    let mut d = Engine::with_patch(SR, 128, &dry());
    let dry_signal = render(&mut d, 28_800, 128);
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
fn trails_ring_out_then_the_slot_passes_through_exactly() {
    let patch = insert(
        "confu.delay",
        r#"{"time": 0.25, "feedback": 0.5, "mix": 0.5}"#,
        "",
    );
    let mut e = Engine::with_patch(SR, 128, &patch);
    render(&mut e, 48_000, 128);
    assert!(e.set_bypass(1, BypassMode::Trails));
    let after = render(&mut e, 48_000 * 8, 128);
    let mut d = Engine::with_patch(SR, 128, &dry());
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
        let mut engine = Engine::with_patch(SR, 128, &patch);
        render(&mut engine, 48_000, block);
        engine.set_bypass(1, BypassMode::Trails);
        render(&mut engine, 1_000, block);
        if cut {
            // The pedalboard changes the policy via a carried graph edit.
            let mut next = patch.clone();
            next.carry = Some(vec![(0, 0), (1, 1)]);
            next.modules[1].bypass = BypassMode::Cut;
            engine.load_prepared(Patch::from_prepared(&next.to_prepared().unwrap()).unwrap());
        }
        render(&mut engine, 2_400, block)
    };
    let dry = render(&mut Engine::with_patch(SR, 128, &dry()), 51_400, 128);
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
        let mut engine = Engine::with_patch(SR, 128, &patch);
        render(&mut engine, 48_000, block);
        engine.set_bypass(1, BypassMode::Cut);
        render(&mut engine, 240, block);
        if trails {
            engine.set_bypass(1, BypassMode::Trails);
        }
        render(&mut engine, 2_400, block)
    };
    let wet = render(&mut Engine::with_patch(SR, 128, &patch), 48_241, 128)[48_240];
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
        let mut e = Engine::with_patch(SR, 128, &patch);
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
fn only_effects_take_a_bypass() {
    let err = Patch::from_json(
        r#"{"modules": [{"slot": 0, "type": "confu.osc", "bypass": "cut"}], "output": [0, "out"]}"#,
    )
    .unwrap_err();
    assert!(err.contains("only effects"), "{err}");
}

/// Isolate the combing due to phase at the middle of a bypass crossfade.
/// Run with `cargo test --release -p confu-render --test bypass measure -- --ignored --nocapture`.
#[test]
#[ignore = "prints the steady-tone phase characterization"]
fn measure_oversampled_bypass_midpoint() {
    let tone = |mut patch: Patch, hz| {
        let source = &mut patch.modules[0];
        for (id, value) in [("freq", hz), ("level", 0.3), ("waveform", 3.0)] {
            source.params[source.descriptor.param_index(id).unwrap()] = value;
        }
        render(&mut Engine::with_patch(SR, 128, &patch), 28_800, 128)
    };
    let fundamental = |samples: &[f32], hz: f32, delay: f32| {
        let whole = delay.floor() as usize;
        let fraction = f64::from(delay.fract());
        let mut re = 0.0;
        let mut im = 0.0;
        // The last 4,800 samples contain whole cycles at the frequencies
        // below, keeping the harmonics out of the fundamental estimate.
        for i in 24_000..28_800 {
            let a = f64::from(samples[i - whole]);
            let b = f64::from(samples[i - whole - 1]);
            let sample = a + fraction * (b - a);
            let (sin, cos) =
                (std::f64::consts::TAU * f64::from(hz) * i as f64 / f64::from(SR)).sin_cos();
            re += sample * cos;
            im += sample * sin;
        }
        let level = re.hypot(im);
        assert!(level > 1e-6);
        (re / level, im / level)
    };
    for module in [
        "confu.overdrive",
        "confu.distortion",
        "confu.saturator",
        "confu.fuzz",
    ] {
        for hz in [120.0, 440.0, 660.0, 700.0, 1_000.0, 3_000.0, 8_000.0] {
            let dry = tone(dry(), hz);
            let wet = tone(insert(module, "{}", ""), hz);
            let wet = fundamental(&wet, hz, 0.0);
            let midpoint = |delay| {
                let d = fundamental(&dry, hz, delay);
                20.0 * (0.5 * (wet.0 + d.0).hypot(wet.1 + d.1)).log10()
            };
            println!(
                "{module:17} {hz:4.0} Hz  current {:6.2} dB  delayed {:6.2} dB",
                midpoint(0.0),
                midpoint(confu_dsp::oversample::LATENCY_4X)
            );
        }
    }
}
