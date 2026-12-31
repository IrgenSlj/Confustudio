//! Bands on the middle or the side alone.

extern crate std;
use std::vec::Vec;

use super::*;
use confu_sdk::Transport;

const SR: f32 = 48_000.0;
type Sides = [Vec<f32>; 2];

fn params(set: &[(&str, f32)]) -> Vec<f32> {
    let mut p: Vec<f32> = PARAMS.iter().map(|p| p.default).collect();
    for (id, value) in set {
        p[DESCRIPTOR.param_index(id).unwrap()] = *value;
    }
    p
}

/// Runs `input` in blocks; `turned` takes over from the frame given.
fn run(first: &[f32], turned: Option<(usize, &[f32])>, input: &Sides, block: usize) -> Sides {
    let mut eq = Eq::new();
    eq.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: block,
    });
    eq.reset(first);
    let mut out = [Vec::new(), Vec::new()];
    let mut queue = confu_sdk::EventQueue::new();
    for at in (0..input[0].len()).step_by(block) {
        let end = (at + block).min(input[0].len());
        let frames = end - at;
        let (mut l, mut r) = (std::vec![0.0; frames], std::vec![0.0; frames]);
        let transport = Transport {
            frame: at as u64,
            ..Transport::default()
        };
        eq.process(&mut ProcessContext {
            frames,
            params: turned.filter(|t| t.0 <= at).map_or(first, |t| t.1),
            events: &[],
            events_out: &mut queue,
            transport: &transport,
            connected_inputs: 0b11,
            inputs: &[&input[0][at..end], &input[1][at..end]],
            outputs: &mut [&mut l, &mut r],
        });
        out[0].extend(l);
        out[1].extend(r);
    }
    out
}

fn sine(hz: f32, level: f32, n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| level * math::sin(core::f32::consts::TAU * hz * i as f32 / SR))
        .collect()
}

/// A middle and a side as left and right.
fn wide(mid: &[f32], side: &[f32]) -> Sides {
    let mix = |sign: f32| mid.iter().zip(side).map(|(m, s)| m + sign * s).collect();
    [mix(1.0), mix(-1.0)]
}

/// The level of the middle and of the side of the second half, dB.
fn levels(out: &Sides) -> [f32; 2] {
    let part = |sign: f32| {
        let (l, r) = (&out[0][out[0].len() / 2..], &out[1][out[1].len() / 2..]);
        let power: f32 = l
            .iter()
            .zip(r)
            .map(|(l, r)| (0.5 * (l + sign * r)).powi(2))
            .sum();
        math::gain_to_db((2.0 * power / l.len() as f32).sqrt().max(1.0e-9))
    };
    [part(1.0), part(-1.0)]
}

#[test]
fn mixer_master_dynamics_a_flat_band_on_a_part_passes_bit_for_bit() {
    let input = wide(&sine(997.0, 0.3, 9_600), &sine(3_001.0, 0.2, 9_600));
    for part in [1.0, 2.0] {
        let p = params(&[
            ("b2_on", 1.0),
            ("b4_on", 1.0),
            ("b2_part", part),
            ("b4_part", part),
        ]);
        assert_eq!(run(&p, None, &input, 128), input);
    }
}

#[test]
fn a_band_moves_its_part_alone_as_the_curve_shows() {
    let n = 48_000;
    let input = wide(&sine(800.0, 0.1, n), &sine(800.0, 0.05, n));
    let before = levels(&input);
    let cases = [
        (0.0, 6.0, [6.0, 6.0]),
        (1.0, 6.0, [6.0, 0.0]),
        (2.0, 6.0, [0.0, 6.0]),
        (2.0, -12.0, [0.0, -12.0]),
    ];
    for (part, gain, moved) in cases {
        let p = params(&[("b4_on", 1.0), ("b4_gain", gain), ("b4_part", part)]);
        let after = levels(&run(&p, None, &input, 128));
        let drawn = Response::new(&p, SR).parts_db(800.0);
        for k in 0..2 {
            assert!((after[k] - before[k] - moved[k]).abs() < 0.05, "{after:?}");
            assert!((drawn[k] - moved[k]).abs() < 0.05, "{drawn:?}");
        }
    }
}

#[test]
fn a_low_cut_on_the_side_leaves_a_mono_low_end() {
    let n = 48_000;
    let input = wide(&sine(40.0, 0.2, n), &sine(40.0, 0.2, n));
    let p = params(&[("b1_on", 1.0), ("b1_freq", 150.0), ("b1_part", 2.0)]);
    let (before, after) = (levels(&input), levels(&run(&p, None, &input, 128)));
    assert!((after[0] - before[0]).abs() < 0.01, "{after:?}");
    assert!(after[1] - before[1] < -40.0, "{after:?}");
}

#[test]
fn a_dynamic_band_on_the_side_hears_the_side() {
    let n = 48_000;
    let p = params(&[
        ("b4_on", 1.0),
        ("b4_dyn", -12.0),
        ("b4_thresh", -40.0),
        ("b4_part", 2.0),
    ]);
    let cut = |mid: f32, side: f32| {
        let input = wide(&sine(800.0, mid, n), &sine(800.0, side, n));
        levels(&run(&p, None, &input, 128))[1] - levels(&input)[1]
    };
    assert!(cut(0.5, 0.001).abs() < 0.05, "a loud middle moves nothing");
    assert!(cut(0.001, 0.5) < -11.0, "a loud side does");
}

#[test]
fn a_part_turned_while_it_plays_changes_over_without_a_click() {
    let n = 48_000;
    let input = wide(&sine(100.0, 0.25, n), &sine(100.0, 0.25, n));
    let step = |v: &[f32]| {
        v.windows(3)
            .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
            .fold(0.0, f32::max)
    };
    let band = |on, part| params(&[("b2_on", on), ("b2_gain", 12.0), ("b2_part", part)]);
    // No louder than the fade of the band's own switch.
    let off = run(&band(1.0, 0.0), Some((9_600, &band(0.0, 0.0))), &input, 64);
    for (from, to) in [(0.0, 1.0), (1.0, 2.0), (2.0, 0.0)] {
        let (a, b) = (band(1.0, from), band(1.0, to));
        let out = run(&a, Some((9_600, &b)), &input, 64);
        for side in &out {
            let (loud, own) = (step(side), step(&off[0]));
            assert!(loud < 1.02 * own, "{from} to {to}: {loud} over {own}");
        }
        assert_eq!(out, run(&a, Some((9_600, &b)), &input, 32), "any block");
        let end = levels(&out);
        let there = levels(&run(&b, None, &input, 64));
        assert!((0..2).all(|k| (end[k] - there[k]).abs() < 0.05), "{end:?}");
    }
}

#[test]
fn boosts_on_two_parts_do_not_add_up_at_the_ceiling() {
    let p = |part| {
        params(&[
            ("b3_on", 1.0),
            ("b3_freq", 800.0),
            ("b3_gain", 24.0),
            ("b3_part", 1.0),
            ("b4_on", 1.0),
            ("b4_gain", 24.0),
            ("b4_part", part),
            ("output", 24.0),
        ])
    };
    let peak = |part| {
        let [mid, side] = Response::new(&p(part), SR).parts_db(800.0);
        mid.max(side)
    };
    assert!((peak(2.0) - CEILING_DB).abs() < 0.1, "each has its own");
    assert!((peak(1.0) - CEILING_DB).abs() < 0.1, "both on one are held");
    let level = |part| Response::new(&p(part), SR).level;
    assert!((level(2.0) - 24.0).abs() < 0.1 && level(1.0) < 1.0);
}
