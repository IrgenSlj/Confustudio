//! Engine acceptance: sample-accurate timing at any block size, determinism,
//! cycles, and the final limiter's true-peak ceiling.

use confu_engine::{Engine, Patch};
use confu_render::render_engine;

const SR: f32 = 48_000.0;
const BEAT: &str = include_str!("../../../../examples/beat.json");

/// At 187.5 BPM one frame is exactly 1/16 tick, so positions are exact.
const EXACT_TEMPO: f64 = 187.5;

fn kick_patch(step: usize) -> Patch {
    Patch::from_json(
        &format!(
            r#"{{"tempo": {EXACT_TEMPO}, "modules": [
            {{"slot": 0, "type": "confu.seq", "data": [[{step}, 0, 1, 1, 0, 0.5]]}},
            {{"slot": 1, "type": "confu.drums", "params": {{"drive": 0, "kick_punch": 0}}}}
        ],
        "cables": [{{"from": [0, "events"], "to": [1, "events"]}}],
        "output": [1, "out"]}}"#
        ),
        &confu_modules::MODULES,
    )
    .unwrap()
}

/// Renders `frames`, handing the engine blocks of `host_block` frames.
fn render_sliced(engine: &mut Engine, frames: usize, host_block: usize) -> Vec<f32> {
    let mut left = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    for (l, r) in left
        .chunks_mut(host_block)
        .zip(right.chunks_mut(host_block))
    {
        engine.process(l, r);
    }
    left
}

fn onset(x: &[f32]) -> usize {
    x.iter()
        .position(|s| s.abs() > 1.0e-6)
        .expect("sound starts")
}

#[test]
fn a_note_scheduled_at_frame_n_starts_at_frame_n_for_any_block_size() {
    // Step 4 is tick 960. Seeking to 960 - n/16 puts it exactly n frames out.
    let start = |n: usize, max_block: usize, host_block: usize| {
        let mut e = Engine::with_patch(&confu_modules::MODULES, SR, max_block, &kick_patch(4));
        e.seek(960.0 - n as f64 / 16.0);
        e.play();
        onset(&render_sliced(&mut e, n + 2_000, host_block))
    };
    let latency = start(0, 128, 128);
    for n in [1, 2, 37, 127, 128, 129, 1_000, 4_801] {
        for (max_block, host_block) in [(128, 128), (128, 1), (64, 7), (128, 300), (1, 1)] {
            assert_eq!(
                start(n, max_block, host_block),
                n + latency,
                "n {n}, engine block {max_block}, host block {host_block}"
            );
        }
    }
}

fn beat(max_block: usize) -> Engine {
    let mut e = Engine::with_patch(
        &confu_modules::MODULES,
        SR,
        max_block,
        &Patch::from_json(BEAT, &confu_modules::MODULES).unwrap(),
    );
    e.play();
    e
}

#[test]
fn a_song_renders_bit_identically_at_any_block_size() {
    let frames = 4 * 48_000;
    let reference = render_sliced(&mut beat(128), frames, 128);
    for (max_block, host_block) in [(128, 37), (64, 128), (17, 1_000), (128, 1)] {
        let other = render_sliced(&mut beat(max_block), frames, host_block);
        let first_diff = reference
            .iter()
            .zip(&other)
            .position(|(a, b)| a.to_bits() != b.to_bits());
        assert_eq!(
            first_diff, None,
            "engine block {max_block}, host block {host_block}"
        );
    }
}

#[test]
fn seeds_make_probability_repeatable_and_distinct() {
    let render = |seed: f32| {
        let mut e = beat(128);
        assert!(e.set_param_by_id(2, "seed", seed)); // hats, with 80% steps
        render_engine(&mut e, 8 * 48_000).0
    };
    let a = render(3.0);
    assert_eq!(a, render(3.0), "same seed, same render");
    assert_ne!(a, render(4.0), "another seed rolls differently");
}

#[test]
fn stop_releases_everything_and_play_resumes_the_position() {
    let mut e = beat(128);
    render_engine(&mut e, 48_000);
    e.stop();
    let held = e.position();
    // Reverb and delay tails ring out, then silence.
    let (tail, _) = render_engine(&mut e, 10 * 48_000);
    assert!(tail[tail.len() - 4_800..].iter().all(|s| s.abs() < 1.0e-4));
    assert_eq!(e.position(), held, "the playhead holds while stopped");
    e.play();
    render_engine(&mut e, 4_800);
    assert!(e.position() > held);
}

