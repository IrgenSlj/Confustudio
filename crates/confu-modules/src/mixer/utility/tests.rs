extern crate std;
use std::{vec, vec::Vec};

use super::super::*;

const SR: f32 = 48_000.0;
/// Two seconds: the second one holds whole cycles of any tone in Hz.
const N: usize = 96_000;

fn id(id: &str) -> usize {
    DESCRIPTOR
        .param_index(id)
        .unwrap_or_else(|| panic!("no {id}"))
}

fn with(set: &[(&str, f32)]) -> Vec<f32> {
    let mut params: Vec<f32> = DESCRIPTOR.params.iter().map(|p| p.default).collect();
    for &(name, value) in set {
        params[id(name)] = DESCRIPTOR.params[id(name)].clamp(value);
    }
    params
}

fn sine(freq: f32) -> Vec<f32> {
    let step = core::f64::consts::TAU * f64::from(freq) / f64::from(SR);
    (0..N)
        .map(|i| (libm::sin(step * i as f64) * 0.5) as f32)
        .collect()
}

/// Channel 1 played in blocks of `block`: its input is mono when there is
/// one side, and `params_at` gives the settings each block starts with.
fn play(input: &[&[f32]], block: usize, params_at: impl Fn(usize) -> Vec<f32>) -> [Vec<f32>; 2] {
    let mut mixer = Mixer::new();
    mixer.reset(&params_at(0));
    let transport = confu_sdk::Transport::default();
    let mut events = confu_sdk::EventQueue::new();
    let mut out = [vec![0.0; N], vec![0.0; N]];
    let silence = vec![0.0; block];
    for start in (0..N).step_by(block) {
        let end = (start + block).min(N);
        let mut inputs: Vec<&[f32]> = vec![&silence[..end - start]; 3 * CHANNELS];
        let stereo = input.len() == 2;
        for (side, sound) in input.iter().enumerate() {
            inputs[if stereo { CHANNELS + side } else { 0 }] = &sound[start..end];
        }
        let [left, right] = &mut out;
        mixer.process(&mut ProcessContext {
            frames: end - start,
            params: &params_at(start),
            events: &[],
            events_out: &mut events,
            transport: &transport,
            connected_inputs: if stereo { 3 << CHANNELS } else { 1 },
            inputs: &inputs,
            outputs: &mut [&mut left[start..end], &mut right[start..end]],
        });
    }
    out
}

fn still(input: &[&[f32]], set: &[(&str, f32)]) -> [Vec<f32>; 2] {
    play(input, 128, |_| with(set))
}

/// Level of the settled half against that of `of`, in dB.
fn change(x: &[f32], of: &[f32]) -> f32 {
    let power = |x: &[f32]| x[N / 2..].iter().map(|x| f64::from(x * x)).sum::<f64>();
    (10.0 * libm::log10(power(x).max(1e-30) / power(of))) as f32
}

fn near(what: &str, got: f32, want: f32, within: f32) {
    assert!(
        (got - want).abs() <= within,
        "{what}: {got:.2} for {want:.2}"
    );
}

/// Settings that are off change no bit, wherever their other knobs stand.
#[test]
fn a_channel_at_rest_passes_its_input_bit_for_bit() {
    let (left, right) = (sine(97.0), sine(1_301.0));
    for law in 0..4 {
        let rest = [("pan_law", law as f32), ("ch1_low_cut_freq", 300.0)];
        let out = still(&[&left, &right], &rest);
        assert!(out == [left.clone(), right.clone()], "stereo, law {law}");
    }
    let mono = still(&[&left], &[("ch1_width", 0.0), ("ch1_mono_below", 300.0)]);
    let whole = still(&[&left], &[("pan_law", 0.0)]);
    assert!(whole == [left.clone(), left.clone()], "mono, 0 dB law");
    assert!(mono == still(&[&left], &[]), "a mono channel has no width");
}

#[test]
fn trim_sets_the_input_and_polarity_turns_it_over() {
    let tone = sine(440.0);
    let [plain, _] = still(&[&tone], &[]);
    for db in [-24.0, -6.0, 6.0, 24.0] {
        let [out, _] = still(&[&tone], &[("ch1_trim", db)]);
        near("trim", change(&out, &plain), db, 0.01);
    }
    let [out, _] = still(&[&tone], &[("ch1_polarity", 1.0)]);
    assert!(out.iter().zip(&plain).all(|(a, b)| *a == -b), "turned over");
    // Before the channel's EQ and its meters: a flipped double cancels.
    let both = still(&[&tone, &tone], &[("ch1_polarity", 1.0)]);
    assert!(
        both.iter()
            .all(|side| side.iter().zip(&tone).all(|(a, b)| *a == -b))
    );
}

/// A Butterworth high-pass's level `octaves` above its corner, in dB.
fn butterworth(order: i32, octaves: i32) -> f32 {
    -10.0 * libm::log10f(1.0 + libm::exp2f((-2 * order * octaves) as f32))
}

