//! The DSP quality report: every measured number the platform ratchets on.
//!
//! [`dsp_metrics`] computes the metrics; `confu measure` prints them and
//! `confu measure --write-golden` stores them in `tests/legacy/golden/metrics.json`.
//! The golden test fails if any metric gets worse than its stored value.
//! Every metric is defined so that **lower is better**.
//!
//! The helpers here are also used by the spec tests in `tests/render/dsp_metrics.rs`.

use confu_dsp::noise::PinkNoise;
use confu_dsp::osc::{Oscillator, Waveform};
use confu_dsp::oversample::Oversampler2x;
use confu_dsp::saturate::{Saturator, tanh_curve};

use crate::spectrum::{
    aliasing_below_db, band_power, bin_amplitude, db, harmonic_analysis, power_spectrum,
};

/// Sample rate of every measurement.
pub const SR: f32 = 48_000.0;

/// Analysis window. A power of two, so a phase increment `bin / N` is exact
/// in `f32` and test tones land exactly on their bins. (With N = 48000 the
/// increment rounds, the tone drifts ~1e-4 Hz off-bin, and leakage floors
/// every reading near -75 dB regardless of what is measured.)
pub const N: usize = 65_536;

/// Fundamental bins for oscillator tests: odd, hence coprime with `N`, so no
/// alias can land on a harmonic bin. At 48 kHz: ~1009, ~4000, ~8000 Hz.
pub const OSC_BINS: [usize; 3] = [1_377, 5_461, 10_923];

/// Bin of 16 kHz, the edge of the band where aliasing counts as audible.
pub const AUDIBLE_BIN: usize = 21_845;

/// A sample rate to measure false tones at, and the edge of the band they
/// count in.
struct At {
    rate: f32,
    edge_hz: f64,
}

/// The engine as it always was.
const FULL: At = At {
    rate: SR,
    edge_hz: 16_000.0,
};
/// The engine in Light. Its band ends where its converters begin to fall.
const LIGHT: At = At {
    rate: 32_000.0,
    edge_hz: 14_000.0,
};

impl At {
    /// The odd bin nearest `hz`, so no false tone lands on a harmonic.
    fn bin(&self, hz: f64) -> usize {
        (hz * N as f64 / f64::from(self.rate)).round() as usize | 1
    }

    fn hz(&self, bin: usize) -> f32 {
        bin as f32 * self.rate / N as f32
    }

    fn edge(&self) -> usize {
        (self.edge_hz * N as f64 / f64::from(self.rate)) as usize
    }
}

/// Settling time skipped before a measured window.
const SKIP: usize = 4_800;

/// Frequency of a bin.
pub fn hz(bin: usize) -> f32 {
    bin as f32 * SR / N as f32
}

/// Nearest bin to a frequency.
pub fn bin(hz: f64) -> usize {
    (hz * N as f64 / f64::from(SR)).round() as usize
}

/// One window of a band-limited oscillator at `bin`.
pub fn band_limited_oscillator(waveform: Waveform, bin: usize) -> Vec<f32> {
    let mut osc = Oscillator::new(waveform);
    osc.set_frequency(hz(bin), SR);
    (0..SKIP + N).map(|_| osc.tick()).skip(SKIP).collect()
}