#[test]
fn feedback_cycles_load_and_stay_finite() {
    // The delay's output returns to the mixer that feeds it: a cycle,
    // delayed by one block, with feedback well below unity.
    let patch = Patch::from_json(
        r#"{"modules": [
            {"slot": 0, "type": "confu.osc", "params": {"level": 0.2}},
            {"slot": 1, "type": "confu.mixer", "params": {"ch1_send_a": 0.5, "ch2_send_a": 0.5}},
            {"slot": 2, "type": "confu.delay", "params": {"feedback": 0.5}}
        ],
        "cables": [
            {"from": [0, "out"], "to": [1, "ch1"]},
            {"from": [1, "send_a"], "to": [2, "in"]},
            {"from": [2, "l"], "to": [1, "ch2"]}
        ],
        "output": [1, "l", "r"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
    assert_eq!(e.order().len(), 3);
    let (l, r) = render_engine(&mut e, 5 * 48_000);
    assert!(l.iter().chain(&r).all(|s| s.is_finite() && s.abs() < 4.0));
}

/// Offline peak estimate using windowed-sinc interpolation independent of
/// the limiter's half-band detector.
fn true_peak(x: &[f32]) -> f32 {
    const PHASES: usize = 8;
    const RADIUS: isize = 24;
    let padding = RADIUS as usize;
    let mut padded = vec![0.0; x.len() + 2 * padding];
    padded[padding..padding + x.len()].copy_from_slice(x);
    let mut peak = x.iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
    for phase in 1..PHASES {
        let fraction = phase as f64 / PHASES as f64;
        let weights: Vec<_> = (-RADIUS + 1..=RADIUS)
            .map(|offset| {
                let distance = offset as f64 - fraction;
                let angle = std::f64::consts::PI * distance;
                (angle.sin() / angle * (0.5 + 0.5 * (angle / RADIUS as f64).cos())) as f32
            })
            .collect();
        for window in padded.windows(weights.len()) {
            let value: f32 = window.iter().zip(&weights).map(|(s, w)| s * w).sum();
            peak = peak.max(value.abs());
        }
    }
    peak
}

#[test]
fn the_final_limiter_holds_the_true_peak_ceiling_after_punch() {
    // The master bus at +12 dB, then Punch crushing (which rounds past any
    // level), then the limiter: the last stage holds for everything above.
    let patch = Patch::from_json(
        r#"{"modules": [
            {"slot": 0, "type": "confu.osc", "params": {"freq": 11025, "level": 1.0, "waveform": 3}},
            {"slot": 1, "type": "confu.osc", "params": {"freq": 55, "level": 1.0, "waveform": 0}},
            {"slot": 2, "type": "confu.drums", "params": {"drive": 1, "level": 1}},
            {"slot": 3, "type": "confu.seq", "data": [[0,0,1,1,0,0.5],[2,0.0833,1,1,0,0.5],[3,0.1667,1,1,0,0.5]]},
            {"slot": 4, "type": "confu.master", "params": {"gain": 12}},
            {"slot": 5, "type": "confu.punch", "params": {"crush": 0.9}},
            {"slot": 6, "type": "confu.limiter", "params": {"ceiling": -1}}
        ],
        "cables": [
            {"from": [3, "events"], "to": [2, "events"]},
            {"from": [0, "out"], "to": [4, "l"]},
            {"from": [1, "out"], "to": [4, "r"]},
            {"from": [2, "out"], "to": [4, "l"]},
            {"from": [2, "out"], "to": [4, "r"]},
            {"from": [4, "l"], "to": [5, "l"]},
            {"from": [4, "r"], "to": [5, "r"]},
            {"from": [5, "l"], "to": [6, "l"]},
            {"from": [5, "r"], "to": [6, "r"]}
        ],
        "output": [6, "l", "r"]}"#, &confu_modules::MODULES)
    .unwrap();
    for rate in [44_100, 48_000, 96_000] {
        let mut engine = Engine::with_patch(&confu_modules::MODULES, rate as f32, 128, &patch);
        engine.play();
        let (left, right) = render_engine(&mut engine, 2 * rate);
        for (channel, samples) in [("left", &left), ("right", &right)] {
            let db = 20.0 * true_peak(samples).log10();
            println!("{rate} Hz {channel}: true peak {db:.2} dBTP");
            assert!(
                (-3.0..=-0.98).contains(&db),
                "{rate} Hz {channel}: {db:.2} dBTP outside the expected limiter range"
            );
        }
    }
}

