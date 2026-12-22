extern crate std;
use std::vec;
use std::vec::Vec;

use super::*;
use confu_sdk::Transport;

const SR: f32 = 48_000.0;

fn defaults() -> Vec<f32> {
    PARAMS.iter().map(|p| p.default).collect()
}

fn index(id: &str) -> usize {
    DESCRIPTOR.param_index(id).unwrap()
}

fn response_db(params: &[f32], freq_hz: f32, sample_rate: f32) -> f32 {
    Response::new(params, sample_rate).db(freq_hz)
}

fn sine(f: f32, n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| 0.25 * math::sin(core::f32::consts::TAU * f * i as f32 / SR))
        .collect()
}

fn run(params: &[f32], input: &[f32], block: usize) -> Vec<f32> {
    let mut eq = Eq::new();
    eq.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: block,
    });
    eq.reset(params);
    let mut out = Vec::new();
    let mut queue = confu_sdk::EventQueue::new();
    for (n, chunk) in input.chunks(block).enumerate() {
        let (mut l, mut r) = (vec![0.0; chunk.len()], vec![0.0; chunk.len()]);
        let transport = Transport {
            frame: (n * block) as u64,
            ..Transport::default()
        };
        eq.process(&mut ProcessContext {
            frames: chunk.len(),
            params,
            events: &[],
            events_out: &mut queue,
            transport: &transport,
            connected_inputs: 0b11,
            inputs: &[chunk, chunk],
            outputs: &mut [&mut l, &mut r],
        });
        out.extend_from_slice(&l);
    }
    out
}

fn peak(v: &[f32]) -> f32 {
    v.iter().fold(0.0f32, |m, x| m.max(x.abs()))
}

#[test]
fn every_band_off_passes_bit_exact() {
    let input = sine(997.0, 9_600);
    assert_eq!(run(&defaults(), &input, 128), input);
    // A band on at 0 dB is flat too.
    let mut p = defaults();
    p[index("b4_on")] = 1.0;
    assert_eq!(run(&p, &input, 128), input);
}

#[test]
fn the_sound_follows_the_drawn_curve() {
    let mut p = defaults();
    p[index("b4_on")] = 1.0;
    p[index("b4_freq")] = 1_000.0;
    p[index("b4_gain")] = 9.0;
    p[index("b1_on")] = 1.0;
    p[index("b1_freq")] = 120.0;
    p[index("b7_on")] = 1.0;
    p[index("b7_gain")] = -6.0;
    for f in [60.0, 997.0, 12_000.0] {
        let out = run(&p, &sine(f, 48_000), 128);
        // RMS, not peak: at 12 kHz there are only four samples a cycle.
        let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
        let input = sine(f, 48_000);
        let measured = 20.0 * math::log10(rms(&out[24_000..]) / rms(&input[24_000..]));
        let drawn = response_db(&p, f, SR);
        assert!(
            (measured - drawn).abs() < 0.1,
            "{f} Hz: measured {measured:.2} dB, curve {drawn:.2} dB"
        );
    }
}

#[test]
fn cuts_steepen_with_the_slope() {
    let mut p = defaults();
    p[index("b8_on")] = 1.0;
    p[index("b8_freq")] = 1_000.0;
    let octave = |p: &[f32]| response_db(p, 2_000.0, SR) - response_db(p, 4_000.0, SR);
    for (slope, want) in [(0.0, 12.0), (1.0, 24.0), (2.0, 48.0)] {
        p[index("b8_slope")] = slope;
        assert!((octave(&p) - want).abs() < 2.0, "{want}: {}", octave(&p));
        // Butterworth: -3 dB at the corner at every slope.
        assert!((response_db(&p, 1_000.0, SR) + 3.01).abs() < 0.1);
    }
}

#[test]
fn the_render_is_the_same_at_any_block_size_while_bands_glide() {
    let mut p = defaults();
    p[index("b3_on")] = 1.0;
    p[index("b3_gain")] = 12.0;
    p[index("b1_on")] = 1.0;
    let input = sine(250.0, 20_000);
    assert_eq!(run(&p, &input, 128), run(&p, &input, 37));
}

