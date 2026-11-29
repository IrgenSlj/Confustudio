//! Measured quality of the DSP building blocks. Thresholds are the M1
//! baseline; they may only be tightened (see docs/PLAN.md §3).

use confu_dsp::noise::PinkNoise;
use confu_dsp::osc::{Oscillator, Waveform};
use confu_render::spectrum::{aliasing_below_db, band_power, db, harmonic_analysis};

const SR: f32 = 48_000.0;
/// A power of two, so the phase increment `bin / N` is exact in `f32` and the
/// oscillator lands exactly on its bin. (With N = 48000 the increment rounds,
/// the tone drifts ~1e-4 Hz off-bin, and leakage floors every reading near
/// -75 dB regardless of the oscillator.)
const N: usize = 65_536;
/// Fundamental bins: odd, hence coprime with N (see `spectrum` docs). At 48 kHz
/// they are ~1009, ~4000 and ~8000 Hz.
const TEST_BINS: [usize; 3] = [1_377, 5_461, 10_923];

fn hz(bin: usize) -> f32 {
    bin as f32 * SR / N as f32
}
/// Bin of 16 kHz: the edge of the band where aliasing is judged audible.
const AUDIBLE_BIN: usize = 21_845;

/// Settling time skipped before the measured window.
const SKIP: usize = 4_800;

fn band_limited(waveform: Waveform, bin: usize) -> Vec<f32> {
    let mut osc = Oscillator::new(waveform);
    osc.set_frequency(hz(bin), SR);
    (0..SKIP + N).map(|_| osc.tick()).skip(SKIP).collect()
}

fn naive(waveform: Waveform, bin: usize) -> Vec<f32> {
    let inc = bin as f64 / N as f64;
    (SKIP..SKIP + N)
        .map(|i| {
            let t = (i as f64 * inc).fract();
            (match waveform {
                Waveform::Saw => 2.0 * t - 1.0,
                Waveform::Pulse => {
                    if t < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                Waveform::Triangle => 1.0 - 4.0 * (t - 0.5).abs(),
                Waveform::Sine => (std::f64::consts::TAU * t).sin(),
            }) as f32
        })
        .collect()
}

/// Worst-case aliasing (dB below the harmonic content) allowed per waveform
/// across `TEST_BINS`. Baseline measured in M1; tighten when improved.
///
/// Full band includes content folded to just below Nyquist (at 8 kHz the
/// third harmonic sits exactly at 24 kHz, inside the kernel's transition
/// band), so these are loose by nature; the audible-band limits below are the
/// ones that matter for listening.
fn aliasing_limit_db(waveform: Waveform) -> f64 {
    match waveform {
        // Measured worst: saw -36.2, pulse -35.2 (both at 8 kHz).
        Waveform::Saw | Waveform::Pulse => -34.0,
        // Measured worst: -44.7 at 8 kHz.
        Waveform::Triangle => -42.0,
        // Measured worst: -130.4 (f32 rounding floor).
        Waveform::Sine => -125.0,
    }
}

#[test]
fn oscillators_alias_less_than_naive_and_within_baseline() {
    for waveform in [
        Waveform::Saw,
        Waveform::Pulse,
        Waveform::Triangle,
        Waveform::Sine,
    ] {
        for bin in TEST_BINS {
            let hz = hz(bin);
            let signal = band_limited(waveform, bin);
            let bl = harmonic_analysis(&signal, bin).aliasing_db();
            let audible = aliasing_below_db(&signal, bin, AUDIBLE_BIN);
            let nv = harmonic_analysis(&naive(waveform, bin), bin).aliasing_db();
            println!(
                "{waveform:?} {hz:.0} Hz: full band {bl:.1} dB, below 16 kHz {audible:.1} dB, naive {nv:.1} dB"
            );
            assert!(
                audible <= audible_limit_db(waveform),
                "{waveform:?} at {hz:.0} Hz aliases at {audible:.1} dB below 16 kHz"
            );
            assert!(
                bl <= aliasing_limit_db(waveform),
                "{waveform:?} at {hz:.0} Hz aliases at {bl:.1} dB"
            );
            if waveform != Waveform::Sine {
                assert!(
                    bl < nv - 6.0,
                    "{waveform:?} at {hz:.0} Hz: {bl:.1} dB is not clearly better than naive {nv:.1} dB"
                );
            }
        }
    }
}

#[test]
fn pink_noise_falls_three_db_per_octave() {
    let mut noise = PinkNoise::new(1234);
    let x: Vec<f32> = (0..192_000).map(|_| noise.tick()).collect();
    // 192000 samples at 48 kHz: bin width is 0.25 Hz, so 100 Hz is bin 400.
    let low = band_power(&x, 360, 440); // ~90..110 Hz
    let high = band_power(&x, 5_760, 7_040); // ~1440..1760 Hz, four octaves up
    let slope = db(high / low) / 4.0;
    println!("pink slope {slope:.2} dB/octave");
    assert!((slope + 3.0).abs() < 0.5, "slope {slope:.2} dB/octave");
}

/// Worst-case aliasing allowed below 16 kHz. Baseline measured in M1:
/// saw -107.9, pulse -111.7, triangle -112.0, sine -141.9.
fn audible_limit_db(waveform: Waveform) -> f64 {
    match waveform {
        Waveform::Saw | Waveform::Pulse | Waveform::Triangle => -100.0,
        Waveform::Sine => -135.0,
    }
}