#[test]
fn a_step_lock_changes_the_sound_on_its_exact_sample_for_any_block_size() {
    // A silent oscillator; step 4's trig locks its level (param 1) up.
    let patch = Patch::from_json(
        &format!(
            r#"{{"tempo": {EXACT_TEMPO}, "modules": [
            {{"slot": 0, "type": "confu.seq", "data": [[4, 0, 1, 1, 0, 0.5, 0, 1, 1, 0.8]]}},
            {{"slot": 1, "type": "confu.osc", "params": {{"level": 0}}}}
        ],
        "cables": [{{"from": [0, "events"], "to": [1, "events"]}}],
        "output": [1, "out"]}}"#
        ),
        &confu_modules::MODULES,
    )
    .unwrap();
    let start = |n: usize, max_block: usize, host_block: usize| {
        let mut e = Engine::with_patch(&confu_modules::MODULES, SR, max_block, &patch);
        e.seek(960.0 - n as f64 / 16.0);
        e.play();
        onset(&render_sliced(&mut e, n + 2_000, host_block))
    };
    // From n = 16 on the oscillator is already running (its first 16
    // samples are its band-limiting latency), so the onset is the lock.
    for n in [16, 17, 37, 127, 128, 129, 1_000] {
        for (max_block, host_block) in [(128, 128), (128, 1), (64, 7), (128, 300)] {
            assert_eq!(
                start(n, max_block, host_block),
                n,
                "n {n}, blocks {max_block}/{host_block}"
            );
        }
    }
}