/// One window of the naive (aliasing) version of `waveform` at `bin`.
pub fn naive_oscillator(waveform: Waveform, bin: usize) -> Vec<f32> {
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

/// Aliasing of the band-limited oscillator: `(full band, below 16 kHz)` dB.
pub fn oscillator_aliasing(waveform: Waveform, bin: usize) -> (f64, f64) {
    let x = band_limited_oscillator(waveform, bin);
    (
        harmonic_analysis(&x, bin).aliasing_db(),
        aliasing_below_db(&x, bin, AUDIBLE_BIN),
    )
}

/// Gain (dB) of the 2× decimation filter for a high-rate (96 kHz) tone at
/// `bin × 48000 / N` Hz, measured where it lands after decimation (folded for
/// tones above 24 kHz).
pub fn decimation_gain_db(bin: usize) -> f64 {
    let mut os = Oversampler2x::new();
    let w = std::f64::consts::TAU * bin as f64 / (2 * N) as f64;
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
    let landed = if bin < N / 2 { bin } else { N - bin };
    20.0 * (bin_amplitude(&out, landed) / 0.5).log10()
}

/// Audible-band aliasing of `tanh(drive·x)` on a 0.8-amplitude ~5 kHz tone:
/// `(naive, through the 4× Saturator)` dB.
pub fn saturation_aliasing(drive: f32) -> (f64, f64) {
    let bin = 6_827;
    let tone: Vec<f32> = (0..24_000 + N)
        .map(|i| (0.8 * (std::f64::consts::TAU * bin as f64 * i as f64 / N as f64).sin()) as f32)
        .collect();
    let naive: Vec<f32> = tone[24_000..]
        .iter()
        .map(|&x| tanh_curve(drive * x))
        .collect();
    let mut sat = Saturator::default();
    sat.set(drive, 0.0, SR);
    let oversampled: Vec<f32> = tone.iter().map(|&x| sat.tick(x)).skip(24_000).collect();
    (
        aliasing_below_db(&naive, bin, AUDIBLE_BIN),
        aliasing_below_db(&oversampled, bin, AUDIBLE_BIN),
    )
}

/// Audible aliasing (dB relative to the fundamental, below 16 kHz) of a drive
/// pedal flat out on a 5 kHz tone at -2 dBFS: the worst realistic case for a
/// waveshaper, whose harmonics above Nyquist fold back as inharmonic tones.
pub fn pedal_aliasing(module: &str, drive_param: &str) -> f64 {
    pedal_aliasing_with(module, &[(drive_param, 1.0)])
}

/// [`pedal_aliasing`] with any params set (a saturator's mode, say).
pub fn pedal_aliasing_with(module: &str, settings: &[(&str, f32)]) -> f64 {
    pedal_aliasing_at(&FULL, module, settings)
}

fn pedal_aliasing_at(at: &At, module: &str, settings: &[(&str, f32)]) -> f64 {
    use confu_sdk::{EventQueue, PrepareContext, ProcessContext, Transport};
    let bin = at.bin(5_000.0);
    let d = confu_modules::REGISTRY
        .iter()
        .find(|d| d.id == module)
        .expect("registered");
    let mut m = confu_modules::create(module).expect("registered");
    m.prepare(&PrepareContext {
        sample_rate: at.rate,
        max_block: N,
    });
    let mut params: Vec<f32> = d.params.iter().map(|p| p.default).collect();
    for (id, value) in settings {
        params[d.param_index(id).expect("param")] = *value;
    }
    m.reset(&params);
    let tone: Vec<f32> = (0..24_000 + N)
        .map(|i| (0.8 * (std::f64::consts::TAU * bin as f64 * i as f64 / N as f64).sin()) as f32)
        .collect();
    let (mut l, mut r) = (vec![0.0; tone.len()], vec![0.0; tone.len()]);
    let mut events = EventQueue::new();
    m.process(&mut ProcessContext {
        frames: tone.len(),
        params: &params,
        events: &[],
        events_out: &mut events,
        transport: &Transport::default(),
        connected_inputs: 0b11,
        inputs: &[&tone, &tone],
        outputs: &mut [&mut l, &mut r],
    });
    aliasing_below_db(&l[24_000..], bin, at.edge())
}

/// Inharmonic energy below 16 kHz for a held saw note through the complete
/// synth voice. No noise, drift, modulation or chorus: their intended
/// sidebands would otherwise be indistinguishable from folded components.
fn voice_aliasing(at: &At, module: &str, hz: f64, settings: &[(&str, f32)]) -> f64 {
    use confu_sdk::{Event, EventKind, EventQueue, PrepareContext, ProcessContext, Transport};

    let fundamental = at.bin(hz);
    let mut voice = confu_modules::create(module).expect("registered voice");
    let descriptor = voice.descriptor();
    let mut params: Vec<_> = descriptor
        .params
        .iter()
        .map(|param| param.default)
        .collect();
    for &(id, value) in settings {
        params[descriptor.param_index(id).expect("measurement param")] = value;
    }
    let frames = SKIP + N;
    voice.prepare(&PrepareContext {
        sample_rate: at.rate,
        max_block: frames,
    });
    voice.reset(&params);
    let pitch = (f64::from(at.hz(fundamental)) / f64::from(confu_dsp::math::pitch_to_hz(0.0)))
        .log2() as f32;
    let mut scratch: Vec<_> = descriptor
        .outputs
        .iter()
        .map(|_| vec![0.0; frames])
        .collect();
    voice.process(&mut ProcessContext {
        frames,
        params: &params,
        events: &[Event::new(
            0,
            EventKind::NoteOn {
                id: confu_sdk::NoteId(0),
                pitch,
                velocity: 1.0,
            },
        )],
        events_out: &mut EventQueue::new(),
        transport: &Transport::default(),
        connected_inputs: 0,
        inputs: &[],
        outputs: &mut scratch
            .iter_mut()
            .map(Vec::as_mut_slice)
            .collect::<Vec<_>>(),
    });
    // The musical pitch conversion can land fractionally off-bin. Window
    // the slow amplitude envelope and include each harmonic's main lobe.
    let mut window = scratch.remove(0).split_off(SKIP);
    for (i, sample) in window.iter_mut().enumerate() {
        let phase = std::f64::consts::TAU * i as f64 / (N - 1) as f64;
        let gain = 0.35875 - 0.48829 * phase.cos() + 0.14128 * (2.0 * phase).cos()
            - 0.01168 * (3.0 * phase).cos();
        *sample *= gain as f32;
    }
    let mut wanted = 0.0;
    let mut other = 0.0;
    for (bin, power) in power_spectrum(&window).into_iter().enumerate().skip(5) {
        let remainder = bin % fundamental;
        if remainder.min(fundamental - remainder) <= 4 {
            wanted += power;
        } else if bin < at.edge() {
            other += power;
        }
    }
    assert!(
        wanted > 1e-8,
        "{module} measurement produced no pitched signal"
    );
    db(other / wanted)
}

const ACID_SAW: &[(&str, f32)] = &[
    ("waveform", 0.0),
    ("cutoff", 12_000.0),
    ("resonance", 0.6),
    ("env_mod", 0.0),
    ("accented", 0.0),
];
const MONO_SAW: &[(&str, f32)] = &[
    ("osc1_wave", 2.0),
    ("osc1_range", 3.0),
    ("osc1_level", 1.0),
    ("osc2_level", 0.0),
    ("osc3_level", 0.0),
    ("noise_level", 0.0),
    ("loop", 0.0),
    ("drift", 0.0),
    ("mod_amount", 0.0),
    ("cutoff", 12_000.0),
    ("emphasis", 0.6),
    ("contour", 0.0),
    ("key_track", 0.0),
    ("a_sustain", 1.0),
];
const POLY_SAW: &[(&str, f32)] = &[
    ("range", 1.0),
    ("saw", 1.0),
    ("pulse", 0.0),
    ("sub", 0.0),
    ("noise", 0.0),
    ("chorus", 0.0),
    ("osc_lfo", 0.0),
    ("cutoff", 12_000.0),
    ("resonance", 0.6),
    ("env_amount", 0.0),
    ("filter_lfo", 0.0),
    ("key_track", 0.0),
    ("amp_mode", 1.0),
];

/// The saw settings with the filter at 3 kHz and resonance 0.9: the loop's
/// saturation does the most folding here.
const ACID_RESONANT: &[(&str, f32)] = &[
    ("waveform", 0.0),
    ("cutoff", 3_000.0),
    ("resonance", 0.9),
    ("env_mod", 0.0),
    ("accented", 0.0),
];
const MONO_RESONANT: &[(&str, f32)] = &[
    ("osc1_wave", 2.0),
    ("osc1_range", 3.0),
    ("osc1_level", 1.0),
    ("osc2_level", 0.0),
    ("osc3_level", 0.0),
    ("noise_level", 0.0),
    ("loop", 0.0),
    ("drift", 0.0),
    ("mod_amount", 0.0),
    ("cutoff", 3_000.0),
    ("emphasis", 0.9),
    ("contour", 0.0),
    ("key_track", 0.0),
    ("a_sustain", 1.0),
];
const POLY_RESONANT: &[(&str, f32)] = &[
    ("range", 1.0),
    ("saw", 1.0),
    ("pulse", 0.0),
    ("sub", 0.0),
    ("noise", 0.0),
    ("chorus", 0.0),
    ("osc_lfo", 0.0),
    ("cutoff", 3_000.0),
    ("resonance", 0.9),
    ("env_amount", 0.0),
    ("filter_lfo", 0.0),
    ("key_track", 0.0),
    ("amp_mode", 1.0),
];

/// Largest gap, in dB, between the diode ladder's measured small-signal
/// response and its analog model, over cutoffs, resonances and frequencies
/// where the response is above −70 dB.
pub fn diode_model_error_db() -> f64 {
    use confu_dsp::diode::DiodeLadder;
    model_error_db(DiodeLadder::response_db, |cutoff, res, sr| {
        let mut d = DiodeLadder::default();
        d.set(cutoff, res, sr);
        move |x| d.tick(x)
    })
}

/// Worst small-signal error of the polysynth's OTA cascade against its
/// linear model, in dB.
pub fn ota_model_error_db() -> f64 {
    use confu_dsp::filter::OtaLadder;
    model_error_db(OtaLadder::response_db, |cutoff, res, sr| {
        let mut d = OtaLadder::default();
        d.set(cutoff, res, sr);
        move |x| d.tick(x)
    })
}

/// Worst error between a filter's measured small-signal response and the
/// model a display draws, over three settings and six frequencies.
fn model_error_db<F: FnMut(f32) -> f32>(
    model: fn(f32, f32, f32, f32) -> f32,
    make: impl Fn(f32, f32, f32) -> F,
) -> f64 {
    let sr = 48_000.0f32;
    let mut worst = 0.0f64;
    for (cutoff, res) in [(300.0, 0.0), (1_200.0, 0.5), (800.0, 0.85)] {
        for f in [60.0f32, 250.0, 700.0, 1_000.0, 1_500.0, 4_000.0] {
            let want = f64::from(model(cutoff, res, f, sr));
            if want < -70.0 {
                continue;
            }
            let mut tick = make(cutoff, res, sr);
            let w = std::f64::consts::TAU * f64::from(f) / f64::from(sr);
            let amp = 1.0e-4;
            let settle = 2 * sr as usize;
            let n = ((f64::from(f) * 0.5).ceil() * f64::from(sr) / f64::from(f)).round() as usize;
            let (mut re, mut im) = (0.0, 0.0);
            for i in 0..settle + n {
                let y = f64::from(tick((amp * (w * i as f64).sin()) as f32));
                if i >= settle {
                    re += y * (w * i as f64).sin();
                    im += y * (w * i as f64).cos();
                }
            }
            let got = 20.0 * (2.0 * (re * re + im * im).sqrt() / (n as f64 * amp)).log10();
            worst = worst.max((got - want).abs());
        }
    }
    worst
}

/// Spectral slope of the pink noise generator in dB per octave.
pub fn pink_slope() -> f64 {
    let mut noise = PinkNoise::new(1_234);
    let x: Vec<f32> = (0..192_000).map(|_| noise.tick()).collect();
    // 192000 samples at 48 kHz: bin width 0.25 Hz, so 100 Hz is bin 400.
    let low = band_power(&x, 360, 440);
    let high = band_power(&x, 5_760, 7_040); // four octaves up
    db(high / low) / 4.0
}

/// A named measurement. Lower is better.
#[derive(Clone, Debug, PartialEq)]
pub struct Metric {
    /// Dotted name, stable across runs.
    pub name: String,
    /// Value; lower is better.
    pub value: f64,
}

fn metric(name: impl Into<String>, value: f64) -> Metric {
    Metric {
        name: name.into(),
        value,
    }
}

/// The false tones of every drive flat out and every synth on a bright saw,
/// at Light's sample rate.
pub fn light_aliasing() -> Vec<Metric> {
    let mut m = module_aliasing(&LIGHT);
    // The note up to C8 with the most of them, at this rate: A sharp 7.
    for (module, settings) in [
        ("confu.acid", ACID_SAW),
        ("confu.mono", MONO_SAW),
        ("confu.poly", POLY_SAW),
    ] {
        m.push(metric(
            format!("voice.{module}.saw_worst.audible_aliasing_db"),
            voice_aliasing(&LIGHT, module, 3_729.3, settings),
        ));
    }
    let bin = LIGHT.bin(5_000.0);
    let mut kit = Saturator::default();
    kit.set(10.0, 0.0, LIGHT.rate);
    let heard: Vec<f32> = (0..24_000 + N)
        .map(|i| 0.8 * (std::f64::consts::TAU * bin as f64 * i as f64 / N as f64).sin())
        .map(|x| kit.tick(x as f32))
        .skip(24_000)
        .collect();
    m.push(metric(
        "saturation.tanh_x10_5khz.audible_aliasing_db",
        aliasing_below_db(&heard, bin, LIGHT.edge()),
    ));
    m
}

fn module_aliasing(at: &At) -> Vec<Metric> {
    let mut m = Vec::new();
    for (name, module, settings) in [
        (
            "overdrive.full_drive",
            "confu.overdrive",
            &[("drive", 1.0)][..],
        ),
        ("distortion.full_dist", "confu.distortion", &[("dist", 1.0)]),
        (
            "saturator.tape.full_drive",
            "confu.saturator",
            &[("mode", 0.0), ("drive", 1.0)],
        ),
        (
            "saturator.tube.full_drive",
            "confu.saturator",
            &[("mode", 1.0), ("drive", 1.0)],
        ),
        (
            "saturator.iron.full_drive",
            "confu.saturator",
            &[("mode", 2.0), ("drive", 1.0)],
        ),
        ("fuzz.full.full_fuzz", "confu.fuzz", &[("fuzz", 1.0)]),
        (
            "fuzz.starved.full_fuzz",
            "confu.fuzz",
            &[("fuzz", 1.0), ("bias", 0.0)],
        ),
        (
            "fuzz.octave.full_fuzz",
            "confu.fuzz",
            &[("fuzz", 1.0), ("octave", 1.0)],
        ),
    ] {
        m.push(metric(
            format!("pedal.{name}_5khz.audible_aliasing_db"),
            pedal_aliasing_at(at, module, settings),
        ));
    }
    for (module, settings) in [
        ("confu.acid", ACID_SAW),
        ("confu.mono", MONO_SAW),
        ("confu.poly", POLY_SAW),
    ] {
        for (khz, hz) in [(1, 1_008.5), (4, 3_999.8)] {
            m.push(metric(
                format!("voice.{module}.saw_{khz}khz.audible_aliasing_db"),
                voice_aliasing(at, module, hz, settings),
            ));
        }
    }
    for (module, settings) in [
        ("confu.acid", ACID_RESONANT),
        ("confu.mono", MONO_RESONANT),
        ("confu.poly", POLY_RESONANT),
    ] {
        m.push(metric(
            format!("voice.{module}.saw_1khz_resonant.audible_aliasing_db"),
            voice_aliasing(at, module, 1_008.5, settings),
        ));
    }
    m
}

/// Computes every ratchet metric.
pub fn dsp_metrics() -> Vec<Metric> {
    let mut m = Vec::new();
    for (waveform, label) in [
        (Waveform::Saw, "saw"),
        (Waveform::Pulse, "pulse"),
        (Waveform::Triangle, "triangle"),
        (Waveform::Sine, "sine"),
    ] {
        for b in OSC_BINS {
            let khz = (hz(b) / 1_000.0).round() as u32;
            let (full, audible) = oscillator_aliasing(waveform, b);
            m.push(metric(format!("osc.{label}.{khz}khz.aliasing_db"), full));
            m.push(metric(
                format!("osc.{label}.{khz}khz.audible_aliasing_db"),
                audible,
            ));
        }
    }
    let passband = [1_000.0, 5_000.0, 10_000.0, 15_000.0, 19_200.0]
        .map(|f| decimation_gain_db(bin(f)).abs())
        .into_iter()
        .fold(0.0, f64::max);
    m.push(metric("halfband.passband_deviation_db", passband));
    let stopband = [28_800.0, 32_000.0, 40_000.0, 47_000.0]
        .map(|f| decimation_gain_db(bin(f)))
        .into_iter()
        .fold(f64::NEG_INFINITY, f64::max);
    m.push(metric("halfband.stopband_rejection_db", stopband));
    m.push(metric(
        "saturation.tanh_x10_5khz.audible_aliasing_db",
        saturation_aliasing(10.0).1,
    ));
    m.extend(module_aliasing(&FULL));
    m.push(metric(
        "filter.diode.model_error_db",
        diode_model_error_db(),
    ));
    m.push(metric("filter.ota.model_error_db", ota_model_error_db()));
    m.push(metric("chorus.mono_sum_loss_db", chorus_mono_sum_loss_db()));
    m.push(metric(
        "noise.pink.slope_error_db",
        (pink_slope() + 3.0).abs(),
    ));
    let (images, loss) = sampler_rate_mismatch();
    m.push(metric("sampler.source_44k1.15khz.aliasing_db", images));
    m.push(metric("sampler.source_44k1.15khz.passband_loss_db", loss));
    m.push(metric(
        "sampler.octave_up.15khz.alias_db",
        sampler_octave_up_alias_db(),
    ));
    for (hz, fundamental) in [(40, LIMITER_BINS[0]), (100, LIMITER_BINS[1])] {
        m.push(metric(
            format!("limiter.sine_{hz}hz_6db_over.thd_db"),
            limiter_thd_db(fundamental),
        ));
    }
    let (coloration, low) = reverb_noise_response();
    m.push(metric("reverb.noise.coloration_db", coloration));
    m.push(metric("reverb.noise.wet_40hz_vs_1khz_db", low));
    m.push(metric(
        "limiter.attack_12db.sidebands_above_2khz_db",
        limiter_attack_sidebands_db(),
    ));
    m
}

/// The default reverb's steady response to white noise, Welch-averaged
/// over 16 segments of 32768: `(coloration, low)`.
///
/// `coloration` is the spread (standard deviation, dB) of the averaged
/// spectrum around its 1/6-octave mean between 500 Hz and 4 kHz. A static
/// network leaves a fixed comb of resonances (about 5.6 dB of spread);
/// moving delay lines average it out toward the estimator's own spread.
/// `low` is the wet level at 40 Hz against 1 kHz: low end in a reverb
/// return is mud.
pub fn reverb_noise_response() -> (f64, f64) {
    use confu_sdk::{EventQueue, PrepareContext, ProcessContext, Transport};
    const SEG: usize = 32_768;
    const SEGMENTS: usize = 16;
    let mut m = confu_modules::create("confu.reverb").expect("registered");
    let d = m.descriptor();
    m.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: 128,
    });
    let params: Vec<f32> = d.params.iter().map(|p| p.default).collect();
    m.reset(&params);
    let settle = 3 * SR as usize;
    let length = settle + SEG * SEGMENTS;
    let mut noise = confu_dsp::noise::Rng::new(0x5eed_1234);
    let input: Vec<f32> = (0..length).map(|_| 0.25 * noise.next_bipolar()).collect();
    let silence = vec![0.0; 128];
    let (mut l, mut r) = (vec![0.0; length], vec![0.0; length]);
    let mut events = EventQueue::new();
    for start in (0..length).step_by(128) {
        let end = (start + 128).min(length);
        let (ol, or) = (&mut l[start..end], &mut r[start..end]);
        m.process(&mut ProcessContext {
            frames: end - start,
            params: &params,
            events: &[],
            events_out: &mut events,
            transport: &Transport::default(),
            connected_inputs: 0b1,
            inputs: &[
                &input[start..end],
                &silence[..end - start],
                &silence[..end - start],
            ],
            outputs: &mut [ol, or],
        });
    }
    let mut average = vec![0.0; SEG / 2];
    for k in 0..SEGMENTS {
        let mut segment = l[settle + k * SEG..settle + (k + 1) * SEG].to_vec();
        for (i, x) in segment.iter_mut().enumerate() {
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / SEG as f64).cos();
            *x *= w as f32;
        }
        for (a, p) in average.iter_mut().zip(power_spectrum(&segment)) {
            *a += p;
        }
    }
    let hz_per_bin = f64::from(SR) / SEG as f64;
    let smooth = |bin: usize| {
        let half = ((bin as f64) * (2f64.powf(1.0 / 12.0) - 1.0)).max(1.0) as usize;
        let range = bin.saturating_sub(half)..(bin + half + 1).min(average.len());
        let count = range.len() as f64;
        average[range].iter().sum::<f64>() / count
    };
    let (lo, hi) = (
        (500.0 / hz_per_bin) as usize,
        (4_000.0 / hz_per_bin) as usize,
    );
    let deviations: Vec<f64> = (lo..hi).map(|b| db(average[b] / smooth(b))).collect();
    let mean = deviations.iter().sum::<f64>() / deviations.len() as f64;
    let spread = (deviations.iter().map(|d| (d - mean).powi(2)).sum::<f64>()
        / deviations.len() as f64)
        .sqrt();
    let low = db(smooth((40.0 / hz_per_bin) as usize) / smooth((1_000.0 / hz_per_bin) as usize));
    (spread, low)
}

