//! C11: a lane belongs to a pattern. The sequencer feeding the slot says
//! which pattern plays and where in its loop, so the lane follows pattern
//! switches and song rows, on any block size.

use confu_engine::{Engine, Patch};
use confu_modules::seq::{LENGTH_BASE, SONG_BASE};

const SR: f32 = 48_000.0;
/// At 120 BPM a sixteenth step is 6000 frames and a bar 96 000.
const STEP: usize = 6_000;
const BAR: usize = 16 * STEP;

/// A sequencer feeding an oscillator whose level (base 0.8) has a flat
/// lane on pattern 2 and a rising one on pattern 5, which loops every 8
/// steps; pattern 9 has none. `song` plays rows 2, 5, 9, one bar each.
fn patch(song: bool) -> Patch {
    Patch::from_json(
        &format!(
            r#"{{"tempo": 120, "modules": [
                {{"slot": 0, "type": "confu.seq", "params": {{"song": {song}, "pattern": 2}},
                  "data": [[128, 0, 1, 1, 0, 0.5], [320, 0, 1, 1, 0, 0.5], [576, 0, 1, 1, 0, 0.5],
                           [{lengths}, 8], [{row}, 2, 1], [{row1}, 5, 1], [{row2}, 9, 1]]}},
                {{"slot": 1, "type": "confu.osc", "params": {{"level": 0.8}},
                  "modulation": [{{"param": "level", "seq": 0, "lanes": [
                      {{"pattern": 2, "points": [[0, 0.2, 0]]}},
                      {{"pattern": 5, "points": [[0, 0, 0], [8, 1, 0]]}}]}}]}}
            ],
            "cables": [{{"from": [0, "events"], "to": [1, "events"]}}],
            "output": [1, "out"]}}"#,
            song = u8::from(song),
            lengths = LENGTH_BASE + 5,
            row = SONG_BASE,
            row1 = SONG_BASE + 1,
            row2 = SONG_BASE + 2,
        ),
        &confu_modules::MODULES,
    )
    .unwrap()
}

/// The level's normalized travel after rendering up to `frame`.
fn level_at(engine: &mut Engine, rendered: &mut usize, frame: usize) -> f32 {
    let mut out = vec![0.0; frame - *rendered];
    let mut right = out.clone();
    for (l, r) in out.chunks_mut(128).zip(right.chunks_mut(128)) {
        engine.process(l, r);
    }
    *rendered = frame;
    let mut pairs = [[0.0; 2]; 1];
    assert_eq!(engine.modulated(1, &mut pairs), 1);
    let level = &engine.descriptor(1).unwrap().params[1];
    assert_eq!(level.id, "level");
    level.to_normalized(pairs[0][1])
}

#[test]
fn pattern_c11_lanes_follow_the_song_rows() {
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch(true));
    e.play();
    let mut at = 0;
    let base = e.descriptor(1).unwrap().params[1].to_normalized(0.8);
    let mut check = |frame: usize, expected: f32, what: &str| {
        let got = level_at(&mut e, &mut at, frame);
        assert!((got - expected).abs() < 0.01, "{what}: {got}");
    };
    check(8 * STEP, 0.2, "row 1 plays pattern 2's lane");
    // Pattern 5 loops every 8 steps: step 12 of its row is step 4 of its
    // second loop.
    check(BAR + 4 * STEP, 0.5, "row 2, first loop");
    check(BAR + 12 * STEP, 0.5, "row 2, second loop");
    check(2 * BAR + 8 * STEP, base, "pattern 9 has no lane: the param");
    check(3 * BAR + 8 * STEP, 0.2, "the song repeats");
}

#[test]
fn pattern_c11_a_pattern_switch_takes_its_lane_at_the_loop_end() {
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch(false));
    e.play();
    let mut at = 0;
    assert!((level_at(&mut e, &mut at, 4 * STEP) - 0.2).abs() < 1e-6);
    // Cued mid-loop, pattern 5 waits for pattern 2's loop to end.
    let index = e.descriptor(0).unwrap().param_index("pattern").unwrap();
    assert!(e.set_param(0, index, 5.0));
    assert!((level_at(&mut e, &mut at, 15 * STEP) - 0.2).abs() < 1e-6);
    let got = level_at(&mut e, &mut at, BAR + 2 * STEP);
    assert!((got - 0.25).abs() < 0.01, "pattern 5 from its start: {got}");
}

#[test]
fn pattern_c11_a_parked_playhead_shows_the_lane_there() {
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch(true));
    e.seek(((BAR + 12 * STEP) / STEP * 240) as f64);
    let mut at = 0;
    let got = level_at(&mut e, &mut at, 128);
    assert!((got - 0.5).abs() < 1e-6, "row 2, step 4 of its loop: {got}");
}

#[test]
fn pattern_c11_lanes_render_bit_identically_at_any_block_size() {
    let render = |max_block: usize, host_block: usize| {
        let mut e = Engine::with_patch(&confu_modules::MODULES, SR, max_block, &patch(true));
        e.play();
        let mut left = vec![0.0; 3 * BAR];
        let mut right = left.clone();
        for (l, r) in left
            .chunks_mut(host_block)
            .zip(right.chunks_mut(host_block))
        {
            e.process(l, r);
        }
        left
    };
    let reference = render(128, 128);
    for (max_block, host_block) in [(128, 7), (64, 300), (37, 37)] {
        let other = render(max_block, host_block);
        assert!(
            reference
                .iter()
                .zip(&other)
                .all(|(a, b)| a.to_bits() == b.to_bits()),
            "blocks {max_block}/{host_block}"
        );
    }
}