#[test]
fn a_scheduled_param_change_lands_on_its_exact_sample_for_any_block_size() {
    // A silent oscillator whose level is scheduled up at tick 960.
    let patch = Patch::from_json(
        r#"{"tempo": 187.5, "modules": [{"slot": 0, "type": "confu.osc", "params": {"level": 0}}],
            "output": [0, "out"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let start = |n: usize, max_block: usize, host_block: usize| {
        let mut e = Engine::with_patch(&confu_modules::MODULES, SR, max_block, &patch);
        e.seek(960.0 - n as f64 / 16.0);
        e.play();
        assert!(e.schedule(0, 1, 0.8, 960.0));
        onset(&render_sliced(&mut e, n + 2_000, host_block))
    };
    for n in [16, 17, 37, 127, 128, 129, 1_000] {
        for (max_block, host_block) in [(128, 128), (128, 1), (64, 7), (128, 300)] {
            assert_eq!(
                start(n, max_block, host_block),
                n,
                "n {n}, blocks {max_block}/{host_block}"
            );
        }
    }
    // Stopped, or already past: applied at once. Unknown targets refused.
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
    assert!(e.schedule(0, 1, 0.8, 1.0e9));
    render_sliced(&mut e, 128, 128);
    assert_eq!(e.params(0).unwrap()[1], 0.8);
    assert!(!e.schedule(0, 99, 1.0, 0.0));
    assert!(!e.schedule(5, 0, 1.0, 0.0));
    assert!(!e.schedule(0, 1, 1.0, f64::NAN));
}

#[test]
fn immediate_params_supersede_pending_changes_and_latest_request_wins_at_a_tick() {
    let patch = Patch::from_json(
        include_str!("../../../../examples/beat.json"),
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    let mute = engine.descriptor(0).unwrap().param_index("mute").unwrap();
    engine.play();
    assert!(engine.schedule(0, mute, 1.0, 96.0));
    assert!(engine.set_param(0, mute, 0.0));
    let mut left = vec![0.0; 4096];
    let mut right = left.clone();
    engine.process(&mut left, &mut right);
    assert_eq!(engine.params(0).unwrap()[mute], 0.0);
    let tick = engine.position() + 96.0;
    for _ in 0..(confu_engine::MAX_SCHEDULED + 3) {
        assert!(engine.schedule(0, mute, 0.0, tick));
    }
    assert!(engine.schedule(0, mute, 1.0, tick));
    engine.process(&mut left, &mut right);
    assert_eq!(engine.params(0).unwrap()[mute], 1.0);
}

/// `patch` with every slot moved up by `by`, carrying each running module
/// to its new slot.
fn relabelled(patch: &Patch, by: usize) -> Patch {
    let mut next = patch.clone();
    for m in &mut next.modules {
        m.slot += by;
    }
    for cable in &mut next.cables {
        match cable {
            confu_engine::Cable::Audio { from, to } => {
                from.0 += by;
                to.0 += by;
            }
            confu_engine::Cable::Events { from, to } => {
                *from += by;
                *to += by;
            }
        }
    }
    if let Some(output) = &mut next.output {
        output.slot += by;
    }
    next.carry = Some(
        patch
            .modules
            .iter()
            .map(|m| (m.slot, m.slot + by))
            .collect(),
    );
    next
}

#[test]
fn scheduled_changes_that_land_on_one_sample_keep_musical_order() {
    let patch = Patch::from_json(
        r#"{"modules":[{"slot":0,"type":"confu.osc"}]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
    engine.play();
    for (tick, value) in [(1.0, 110.0), (2.0, 220.0), (3.0, 330.0)] {
        assert!(engine.schedule(0, 0, value, tick));
    }
    // All three changes are due on the first frame after the seek.
    engine.seek(4.0);
    render_sliced(&mut engine, 128, 128);
    assert_eq!(engine.params(0).unwrap()[0], 330.0);

    // Distinct ticks can also round to the same frame at the current tempo.
    // The edit at the last tick wins regardless of arrival order.
    engine.seek(0.0);
    for (tick, value) in [(1.02, 440.0), (1.01, 550.0), (1.001, 660.0)] {
        assert!(engine.schedule(0, 0, value, tick));
    }
    render_sliced(&mut engine, 128, 128);
    assert_eq!(engine.params(0).unwrap()[0], 440.0);
}

#[test]
fn scheduled_changes_follow_only_modules_that_are_actually_carried() {
    let start = Patch::from_json(
        r#"{"modules":[{"slot":0,"type":"confu.osc"},{"slot":1,"type":"confu.osc"}]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let end = Patch::from_json(
        r#"{"modules":[{"slot":1,"type":"confu.osc"},{"slot":0,"type":"confu.synth"}],
            "carry":[[0,1],[1,0]]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, SR, 128, &start);
    engine.play();
    assert!(engine.schedule(0, 0, 220.0, 1.0));
    assert!(engine.schedule(1, 0, 440.0, 1.0));
    engine.load_prepared(
        Patch::from_prepared(
            &end.to_prepared(&confu_modules::MODULES).unwrap(),
            &confu_modules::MODULES,
        )
        .unwrap(),
    );

    let rebuilt = engine.params(0).unwrap()[0];
    render_sliced(&mut engine, 128, 128);
    assert_eq!(engine.params(1).unwrap()[0], 220.0);
    assert_eq!(engine.params(0).unwrap()[0], rebuilt);
}

#[test]
fn a_live_replacement_that_carries_every_module_is_seamless() {
    let frames = 4 * 48_000;
    let reference = render_sliced(&mut beat(128), frames, 128);
    let patch = Patch::from_json(BEAT, &confu_modules::MODULES).unwrap();
    for by in [0, 3] {
        let mut e = beat(128);
        let mut out = render_sliced(&mut e, frames / 2, 128);
        let position = e.position();
        e.load(&relabelled(&patch, by));
        assert!(e.playing(), "a live edit keeps the transport running");
        assert_eq!(e.position(), position, "and the playhead where it was");
        out.extend(render_sliced(&mut e, frames / 2, 128));
        let first_diff = reference
            .iter()
            .zip(&out)
            .position(|(a, b)| a.to_bits() != b.to_bits());
        assert_eq!(first_diff, None, "slots moved by {by}");
    }
}

#[test]
fn a_rebuilt_sequencer_starts_at_the_current_loop_without_replaying_history() {
    let mut patch = kick_patch(1);
    let tick = 3_840.0 * 10_000.0;
    let mut live = Engine::with_patch(
        &confu_modules::MODULES,
        SR,
        128,
        &Patch::from_json(r#"{"modules":[]}"#, &confu_modules::MODULES).unwrap(),
    );
    live.seek(tick);
    live.play();
    render_sliced(&mut live, 128, 128);
    // The global restart has already been consumed. Restore the graph on
    // the following block, which is well into the current loop.
    let before = live.position();
    patch.carry = Some(Vec::new());
    live.load(&patch);
    // The patch's tempo starts at the last rendered frame: the position
    // moves by less than one frame's ticks.
    let position = live.position();
    assert!((position - before).abs() < EXACT_TEMPO * 960.0 / 60.0 / f64::from(SR));
    assert!(live.playing());
    let mut reference = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
    reference.seek(position);
    reference.play();
    let expected = render_sliced(&mut reference, 5_000, 128);

    let actual = render_sliced(&mut live, 5_000, 128);
    let mut decision = [0.0; 3];
    assert_eq!(live.telemetry(0, &mut decision), 3);
    assert_eq!(decision, [0.0, 1.0, 0.0]);
    assert!(expected.iter().any(|sample| sample.abs() > 0.001));
    assert_eq!(actual, expected);
}

#[test]
fn a_live_replacement_rebuilds_modules_it_does_not_carry() {
    let patch = Patch::from_json(BEAT, &confu_modules::MODULES).unwrap();
    let mut e = beat(128);
    render_engine(&mut e, 48_000);
    // Carry nothing: every module restarts from the patch, mid-song.
    let mut fresh = patch.clone();
    fresh.carry = Some(Vec::new());
    e.load(&fresh);
    assert!(e.playing());
    let (left, _) = render_engine(&mut e, 48_000);
    assert!(left.iter().all(|s| s.is_finite()));
    assert!(
        left.iter().any(|s| s.abs() > 0.01),
        "the rebuilt graph plays"
    );
    // A fresh load still stops at the top.
    e.load(&patch);
    assert!(!e.playing());
    assert_eq!(e.position(), 0.0);
}

/// A synth playing four notes a bar, with a cutoff lane over the bar, a
/// note-retriggered LFO on resonance and a free LFO on level.
fn modulated_synth(modulation: bool) -> Patch {
    let modulation = if modulation {
        r#", "modulation": [
            {"param": "cutoff", "seq": 0, "lanes": [{"pattern": 0, "points": [[0, 0.2, 0], [8, 0.9, 0.6], [15, 0.4, -0.5]]}]},
            {"param": "resonance", "lfos": [{"period": 480, "depth": 0.5, "phase": 0.25, "retrigger": "note",
                "shape": [[0, -1, 0], [0.5, 1, 0.3]]}]},
            {"param": "level", "lfos": [{"period": 1920, "depth": -0.3, "retrigger": "free",
                "shape": [[0, 0, 0], [0.25, 1, 0], [0.75, -1, 0]]}]}
        ]"#
    } else {
        ""
    };
    Patch::from_json(&format!(
        r#"{{"tempo": {EXACT_TEMPO}, "modules": [
            {{"slot": 0, "type": "confu.seq", "data": [[0, 0, 1, 1, 0, 0.5], [4, 3, 1, 1, 0, 0.5], [8, 7, 1, 1, 0, 0.5], [12, 5, 1, 1, 0, 0.5]]}},
            {{"slot": 1, "type": "confu.synth", "params": {{"cutoff": 800}}{modulation}}}
        ],
        "cables": [{{"from": [0, "events"], "to": [1, "events"]}}],
        "output": [1, "out"]}}"#
    ), &confu_modules::MODULES)
    .unwrap()
}

#[test]
fn modulation_renders_bit_identically_at_any_block_size() {
    let render = |patch: &Patch, max_block: usize, host_block: usize| {
        let mut e = Engine::with_patch(&confu_modules::MODULES, SR, max_block, patch);
        e.play();
        render_sliced(&mut e, 2 * 48_000, host_block)
    };
    let patch = modulated_synth(true);
    let reference = render(&patch, 128, 128);
    for (max_block, host_block) in [(128, 1), (64, 7), (128, 300), (37, 37)] {
        let other = render(&patch, max_block, host_block);
        assert!(
            reference
                .iter()
                .zip(&other)
                .all(|(a, b)| a.to_bits() == b.to_bits()),
            "blocks {max_block}/{host_block}"
        );
    }
    let dry = render(&modulated_synth(false), 128, 128);
    let differs = reference.iter().zip(&dry).filter(|(a, b)| a != b).count();
    assert!(
        differs > 48_000,
        "modulation changes the sound ({differs} samples)"
    );
}

#[test]
fn a_note_before_the_modulation_grid_retriggers_across_host_blocks() {
    let patch = modulated_synth(true);
    for offset in [1, 31, 32, 63, 127] {
        let render = |block| {
            let mut engine = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
            // Step 4 lands at the requested frame, including the last
            // frame of some host blocks.
            engine.seek(960.0 - f64::from(offset) / 16.0);
            engine.play();
            render_sliced(&mut engine, 1_024, block)
        };
        let expected = render(128);
        for block in [1, 7, 32, 37] {
            let first_diff = expected
                .iter()
                .zip(render(block))
                .position(|(a, b)| a.to_bits() != b.to_bits());
            assert_eq!(first_diff, None, "note frame {offset}, host block {block}");
        }
    }
}

#[test]
fn a_step_lock_wins_over_a_lane_while_it_holds() {
    // An oscillator whose level lane sits at zero; step 0 locks the level
    // (param 1) up, so only the lock makes sound.
    let patch = |lock: bool| {
        let data = if lock {
            "[[0, 0, 1, 1, 0, 0.5, 0, 1, 1, 0.8]]"
        } else {
            "[[0, 0, 1, 1, 0, 0.5]]"
        };
        Patch::from_json(&format!(
            r#"{{"tempo": {EXACT_TEMPO}, "modules": [
                {{"slot": 0, "type": "confu.seq", "data": {data}}},
                {{"slot": 1, "type": "confu.osc", "params": {{"level": 0.8}},
                  "modulation": [{{"param": "level", "seq": 0, "lanes": [{{"pattern": 0, "points": [[0, 0, 0]]}}]}}]}}
            ],
            "cables": [{{"from": [0, "events"], "to": [1, "events"]}}],
            "output": [1, "out"]}}"#
        ), &confu_modules::MODULES)
        .unwrap()
    };
    // The level smooths over ~10 ms; the trig's lock lasts half a step
    // (1920 frames at this tempo).
    let peak = |p: &Patch, from: usize, to: usize| {
        let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, p);
        e.play();
        render_sliced(&mut e, to, 128)[from..]
            .iter()
            .fold(0.0_f32, |m, x| m.max(x.abs()))
    };
    assert!(
        peak(&patch(false), 2_400, 3_800) < 0.01,
        "the lane holds the level at zero"
    );
    assert!(
        peak(&patch(true), 800, 1_800) > 0.3,
        "the step lock overrides the lane"
    );
}