/// Highest gain-modulation sideband above 2 kHz, relative to the gain
/// step, when a held level jumps 12 dB over the ceiling.
///
/// A DC input makes the limiter's output its gain curve. The spectrum of
/// that curve's derivative is the attack's modulation: what it adds around
/// every partial of the music. A linear ramp leaves sinc sidelobes that
/// click; a smoother attack keeps them far below the step.
pub fn limiter_attack_sidebands_db() -> f64 {
    use confu_sdk::{EventQueue, PrepareContext, ProcessContext, Transport};
    let mut m = confu_modules::create("confu.limiter").expect("registered");
    let d = m.descriptor();
    m.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: 128,
    });
    let params: Vec<f32> = d.params.iter().map(|p| p.default).collect();
    m.reset(&params);
    let ceiling = 10f32.powf(params[0] / 20.0);
    let (quiet, loud) = (0.5 * ceiling, 4.0 * ceiling);
    let length = 8_192;
    let step = 2_048;
    let input: Vec<f32> = (0..length)
        .map(|i| if i < step { quiet } else { loud })
        .collect();
    let mut out = vec![0.0; length];
    let mut scratch = vec![0.0; length];
    let mut events = EventQueue::new();
    for start in (0..length).step_by(128) {
        let end = start + 128;
        m.process(&mut ProcessContext {
            frames: 128,
            params: &params,
            events: &[],
            events_out: &mut events,
            transport: &Transport::default(),
            connected_inputs: 0b11,
            inputs: &[&input[start..end], &input[start..end]],
            outputs: &mut [&mut out[start..end], &mut scratch[start..end]],
        });
    }
    // Gain from the output over the delayed input, then its
    // sample-to-sample change (the input's own jump divides out).
    let delay = out.iter().position(|&x| x != 0.0).expect("output");
    let gain: Vec<f64> = (delay..length)
        .map(|i| f64::from(out[i]) / f64::from(input[i - delay]))
        .collect();
    let change: Vec<f64> = gain.windows(2).map(|w| w[1] - w[0]).collect();
    let total: f64 = change.iter().sum::<f64>().abs();
    let mut worst = f64::NEG_INFINITY;
    for hz in (2_000..=20_000).step_by(50) {
        let w = std::f64::consts::TAU * f64::from(hz) / f64::from(SR);
        let (mut re, mut im) = (0.0, 0.0);
        for (n, c) in change.iter().enumerate() {
            re += c * (w * n as f64).cos();
            im -= c * (w * n as f64).sin();
        }
        worst = worst.max(20.0 * (re.hypot(im) / total).log10());
    }
    worst
}

