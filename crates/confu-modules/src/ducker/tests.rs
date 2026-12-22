//! Tests of the ducker.

extern crate std;
use std::vec;
use std::vec::Vec;

use super::*;
use confu_sdk::Transport;

const SR: f32 = 48_000.0;

fn defaults() -> [f32; 10] {
    PARAMS.map(|p| p.default)
}

/// Renders `n` frames of a constant 0.5 in blocks of `block`.
fn run(params: &[f32], playing: bool, n: usize, block: usize) -> Vec<f32> {
    run_with(params, playing, n, block, &[])
}

/// As [`run`], with key-track notes at these frames.
fn run_with(params: &[f32], playing: bool, n: usize, block: usize, hits: &[usize]) -> Vec<f32> {
    let mut d = Ducker::new();
    d.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: block,
    });
    d.reset(params);
    let input = vec![0.5f32; block];
    let mut out = Vec::new();
    let mut queue = confu_sdk::EventQueue::new();
    let mut frame = 0;
    while frame < n {
        let (mut l, mut r) = (vec![0.0; block], vec![0.0; block]);
        let transport = Transport {
            playing,
            tempo: 120.0,
            sample_rate: SR as f64,
            frame: frame as u64,
            ..Transport::default()
        };
        let events: Vec<confu_sdk::Event> = hits
            .iter()
            .filter(|&&h| h >= frame && h < frame + block)
            .map(|&h| {
                confu_sdk::Event::new(
                    (h - frame) as u32,
                    EventKind::NoteOn {
                        id: confu_sdk::NoteId(0),
                        pitch: 0.0,
                        velocity: 1.0,
                    },
                )
            })
            .collect();
        d.process(&mut ProcessContext {
            frames: block,
            params,
            events: &events,
            events_out: &mut queue,
            transport: &transport,
            connected_inputs: 0b11,
            inputs: &[&input, &input],
            outputs: &mut [&mut l, &mut r],
        });
        out.extend_from_slice(&l);
        frame += block;
    }
    out.truncate(n);
    out
}

#[test]
fn stopped_or_flat_it_passes_bit_exact() {
    let out = run(&defaults(), false, 4_800, 128);
    assert!(out.iter().all(|&y| y == 0.5));
    let mut p = defaults();
    p[DEPTH] = 0.0;
    let out = run(&p, true, 48_000, 128);
    assert!(out.iter().all(|&y| y == 0.5));
}

#[test]
fn each_beat_ducks_to_the_floor_and_returns_to_unity() {
    // 120 BPM, quarter notes: a period of 24000 frames.
    let mut p = defaults();
    p[DEPTH] = 0.75;
    p[RELEASE] = 0.5;
    let out = run(&p, true, 72_000, 128);
    // Second beat: the bottom of the duck after the fade, unity after
    // the release ends (attack 2% + hold 5% + release 50% = 57%).
    let beat = 24_000;
    let floor = out[beat + beat * 4 / 100];
    assert!((floor - 0.5 * 0.25).abs() < 1e-4, "{floor}");
    assert_eq!(out[beat + beat * 60 / 100], 0.5);
    assert!(out[beat + beat * 30 / 100] < 0.5);
}

#[test]
fn the_render_is_the_same_at_any_block_size() {
    let a = run(&defaults(), true, 50_000, 128);
    let b = run(&defaults(), true, 50_000, 37);
    assert_eq!(a, b);
}

#[test]
fn the_curve_knob_bends_the_release() {
    let shape = |s| Shape::new(1.0, 0.0, 0.0, 1.0, s, 0.0).gain(0.25);
    // A quarter of the way through: the snap is mostly back, the swell
    // has barely moved, the straight line is a quarter back.
    assert!(shape(1.0) > 0.6);
    assert!((shape(0.0) - 0.25).abs() < 1e-6);
    assert!(shape(-1.0) < 0.1);
}

#[test]
fn the_fade_down_never_clicks() {
    let mut p = defaults();
    p[DEPTH] = 1.0;
    p[ATTACK] = 0.0;
    p[RATE] = 0.0; // 1/16
    let out = run(&p, true, 48_000, 64);
    let steepest = out
        .windows(2)
        .fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    // A 1 ms smoothstep from 0.5 to 0: at most 1.5 * 0.5 / 48 per sample.
    assert!(steepest < 0.02, "{steepest}");
}