#[test]
fn the_engine_reports_the_live_value_of_an_automated_param() {
    // A level lane ramping 0 → 1 over the first 16 steps of a 32-step
    // pattern: 8 steps in, the knob sits half way and the engine reports
    // the value there (the level follows the fader law, so that is about
    // -20 dB).
    let patch = Patch::from_json(&format!(
        r#"{{"tempo": {EXACT_TEMPO}, "modules": [
            {{"slot": 0, "type": "confu.seq", "params": {{"length": 32}}}},
            {{"slot": 1, "type": "confu.osc", "params": {{"level": 0.8}},
              "modulation": [{{"param": "level", "seq": 0, "lanes": [{{"pattern": 0, "points": [[0, 0, 0], [16, 1, 0]]}}]}}]}}
        ],
        "cables": [{{"from": [0, "events"], "to": [1, "events"]}}],
        "output": [1, "out"]}}"#
    ), &confu_modules::MODULES)
    .unwrap();
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
    let mut pairs = [[0.0; 2]; 4];
    assert_eq!(
        e.modulated(1, &mut pairs),
        0,
        "nothing before the first block"
    );
    e.play();
    render_sliced(&mut e, 8 * 3840, 128); // 8 steps of 3840 frames
    assert_eq!(e.modulated(1, &mut pairs), 1);
    assert_eq!(pairs[0][0], 1.0, "param index of level");
    let osc = confu_modules::REGISTRY
        .iter()
        .find(|d| d.id == "confu.osc")
        .unwrap();
    let level = &osc.params[1];
    let travel = level.to_normalized(pairs[0][1]);
    assert!((travel - 0.5).abs() < 0.05, "half way: {travel}");
    assert_eq!(
        e.modulated(2, &mut pairs),
        0,
        "an empty slot reports nothing"
    );
}