/// Output bin of the sampler tests' 15 kHz tone (odd, see [`OSC_BINS`]).
const SAMPLER_BIN: usize = 20_479;

/// Renders a mono sine of `hz` stored at `source_rate`, played from its
/// first frame at `tune` semitones into `SKIP + N` frames at [`SR`].
fn sampler_render(source_rate: u32, hz: f64, tune: f32) -> Vec<f32> {
    use confu_sdk::{Event, EventKind, EventQueue, PrepareContext, ProcessContext, Transport};
    let frames = (f64::from(source_rate) * 2.5) as u32;
    let mut asset = b"CFP1".to_vec();
    for word in [source_rate, 1, frames] {
        asset.extend(word.to_le_bytes());
    }
    for n in 0..frames {
        let x = 0.5 * (std::f64::consts::TAU * hz * f64::from(n) / f64::from(source_rate)).sin();
        asset.extend((x as f32).to_le_bytes());
    }
    let sample = confu_assets::Sample::from_canonical(&asset).expect("valid asset");
    let mut m = confu_modules::create("confu.sampler").expect("registered");
    let d = m.descriptor();
    let mut params: Vec<f32> = d.params.iter().map(|p| p.default).collect();
    params[d.param_index("tune").expect("tune")] = tune;
    params[d.param_index("level").expect("level")] = 1.0;
    let length = SKIP + N;
    m.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: length,
    });
    m.reset(&params);
    assert!(m.write_data(0, &[0.0; 16]));
    m.bind_sample(&[0; 32], std::sync::Arc::new(sample));
    let (mut l, mut r) = (vec![0.0; length], vec![0.0; length]);
    let mut events = EventQueue::new();
    m.process(&mut ProcessContext {
        frames: length,
        params: &params,
        events: &[Event::new(
            0,
            EventKind::NoteOn {
                id: confu_sdk::NoteId(0),
                pitch: 0.0,
                velocity: 1.0,
            },
        )],
        events_out: &mut events,
        transport: &Transport::default(),
        connected_inputs: 0,
        inputs: &[],
        outputs: &mut [&mut l, &mut r],
    });
    l.split_off(SKIP)
}

