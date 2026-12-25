//! Render checks for the mixer's sound colour effects: what a channel's
//! filter knob does with one of their keys lit.

use super::mx1_console::{Desk, RATE};
use super::mx1_rack::{knock, near, repeat};

const FILTER: f32 = 1.0;
const SWEEP: f32 = 2.0;
const NOISE: f32 = 3.0;
const DUB: f32 = 4.0;

fn colour(effect: f32, parameter: f32, knob: f32) -> Desk {
    Desk::new(&[
        ("scfx_effect", effect),
        ("scfx_parameter", parameter),
        ("ch1_filter", knob),
    ])
}

fn tone(hz: f32, frames: usize) -> Vec<f32> {
    let step = hz * core::f32::consts::TAU / RATE as f32;
    (0..frames).map(|i| (i as f32 * step).sin() * 0.3).collect()
}

/// How loud `heard` is after its first tenth of a second, in dB.
fn loud(heard: &[f32]) -> f32 {
    let heard = &heard[RATE / 10..];
    10.0 * (heard.iter().map(|x| x * x).sum::<f32>() / heard.len() as f32 + 1e-12).log10()
}

/// What the effect does to a tone, in dB.
fn gain(effect: f32, parameter: f32, knob: f32, hz: f32) -> f32 {
    let signal = tone(hz, RATE / 2);
    let plain = loud(&Desk::new(&[]).hear(&signal));
    loud(&colour(effect, parameter, knob).hear(&signal)) - plain
}

#[test]
fn mx1_colour_does_nothing_while_the_knob_is_centred() {
    let signal = tone(300.0, RATE / 4);
    let plain = Desk::new(&[]).hear(&signal);
    for effect in [FILTER, SWEEP, NOISE, DUB] {
        assert!(colour(effect, 1.0, 0.0).hear(&signal) == plain, "{effect}");
    }
}

#[test]
fn mx1_colour_filter_rings_at_its_corner_as_parameter_says() {
    let signal = tone(300.0, RATE / 4);
    let without = colour(0.0, 1.0, -0.5).hear(&signal);
    assert!(colour(FILTER, 0.0, -0.5).hear(&signal) == without);
    // Half way down the low-pass stands near 1,300 Hz.
    let corner = |parameter| gain(FILTER, parameter, -0.5, 1_300.0);
    assert!(corner(1.0) > corner(0.0) + 12.0, "{}", corner(1.0));
    assert!(gain(FILTER, 1.0, -0.5, 8_000.0) < -20.0);
}

#[test]
fn mx1_colour_sweep_cuts_a_hole_or_leaves_only_what_was_in_it() {
    // PARAMETER in the middle stands near 1,265 Hz.
    let [hole, beside] = [1_265.0, 100.0].map(|hz| gain(SWEEP, 0.5, -0.5, hz));
    assert!(hole < -20.0 && beside > -3.0, "{hole} {beside}");
    let [band, beside] = [1_265.0, 100.0].map(|hz| gain(SWEEP, 0.5, 1.0, hz));
    assert!(band > -1.0 && beside < -20.0, "{band} {beside}");
    let moved = gain(SWEEP, 0.0, -0.5, 200.0);
    assert!(moved < -20.0, "PARAMETER moves it: {moved}");
}

#[test]
fn mx1_colour_noise_comes_in_with_the_knob_and_parameter() {
    let silence = vec![0.0; RATE / 2];
    let heard = |parameter, knob| colour(NOISE, parameter, knob).hear(&silence);
    let [soft, full] = [0.3, 1.0].map(|parameter| loud(&heard(parameter, 0.5)));
    assert!(full > soft + 12.0 && full > -30.0 && full < -6.0, "{full}");
    assert_eq!(heard(0.0, 0.5), silence);
    // Left it is dark, right it is thin and bright.
    let rough = |heard: Vec<f32>| {
        let steps: Vec<_> = heard.windows(2).map(|w| w[1] - w[0]).collect();
        loud(&steps) - loud(&heard)
    };
    assert!(rough(heard(1.0, 0.8)) > rough(heard(1.0, -0.8)) + 20.0);
}

#[test]
fn mx1_colour_dub_echo_repeats_at_the_channels_tempo_and_rings_out() {
    let mut desk = colour(DUB, 0.5, -0.5);
    desk.tempo = Some(100.0);
    desk.hear(&vec![0.0; 4 * RATE]);
    let heard = desk.hear(&knock(RATE, 100));
    near(repeat(&heard, 100), 0.45);
    // The key goes out: what was sent still sounds, and then nothing.
    desk.turn("scfx_effect", 0.0);
    let tail = desk.hear(&vec![0.0; RATE]);
    assert!(tail.iter().any(|x| x.abs() > 1e-3));
    desk.hear(&vec![0.0; 60 * RATE]);
    let signal = tone(300.0, RATE / 4);
    let plain = colour(0.0, 0.5, -0.5).hear(&signal);
    assert!(desk.hear(&signal) == plain, "rung out");
}

/// A knob thrown from end to end, or PARAMETER under it, does not click.
#[test]
fn mx1_colour_a_thrown_knob_does_not_click() {
    let signal = tone(220.0, RATE / 5);
    let step = |heard: &[f32]| (heard.windows(2)).fold(0.0_f32, |m, w| m.max((w[1] - w[0]).abs()));
    let own = step(&signal);
    for effect in [0.0, FILTER, SWEEP] {
        for (id, from, to) in [
            ("ch1_filter", -1.0, 1.0),
            ("ch1_filter", 1.0, -1.0),
            ("ch1_filter", -0.4, -0.9),
            ("scfx_parameter", 0.0, 1.0),
        ] {
            let mut desk = colour(effect, 0.5, -0.5);
            desk.turn(id, from);
            let before = desk.hear(&signal);
            desk.turn(id, to);
            let moved = [&before[before.len() - 64..], &desk.hear(&signal)[..2_400]].concat();
            let most = step(&moved);
            assert!(most < 3.0 * own, "{effect} {id} to {to}: {most} for {own}");
        }
    }
}

/// The first echo after a start does not slide in from another time.
#[test]
fn mx1_colour_dub_echo_repeats_in_time_from_the_first_knock() {
    let heard = colour(DUB, 0.5, -0.5).hear(&knock(RATE, 100));
    near(repeat(&heard, 100), 0.375);
}

/// Whether all of it is heard the same in blocks of any size, and a change of
/// the effect under a turned knob does not click.
#[test]
fn mx1_colour_changes_without_clicks_in_blocks_of_any_size() {
    let render = |block: usize| {
        let mut desk = colour(FILTER, 0.5, -0.6);
        desk.block = block;
        desk.tempo = Some(100.0);
        let signal = tone(110.0, RATE / 10);
        let mut heard = desk.hear(&signal);
        for effect in [SWEEP, DUB, 0.0, NOISE, FILTER, DUB] {
            desk.turn("scfx_effect", effect);
            heard.extend(desk.hear(&signal));
        }
        heard
    };
    let whole = render(960);
    for block in [1, 32, 96] {
        assert!(render(block) == whole, "blocks of {block}");
    }
    // The noise aside, no step is far over the tone's own, 0.0043.
    let most = |heard: &[f32]| (heard.windows(2)).fold(0.0_f32, |m, w| m.max((w[1] - w[0]).abs()));
    let most = most(&whole[..RATE * 4 / 10]);
    assert!(most < 0.012, "{most}");
}