#[test]
fn a_saturated_release_queue_does_not_leave_an_already_held_note_on() {
    let patch = Patch::from_json(
        r#"{"modules":[{"slot":0,"type":"confu.poly"}],"output":[0,"l","r"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
    assert!(engine.note(0, true, 0.0, 0.8));
    let held = render_sliced(&mut engine, 4_800, 128);
    assert!(held.iter().any(|x| x.abs() > 0.01));

    for i in 0..confu_sdk::EventQueue::CAPACITY {
        assert!(engine.note(0, false, 1.0 + i as f32 / 256.0, 0.0));
    }
    engine.note(0, false, 0.0, 0.0);
    let released = render_sliced(&mut engine, 4 * SR as usize, 128);
    assert_eq!(engine.dropped_events(), 1);
    assert!(
        released[released.len() - 4_800..]
            .iter()
            .all(|x| x.abs() < 1e-6)
    );
}

#[test]
fn a_note_burst_past_queue_capacity_is_counted_and_hangs_no_note() {
    let patch = Patch::from_json(
        r#"{"tempo": 120, "modules": [{"slot": 0, "type": "confu.synth"}], "output": [0, "out"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
    // 300 starts and 300 releases land in one block's host queue (256).
    let pitch = |i: usize| (i % 48) as f32 / 12.0 - 2.0;
    for i in 0..300 {
        e.note(0, true, pitch(i), 1.0);
    }
    for i in 0..300 {
        e.note(0, false, pitch(i), 0.0);
    }
    let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
    e.process(&mut l, &mut r);
    // 44 starts lost on arrival, 256 displaced by releases, 44 releases lost
    // once only releases remain.
    assert_eq!(e.dropped_events(), 344);
    // Every release went through: after the longest release, silence.
    let (tail, _) = render_engine(&mut e, 4 * SR as usize);
    let last = &tail[tail.len() - 4800..];
    assert!(last.iter().all(|s| s.abs() < 1.0e-6), "a note hung");
}

#[test]
fn the_playheads_say_where_each_sequencer_is() {
    use confu_engine::status::{Playhead, Playheads};
    // At this tempo a sixteenth is exactly 3840 frames.
    const STEP: usize = 3_840;
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &kick_patch(1));
    let mut heads = Playheads::default();
    // With the hits it has played: step 1 holds the pattern's one.
    let at = |step, hits| {
        Some(Playhead {
            slot: 0,
            pattern: 0,
            step,
            hits,
        })
    };
    e.play();
    e.playheads(&mut heads);
    assert_eq!(heads.of(0), at(0, 0), "about to start");
    assert_eq!(heads.as_slice().len(), 1, "the drums have none");
    render_sliced(&mut e, 5 * STEP, 128);
    e.playheads(&mut heads);
    assert_eq!(
        heads.of(0),
        at(4, 1),
        "the last frame rendered was in step 4"
    );
    render_sliced(&mut e, 1, 1);
    e.playheads(&mut heads);
    assert_eq!(heads.of(0), at(5, 1));
    render_sliced(&mut e, 13 * STEP, 128);
    e.playheads(&mut heads);
    assert_eq!(heads.of(0), at(2, 2), "it looped and hit again");
    e.stop();
    render_sliced(&mut e, 3 * STEP, 128);
    e.playheads(&mut heads);
    assert_eq!(heads.of(0), at(2, 2), "parked where it stopped");

    // Every sequencer, in slot order.
    let two = Patch::from_json(
        r#"{"modules": [
            {"slot": 0, "type": "confu.seq", "data": [[0, 0, 1, 1, 0, 0.5]]},
            {"slot": 1, "type": "confu.drums"},
            {"slot": 2, "type": "confu.seq", "data": []}
        ],
        "cables": [{"from": [0, "events"], "to": [1, "events"]}],
        "output": [1, "out"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    e.load(&two);
    e.playheads(&mut heads);
    let slots: Vec<_> = heads.as_slice().iter().map(|h| h.slot).collect();
    assert_eq!(slots, [0, 2]);
}

/// The kick through a mixer's third channel at `gain` dB. An LFO on the
/// second one cuts every block into pieces of 32 frames.
fn kick_in_a_mixer(gain: f32) -> Patch {
    Patch::from_json(
        &format!(
            r#"{{"tempo": {EXACT_TEMPO}, "modules": [
            {{"slot": 0, "type": "confu.seq", "data": [[1, 0, 1, 1, 0, 0.5]]}},
            {{"slot": 1, "type": "confu.drums"}},
            {{"slot": 2, "type": "confu.mixer", "params": {{"ch3_gain": {gain}}},
             "modulation": [{{"param": "ch2_gain", "lfos": [{{"period": 960, "depth": 0.5, "shape": [[0, 0, 0], [0.5, 1, 0]]}}]}}]}}
        ],
        "cables": [
            {{"from": [0, "events"], "to": [1, "events"]}},
            {{"from": [1, "out"], "to": [2, "ch3"]}}
        ],
        "output": [2, "l"]}}"#
        ),
        &confu_modules::MODULES,
    )
    .unwrap()
}

