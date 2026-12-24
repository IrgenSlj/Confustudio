//! Sleeping slots: idle work skipped, never heard.

use confu_engine::{Activity, Engine, Patch};

#[test]
fn a_param_change_wakes_a_sleeping_slot_to_hear_it() {
    // A silent oscillator into an overdrive, rendered with sleep on and off.
    let patch = Patch::from_json(
        r#"{"modules": [
            {"slot": 0, "type": "confu.osc", "params": {"freq": 220, "level": 0}},
            {"slot": 1, "type": "confu.overdrive"}],
        "cables": [{"from": [0, "out"], "to": [1, "l"]}, {"from": [0, "out"], "to": [1, "r"]}],
        "output": [1, "l", "r"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engines = [true, false].map(|sleeping| {
        let mut e = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
        e.set_sleeping(sleeping);
        e
    });
    let render = |engines: &mut [Engine; 2], blocks: usize| {
        for k in 0..blocks {
            let mut out = [[0.0_f32; 256]; 2];
            for (e, o) in engines.iter_mut().zip(&mut out) {
                let (l, r) = o.split_at_mut(128);
                e.process(l, r);
            }
            assert_eq!(
                out[0].map(f32::to_bits),
                out[1].map(f32::to_bits),
                "block {k}"
            );
        }
    };
    render(&mut engines, 100);
    assert_eq!(engines[0].activity(1), Some(Activity::Asleep));
    // Turned while asleep, then heard once the oscillator sounds.
    let d = engines[0].descriptor(1).unwrap();
    let drive = d.param_index("drive").unwrap();
    let level = engines[0]
        .descriptor(0)
        .unwrap()
        .param_index("level")
        .unwrap();
    for e in &mut engines {
        assert!(e.set_param(1, drive, d.params[drive].max));
    }
    render(&mut engines, 200);
    for e in &mut engines {
        assert!(e.set_param(0, level, 0.5));
    }
    render(&mut engines, 50);
}

/// A pedal under a curve sleeps where the curve stands still, and is there
/// with the right value when the sound comes: with sleep on and off it
/// renders the same, over holds, a glide, a gap and a pattern with no curve.
#[test]
fn automation_a_silent_pedal_sleeps_while_its_curve_stands_still() {
    // Sixteen steps: held low, then up a line, then let go. Only note 9 sounds.
    let patch = |points: &str| {
        let text = format!(
            r#"{{"tempo": 120, "modules": [
                {{"slot": 0, "type": "confu.seq"}},
                {{"slot": 1, "type": "confu.osc", "params": {{"freq": 220, "level": 0}}}},
                {{"slot": 2, "type": "confu.overdrive", "modulation": [
                    {{"param": "drive", "lanes": [
                        {{"pattern": 0, "seq": 0, "points": {points}}}]}}]}}],
            "cables": [{{"from": [1, "out"], "to": [2, "l"]}},
                       {{"from": [1, "out"], "to": [2, "r"]}}],
            "output": [2, "l", "r"]}}"#
        );
        Patch::from_json(&text, &confu_modules::MODULES).unwrap()
    };
    let glide = "[[0, 0.2, 0], [3.999, 0.2, 0], [4, 0.2, 0], [8, 0.9, 0]]";
    // An odd block size: the control grid falls inside and between blocks.
    for (block, points) in [
        (128, glide),
        (100, glide),
        (17, glide),
        (128, "[[0, 0.7, 0]]"),
    ] {
        let mut engines = [true, false].map(|sleeping| {
            let mut e = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch(points));
            e.set_sleeping(sleeping);
            e
        });
        let level = engines[0].descriptor(1).unwrap().param_index("level");
        let render = |engines: &mut [Engine; 2], frames: usize| {
            let (mut asleep, mut blocks) = (0, 0);
            for k in 0..frames / block {
                let mut out = [[0.0_f32; 256]; 2];
                for (e, o) in engines.iter_mut().zip(&mut out) {
                    let (l, r) = o[..2 * block].split_at_mut(block);
                    e.process(l, r);
                }
                assert_eq!(out[0].map(f32::to_bits), out[1].map(f32::to_bits), "{k}");
                asleep += usize::from(engines[0].activity(2) == Some(Activity::Asleep));
                blocks += 1;
            }
            asleep as f64 / f64::from(blocks)
        };
        // Stopped, a curve stands still.
        render(&mut engines, 24_000);
        assert!(render(&mut engines, 4_800) > 0.99, "{block}: asleep");
        engines.iter_mut().for_each(Engine::play);
        // Two seconds a loop: a quarter held, a quarter moving, half held.
        let share = render(&mut engines, 96_000);
        let most = if points == glide { 0.5..0.8 } else { 0.9..1.01 };
        assert!(most.contains(&share), "{block}: asleep {share}");
        // Sounds in the middle of the line, and rings out.
        render(&mut engines, 30_000);
        for on in [0.5, 0.0, 0.5] {
            for e in &mut engines {
                assert!(e.set_param(1, level.unwrap(), on));
            }
            render(&mut engines, 40_000);
        }
    }
}

#[test]
fn a_deck_told_to_play_starts_when_its_sound_arrives_late() {
    let patch = Patch::from_json(
        r#"{"modules": [{"slot": 0, "type": "confu.deck", "params": {"play": 1},
            "data": [[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]]}], "output": [0, "l", "r"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    let (mut l, mut r) = ([1.0; 128], [1.0; 128]);
    for _ in 0..8 {
        engine.process(&mut l, &mut r);
    }
    assert_eq!(engine.activity(0), Some(Activity::Asleep));
    let mut bytes = b"CFP1".to_vec();
    for word in [48_000_u32, 1, 48_000] {
        bytes.extend(word.to_le_bytes());
    }
    bytes.extend([0.25_f32.to_le_bytes(); 48_000].concat());
    let sound = confu_assets::Sample::from_canonical(&bytes).unwrap();
    assert!(engine.install_sample([0; 32], sound));
    for _ in 0..40 {
        engine.process(&mut l, &mut r);
    }
    assert_eq!(l[127], 0.25);
}