/// A 15 kHz tone recorded at 44.1 kHz and played at 48 kHz: the energy that
/// is not the tone (images of the source spectrum), relative to the tone,
/// and how far the tone's level falls short (dB, positive).
pub fn sampler_rate_mismatch() -> (f64, f64) {
    let out = sampler_render(44_100, f64::from(hz(SAMPLER_BIN)), 0.0);
    let report = harmonic_analysis(&out, SAMPLER_BIN);
    let loss = -20.0 * (bin_amplitude(&out, SAMPLER_BIN) / 0.5).log10();
    (report.aliasing_db().max(-140.0), loss.abs())
}

/// A 15 kHz tone recorded at 48 kHz, played an octave up: its 30 kHz
/// partial is above Nyquist, so everything that comes out is aliasing.
/// Output power relative to the source tone, in dB.
pub fn sampler_octave_up_alias_db() -> f64 {
    let out = sampler_render(48_000, f64::from(hz(SAMPLER_BIN)), 12.0);
    let power = out
        .iter()
        .map(|&x| f64::from(x) * f64::from(x))
        .sum::<f64>()
        / out.len() as f64;
    db(power / 0.125).max(-140.0)
}

/// Low tones for the limiter's distortion test: odd bins near 40 and 100 Hz.
pub const LIMITER_BINS: [usize; 2] = [55, 137];