#[test]
fn a_channel_level_is_its_loudest_sample_since_the_last_report() {
    use confu_engine::status::Levels;
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &kick_in_a_mixer(-6.0));
    let mut levels = Levels::default();
    e.play();
    let mut heard = 0;
    for _ in 0..60 {
        // About a thirtieth of a second, as a host reports.
        render_sliced(&mut e, 12 * 128, 128);
        e.take_levels(&mut levels);
        // The one channel playing is all the mixer puts out.
        let [l, r] = e.take_peak(2);
        let reported: Vec<_> = levels
            .as_slice()
            .iter()
            .map(|at| (at.slot, at.channel, at.clips, at.peak))
            .collect();
        if l.max(r) == 0.0 {
            assert_eq!(reported, [], "silence is left out");
        } else {
            assert_eq!(reported, [(2, 2, 0, l.max(r))]);
            heard += 1;
        }
    }
    assert!((10..60).contains(&heard), "the kick plays and rests");
}

#[test]
fn a_channel_counts_the_reports_that_reached_full_scale() {
    use confu_engine::status::Levels;
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &kick_in_a_mixer(12.0));
    let mut levels = Levels::default();
    e.play();
    let mut clips = 0;
    let mut last = 0.0;
    for _ in 0..60 {
        render_sliced(&mut e, 12 * 128, 128);
        e.take_levels(&mut levels);
        for at in levels.as_slice() {
            clips += u8::from(at.peak >= 1.0);
            assert_eq!((at.slot, at.channel, at.clips), (2, 2, clips));
            last = at.peak;
        }
    }
    assert!(clips > 1, "each loud report counts: {clips}");
    // It keeps the count while silent, so a page that skips a report sees it.
    e.stop();
    render_sliced(&mut e, 4 * SR as usize, 128);
    e.take_levels(&mut levels);
    e.take_levels(&mut levels);
    let kept: Vec<_> = levels
        .as_slice()
        .iter()
        .map(|at| (at.clips, at.peak))
        .collect();
    assert_eq!(kept, [(clips, 0.0)], "after {last}");
}