#[test]
fn switching_a_band_on_fades_in_without_a_click() {
    // Engage a +18 dB bell mid-tone: the jump between samples stays small.
    let mut eq = Eq::new();
    let mut p = defaults();
    eq.reset(&p);
    let input = sine(997.0, 9_600);
    let mut queue = confu_sdk::EventQueue::new();
    let mut out = Vec::new();
    for (n, chunk) in input.chunks(128).enumerate() {
        if n == 20 {
            p[index("b4_on")] = 1.0;
            p[index("b4_freq")] = 1_000.0;
            p[index("b4_gain")] = 18.0;
        }
        let (mut l, mut r) = (vec![0.0; chunk.len()], vec![0.0; chunk.len()]);
        let transport = Transport {
            frame: (n * 128) as u64,
            ..Transport::default()
        };
        eq.process(&mut ProcessContext {
            frames: chunk.len(),
            params: &p,
            events: &[],
            events_out: &mut queue,
            transport: &transport,
            connected_inputs: 0b11,
            inputs: &[chunk, chunk],
            outputs: &mut [&mut l, &mut r],
        });
        out.extend_from_slice(&l);
    }
    let step = out
        .windows(2)
        .fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    // A 997 Hz sine at +18 dB moves at most ~0.26 per sample.
    assert!(step < 0.3, "{step}");
    assert!(
        peak(&out[8_000..]) > 1.9,
        "the bell is in: {}",
        peak(&out[8_000..])
    );
}

fn rms(v: &[f32]) -> f32 {
    (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt()
}

fn tone(f: f32, amplitude: f32, n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| amplitude * math::sin(core::f32::consts::TAU * f * i as f32 / SR))
        .collect()
}

/// Band 5 at 2.5 kHz, on and flat, with a Dyn range and a −30 dB threshold.
fn dynamic_bell(range: f32) -> Vec<f32> {
    let mut p = defaults();
    p[index("b5_on")] = 1.0;
    p[index("b5_freq")] = 2_500.0;
    p[index("b5_q")] = 2.0;
    p[index("b5_dyn")] = range;
    p[index("b5_thresh")] = -30.0;
    p
}

fn gain_db(p: &[f32], f: f32, amplitude: f32) -> f32 {
    let input = tone(f, amplitude, 24_000);
    let out = run(p, &input, 128);
    20.0 * math::log10(rms(&out[12_000..]) / rms(&input[12_000..]))
}

#[test]
fn the_knee_moves_a_band_one_db_per_two_over_up_to_the_range() {
    assert_eq!(dynamic_db(-40.0, -30.0, -12.0), 0.0);
    assert!((dynamic_db(-10.0, -30.0, -12.0) + 10.0).abs() < 1e-5);
    assert!((dynamic_db(0.0, -30.0, -12.0) + 12.0).abs() < 1e-5);
    assert!((dynamic_db(-10.0, -30.0, 6.0) - 6.0).abs() < 1e-5);
    // Continuous through the knee.
    let at = |o: f32| dynamic_db(-30.0 + o, -30.0, -24.0);
    assert!((at(3.0) - at(2.999)).abs() < 1e-3 && at(-3.0) == 0.0);
}

#[test]
fn a_quiet_band_is_untouched_and_dyn_zero_is_the_static_eq() {
    // −46 dBFS at 2.5 kHz: under the threshold, bit-exact.
    let input = tone(2_500.0, 0.005, 9_600);
    assert_eq!(run(&dynamic_bell(-12.0), &input, 128), input);
    let mut p = dynamic_bell(0.0);
    p[index("b5_gain")] = 6.0;
    let mut static_eq = defaults();
    static_eq[index("b5_on")] = 1.0;
    static_eq[index("b5_freq")] = 2_500.0;
    static_eq[index("b5_q")] = 2.0;
    static_eq[index("b5_gain")] = 6.0;
    let input = tone(2_500.0, 0.5, 9_600);
    assert_eq!(run(&p, &input, 128), run(&static_eq, &input, 128));
}

