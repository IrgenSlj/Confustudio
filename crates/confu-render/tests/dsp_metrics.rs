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

// ---------------------------------------------------------------- filters

use confu_dsp::filter::{Ladder, Svf, SvfMode};

/// Steady-state gain of `process` at an exact bin, in dB.
fn measured_gain_db(bin: usize, amplitude: f64, mut process: impl FnMut(f32) -> f32) -> f64 {
    let settle = 24_000;
    let w = std::f64::consts::TAU * bin as f64 / N as f64;
    let out: Vec<f32> = (0..settle + N)
        .map(|i| process((amplitude * (w * i as f64).sin()) as f32))
        .skip(settle)
        .collect();
    20.0 * (confu_render::spectrum::bin_amplitude(&out, bin) / amplitude).log10()
}

/// Warped normalized frequency of the TPT prototypes.
fn warped(bin: usize, cutoff: f64) -> f64 {
    let f = bin as f64 * f64::from(SR) / N as f64;
    let pi = std::f64::consts::PI;
    (pi * f / f64::from(SR)).tan() / (pi * cutoff / f64::from(SR)).tan()
}

/// Bins from ~50 Hz to ~18 kHz.
const RESPONSE_BINS: [usize; 9] = [69, 273, 683, 1_365, 2_731, 5_461, 10_923, 16_384, 24_576];

#[test]
fn svf_matches_the_analog_response_exactly() {
    let cutoff = 1_000.0_f64;
    for q in [0.5_f64, std::f64::consts::FRAC_1_SQRT_2, 4.0] {
        let k = 1.0 / q;
        for mode in [
            SvfMode::Lowpass,
            SvfMode::Bandpass,
            SvfMode::Highpass,
            SvfMode::Notch,
        ] {
            for bin in RESPONSE_BINS {
                let w = warped(bin, cutoff);
                let den = ((1.0 - w * w).powi(2) + (k * w).powi(2)).sqrt();
                let num = match mode {
                    SvfMode::Lowpass => 1.0,
                    SvfMode::Bandpass => w,
                    SvfMode::Highpass => w * w,
                    SvfMode::Notch => (1.0 - w * w).abs(),
                };
                let expected = 20.0 * (num / den).log10();
                let mut f = Svf::default();
                f.set(cutoff as f32, q as f32, SR);
                let got = measured_gain_db(bin, 0.5, |x| f.tick(x, mode));
                // Below -90 dB the f32 noise floor dominates.
                if expected > -90.0 {
                    assert!(
                        (got - expected).abs() < 0.01,
                        "{mode:?} q={q} bin {bin}: {got:.4} dB vs {expected:.4} dB"
                    );
                }
            }
        }
    }
}

