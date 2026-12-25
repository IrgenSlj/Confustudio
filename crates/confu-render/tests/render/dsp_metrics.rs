//! Spec-level properties of the DSP building blocks: exact filter responses,
//! band-limited beats naive, and fixed requirements on the half-band and the
//! saturator. The ratcheting baselines live in `tests/legacy/golden/metrics.json`
//! (see `golden.rs`).

use confu_dsp::filter::{Ladder, Svf, SvfMode};
use confu_dsp::osc::Waveform;
use confu_render::report::{
    N, OSC_BINS, SR, bin, decimation_gain_db, hz, light_aliasing, naive_oscillator,
    oscillator_aliasing, pedal_aliasing, pedal_aliasing_with, pink_slope, saturation_aliasing,
};
use confu_render::spectrum::{bin_amplitude, harmonic_analysis};

#[test]
fn band_limited_oscillators_beat_naive_by_a_wide_margin() {
    for waveform in [Waveform::Saw, Waveform::Pulse, Waveform::Triangle] {
        for b in OSC_BINS {
            let (full, audible) = oscillator_aliasing(waveform, b);
            let naive = harmonic_analysis(&naive_oscillator(waveform, b), b).aliasing_db();
            println!(
                "{waveform:?} {:.0} Hz: full band {full:.1} dB, below 16 kHz {audible:.1} dB, naive {naive:.1} dB",
                hz(b)
            );
            assert!(
                full < naive - 10.0,
                "{waveform:?} {b}: {full:.1} vs naive {naive:.1}"
            );
            // Requirement: aliasing in the audible band is below 24-bit noise.
            assert!(
                audible < -100.0,
                "{waveform:?} {b}: {audible:.1} dB below 16 kHz"
            );
        }
    }
}

#[test]
fn pink_noise_falls_three_db_per_octave() {
    let slope = pink_slope();
    assert!((slope + 3.0).abs() < 0.5, "slope {slope:.2} dB/octave");
}

#[test]
fn half_band_is_flat_in_the_passband_and_rejects_the_stopband() {
    for f in [1_000.0, 5_000.0, 10_000.0, 15_000.0, 19_200.0] {
        let g = decimation_gain_db(bin(f));
        assert!(g.abs() < 0.01, "{f} Hz: {g} dB");
    }
    for f in [28_800.0, 32_000.0, 40_000.0, 47_000.0] {
        let g = decimation_gain_db(bin(f));
        assert!(g < -70.0, "{f} Hz rejected only {g} dB");
    }
}

#[test]
fn oversampled_saturation_aliases_far_less_than_naive() {
    let (naive, oversampled) = saturation_aliasing(10.0);
    println!("tanh x10 at 5 kHz below 16 kHz: naive {naive:.1} dB, 4x {oversampled:.1} dB");
    assert!(
        oversampled < naive - 40.0,
        "4x {oversampled:.1} vs naive {naive:.1}"
    );
}

// ---------------------------------------------------------------- filters

/// Steady-state gain of `process` at an exact bin, in dB.
fn measured_gain_db(bin: usize, amplitude: f64, mut process: impl FnMut(f32) -> f32) -> f64 {
    let settle = 24_000;
    let w = std::f64::consts::TAU * bin as f64 / N as f64;
    let out: Vec<f32> = (0..settle + N)
        .map(|i| process((amplitude * (w * i as f64).sin()) as f32))
        .skip(settle)
        .collect();
    20.0 * (bin_amplitude(&out, bin) / amplitude).log10()
}

