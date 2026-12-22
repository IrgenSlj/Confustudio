//! The minimum requirements signals of EBU Tech 3341 and Tech 3342 (2023),
//! synthesized as their tables say. Left out: 3341's six-channel case 6, and
//! the authentic programmes (3341's 7 and 8, 3342's 5 and 6), which are
//! recordings.

use super::*;
use core::f64::consts::TAU;
use std::vec::Vec;

const RATES: [f64; 3] = [44_100.0, 48_000.0, 96_000.0];

/// Parts of `(seconds, dBFS)`: a 1 kHz tone, or silence without a level.
type Parts = Vec<(f64, Option<f64>)>;

fn tones(parts: &[(f64, f64)]) -> Parts {
    parts.iter().map(|&(s, db)| (s, Some(db))).collect()
}

/// Plays `parts` in phase on both sides, in blocks of 128, telling `heard`
/// the time after each block.
fn play(meter: &mut Meter, rate: f64, parts: &Parts, mut heard: impl FnMut(&Meter, f64)) {
    let (mut frame, mut end) = (0u64, 0.0);
    let mut block = Vec::new();
    for (i, &(seconds, level)) in parts.iter().enumerate() {
        end += seconds * rate;
        let gain = level.map_or(0.0, |db| libm::pow(10.0, db / 20.0));
        while (frame as f64) < libm::round(end) {
            let phase = TAU * 1_000.0 * frame as f64 / rate;
            block.push((gain * libm::sin(phase)) as f32);
            frame += 1;
            if block.len() == 128 {
                meter.process(&block, &block);
                block.clear();
                heard(meter, frame as f64 / rate);
            }
        }
        if i + 1 == parts.len() {
            meter.process(&block, &block);
            heard(meter, frame as f64 / rate);
        }
    }
}

fn measured(rate: f64, parts: &Parts) -> Meter {
    let mut meter = Meter::new(rate);
    play(&mut meter, rate, parts, |_, _| {});
    meter
}

fn near(what: &str, got: f64, want: f64, within: f64) {
    assert!((got - want).abs() <= within, "{what}: {got:.3}, not {want}");
}

#[test]
fn steady_tones_read_their_level_on_all_three_windows() {
    for rate in RATES {
        for level in [-23.0, -33.0] {
            let m = measured(rate, &tones(&[(20.0, level)]));
            near("M", m.momentary(), level, 0.1);
            near("S", m.short_term(), level, 0.1);
            near("I", m.integrated(), level, 0.1);
            near("max M", m.max_momentary(), level, 0.1);
            near("max S", m.max_short_term(), level, 0.1);
        }
    }
}

#[test]
fn integrated_loudness_gates_quiet_parts() {
    let cases: [&[(f64, f64)]; 3] = [
        &[(10.0, -36.0), (60.0, -23.0), (10.0, -36.0)],
        &[
            (10.0, -72.0),
            (10.0, -36.0),
            (60.0, -23.0),
            (10.0, -36.0),
            (10.0, -72.0),
        ],
        &[(20.0, -26.0), (20.1, -20.0), (20.0, -26.0)],
    ];
    for (i, case) in cases.iter().enumerate() {
        let m = measured(48_000.0, &tones(case));
        near(&std::format!("case {}", i + 3), m.integrated(), -23.0, 0.1);
    }
}

#[test]
fn short_term_loudness_holds_over_three_seconds() {
    let rate = 48_000.0;
    // Case 9: constant after 3 s.
    let pair = [(1.34, -20.0), (1.66, -30.0)];
    play(
        &mut Meter::new(rate),
        rate,
        &tones(&pair.repeat(5)),
        |m, t| {
            if t >= 3.0 {
                near(&std::format!("S at {t:.2} s"), m.short_term(), -23.0, 0.1);
            }
        },
    );
    // Case 11: twenty values read one after another from one signal.
    let mut meter = Meter::new(rate);
    for i in 0..20 {
        let (wait, level) = (f64::from(i) * 0.15, f64::from(i) - 38.0);
        // Case 10: each segment by itself.
        let alone = measured(
            rate,
            &std::vec![(wait, None), (3.0, Some(-23.0)), (1.0, None)],
        );
        near("max S alone", alone.max_short_term(), -23.0, 0.1);
        let segment = std::vec![(wait, None), (3.0, Some(level)), (3.0 - wait, None)];
        let mut max = SILENCE_LUFS;
        play(&mut meter, rate, &segment, |m, _| {
            max = max.max(m.short_term())
        });
        near("max S", max, level, 0.1);
    }
}

