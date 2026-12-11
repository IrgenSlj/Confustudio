//! Measurements of the actual piano module at its normal event input.

mod support;

use confu_dsp::math;
use confu_render::spectrum::{mean_power, power_spectrum};
use confu_sdk::{Event, EventKind, EventQueue, PrepareContext, ProcessContext, Transport};

const RATE: f32 = 48_000.0;

fn render(
    pitch: f32,
    velocity: f32,
    sustain: bool,
    frames: usize,
    block: usize,
    coupling: f32,
) -> Vec<f32> {
    let mut piano = confu_modules::create("confu.piano").unwrap();
    let descriptor = piano.descriptor();
    let mut params: Vec<_> = descriptor
        .params
        .iter()
        .map(|param| param.default)
        .collect();
    params[descriptor.param_index("sustain").unwrap()] = if sustain { 1.0 } else { 0.0 };
    params[descriptor.param_index("body").unwrap()] = 0.0;
    params[descriptor.param_index("bridge_coupling").unwrap()] = coupling;
    params[descriptor.param_index("width").unwrap()] = 0.0;
    piano.prepare(&PrepareContext {
        sample_rate: RATE,
        max_block: block,
    });
    piano.reset(&params);

    let score = [
        (
            13,
            EventKind::NoteOn {
                id: confu_sdk::NoteId(0),
                pitch,
                velocity,
            },
        ),
        (
            24_013,
            EventKind::NoteOff {
                id: confu_sdk::NoteId(0),
                pitch,
            },
        ),
        (72_019, EventKind::AllNotesOff),
    ];
    let mut left = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    let mut events_out = EventQueue::new();
    for start in (0..frames).step_by(block) {
        let end = (start + block).min(frames);
        let events: Vec<_> = score
            .iter()
            .filter(|(at, _)| (start..end).contains(at))
            .map(|&(at, kind)| Event::new((at - start) as u32, kind))
            .collect();
        piano.process(&mut ProcessContext {
            frames: end - start,
            params: &params,
            events: &events,
            events_out: &mut events_out,
            transport: &Transport::default(),
            connected_inputs: 0,
            inputs: &[],
            outputs: &mut [&mut left[start..end], &mut right[start..end]],
        });
    }
    assert_eq!(left, right, "zero stereo width centers the piano");
    left
}

fn windowed(samples: &[f32]) -> Vec<f64> {
    let size = (samples.len() - 1) as f64;
    let tapered: Vec<_> = samples
        .iter()
        .enumerate()
        .map(|(i, sample)| {
            let window = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / size).cos();
            *sample * window as f32
        })
        .collect();
    power_spectrum(&tapered)
}

fn peak_hz(spectrum: &[f64], expected: f64, bins: usize) -> f64 {
    let hz_per_bin = f64::from(RATE) / ((spectrum.len() - 1) * 2) as f64;
    let center = (expected / hz_per_bin).round() as usize;
    let bin = (center - bins..=center + bins)
        .max_by(|&a, &b| spectrum[a].total_cmp(&spectrum[b]))
        .unwrap();
    let [lower, middle, upper] = [spectrum[bin - 1], spectrum[bin], spectrum[bin + 1]].map(f64::ln);
    let offset = 0.5 * (lower - upper) / (lower - 2.0 * middle + upper);
    (bin as f64 + offset) * hz_per_bin
}

#[test]
fn piano_tunes_the_fundamental_and_audibly_stretches_upper_partials() {
    for pitch in [-2.0, 0.0, 2.0] {
        let audio = render(pitch, 0.85, true, 70_000, 128, 0.0);
        let spectrum = windowed(&audio[4096..4096 + 65_536]);
        let stretch = confu_modules::piano::stretch_cents(pitch * 12.0 + 60.0);
        let fundamental = f64::from(math::pitch_to_hz(pitch) * math::exp2(stretch / 1200.0));
        let measured = peak_hz(&spectrum, fundamental, 4);
        let cents = 1200.0 * (measured / fundamental).log2();
        let upper_spectrum = windowed(&audio[256..256 + 16_384]);
        let partial = peak_hz(
            &upper_spectrum,
            5.0 * fundamental,
            (fundamental * 0.035).ceil() as usize,
        );
        let stretch = 1200.0 * (partial / (5.0 * measured)).log2();
        println!(
            "{fundamental:.2} Hz: pitch error {cents:.2} cents, fifth partial stretch {stretch:.2} cents"
        );
        assert!(cents.abs() <= 1.0, "{fundamental}: {cents} cents");
        assert!(
            stretch > 0.3,
            "{fundamental}: partial stretch {stretch} cents"
        );
    }
}

