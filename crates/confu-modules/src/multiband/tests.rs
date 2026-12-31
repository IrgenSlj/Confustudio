//! Tests of Coalition.

extern crate std;
use std::vec;
use std::vec::Vec;

use super::*;

const SR: f32 = 48_000.0;
const REST: [f32; 4] = [0.0; 4];

/// The left side of `input` through a new one, in blocks of `block`.
fn run(params: &[f32], input: &[f32], block: usize) -> (Vec<f32>, Multiband) {
    let mut m = Multiband::default();
    m.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: block,
    });
    m.reset(params);
    let mut out = Vec::new();
    let mut queue = confu_sdk::EventQueue::new();
    let mut transport = confu_sdk::Transport::default();
    for part in input.chunks(block) {
        let (mut l, mut r) = (vec![0.0; part.len()], vec![0.0; part.len()]);
        m.process(&mut ProcessContext {
            frames: part.len(),
            params,
            events: &[],
            events_out: &mut queue,
            transport: &transport,
            connected_inputs: 0b11,
            inputs: &[part, part],
            outputs: &mut [&mut l, &mut r],
        });
        assert_eq!(l, r);
        transport.frame += part.len() as u64;
        out.extend(l);
    }
    (out, m)
}

fn sine(hz: f32, amplitude: f32, seconds: f32) -> Vec<f32> {
    (0..(seconds * SR) as usize)
        .map(|i| amplitude * math::sin(core::f32::consts::TAU * hz * i as f32 / SR))
        .collect()
}

/// The amplitude at `hz` of the last half second.
fn amplitude(signal: &[f32], hz: f64) -> f64 {
    let part = &signal[signal.len() - (SR / 2.0) as usize..];
    let step = core::f64::consts::TAU * hz / f64::from(SR);
    let (mut re, mut im, mut all) = (0.0, 0.0, 0.0);
    for (i, &x) in part.iter().enumerate() {
        let (at, i) = (i as f64 / part.len() as f64, i as f64);
        // A Blackman–Harris window: what leaks lies 92 dB down.
        let c = |n: f64| libm::cos(core::f64::consts::TAU * n * at);
        let w = 0.358_75 - 0.488_29 * c(1.0) + 0.141_28 * c(2.0) - 0.011_68 * c(3.0);
        re += w * f64::from(x) * libm::cos(step * i);
        im += w * f64::from(x) * libm::sin(step * i);
        all += w;
    }
    2.0 * libm::sqrt(re * re + im * im) / all
}

fn db(ratio: f64) -> f64 {
    20.0 * libm::log10(ratio)
}

fn noise(n: usize, amplitude: f32) -> Vec<f32> {
    let mut seed = 1_u32;
    (0..n)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            amplitude * (seed as f32 / u32::MAX as f32 * 2.0 - 1.0)
        })
        .collect()
}

#[test]
fn mixer_master_dynamics_at_rest_what_comes_in_goes_out_bit_for_bit() {
    let input = noise(48_000, 1.0);
    let (out, m) = run(&REST, &input, 128);
    assert_eq!(out, input);
    // And with the bands set, while the music stays under what they hold.
    let quiet = noise(48_000, 0.001);
    let (out, _) = run(&[0.5, 0.5, 0.5, 0.0], &quiet, 128);
    assert_eq!(out, quiet);
    assert!(m.at_rest());
}

#[test]
fn each_band_holds_back_its_own_by_what_its_curve_says() {
    // Not 12 kHz: four samples a round, and none need fall on its peak.
    for (band, hz) in [(0, 30.0), (1, 550.0), (2, 11_300.0)] {
        let mut params = REST;
        params[band] = 0.5;
        let input = sine(hz, 0.5, 2.0);
        let (out, _) = run(&params, &input, 128);
        let got = db(amplitude(&out, f64::from(hz)) / 0.5);
        let wanted = -f64::from(attenuation_db(20.0 * math::log10(0.5), -18.0, RATIO));
        assert!(
            (got - wanted).abs() < 0.5,
            "{hz} Hz: {got:.2} dB, wanted {wanted:.2}"
        );
    }
}

#[test]
fn a_band_leaves_the_others_alone() {
    // A loud low note, held back, beside a quiet high one.
    let (low, high) = (sine(40.0, 0.7, 2.0), sine(9_000.0, 0.05, 2.0));
    let input: Vec<f32> = low.iter().zip(&high).map(|(a, b)| a + b).collect();
    let (out, _) = run(&[0.6, 0.0, 0.0, 0.0], &input, 128);
    let left = |hz: f64, was: f64| db(amplitude(&out, hz) / was);
    assert!(left(40.0, 0.7) < -8.0, "{:.2}", left(40.0, 0.7));
    assert!(
        left(9_000.0, 0.05).abs() < 0.1,
        "{:.2}",
        left(9_000.0, 0.05)
    );
}

#[test]
fn the_moving_shelves_add_no_tones_of_their_own() {
    // The chunks come 1,500 times a second: beside that, all is the note's.
    let input = sine(50.0, 0.7, 2.0);
    let (out, _) = run(&[0.6, 0.0, 0.0, 0.0], &input, 128);
    for hz in [1_450.0, 1_500.0, 1_550.0, 2_950.0, 3_000.0, 3_050.0] {
        let tone = db(amplitude(&out, hz) / 0.7);
        assert!(tone < -80.0, "{hz} Hz at {tone:.1} dB");
    }
}

#[test]
fn a_hit_moves_the_gain_without_a_click() {
    // Silence, then a loud low note from its zero crossing: no sample may
    // leap further than the note's own steepest.
    let mut input = vec![0.0; 4_800];
    input.extend(sine(50.0, 0.9, 0.5));
    let (out, _) = run(&[1.0, 1.0, 1.0, 0.0], &input, 128);
    let steepest = |s: &[f32]| {
        s.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    };
    assert!(steepest(&out) <= steepest(&input) * 1.01);
}

#[test]
fn the_hosts_blocks_do_not_matter() {
    let input = noise(24_000, 0.8);
    let params = [0.7, 0.4, 0.6, 3.0];
    assert_eq!(run(&params, &input, 128).0, run(&params, &input, 441).0);
}

#[test]
fn after_the_music_it_comes_to_rest() {
    let mut input = noise(24_000, 0.8);
    input.extend(vec![0.0; 5 * 48_000]);
    let (out, m) = run(&[1.0, 1.0, 1.0, 0.0], &input, 128);
    assert!(m.at_rest());
    assert_eq!(out.last(), Some(&0.0));
}