/// Warped normalized frequency of the TPT prototypes.
fn warped(bin: usize, cutoff: f64) -> f64 {
    let pi = std::f64::consts::PI;
    (pi * f64::from(hz(bin)) / f64::from(SR)).tan() / (pi * cutoff / f64::from(SR)).tan()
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
            for b in RESPONSE_BINS {
                let w = warped(b, cutoff);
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
                let got = measured_gain_db(b, 0.5, |x| f.tick(x, mode));
                // Below -90 dB the f32 noise floor dominates.
                if expected > -90.0 {
                    assert!(
                        (got - expected).abs() < 0.01,
                        "{mode:?} q={q} bin {b}: {got:.4} dB vs {expected:.4} dB"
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
        for b in RESPONSE_BINS {
            // H1 = 1 / (1 + jw); H = H1^4 / (1 + k·H1^4).
            let w = warped(b, cutoff);
            let h1 = C(1.0, 0.0).div(C(1.0, w));
            let h4 = h1.mul(h1).mul(h1).mul(h1);
            let h = h4.div(C(1.0 + k * h4.0, k * h4.1));
            let expected = 20.0 * h.abs().log10();
            let mut f = Ladder::default();
            f.set(cutoff as f32, resonance, SR);
            // Small amplitude keeps the tanh linear.
            let got = measured_gain_db(b, 1e-3, |x| f.tick(x));
            if expected > -80.0 {
                assert!(
                    (got - expected).abs() < 0.02,
                    "res {resonance} bin {b}: {got:.4} dB vs {expected:.4} dB"
                );
            }
        }
    }
}

/// Upward zero crossings per second in the held part of a synth note.
fn synth_pitch_hz(bend: f32, vibrato: f32) -> (f32, Vec<f32>) {
    let d = confu_modules::synth::DESCRIPTOR.params;
    let mut params: Vec<f32> = d.iter().map(|p| p.default).collect();
    let set = |params: &mut Vec<f32>, id: &str, v: f32| {
        params[d.iter().position(|p| p.id == id).unwrap()] = v;
    };
    set(&mut params, "detune", 0.0);
    set(&mut params, "cutoff", 20_000.0);
    set(&mut params, "resonance", 0.0);
    set(&mut params, "env_amount", 0.0);
    set(&mut params, "sustain", 1.0);
    set(&mut params, "bend", bend);
    set(&mut params, "vibrato", vibrato);
    let mut synth = confu_modules::create("confu.synth").unwrap();
    synth.prepare(&confu_sdk::PrepareContext {
        sample_rate: 48_000.0,
        max_block: 128,
    });
    synth.reset(&params);
    let out = confu_render::render_module(synth.as_mut(), &params, 96_000, 128);
    let held = &out[24_000..48_000];
    let ups = held
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count();
    (ups as f32 * 2.0, held.to_vec())
}

#[test]
fn synth_bend_moves_pitch_by_its_semitones_and_vibrato_wobbles_around_it() {
    let (rest, still) = synth_pitch_hz(0.0, 0.0);
    assert!(rest > 200.0, "a held note measured at {rest} Hz");
    for semitones in [-2.0, 1.0, 2.0] {
        let (bent, _) = synth_pitch_hz(semitones, 0.0);
        let expected = rest * 2f32.powf(semitones / 12.0);
        assert!(
            (bent / expected - 1.0).abs() < 0.01,
            "bend {semitones}: {bent} Hz"
        );
    }
    // Vibrato changes the waveform but keeps the average pitch.
    let (wobbling, moving) = synth_pitch_hz(0.0, 1.0);
    assert!(
        (wobbling / rest - 1.0).abs() < 0.01,
        "vibrato drifts to {wobbling} Hz"
    );
    assert_ne!(still, moving);
}

/// Held synth note with `waveform` at zero detune: (pitch in Hz from upward
/// zero crossings, RMS).
fn synth_unison(waveform: f32) -> (f32, f32) {
    let d = confu_modules::synth::DESCRIPTOR.params;
    let mut params: Vec<f32> = d.iter().map(|p| p.default).collect();
    for (id, v) in [
        ("waveform", waveform),
        ("detune", 0.0),
        ("cutoff", 20_000.0),
        ("resonance", 0.0),
        ("env_amount", 0.0),
        ("sustain", 1.0),
    ] {
        params[d.iter().position(|p| p.id == id).unwrap()] = v;
    }
    let mut synth = confu_modules::create("confu.synth").unwrap();
    synth.prepare(&confu_sdk::PrepareContext {
        sample_rate: 48_000.0,
        max_block: 128,
    });
    synth.reset(&params);
    let out = confu_render::render_module(synth.as_mut(), &params, 96_000, 128);
    let held = &out[24_000..48_000];
    let ups = held
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count();
    let rms = (held.iter().map(|x| x * x).sum::<f32>() / held.len() as f32).sqrt();
    (ups as f32 * 2.0, rms)
}

#[test]
fn synth_oscillators_reinforce_each_other_at_zero_detune() {
    // C4 is 261.6 Hz. Two oscillators started half a cycle apart would sound
    // a saw an octave up and cancel a square to silence.
    for waveform in [0.0, 1.0, 2.0, 3.0] {
        let (hz, rms) = synth_unison(waveform);
        assert!(
            (hz - 261.6).abs() < 3.0,
            "waveform {waveform} sounds at {hz} Hz"
        );
        assert!(rms > 0.1, "waveform {waveform} RMS {rms}");
    }
}

#[test]
fn drive_pedals_keep_their_aliases_far_below_the_tone() {
    // Measured after each pedal's tone stage, as the player hears it. 4x
    // alone left the overdrive at -31 dB; with antiderivative anti-aliasing
    // it is -65 dB. The hard clipper at 220x gain was -53 dB with first-order
    // ADAA (its mid-scoop stack dips the 5 kHz tone below the low aliases);
    // second-order ADAA on the clip makes it -75 dB, better than 8x (-66 dB).
    // The golden file ratchets both.
    for (module, drive, bound) in [
        ("confu.overdrive", "drive", -60.0),
        ("confu.distortion", "dist", -70.0),
    ] {
        let aliasing = pedal_aliasing(module, drive);
        println!("{module} flat out at 5 kHz: audible aliasing {aliasing:.1} dB");
        assert!(aliasing < bound, "{module}: {aliasing:.1} dB");
    }
    // The saturator's three voices at full drive: tape (substepped RK4
    // hysteresis at 4x, -76 dB; one RK4 stage per sample was -32 dB), tube
    // and iron (ADAA tanh at 4x, -61 and -62 dB).
    for (mode, name, bound) in [
        (0.0, "tape", -60.0),
        (1.0, "tube", -60.0),
        (2.0, "iron", -60.0),
    ] {
        let aliasing = pedal_aliasing_with("confu.saturator", &[("mode", mode), ("drive", 1.0)]);
        println!("confu.saturator {name} flat out at 5 kHz: audible aliasing {aliasing:.1} dB");
        assert!(aliasing < bound, "saturator {name}: {aliasing:.1} dB");
    }
    // The fuzz flat out (54 dB into the transistor curve, ADAA2 at 4x), with
    // the bias starved and with the octave rectifier (ADAA at 4x) in front.
    for (name, settings) in [
        ("full", &[("fuzz", 1.0)][..]),
        ("starved", &[("fuzz", 1.0), ("bias", 0.0)][..]),
        ("octave", &[("fuzz", 1.0), ("octave", 1.0)][..]),
    ] {
        let aliasing = pedal_aliasing_with("confu.fuzz", settings);
        println!("confu.fuzz {name} flat out at 5 kHz: audible aliasing {aliasing:.1} dB");
        assert!(aliasing < -60.0, "fuzz {name}: {aliasing:.1} dB");
    }
}

/// Light runs the engine at 32 kHz. Every drive flat out and every synth on
/// a bright saw keeps its false tones below 14 kHz at least 60 dB down there
/// too, the drives' own limit at full rate.
#[test]
fn false_tones_stay_60_db_down_at_lights_rate() {
    let loud: Vec<_> = light_aliasing()
        .into_iter()
        .inspect(|m| println!("{}: {:.1} dB", m.name, m.value))
        .filter(|m| m.value > -60.0)
        .map(|m| (m.name, m.value))
        .collect();
    assert!(loud.is_empty(), "{loud:?}");
}