#[test]
fn momentary_loudness_holds_over_400_ms() {
    let rate = 48_000.0;
    // Case 12: constant after 1 s.
    let pair = [(0.18, -20.0), (0.22, -30.0)];
    play(
        &mut Meter::new(rate),
        rate,
        &tones(&pair.repeat(25)),
        |m, t| {
            if t >= 1.0 {
                near(&std::format!("M at {t:.2} s"), m.momentary(), -23.0, 0.1);
            }
        },
    );
    // Cases 13 and 14, as 10 and 11.
    let mut meter = Meter::new(rate);
    for i in 0..20 {
        let (wait, level) = (f64::from(i) * 0.02, f64::from(i) - 38.0);
        let alone = measured(
            rate,
            &std::vec![(wait, None), (0.4, Some(-23.0)), (1.0, None)],
        );
        near("max M alone", alone.max_momentary(), -23.0, 0.1);
        let segment = std::vec![(wait, None), (0.4, Some(level)), (0.4 - wait, None)];
        let mut max = SILENCE_LUFS;
        play(&mut meter, rate, &segment, |m, _| {
            max = max.max(m.momentary())
        });
        near("max M", max, level, 0.1);
    }
}

#[test]
fn loudness_range_spans_the_quiet_and_the_loud() {
    let cases: [(&[f64], f64); 4] = [
        (&[-20.0, -30.0], 10.0),
        (&[-20.0, -15.0], 5.0),
        (&[-40.0, -20.0], 20.0),
        (&[-50.0, -35.0, -20.0, -35.0, -50.0], 15.0),
    ];
    for (levels, range) in cases {
        let parts: Vec<_> = levels.iter().map(|&db| (20.0, db)).collect();
        for times in [1, 2] {
            let m = measured(48_000.0, &tones(&parts.repeat(times)));
            near("range", m.range(), range, 1.0);
        }
    }
}

/// A sine of `frequency` (of the sample rate), tapered over 10 ms.
fn tapered(rate: f64, frequency: f64, amplitude: f64, degrees: f64) -> Vec<f32> {
    let (n, taper) = (rate as usize / 2, rate / 100.0);
    let phase = degrees.to_radians();
    (0..n)
        .map(|i| {
            let edge = (i.min(n - 1 - i) as f64 / taper).min(1.0);
            (edge * amplitude * libm::sin(TAU * frequency * i as f64 + phase)) as f32
        })
        .collect()
}

fn true_peak(rate: f64, x: &[f32]) -> f64 {
    let mut meter = Meter::new(rate);
    for block in x.chunks(128) {
        meter.process(block, block);
    }
    meter.true_peak()
}

fn within_true_peak(what: &str, got: f64, want: f64) {
    let off = got - want;
    assert!((-0.4..=0.2).contains(&off), "{what}: {got:.3}, not {want}");
}

#[test]
fn true_peak_finds_the_peaks_between_samples() {
    for rate in RATES {
        for (case, divisor, amplitude, degrees, want) in [
            (15, 4.0, 0.5, 0.0, -6.0),
            (16, 4.0, 0.5, 45.0, -6.0),
            (17, 6.0, 0.5, 60.0, -6.0),
            (18, 8.0, 0.5, 67.5, -6.0),
            (19, 4.0, 1.41, 45.0, 3.0),
        ] {
            let x = tapered(rate, 1.0 / divisor, amplitude, degrees);
            let what = std::format!("case {case} at {rate}");
            within_true_peak(&what, true_peak(rate, &x), want);
        }
    }
}

