//! The jog: a hand on the platter, SEARCH and the direction lever.

use super::*;

const WAIT: usize = 40;

/// A light platter, moved up to `steep` times as fast as the track runs.
fn player(steep: f32) -> Player {
    let mut p = Player::new();
    p.params[WEIGHT] = 0.0;
    p.steep = steep;
    p
}

/// A scratch: two strokes, back and on, a move a block for `blocks` blocks.
fn scratch(p: &mut Player, blocks: usize) -> Vec<f32> {
    let mut all = Vec::new();
    for i in 0..blocks {
        let t = i as f32 / blocks as f32 * std::f32::consts::TAU * 2.0;
        p.press(HAND, &[1.0, -0.15 * t.sin()]);
        all.extend(p.run(1));
    }
    all
}

#[test]
fn pl1_jog_a_held_track_goes_where_the_hand_does() {
    let mut p = player(4.0);
    p.run(200);
    let from = p.frame();
    p.press(HAND, &[1.0, 0.0]);
    p.run(200);
    let held = p.frame();
    assert!((held - from).abs() < 3_000.0, "{from} to {held}");
    p.run(100);
    assert!((p.frame() - held).abs() <= 1.0, "it holds still");
    let still = p.run(1);
    assert!(still.iter().all(|x| x.abs() < 1e-3), "and silent");
    p.press(HAND, &[1.0, -0.25]);
    p.run(200);
    assert!((p.frame() - (held - 12_000.0)).abs() < 3.0, "{}", p.frame());
    assert!(scratch(&mut p, 100).iter().any(|x| x.abs() > 0.1));
    // Let go, it plays on at its own speed.
    p.press(HAND, &[0.0, 0.0]);
    p.run(600);
    let from = p.frame();
    p.run(100);
    assert_eq!(p.frame() - from, 12_800.0);
}

#[test]
fn pl1_jog_a_scratch_is_the_same_twice() {
    let once = || {
        let mut p = player(4.0);
        p.run(100);
        let mut all = scratch(&mut p, 150);
        p.press(HAND, &[0.0, 0.0]);
        all.extend(p.run(200));
        // A throw while it stands, and the brake of the deck's own pause.
        p.params[BRAKE] = 300.0;
        p.params[PLAY] = 0.0;
        all.extend(p.run(150));
        for i in 0..20 {
            p.press(HAND, &[1.0, 0.004 * i as f32]);
            all.extend(p.run(1));
        }
        p.press(HAND, &[0.0, 0.0]);
        all.extend(p.run(1_000));
        assert!(p.deck.at_rest(), "it comes to rest");
        all
    };
    assert_eq!(once(), once());
}

/// Between two moves of a hand the sound is the same in blocks of any size.
#[test]
fn pl1_jog_a_throw_and_the_lever_sound_alike_in_any_block() {
    let render = |size: usize| {
        let mut p = player(8.0);
        p.run(100);
        p.size = size;
        let n = 128 / size;
        let mut all = Vec::new();
        p.press(HAND, &[1.0, -0.1]);
        all.extend(p.run(20 * n));
        p.press(HAND, &[0.0, 0.0]);
        all.extend(p.run(300 * n));
        for (param, value) in [(DIRECTION, 2.0), (SEARCH, 1.0), (SEARCH, 0.0), (PLAY, 0.0)] {
            p.params[param] = value;
            all.extend(p.run(100 * n));
        }
        all
    };
    let whole = render(128);
    for size in [64, 32, 1] {
        assert!(render(size) == whole, "blocks of {size}");
    }
}

#[test]
fn pl1_jog_a_nudge_bends_and_a_paused_one_steps() {
    let mut p = player(1.5);
    p.run(100);
    let from = p.frame();
    p.press(HAND, &[2.0, 0.2]);
    p.run(100);
    let ran = p.frame() - from;
    assert!(ran > 12_900.0 && ran < 14_200.0, "{ran}");
    p.press(HAND, &[0.0, 0.0]);
    p.params[PLAY] = 0.0;
    p.run(WAIT);
    let from = p.frame();
    p.press(HAND, &[2.0, 0.0085]);
    p.run(200);
    assert!((p.frame() - from - 320.0).abs() <= 1.0, "a step of 1/150 s");
}

#[test]
fn pl1_jog_a_touch_on_a_still_track_is_silent() {
    let mut p = player(1.0);
    p.params[PLAY] = 0.0;
    p.run(WAIT);
    p.press(HAND, &[1.0, 0.0]);
    assert!(p.run(20).iter().all(|&x| x == 0.0));
}

#[test]
fn pl1_jog_slip_goes_on_under_a_scratch() {
    let mut p = player(4.0);
    p.params[SLIP] = 1.0;
    p.run(100);
    let from = p.frame();
    scratch(&mut p, 100);
    p.press(HAND, &[0.0, 0.0]);
    p.run(400);
    let at = p.frame() - from;
    assert!((at - 500.0 * 128.0).abs() < 13_000.0, "{at}");
}

#[test]
fn pl1_direction_plays_backwards_and_slip_rev_comes_back() {
    let mut p = player(1.0);
    p.run(600);
    p.params[DIRECTION] = 1.0;
    p.run(200);
    let from = p.frame();
    p.run(100);
    assert_eq!(p.frame() - from, -12_800.0);
    // A loop turns the other way too.
    p.press(LOOP, &[0.1]);
    for _ in 0..200 {
        p.run(1);
        let (at, round) = p.looped();
        let (start, length) = round.unwrap();
        assert!(at + 1 >= start && at <= start + length, "{at} in {start}");
    }
    p.press(LOOP_EXIT, &[0.0]);
    // At the track's start it waits, silent.
    p.run(1_000);
    assert_eq!(p.frame(), 0.0);
    assert!(p.run(4).iter().all(|&x| x == 0.0));

    let mut p = player(1.0);
    p.params[SLIP] = 1.0;
    p.run(500);
    p.params[DIRECTION] = 2.0;
    p.run(200);
    assert!(p.frame() < 504.0 * 128.0, "{}", p.frame());
    p.params[DIRECTION] = 0.0;
    p.run(200);
    assert!(
        (p.frame() - 904.0 * 128.0).abs() < 13_000.0,
        "{}",
        p.frame()
    );
}

#[test]
fn pl1_search_scans_with_sound_and_stops() {
    for playing in [1.0, 0.0] {
        let mut p = player(8.0);
        p.params[PLAY] = playing;
        p.run(WAIT);
        let from = p.frame();
        p.params[SEARCH] = 2.0;
        let heard = p.run(100).iter().any(|x| x.abs() > 0.1);
        assert!(heard);
        assert!(p.frame() - from > 5.0 * 12_800.0, "{}", p.frame() - from);
        p.params[SEARCH] = 0.0;
        p.press(SEEK, &[10_000.0]);
        p.run(300);
        let from = p.frame();
        p.run(10);
        assert_eq!(p.frame() - from, playing * 1_280.0);
    }
}

#[test]
fn pl1_tempo_a_fader_all_the_way_down_stands_still_and_silent() {
    let mut p = Player::new();
    p.run(100);
    p.params[RATE] = 0.0;
    p.run(100);
    let from = p.frame();
    assert!(p.run(100).iter().all(|&x| x == 0.0));
    assert_eq!(p.frame(), from);
    p.params[RATE] = 1.0;
    p.run(100);
    assert!(p.frame() > from + 12_000.0);
}