#[test]
fn a_loud_band_is_cut_only_while_it_rings_and_lifted_when_asked() {
    // −6 dBFS: 24 dB over, so −12 dB (the range) or +6 (the range).
    let cut = gain_db(&dynamic_bell(-12.0), 2_500.0, 0.5);
    assert!((cut + 12.0).abs() < 1.0, "cut {cut} dB");
    let lift = gain_db(&dynamic_bell(6.0), 2_500.0, 0.5);
    assert!((lift - 6.0).abs() < 1.0, "lift {lift} dB");
    // −18 dBFS: 12 dB over, so about −6.
    let half = gain_db(&dynamic_bell(-12.0), 2_500.0, 0.125);
    assert!((half + 6.0).abs() < 1.0, "half {half} dB");
    // A loud bass note does not trip the 2.5 kHz band.
    let bass = gain_db(&dynamic_bell(-12.0), 100.0, 0.5);
    assert!(bass.abs() < 0.2, "bass {bass} dB");
}

#[test]
fn dynamic_bands_render_the_same_at_any_block_size() {
    let mut input = tone(2_500.0, 0.5, 20_000);
    for (i, x) in input.iter_mut().enumerate() {
        // A swell, so the band moves.
        *x *= (i as f32 / 20_000.0).min(1.0);
    }
    let p = dynamic_bell(-12.0);
    assert_eq!(run(&p, &input, 128), run(&p, &input, 37));
}

fn set(p: &mut [f32], band: usize, what: &str, value: f32) {
    p[index(&std::format!("b{band}_{what}"))] = value;
}

/// The stacked curve with no ceiling, Output aside, dB.
fn uncapped(p: &[f32], f: f32) -> f32 {
    let phi = matched::phi(f64::from(f), f64::from(SR));
    let power: f64 = settled(p, SR).iter().map(|s| s.power(phi)).product();
    math::power_to_db(power) as f32
}

fn log_scan(n: usize) -> impl Iterator<Item = f32> {
    (0..n).map(move |i| 20.0 * math::pow(1_200.0, i as f32 / (n - 1) as f32))
}

/// Every bell and both shelves lifting 1 kHz by +24 dB, and Output at
/// +24: about 160 dB, were there no ceiling.
fn stacked() -> Vec<f32> {
    let mut p = defaults();
    for band in 2..=7 {
        set(&mut p, band, "on", 1.0);
        set(&mut p, band, "gain", 24.0);
    }
    for band in 3..=6 {
        set(&mut p, band, "freq", 1_000.0);
        set(&mut p, band, "q", 1.0);
    }
    set(&mut p, 2, "freq", 4_000.0);
    set(&mut p, 7, "freq", 250.0);
    p[OUTPUT] = 24.0;
    p
}

#[test]
fn stacked_boosts_stop_at_the_ceiling_and_keep_their_shape() {
    let p = stacked();
    assert!(uncapped(&p, 1_000.0) + p[OUTPUT] > 150.0);
    let drawn = log_scan(4_000)
        .map(|f| response_db(&p, f, SR))
        .fold(f32::MIN, f32::max);
    assert!((drawn - CEILING_DB).abs() < 0.05, "drawn peak {drawn} dB");
    // Output came down; the bands did not.
    for (a, b) in [(1_000.0, 100.0), (1_000.0, 12_000.0), (300.0, 3_000.0)] {
        let drawn = response_db(&p, a, SR) - response_db(&p, b, SR);
        let shape = uncapped(&p, a) - uncapped(&p, b);
        assert!(
            (drawn - shape).abs() < 1e-3,
            "{a}/{b} Hz: {drawn} vs {shape}"
        );
    }
    let heard = gain_db(&p, 1_000.0, 1e-4);
    let want = response_db(&p, 1_000.0, SR);
    assert!((heard - want).abs() < 0.2, "heard {heard} dB, drawn {want}");
}