#[test]
fn notes_restart_the_curve_and_it_rests_between_them() {
    let mut p = defaults();
    p[SOURCE] = 1.0;
    p[DEPTH] = 1.0;
    p[RATE] = 0.0; // 1/16 at 120 BPM: 6000 frames
    let hits = [10_000, 30_000];
    let out = run_with(&p, true, 40_000, 128, &hits);
    // Unity before the first note and after its curve.
    assert_eq!(out[9_000], 0.5);
    assert_eq!(out[20_000], 0.5);
    // Ducked right after each note.
    assert!(out[10_000 + 300] < 0.05, "{}", out[10_300]);
    assert!(out[30_000 + 300] < 0.05);
    // The same at another block size.
    assert_eq!(out, run_with(&p, true, 40_000, 53, &hits));
}

/// Renders a constant 0.5 keyed by `key`'s sound, in blocks of `n`.
fn keyed(params: &[f32], key: &[f32], n: usize) -> Vec<f32> {
    let mut d = Ducker::new();
    d.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: n,
    });
    d.reset(params);
    let input = vec![0.5f32; n];
    let mut out = Vec::new();
    let mut queue = confu_sdk::EventQueue::new();
    for (b, key) in key.chunks_exact(n).enumerate() {
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        let transport = Transport {
            playing: true,
            tempo: 120.0,
            sample_rate: SR as f64,
            frame: (b * n) as u64,
            ..Transport::default()
        };
        d.process(&mut ProcessContext {
            frames: n,
            params,
            events: &[],
            events_out: &mut queue,
            transport: &transport,
            connected_inputs: 0b1111,
            inputs: &[&input, &input, key, key],
            outputs: &mut [&mut l, &mut r],
        });
        out.extend_from_slice(&l);
    }
    out
}

/// A decaying hit of `hz` from `at` on, added into `key`.
fn strike(key: &mut [f32], at: usize, hz: f32) {
    for (i, x) in key[at..].iter_mut().enumerate() {
        let t = i as f32 / SR;
        *x += 0.8 * math::exp(-t * 20.0) * math::cos(core::f32::consts::TAU * hz * t);
    }
}

fn by_key() -> [f32; 10] {
    let mut p = defaults();
    p[SOURCE] = 1.0;
    p[DEPTH] = 1.0;
    p[RATE] = 0.0; // 1/16 at 120 BPM: 6000 frames
    p
}

#[test]
fn each_hit_of_the_keys_sound_ducks_from_its_own_sample() {
    let p = by_key();
    let mut key = vec![0.0; 48_000];
    let hits = [10_007, 34_001];
    for at in hits {
        strike(&mut key, at, 50.0);
    }
    let out = keyed(&p, &key, 96);
    // The same as notes at the same samples: a hit is one hit, however
    // many cycles of its sound pass the level.
    assert_eq!(out, run_with(&p, true, 48_000, 96, &hits));
    assert_eq!(out, keyed(&p, &key, 30), "at any block size");
}

#[test]
fn the_key_level_and_high_pass_choose_the_hits() {
    let mut p = by_key();
    let mut key = vec![0.0; 48_000];
    strike(&mut key, 10_000, 50.0);
    strike(&mut key, 34_000, 4_000.0);
    let ducks = |p: &[f32]| {
        let out = keyed(p, &key, 96);
        [out[10_300] < 0.1, out[34_300] < 0.1]
    };
    assert_eq!(ducks(&p), [true, true]);
    p[KEY_LEVEL] = 0.0;
    assert_eq!(ducks(&p), [false, false], "both under 0 dB");
    p[KEY_LEVEL] = -12.0;
    p[KEY_HPF] = 1_000.0;
    // A sudden start is high too, so the low hit starts softly here.
    for (i, x) in key[10_000..10_960].iter_mut().enumerate() {
        *x *= i as f32 / 960.0;
    }
    let out = keyed(&p, &key, 96);
    assert!(out[10_000..30_000].iter().all(|&x| x == 0.5), "the low one");
    assert!(out[34_300] < 0.1, "the high one still does");
}

#[test]
fn a_hit_in_the_middle_of_a_curve_does_not_click() {
    let p = by_key();
    // The second note lands in the first one's release, still ducked.
    let out = run_with(&p, true, 24_000, 96, &[10_000, 11_000]);
    assert!(out[10_999] < 0.4, "{}", out[10_999]);
    let steepest = out
        .windows(2)
        .fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    assert!(steepest < 0.02, "{steepest}");
    // Then it holds and releases as any other.
    let one = run_with(&p, true, 24_000, 96, &[11_000]);
    assert_eq!(out[11_200..], one[11_200..]);
}
