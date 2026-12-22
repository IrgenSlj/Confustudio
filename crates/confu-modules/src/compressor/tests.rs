//! Tests of the compressor.

extern crate std;
use std::vec;
use std::vec::Vec;

use super::*;

const SR: f32 = 48_000.0;

fn run(params: &[f32], input: &[f32]) -> (Vec<f32>, f32) {
    let mut c = Compressor::new();
    c.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: input.len(),
    });
    c.reset(params);
    let (mut l, mut r) = (vec![0.0; input.len()], vec![0.0; input.len()]);
    let mut queue = confu_sdk::EventQueue::new();
    let transport = confu_sdk::Transport::default();
    c.process(&mut ProcessContext {
        frames: input.len(),
        params,
        events: &[],
        events_out: &mut queue,
        transport: &transport,
        connected_inputs: 0b11,
        inputs: &[input, input],
        outputs: &mut [&mut l, &mut r],
    });
    (l, c.reduction)
}

fn sine(amplitude: f32, n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| amplitude * math::sin(core::f32::consts::TAU * 997.0 * i as f32 / SR))
        .collect()
}

fn defaults() -> [f32; 9] {
    PARAMS.map(|p| p.default)
}

#[test]
fn the_static_curve_matches_the_design_within_a_tenth_of_a_db() {
    for ratio in RATIOS {
        // Far under the knee: nothing. Far over: (1 - 1/R) per dB over.
        assert_eq!(attenuation_db(-30.0, -20.0, ratio), 0.0);
        let over = attenuation_db(-5.0, -20.0, ratio);
        assert!((over - 15.0 * (1.0 - 1.0 / ratio)).abs() < 0.1);
        // At the threshold, the soft knee gives (1 - 1/R) * W / 8.
        let knee = attenuation_db(-20.0, -20.0, ratio);
        assert!((knee - (1.0 - 1.0 / ratio) * KNEE_DB / 8.0).abs() < 1e-4);
    }
}

#[test]
fn quiet_material_passes_bit_exact() {
    let input = sine(0.01, 9_600); // -40 dBFS, under a -14 dB threshold
    let (out, reduction) = run(&defaults(), &input);
    assert_eq!(out, input);
    assert_eq!(reduction, 0.0);
}

#[test]
fn a_loud_tone_settles_to_the_static_curve() {
    let mut p = defaults();
    p[SUPPRESS] = 0.5; // -20 dB
    p[RATIO] = 1.0; // 4:1
    p[ATTACK] = 1.0;
    let input = sine(0.5, 48_000); // peaks at -6 dBFS
    let (out, reduction) = run(&p, &input);
    let expected = attenuation_db(20.0 * math::log10(0.5), -20.0, 4.0);
    // A peak detector on a sine ripples a little within each cycle.
    assert!(
        (reduction - expected).abs() < 0.5,
        "{reduction} vs {expected}"
    );
    let peak = out[40_000..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let want = 0.5 * math::db_to_gain(-expected);
    assert!((peak / want - 1.0).abs() < 0.08, "{peak} vs {want}");
}

#[test]
fn iron_squashes_harder_and_lets_the_attack_through() {
    let mut p = defaults();
    p[SUPPRESS] = 0.7;
    let burst: Vec<f32> = (0..24_000)
        .map(|i| {
            if i < 2_000 {
                0.0
            } else {
                0.8 * math::sin(i as f32 * 0.05)
            }
        })
        .collect();
    let (comrade, _) = run(&p, &burst);
    p[REGIME] = 1.0;
    let (iron, _) = run(&p, &burst);
    let peak = |v: &[f32]| v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    // Feedback reacts to its own output: a hotter first transient...
    assert!(peak(&iron[2_000..2_400]) >= peak(&comrade[2_000..2_400]));
    // ...and a different settled level from the same settings.
    assert!((peak(&iron[20_000..]) - peak(&comrade[20_000..])).abs() > 1e-3);
}

#[test]
fn auto_release_recovers_fast_from_a_hit_and_holds_a_long_note() {
    let mut p = defaults();
    p[SUPPRESS] = 0.6;
    p[AUTO] = 1.0;
    // A 5 ms hit, then quiet: the fast follower lets go.
    let hit: Vec<f32> = (0..24_000)
        .map(|i| if i < 240 { 0.9 } else { 0.0 })
        .collect();
    let (_, after_hit) = run(&p, &hit);
    // A held tone: the slow follower holds the reduction steady.
    let (_, held) = run(&p, &sine(0.9, 48_000));
    assert!(after_hit < 1.0, "a hit lets go: {after_hit} dB");
    assert!(held > 3.0, "a held note stays compressed: {held} dB");
}

#[test]
fn mix_blends_dry_and_compressed() {
    let mut p = defaults();
    p[SUPPRESS] = 1.0;
    p[MIX] = 0.0;
    let input = sine(0.8, 4_800);
    let (dry, _) = run(&p, &input);
    assert_eq!(dry, input, "mix 0 is the dry signal");
}

/// As [`run`], with a key: its sound, or notes `(frame, on, velocity)`.
/// Rendered in blocks of `n`. Returns the gain at each frame on a steady
/// input quiet enough to pass by itself.
fn keyed(params: &[f32], key: &[f32], notes: Option<&[(usize, bool, f32)]>, n: usize) -> Vec<f32> {
    const INPUT: f32 = 0.01;
    let mut c = Compressor::new();
    c.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: n,
    });
    c.reset(params);
    assert!(c.write_data(0, &[f32::from(u8::from(notes.is_some()))]));
    let mut gains = Vec::new();
    let mut queue = confu_sdk::EventQueue::new();
    let transport = confu_sdk::Transport::default();
    let input = vec![INPUT; n];
    for (b, key) in key.chunks_exact(n).enumerate() {
        let events: Vec<_> = notes
            .unwrap_or_default()
            .iter()
            .filter(|(at, ..)| at / n == b)
            .map(|&(at, on, velocity)| {
                let (id, pitch) = (NoteId(1), 0.0);
                let kind = if on {
                    EventKind::NoteOn {
                        id,
                        pitch,
                        velocity,
                    }
                } else {
                    EventKind::NoteOff { id, pitch }
                };
                confu_sdk::Event::new((at % n) as u32, kind)
            })
            .collect();
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        c.process(&mut ProcessContext {
            frames: n,
            params,
            events: &events,
            events_out: &mut queue,
            transport: &transport,
            connected_inputs: if notes.is_some() { 0b11 } else { 0b1111 },
            inputs: &[&input, &input, key, key],
            outputs: &mut [&mut l, &mut r],
        });
        gains.extend(l.iter().map(|y| y / INPUT));
    }
    gains
}