/// Cases 20 to 23: one loud period inside a tone, made at four times the
/// rate, low-passed, and sampled from each of the four offsets.
#[test]
fn true_peak_is_the_same_wherever_the_samples_fall() {
    // At 4·fs: fs/6 is 24 samples a period and fs/4 is 16.
    let n = 24 * 1_000;
    let middle = n / 2;
    let high: Vec<f64> = (0..n + 16)
        .map(|i| {
            let edge = (i.min(n + 15 - i) as f64 / 1_920.0).min(1.0);
            let (amplitude, turns) = match i {
                _ if i < middle => (0.5, i as f64 / 24.0),
                _ if i < middle + 16 => (1.0, (i - middle) as f64 / 16.0),
                _ => (0.5, (i - middle - 16) as f64 / 24.0),
            };
            edge * amplitude * libm::sin(TAU * turns)
        })
        .collect();
    // A windowed sinc, cutting just below half the low rate.
    let (half, cutoff) = (256_i32, 0.118);
    let taps: Vec<f64> = (-half..=half)
        .map(|k| {
            let x = TAU * cutoff * f64::from(k);
            let sinc = if k == 0 { 1.0 } else { libm::sin(x) / x };
            let window = 0.5 + 0.5 * libm::cos(TAU * f64::from(k) / f64::from(2 * half + 1));
            2.0 * cutoff * sinc * window
        })
        .collect();
    let low = |i: usize| -> f64 {
        (taps.iter().enumerate())
            .filter_map(|(k, t)| Some(t * high.get((i + k).checked_sub(half as usize)?)?))
            .sum()
    };
    for offset in 0..4 {
        let x: Vec<f32> = (offset..n).step_by(4).map(|i| low(i) as f32).collect();
        let what = std::format!("case {}", 20 + offset);
        within_true_peak(&what, true_peak(48_000.0, &x), 0.0);
    }
}

#[test]
fn silence_reads_the_floor_and_a_reset_forgets() {
    let mut meter = measured(48_000.0, &tones(&[(5.0, -20.0)]));
    let floor = |m: &Meter| {
        let all = [
            m.momentary(),
            m.short_term(),
            m.integrated(),
            m.max_momentary(),
            m.max_short_term(),
        ];
        assert_eq!(all, [SILENCE_LUFS; 5]);
        assert_eq!((m.range(), m.true_peak()), (0.0, SILENCE_LUFS));
    };
    meter.reset();
    floor(&meter);
    floor(&measured(48_000.0, &std::vec![(5.0, None)]));
}

/// What a block holds, and how it is cut, changes nothing.
#[test]
fn any_block_size_reads_the_same() {
    let tone = tapered(48_000.0, 0.02, 0.7, 0.0);
    let read = |block: usize| {
        let mut m = Meter::new(48_000.0);
        for x in tone.chunks(block) {
            m.process(x, x);
        }
        [m.momentary(), m.integrated(), m.true_peak()]
    };
    for block in [1, 127, 1_024, tone.len()] {
        assert_eq!(read(block), read(128), "blocks of {block}");
    }
}

#[test]
fn derived_coefficients_match_the_bs1770_reference_at_48k() {
    let [shelf, highpass] = k_weighting(48_000.0);
    let got = [shelf.b.as_slice(), &shelf.a, &highpass.a].concat();
    let reference = [
        1.535_124_859_586_97,
        -2.691_696_189_406_38,
        1.198_392_810_852_85,
        -1.690_659_293_182_41,
        0.732_480_774_215_85,
        -1.990_047_454_833_98,
        0.990_072_250_366_21,
    ];
    for (got, want) in got.iter().zip(reference) {
        near("a coefficient", *got, want, 1e-8);
    }
}

/// Pure silence is gated out; windows across its edges are partly silent,
/// pass both gates and pull the result a little below the tone's.
#[test]
fn silence_is_gated_out() {
    let m = measured(
        48_000.0,
        &std::vec![(10.0, None), (10.0, Some(-23.0)), (10.0, None)],
    );
    let i = m.integrated();
    assert!(i < -23.0 && i > -23.2, "{i}");
}

/// BS.1770: a full-scale 1 kHz sine on one side is -3.01 LUFS.
#[test]
fn a_full_scale_sine_on_one_side_reads_minus_three() {
    let tone: Vec<f32> = (0..240_000)
        .map(|i| libm::sin(TAU * f64::from(i) / 48.0) as f32)
        .collect();
    let mut m = Meter::new(48_000.0);
    m.process(&tone, &std::vec![0.0; tone.len()]);
    near("I", m.integrated(), -3.01, 0.05);
    near("max M", m.max_momentary(), -3.01, 0.05);
}