#[test]
fn settings_under_the_ceiling_get_exactly_their_output() {
    let mut one = defaults();
    set(&mut one, 4, "on", 1.0);
    set(&mut one, 4, "gain", 24.0);
    one[OUTPUT] = 23.9;
    // Four +15 dB bells apart: their bound passes the ceiling, the
    // curve does not, so the search runs and finds nothing to do.
    let mut apart = defaults();
    for (band, f) in [(3, 100.0), (4, 500.0), (5, 2_000.0), (6, 8_000.0)] {
        set(&mut apart, band, "on", 1.0);
        set(&mut apart, band, "gain", 15.0);
        set(&mut apart, band, "freq", f);
        set(&mut apart, band, "q", 2.0);
    }
    apart[OUTPUT] = 20.0;
    let grid = grid(SR);
    for (p, searched) in [(&one, false), (&apart, true)] {
        let slots = settled(p, SR);
        let mut ceiling = Ceiling::new(&slots);
        assert_eq!(
            ceiling.level(p[OUTPUT], &slots, &grid).to_bits(),
            p[OUTPUT].to_bits()
        );
        assert_eq!(ceiling.curve_db.is_some(), searched);
    }
}

/// Two bells at 2.5 kHz at +24 dB, each with +24 dB of Dyn.
fn stacked_dynamic() -> Vec<f32> {
    let mut p = defaults();
    for band in [4, 5] {
        set(&mut p, band, "on", 1.0);
        set(&mut p, band, "freq", 2_500.0);
        set(&mut p, band, "q", 2.0);
        set(&mut p, band, "gain", 24.0);
        set(&mut p, band, "dyn", 24.0);
        set(&mut p, band, "thresh", -30.0);
    }
    p
}

#[test]
fn a_dynamic_lift_stops_at_the_ceiling() {
    // −6 dBFS: 24 dB over, so each band would lift another 12.
    let heard = gain_db(&stacked_dynamic(), 2_500.0, 0.5);
    assert!((heard - CEILING_DB).abs() < 0.5, "heard {heard} dB");
}

#[test]
fn the_ceiling_renders_the_same_at_any_block_size() {
    let mut input = tone(2_500.0, 0.5, 20_000);
    for (i, x) in input.iter_mut().enumerate() {
        *x *= (i as f32 / 20_000.0).min(1.0);
    }
    let p = stacked_dynamic();
    let reference = run(&p, &input, 128);
    for block in [1, 37] {
        assert_eq!(run(&p, &input, block), reference, "block {block}");
    }
}

#[test]
fn the_search_finds_the_stacked_peak() {
    let grid = grid(SR);
    let mut worst = 0.0_f32;
    for seed in 0..100u64 {
        let mut p = defaults();
        for band in 1..=6 {
            let r = |k: u64| {
                (confu_dsp::noise::counter(seed, 10 * band as u64 + k) % 10_000) as f32 / 10_000.0
            };
            set(&mut p, band + 1, "on", 1.0);
            set(&mut p, band + 1, "freq", 200.0 * math::pow(10.0, r(0)));
            set(&mut p, band + 1, "q", 0.3 * math::pow(60.0, r(1)));
            set(&mut p, band + 1, "gain", 24.0 * r(2));
        }
        let slots = settled(&p, SR);
        let found = curve_peak_db(&slots, &grid);
        let scanned = log_scan(20_000)
            .map(|f| uncapped(&p, f))
            .fold(f32::MIN, f32::max);
        // The search only reads the curve, so it can top the scan only
        // by what falls between the scan's points.
        assert!(
            found <= scanned + 0.01,
            "seed {seed}: {found} above {scanned}"
        );
        worst = worst.max(scanned - found);
    }
    assert!(worst < 0.1, "worst shortfall {worst} dB");
}