/// A keyed compressor turns down a sound that would pass by itself, from
/// the key's first loud sample on, in either regime.
#[test]
fn a_key_turns_the_sound_down_from_its_first_sample() {
    let mut p = defaults();
    p[SUPPRESS] = 0.6;
    p[ATTACK] = 0.1;
    let mut key = vec![0.0; 9_600];
    key[1_003..5_000].fill(0.9);
    for regime in [0.0, 1.0] {
        p[REGIME] = regime;
        let gains = keyed(&p, &key, None, 96);
        assert!(gains[..1_003].iter().all(|&g| g == 1.0), "before the key");
        assert!(gains[1_003] < 1.0, "on the key: {}", gains[1_003]);
        let want = attenuation_db(20.0 * math::log10(0.9), -24.0, 4.0);
        let got = -20.0 * math::log10(gains[4_000]);
        assert!((got - want).abs() < 0.05, "held: {got} dB, not {want}");
        assert_eq!(gains, keyed(&p, &key, None, 30), "at any block size");
    }
}

/// The detector's high-pass filters the key: a low key loses its hold and
/// a high one keeps it.
#[test]
fn the_high_pass_filters_the_key() {
    let mut p = defaults();
    p[SUPPRESS] = 0.6;
    let tone = |hz: f32| -> Vec<f32> {
        (0..24_000)
            .map(|i| 0.5 * math::sin(core::f32::consts::TAU * hz * i as f32 / SR))
            .collect()
    };
    let deepest = |p: &[f32], hz| {
        let gains = keyed(p, &tone(hz), None, 96);
        gains[12_000..].iter().copied().fold(1.0, f32::min)
    };
    let (low, high) = (deepest(&p, 40.0), deepest(&p, 2_000.0));
    assert!(low < 0.6 && high < 0.6, "both hold it down: {low} {high}");
    p[HPF] = 300.0;
    assert_eq!(deepest(&p, 40.0), 1.0, "from {low}");
    assert!((deepest(&p, 2_000.0) - high).abs() < 0.01);
}

/// A key track's note holds the sound down for as long as it lasts, by its
/// velocity, whatever the high-pass says.
#[test]
fn a_key_note_holds_the_sound_down_by_its_velocity() {
    let mut p = defaults();
    p[SUPPRESS] = 0.6;
    p[ATTACK] = 0.1;
    p[RELEASE] = 50.0;
    p[HPF] = 300.0;
    let silence = vec![0.0; 19_200];
    for velocity in [0.5, 1.0] {
        let notes = [(1_003, true, velocity), (5_000, false, 0.0)];
        let gains = keyed(&p, &silence, Some(&notes), 96);
        assert!(gains[..1_003].iter().all(|&g| g == 1.0));
        assert!(gains[1_003] < 1.0, "from the note's own sample");
        let want = attenuation_db(20.0 * math::log10(velocity), -24.0, 4.0);
        let got = -20.0 * math::log10(gains[4_999]);
        assert!((got - want).abs() < 0.05, "{got} dB, not {want}");
        assert!(gains[5_001] > gains[4_999], "let go");
        assert!(gains[19_000] > 0.99);
        assert_eq!(gains, keyed(&p, &silence, Some(&notes), 30));
    }
}

#[test]
fn another_key_track_lets_go_of_the_note_held() {
    let on = |velocity| EventKind::NoteOn {
        id: NoteId(1),
        pitch: 0.0,
        velocity,
    };
    let mut c = Compressor::new();
    let level = |c: &Compressor| c.notes.map(|held| held.level());
    assert!(c.write_data(0, &[2.0]));
    c.notes.as_mut().unwrap().hear(&on(0.8));
    assert!(c.write_data(0, &[2.0]));
    assert_eq!(level(&c), Some(0.8), "the same key holds on");
    assert!(c.write_data(0, &[3.0]));
    assert_eq!(level(&c), Some(0.0), "another starts afresh");
    assert!(c.write_data(0, &[0.0]));
    assert_eq!(level(&c), None);
}