#[test]
fn a_group_reports_the_level_it_puts_out() {
    use confu_engine::status::Levels;
    let patch = Patch::from_json(
        &format!(
            r#"{{"tempo": {EXACT_TEMPO}, "modules": [
            {{"slot": 0, "type": "confu.seq", "data": [[0, 0, 1, 1, 0, 0.5]]}},
            {{"slot": 1, "type": "confu.drums"}},
            {{"slot": 2, "type": "confu.mixer", "params": {{"ch1_bus": 1}}}},
            {{"slot": 3, "type": "confu.group", "params": {{"gain": -9, "pan": 0.4}}}}
        ],
        "cables": [
            {{"from": [0, "events"], "to": [1, "events"]}},
            {{"from": [1, "out"], "to": [2, "ch1"]}},
            {{"from": [2, "bus_a_l"], "to": [3, "l"]}},
            {{"from": [2, "bus_a_r"], "to": [3, "r"]}}
        ],
        "output": [3, "l", "r"]}}"#
        ),
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
    e.play();
    render_sliced(&mut e, 40 * 128, 128);
    let mut levels = Levels::default();
    e.take_levels(&mut levels);
    let [channel, group] = levels.as_slice() else {
        panic!("a channel and its group: {levels:?}");
    };
    assert_eq!((channel.slot, channel.channel), (2, 0));
    assert_eq!((group.slot, group.channel), (3, 0));
    let [l, r] = e.take_peak(3);
    assert!(r > l, "it is balanced to the right");
    assert_eq!(group.peak, r);
    assert!(channel.peak > group.peak, "each after its own fader");
}

#[test]
fn before_the_fader_a_level_ignores_fader_pan_and_mute() {
    use confu_engine::status::Levels;
    // A kick on a channel that is down, panned and muted, into a group and
    // a return that are down too; and the same with every fader at rest.
    let patch = |strip: &str, group: &str, ret: f32| {
        Patch::from_json(
            &format!(
                r#"{{"tempo": {EXACT_TEMPO}, "modules": [
                {{"slot": 0, "type": "confu.seq", "data": [[0, 0, 1, 1, 0, 0.5]]}},
                {{"slot": 1, "type": "confu.drums"}},
                {{"slot": 2, "type": "confu.mixer", "params": {strip}}},
                {{"slot": 3, "type": "confu.group", "params": {group}}},
                {{"slot": 4, "type": "confu.master", "params": {{"return_a": {ret}}}}}
            ],
            "cables": [
                {{"from": [0, "events"], "to": [1, "events"]}},
                {{"from": [1, "out"], "to": [2, "ch1"]}},
                {{"from": [1, "out"], "to": [3, "l"]}},
                {{"from": [1, "out"], "to": [3, "r"]}},
                {{"from": [1, "out"], "to": [4, "return_a_l"]}},
                {{"from": [1, "out"], "to": [4, "return_a_r"]}}
            ],
            "output": [4, "l", "r"]}}"#
            ),
            &confu_modules::MODULES,
        )
        .unwrap()
    };
    let low = patch(
        r#"{"ch1_gain": -40, "ch1_pan": 0.7, "ch1_mute": 1}"#,
        r#"{"gain": -40, "pan": -0.7, "mute": 1}"#,
        0.01,
    );
    let heard = |e: &mut Engine| {
        let mut levels = Levels::default();
        e.seek(0.0);
        e.play();
        render_sliced(e, 40 * 128, 128);
        e.take_levels(&mut levels);
        let [kick, _] = e.take_peak(1);
        let peaks: Vec<_> = levels
            .as_slice()
            .iter()
            .map(|at| (at.slot, at.peak))
            .collect();
        (kick, peaks)
    };
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &low);
    let (kick, after) = heard(&mut e);
    assert!(kick > 0.1);
    assert_eq!(after.len(), 1, "two are muted: {after:?}");
    assert!(
        (after[0].1 - kick * 0.01).abs() < 1e-4,
        "the return is down"
    );

    e.stop();
    e.reset();
    e.set_prefader(true);
    let (kick, before) = heard(&mut e);
    assert_eq!(before, [(2, kick), (3, kick), (4, kick)]);

    // A song loaded later is measured the same way.
    e.load(&patch("{}", "{}", 1.0));
    let (kick, before) = heard(&mut e);
    assert_eq!(before, [(2, kick), (3, kick), (4, kick)]);
    e.stop();
    e.reset();
    e.set_prefader(false);
    let (_, after) = heard(&mut e);
    assert_eq!(after.len(), 3);
    assert_ne!(after[0], before[0], "after the fader again");
}