/// Complex arithmetic for the ladder's linear response.
#[derive(Clone, Copy)]
struct C(f64, f64);
impl C {
    fn mul(self, o: C) -> C {
        C(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    fn div(self, o: C) -> C {
        let d = o.0 * o.0 + o.1 * o.1;
        C(
            (self.0 * o.0 + self.1 * o.1) / d,
            (self.1 * o.0 - self.0 * o.1) / d,
        )
    }
    fn abs(self) -> f64 {
        self.0.hypot(self.1)
    }
}

#[test]
fn ladder_matches_the_linear_analog_response() {
    let cutoff = 1_000.0_f64;
    for resonance in [0.0_f32, 0.5, 0.85] {
        let k = f64::from(resonance * Ladder::MAX_FEEDBACK);
        for bin in RESPONSE_BINS {
            // H1 = 1 / (1 + jw); H = H1^4 / (1 + k·H1^4).
            let w = warped(bin, cutoff);
            let h1 = C(1.0, 0.0).div(C(1.0, w));
            let h4 = h1.mul(h1).mul(h1).mul(h1);
            let h = h4.div(C(1.0 + k * h4.0, k * h4.1));
            let expected = 20.0 * h.abs().log10();
            let mut f = Ladder::default();
            f.set(cutoff as f32, resonance, SR);
            // Small amplitude keeps the tanh linear.
            let got = measured_gain_db(bin, 1e-3, |x| f.tick(x));
            if expected > -80.0 {
                assert!(
                    (got - expected).abs() < 0.02,
                    "res {resonance} bin {bin}: {got:.4} dB vs {expected:.4} dB"
                );
            }
        }
    }
}

// ------------------------------------------------- oversampling, saturation

use confu_dsp::oversample::Oversampler2x;
use confu_dsp::saturate::{Saturator, tanh_curve};

/// Gain of the 2× decimation path for a high-rate (96 kHz) tone at
/// `base_bin * 48000 / N` Hz, measured at the bin it lands on after
/// decimation (folded for tones above 24 kHz), in dB.
fn decimation_gain_db(base_bin: usize) -> f64 {
    let mut os = Oversampler2x::new();
    let w = std::f64::consts::TAU * base_bin as f64 / (2 * N) as f64;
    let mut n = 0_u64;
    let mut high_rate_tone = || {
        let s = (0.5 * (w * n as f64).sin()) as f32;
        n += 1;
        s
    };
    // The closure ignores the upsampled input and injects the high-rate tone,
    // so only the decimation filter is measured.
    let out: Vec<f32> = (0..24_000 + N)
        .map(|_| os.process(0.0, |_| high_rate_tone()))
        .skip(24_000)
        .collect();
    let landed = if base_bin < N / 2 {
        base_bin
    } else {
        N - base_bin
    };
    20.0 * (confu_render::spectrum::bin_amplitude(&out, landed) / 0.5).log10()
}

#[test]
fn half_band_is_flat_in_the_passband_and_rejects_the_stopband() {
    let bin = |hz: f64| (hz * N as f64 / f64::from(SR)).round() as usize;
    for hz in [1_000.0, 5_000.0, 10_000.0, 15_000.0, 19_200.0] {
        let g = decimation_gain_db(bin(hz));
        println!("half-band passband {hz} Hz: {g:+.4} dB");
        assert!(g.abs() < 0.01, "{hz} Hz: {g} dB");
    }
    for hz in [28_800.0, 32_000.0, 40_000.0, 47_000.0] {
        let g = decimation_gain_db(bin(hz));
        println!("half-band stopband {hz} Hz: {g:.1} dB");
        assert!(g < -70.0, "{hz} Hz rejected only {g} dB");
    }
}

#[test]
fn oversampled_saturation_aliases_far_less_than_naive() {
    // ~5 kHz, odd bin so harmonics and aliases never share a bin.
    let bin = 6_827;
    let tone: Vec<f32> = (0..24_000 + N)
        .map(|i| (0.8 * (std::f64::consts::TAU * bin as f64 * i as f64 / N as f64).sin()) as f32)
        .collect();

    let drive = 10.0;
    let naive: Vec<f32> = tone[24_000..]
        .iter()
        .map(|&x| tanh_curve(drive * x))
        .collect();
    let mut sat = Saturator::default();
    sat.set(drive, 0.0, SR);
    let oversampled: Vec<f32> = tone.iter().map(|&x| sat.tick(x)).skip(24_000).collect();

    let naive_db = aliasing_below_db(&naive, bin, AUDIBLE_BIN);
    let os_db = aliasing_below_db(&oversampled, bin, AUDIBLE_BIN);
    println!(
        "tanh x{drive} at 5 kHz, aliasing below 16 kHz: naive {naive_db:.1} dB, 4x {os_db:.1} dB"
    );
    assert!(
        os_db < naive_db - 20.0,
        "4x {os_db:.1} vs naive {naive_db:.1}"
    );
    assert!(os_db < SATURATION_ALIASING_LIMIT_DB, "{os_db:.1} dB");
}

/// Baseline for hard (x10) tanh saturation of a 5 kHz tone through the 4×
/// saturator, audible band. Measured in M1; tighten when improved.
const SATURATION_ALIASING_LIMIT_DB: f64 = -66.0; // measured -69.1
