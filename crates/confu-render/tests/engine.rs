//! Engine acceptance: sample-accurate timing at any block size, determinism,
//! cycles, and the final limiter's true-peak ceiling.

use confu_dsp::oversample::Oversampler4x;
use confu_engine::{Engine, Patch};
use confu_render::render_engine;

const SR: f32 = 48_000.0;
const BEAT: &str = include_str!("../../../examples/beat.json");

/// At 187.5 BPM one frame is exactly 1/16 tick, so positions are exact.
const EXACT_TEMPO: f64 = 187.5;

fn kick_patch(step: usize) -> Patch {
    Patch::from_json(&format!(
        r#"{{"tempo": {EXACT_TEMPO}, "modules": [
            {{"slot": 0, "type": "confu.seq", "data": [[{step}, 0, 1, 1, 0, 0.5]]}},
            {{"slot": 1, "type": "confu.drums", "params": {{"drive": 0, "kick_punch": 0}}}}
        ],
        "cables": [{{"from": [0, "events"], "to": [1, "events"]}}],
        "output": [1, "out"]}}"#
    ))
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
        let mut e = Engine::with_patch(SR, max_block, &kick_patch(4));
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
    let mut e = Engine::with_patch(SR, max_block, &Patch::from_json(BEAT).unwrap());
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
    )
    .unwrap();
    let mut e = Engine::with_patch(SR, 128, &patch);
    assert_eq!(e.order().len(), 3);
    let (l, r) = render_engine(&mut e, 5 * 48_000);
    assert!(l.iter().chain(&r).all(|s| s.is_finite() && s.abs() < 4.0));
}

/// Peak of a signal measured on a 4× oversampled copy.
fn true_peak(x: &[f32]) -> f32 {
    let mut os = Oversampler4x::new();
    let mut peak = 0.0_f32;
    for &s in x {
        os.process(s, |u| {
            peak = peak.max(u.abs());
            u
        });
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
        "output": [6, "l", "r"]}"#,
    )
    .unwrap();
    let mut e = Engine::with_patch(SR, 128, &patch);
    e.play();
    let (l, r) = render_engine(&mut e, 4 * 48_000);
    let ceiling = 10f32.powf(-1.0 / 20.0);
    for (name, x) in [("left", &l), ("right", &r)] {
        let tp = true_peak(x);
        let db = 20.0 * tp.log10();
        println!("{name}: true peak {db:.2} dBTP");
        assert!(
            tp <= ceiling * 1.012,
            "{name}: {db:.2} dBTP over the -1 dB ceiling"
        );
        assert!(
            db > -3.0,
            "{name}: limiter should not over-reduce ({db:.2} dBTP)"
        );
    }
}

#[test]
fn a_step_lock_changes_the_sound_on_its_exact_sample_for_any_block_size() {
    // A silent oscillator; step 4's trig locks its level (param 1) up.
    let patch = Patch::from_json(&format!(
        r#"{{"tempo": {EXACT_TEMPO}, "modules": [
            {{"slot": 0, "type": "confu.seq", "data": [[4, 0, 1, 1, 0, 0.5, 0, 1, 1, 0.8]]}},
            {{"slot": 1, "type": "confu.osc", "params": {{"level": 0}}}}
        ],
        "cables": [{{"from": [0, "events"], "to": [1, "events"]}}],
        "output": [1, "out"]}}"#
    ))
    .unwrap();
    let start = |n: usize, max_block: usize, host_block: usize| {
        let mut e = Engine::with_patch(SR, max_block, &patch);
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
    )
    .unwrap();
    let start = |n: usize, max_block: usize, host_block: usize| {
        let mut e = Engine::with_patch(SR, max_block, &patch);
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
    let mut e = Engine::with_patch(SR, 128, &patch);
    assert!(e.schedule(0, 1, 0.8, 1.0e9));
    render_sliced(&mut e, 128, 128);
    assert_eq!(e.params(0).unwrap()[1], 0.8);
    assert!(!e.schedule(0, 99, 1.0, 0.0));
    assert!(!e.schedule(5, 0, 1.0, 0.0));
    assert!(!e.schedule(0, 1, 1.0, f64::NAN));
}

#[test]
fn immediate_params_supersede_pending_changes_and_latest_request_wins_at_a_tick() {
    let patch = Patch::from_json(include_str!("../../../examples/beat.json")).unwrap();
    let mut engine = Engine::with_patch(48_000.0, 128, &patch);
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
fn a_live_replacement_that_carries_every_module_is_seamless() {
    let frames = 4 * 48_000;
    let reference = render_sliced(&mut beat(128), frames, 128);
    let patch = Patch::from_json(BEAT).unwrap();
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
fn a_live_replacement_rebuilds_modules_it_does_not_carry() {
    let patch = Patch::from_json(BEAT).unwrap();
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