/// Both slopes are 3 dB down at the corner, at both ends of its range,
/// then fall 12 or 24 dB an octave; the sound above passes.
#[test]
fn the_low_cut_has_two_slopes_from_20_to_300_hz() {
    let range = &DESCRIPTOR.params[id("ch1_low_cut_freq")];
    assert_eq!((range.min, range.max), (20.0, 300.0));
    assert!((butterworth(2, -1) + 12.3).abs() < 0.01);
    assert!((butterworth(4, -1) + 24.1).abs() < 0.01);
    for (slope, order) in [(1.0, 2), (2.0, 4)] {
        for corner in [20.0, 80.0, 300.0] {
            let set = [("ch1_low_cut", slope), ("ch1_low_cut_freq", corner)];
            for octaves in [-2, -1, 0, 3] {
                let freq = corner * libm::exp2f(octaves as f32);
                let want = butterworth(order, octaves);
                let tone = sine(freq);
                let what = std::format!("{slope}: {freq} Hz through {corner} Hz");
                let [mono, _] = still(&[&tone], &set);
                let [plain, _] = still(&[&tone], &[]);
                near(&what, change(&mono, &plain), want, 0.05);
                let [left, right] = still(&[&tone, &tone], &set);
                near(&what, change(&left, &tone), want, 0.05);
                assert_eq!(left, right);
            }
        }
    }
}

#[test]
fn width_scales_the_sides_and_leaves_the_middle() {
    let (left, right) = (sine(220.0), sine(3_000.0));
    let sum =
        |[l, r]: &[Vec<f32>; 2]| -> Vec<f32> { l.iter().zip(r).map(|(l, r)| l + r).collect() };
    let gap =
        |[l, r]: &[Vec<f32>; 2]| -> Vec<f32> { l.iter().zip(r).map(|(l, r)| l - r).collect() };
    let plain = [left.clone(), right.clone()];
    for (width, db) in [(0.5, -6.02), (1.5, 3.52), (2.0, 6.02)] {
        let out = still(&[&left, &right], &[("ch1_width", width)]);
        near("sides", change(&gap(&out), &gap(&plain)), db, 0.01);
        near("middle", change(&sum(&out), &sum(&plain)), 0.0, 0.001);
    }
    let [l, r] = still(&[&left, &right], &[("ch1_width", 0.0)]);
    assert_eq!(l, r, "no width is mono");
}

/// Below the set frequency only the middle is left; above it the sides
/// stay, and the middle passes everywhere.
#[test]
fn the_bass_is_mono_below_the_set_frequency() {
    let set = [("ch1_mono_below", 120.0)];
    for octaves in [-2, -1, 0, 3] {
        let want = butterworth(4, octaves);
        let freq = 120.0 * libm::exp2f(octaves as f32);
        let tone = sine(freq);
        let turned: Vec<f32> = tone.iter().map(|x| -x).collect();
        let [side, _] = still(&[&tone, &turned], &set);
        near(&std::format!("{freq} Hz"), change(&side, &tone), want, 0.05);
        let [middle, _] = still(&[&tone, &tone], &set);
        assert_eq!(middle, tone, "{freq} Hz in the middle");
    }
}

#[test]
fn the_song_sets_what_the_centre_of_a_mono_channel_loses() {
    let tone = sine(440.0);
    let turned = [sine(97.0), sine(1_301.0)];
    let halfway = still(&[&turned[0], &turned[1]], &[("ch1_pan", 0.5)]);
    for (law, centre) in [(0.0, 0.0), (1.0, -3.01), (2.0, -4.5), (3.0, -6.02)] {
        let at = |pan| still(&[&tone], &[("pan_law", law), ("ch1_pan", pan)]);
        for side in &at(0.0) {
            near("centre", change(side, &tone), centre, 0.02);
        }
        let [left, right] = at(-1.0);
        near("the near side", change(&left, &tone), 0.0, 0.001);
        assert!(change(&right, &tone) < -100.0, "the far side is silent");
        let [near_side, far] = at(-0.5).map(|side| change(&side, &tone));
        assert!(
            near_side >= centre && far < centre,
            "between: {near_side} {far}"
        );
        let set = [("pan_law", law), ("ch1_pan", 0.5)];
        let same = still(&[&turned[0], &turned[1]], &set) == halfway;
        assert!(same, "a stereo channel's balance is the same in every law");
    }
}

/// Every utility moves without a click and lands in the same place for any
/// block size.
#[test]
fn utilities_change_smoothly() {
    let (left, right) = (sine(90.0), sine(140.0));
    let step = |out: &[Vec<f32>; 2]| {
        let steps = |x: &Vec<f32>| {
            (x.windows(3))
                .map(|w| (w[0] - 2.0 * w[1] + w[2]).abs())
                .fold(0.0, f32::max)
        };
        out.iter().map(steps).fold(0.0, f32::max)
    };
    for (name, value) in [
        ("ch1_trim", 12.0),
        ("ch1_polarity", 1.0),
        ("ch1_low_cut", 1.0),
        ("ch1_low_cut", 2.0),
        ("ch1_width", 0.0),
        ("ch1_mono_below", 300.0),
        ("pan_law", 3.0),
    ] {
        // On at a quarter of the way, off again at half.
        let set = |at: usize| match at {
            24_000..48_000 => with(&[(name, value)]),
            _ => with(&[]),
        };
        let out = play(&[&left, &right], 120, set);
        assert!(step(&out) < 0.006, "{name} steps by {}", step(&out));
        assert!(out[0][95_000..] == left[95_000..], "{name} is off again");
        let mono = play(&[&left], 120, set);
        assert!(step(&mono) < 0.006, "{name} steps by {}", step(&mono));
        for block in [8, 1_000] {
            let same = play(&[&left, &right], block, set) == out;
            assert!(same, "{name} in blocks of {block}");
        }
    }
}