#[test]
fn harder_strikes_brighten_and_sustain_leaves_a_tail_until_stop() {
    let centroid = |audio: &[f32]| {
        let spectrum = windowed(&audio[..8192]);
        spectrum
            .iter()
            .enumerate()
            .map(|(i, power)| i as f64 * power)
            .sum::<f64>()
            / spectrum.iter().sum::<f64>()
    };
    let soft = render(0.0, 0.2, false, 8192, 128, 0.0);
    let medium = render(0.0, 0.55, false, 8192, 128, 0.0);
    let hard = render(0.0, 1.0, false, 96_000, 128, 0.0);
    let held = render(0.0, 1.0, true, 96_000, 128, 0.0);
    assert!(centroid(&medium) > centroid(&soft) * 1.05);
    assert!(centroid(&hard) > centroid(&medium) * 1.05);
    assert!(mean_power(&held[36_000..40_000]) > 50.0 * mean_power(&hard[36_000..40_000]));
    assert!(mean_power(&held[90_000..96_000]) < 0.002 * mean_power(&held[60_000..69_000]));
}

#[test]
fn note_and_damper_timing_are_independent_of_block_size() {
    let a = render(-1.0, 0.9, true, 96_000, 41, 0.0);
    let b = render(-1.0, 0.9, true, 96_000, 128, 0.0);
    assert!(a[..13].iter().all(|sample| *sample == 0.0));
    assert_eq!(a, b);
}

#[test]
fn coupling_changes_unison_decay_at_the_same_attack_strength() {
    let dry = render(0.0, 0.8, true, 70_000, 128, 0.0);
    let coupled = render(0.0, 0.8, true, 70_000, 128, 0.65);
    let db = |audio: &[f32]| 10.0 * mean_power(audio).log10();
    let attack_delta = db(&coupled[13..301]) - db(&dry[13..301]);
    let decay_delta = db(&coupled[24_000..36_000]) - db(&dry[24_000..36_000]);
    println!("Bridge C4: {attack_delta:.2} dB at attack, {decay_delta:.2} dB at 0.5–0.75 s");
    assert!(attack_delta.abs() < 0.5);
    // Model regression range, based on the deterministic C4 fixture above.
    assert!((-12.3..=-10.3).contains(&decay_delta), "{decay_delta} dB");
    let alternate_block = render(0.0, 0.8, true, 70_000, 41, 0.65);
    assert_eq!(coupled, alternate_block);
    let single_string = render(-3.0, 0.8, true, 70_000, 128, 0.0);
    assert_eq!(single_string, render(-3.0, 0.8, true, 70_000, 128, 1.0));
}

#[test]
fn an_extreme_pedalled_chord_run_leaves_raw_output_headroom() {
    use confu_engine::{Engine, Patch};
    use confu_render::render_engine;

    // Run clustered six-note chords chromatically through the register
    // transitions at maximum hardness, level and soundboard gain.
    let score = (21..107)
        .step_by(2)
        .enumerate()
        .map(|(step, midi)| {
            let pitch = f64::from(midi - 60) / 12.0;
            format!(
                "[{step}, {pitch}, 1, 1, 0, 3.5, 0, 1, -1, 0, -1, 0, -1, 0, -1, 0, 1, 2, 3, 5, 7]"
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    for coupling in [0.0, 0.65, 1.0] {
        let patch = Patch::from_json(&format!(
            r#"{{"tempo":180,"modules":[
                {{"slot":0,"type":"confu.seq","params":{{"length":48}},"data":[{score}]}},
                {{"slot":1,"type":"confu.piano","params":{{"sustain":1,"body":1,"hardness":1,"level":1,"bridge_coupling":{coupling}}}}}
            ],"cables":[{{"from":[0,"events"],"to":[1,"events"]}}],"output":[1,"l","r"]}}"#
        ), &confu_modules::MODULES).unwrap();
        let mut engine = Engine::new(&confu_modules::MODULES, RATE, 128);
        engine.load(&patch);
        engine.play();
        let (left, right) = render_engine(&mut engine, 8 * RATE as usize);
        let peak = left
            .iter()
            .chain(&right)
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        println!(
            "Piano stress peak at coupling {coupling}: {:.2} dBFS",
            math::gain_to_db(peak)
        );
        assert!(peak > 0.1);
        assert!(peak < math::db_to_gain(-1.5), "raw output peak {peak:.3}");
    }
}