/// Harmonic distortion the final limiter adds to a sustained sine 6 dB over
/// its ceiling, measured after two seconds of settling. A gain that follows
/// the waveform inside each cycle shows up here as harmonics. Readings below
/// -120 dB are rounding noise and report as -120, so the golden value stays
/// stable across machines.
pub fn limiter_thd_db(fundamental: usize) -> f64 {
    use confu_sdk::{EventQueue, PrepareContext, ProcessContext, Transport};
    let d = confu_modules::REGISTRY
        .iter()
        .find(|d| d.id == "confu.limiter")
        .expect("registered");
    let mut m = confu_modules::create("confu.limiter").expect("registered");
    m.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: 128,
    });
    let params: Vec<f32> = d.params.iter().map(|p| p.default).collect();
    m.reset(&params);
    let ceiling = 10f64.powf(f64::from(params[0]) / 20.0);
    let settle = 2 * SR as usize;
    let tone: Vec<f32> = (0..settle + N)
        .map(|i| {
            let phase = std::f64::consts::TAU * (fundamental * i) as f64 / N as f64;
            (2.0 * ceiling * phase.sin()) as f32
        })
        .collect();
    let (mut l, mut r) = (vec![0.0; tone.len()], vec![0.0; tone.len()]);
    let mut events = EventQueue::new();
    for start in (0..tone.len()).step_by(128) {
        let end = (start + 128).min(tone.len());
        let (ol, or) = (&mut l[start..end], &mut r[start..end]);
        m.process(&mut ProcessContext {
            frames: end - start,
            params: &params,
            events: &[],
            events_out: &mut events,
            transport: &Transport::default(),
            connected_inputs: 0b11,
            inputs: &[&tone[start..end], &tone[start..end]],
            outputs: &mut [ol, or],
        });
    }
    harmonic_analysis(&l[settle..], fundamental)
        .thd_db()
        .max(-120.0)
}