/// `frames` more of `engine`, `block` at a time.
fn render(engine: &mut Engine, frames: usize, block: usize) -> Vec<f32> {
    let mut left = vec![0.0; frames];
    let mut right = left.clone();
    for (l, r) in left.chunks_mut(block).zip(right.chunks_mut(block)) {
        engine.process(l, r);
    }
    left
}

/// A lane drawn while the song plays against an offline render that had it
/// from the start. The level it had fades out of the smoother, which follows
/// a moving lane without ever resting; from the next row on, where it rests,
/// every bit is the same, the lane's second time round included.
#[test]
fn pattern_a5_a_lane_drawn_live_plays_as_it_renders_offline() {
    let with = patch(true);
    let mut without = with.clone();
    assert!(!std::mem::take(&mut without.modules[1].modulation).is_empty());

    let mut offline = Engine::with_patch(&confu_modules::MODULES, SR, 512, &with);
    offline.play();
    let whole = render(&mut offline, 5 * BAR, 512);

    let mut live = Engine::with_patch(&confu_modules::MODULES, SR, 128, &without);
    live.play();
    let drawn = BAR + 5 * STEP + 64;
    let mut heard = render(&mut live, drawn, 128);
    assert!(heard[..] != whole[..drawn], "the lane is heard");
    let mut edit = with;
    edit.carry = Some(vec![(0, 0), (1, 1)]);
    live.load(&edit);
    heard.extend(render(&mut live, 5 * BAR - drawn, 128));

    let apart = |from: usize| {
        let pairs = heard[from..].iter().zip(&whole[from..]);
        pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
    };
    assert!(apart(drawn + 4_800) < 1e-4, "a tenth of a second later");
    assert_eq!(apart(2 * BAR), 0.0);
}

/// Two sequencers behind the effect they place: it stands first and hears
/// no events. Pattern 2 loops over 16 steps on slot 1 and 8 on slot 2,
/// pattern 5 the other way round, and each lane names the longer one.
fn mix() -> Patch {
    let seq = |slot: u32, two: u32, five: u32| {
        format!(
            r#"{{"slot": {slot}, "type": "confu.seq", "params": {{"song": 1, "pattern": 2}},
                "data": [[{}, {two}], [{}, {five}], [{SONG_BASE}, 2, 1], [{}, 5, 1]]}}"#,
            LENGTH_BASE + 2,
            LENGTH_BASE + 5,
            SONG_BASE + 1,
        )
    };
    Patch::from_json(
        &format!(
            r#"{{"tempo": 120, "modules": [
                {{"slot": 0, "type": "confu.osc"}},
                {{"slot": 1, "type": "confu.osc", "params": {{"level": 0.8}},
                  "modulation": [{{"param": "level", "lanes": [
                      {{"pattern": 2, "seq": 2, "points": [[0, 0, 0], [16, 1, 0]]}},
                      {{"pattern": 5, "seq": 3, "points": [[0, 1, 0], [16, 0, 0]]}}]}}]}},
                {}, {}], "cables": [], "output": [1, "out"]}}"#,
            seq(2, 16, 8),
            seq(3, 8, 16),
        ),
        &confu_modules::MODULES,
    )
    .unwrap()
}

#[test]
fn perform_record_held_effects_a_lane_follows_the_sequencer_it_names() {
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &mix());
    e.play();
    let mut at = 0;
    for (frame, expected) in [
        (4 * STEP, 0.25),
        (12 * STEP, 0.75),
        (BAR + 4 * STEP, 0.75),
        (BAR + 12 * STEP, 0.25),
        (2 * BAR + 12 * STEP, 0.75),
    ] {
        let got = level_at(&mut e, &mut at, frame);
        assert!((got - expected).abs() < 0.01, "{frame}: {got}");
    }
}

/// The sequencers run before the effect wherever they stand, or the first
/// block of a row would still read the row before it.
#[test]
fn perform_record_held_effects_a_named_sequencer_runs_first() {
    let whole = |block: usize| {
        let mut e = Engine::with_patch(&confu_modules::MODULES, SR, block, &mix());
        e.play();
        render(&mut e, 3 * BAR, block)
    };
    let reference = whole(32);
    for block in [37, 128, 1024] {
        assert!(whole(block) == reference, "blocks of {block}");
    }
}

/// A module new to the engine starts where its curve is, not where its own
/// setting is.
#[test]
fn pattern_c11_a_song_starts_on_its_curve() {
    let from = |first: f32| {
        let json = format!(
            r#"{{"tempo": 120, "modules": [
                {{"slot": 0, "type": "confu.seq"}},
                {{"slot": 1, "type": "confu.osc", "params": {{"level": 0.8}},
                  "modulation": [{{"param": "level", "seq": 0,
                      "lanes": [{{"pattern": 0, "points": [[0, {first}, 0]]}}]}}]}}],
            "cables": [{{"from": [0, "events"], "to": [1, "events"]}}],
            "output": [1, "out"]}}"#
        );
        let patch = Patch::from_json(&json, &confu_modules::MODULES).unwrap();
        let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
        e.play();
        let started = render(&mut e, 2_000, 128);
        e.reset();
        (started, render(&mut e, 2_000, 128))
    };
    let (started, again) = from(0.0);
    assert!(started.iter().all(|x| *x == 0.0), "a song that starts");
    assert!(again.iter().all(|x| *x == 0.0), "after a reset");
    assert!(from(1.0).0.iter().any(|x| x.abs() > 0.5), "it does sound");
}