/// What summing the stereo chorus to mono loses against its two channels,
/// in dB (positive), worst over the three modes at 220 Hz, 1 kHz and 3 kHz.
pub fn chorus_mono_sum_loss_db() -> f64 {
    use confu_dsp::chorus::{Chorus, Mode};
    let sr = 48_000.0f32;
    let rms =
        |x: &[f32]| (x.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
    let mut worst = 0.0f64;
    for mode in [Mode::One, Mode::Two, Mode::Both] {
        for f in [220.0f32, 1_000.0, 3_000.0] {
            let mut c = Chorus::new(sr);
            c.set_mode(mode);
            let n = 4 * sr as usize;
            let (mut l, mut r, mut sum) = (Vec::new(), Vec::new(), Vec::new());
            for i in 0..n {
                let x = (std::f32::consts::TAU * f * i as f32 / sr).sin();
                let (a, b) = c.tick(x, false);
                if i >= 4_800 {
                    l.push(a);
                    r.push(b);
                    sum.push(0.5 * (a + b));
                }
            }
            let channels = (0.5 * (rms(&l).powi(2) + rms(&r).powi(2))).sqrt();
            worst = worst.max(-20.0 * (rms(&sum) / channels).log10());
        }
    }
    worst
}

/// Serializes metrics as the golden JSON file: one `"name": value` per line.
pub fn to_golden_json(metrics: &[Metric]) -> String {
    let body: Vec<String> = metrics
        .iter()
        .map(|m| format!("  \"{}\": {:.4}", m.name, m.value))
        .collect();
    format!("{{\n{}\n}}\n", body.join(",\n"))
}

/// Parses the golden JSON written by [`to_golden_json`].
pub fn parse_golden_json(text: &str) -> Result<Vec<Metric>, String> {
    text.lines()
        .map(str::trim)
        .filter(|l| l.starts_with('"'))
        .map(|line| {
            let line = line.trim_end_matches(',');
            let (name, value) = line
                .split_once(':')
                .ok_or_else(|| format!("bad line: {line}"))?;
            let name = name.trim().trim_matches('"').to_owned();
            let value: f64 = value
                .trim()
                .parse()
                .map_err(|_| format!("bad number in: {line}"))?;
            Ok(Metric { name, value })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_json_round_trips() {
        let metrics = vec![metric("a.b_db", -12.3456), metric("c", 0.5)];
        let parsed = parse_golden_json(&to_golden_json(&metrics)).unwrap();
        assert_eq!(parsed, metrics);
    }
}
