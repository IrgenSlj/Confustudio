//! Latency: what each module reports (B5) against where its output lands,
//! and the uncompensated paths it adds up to.

use confu_engine::{Engine, Patch};
use confu_modules::{limiter::Limiter, osc::Osc};
use confu_sdk::{EventQueue, PrepareContext, ProcessContext, Transport};

const RATES: [usize; 3] = [44_100, 48_000, 96_000];
const BLOCK: usize = 128;
const FLOOR: f32 = 1.0e-6;

fn note_to_bus(rate: usize, module: &str, params: &str, stereo: bool) -> (usize, usize, usize) {
    let source_cables = if stereo {
        r#"{"from":[0,"l"],"to":[1,"ch1_l"]},{"from":[0,"r"],"to":[1,"ch1_r"]}"#
    } else {
        r#"{"from":[0,"out"],"to":[1,"ch1"]}"#
    };
    let patch = Patch::from_json(
        &format!(
            r#"{{"modules":[
            {{"slot":0,"type":"{module}","params":{params}}},
            {{"slot":1,"type":"confu.mixer"}},
            {{"slot":2,"type":"confu.master","params":{{"gain":-18}}}},
            {{"slot":3,"type":"confu.limiter"}}
        ],"cables":[
            {source_cables},
            {{"from":[1,"l"],"to":[2,"l"]}},{{"from":[1,"r"],"to":[2,"r"]}},
            {{"from":[2,"l"],"to":[3,"l"]}},{{"from":[2,"r"],"to":[3,"r"]}}
        ],"output":[3,"l","r"]}}"#
        ),
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, rate as f32, BLOCK, &patch);
    if module != "confu.osc" {
        assert!(engine.note(0, true, 0.0, 0.8));
    }

    let attack_frames = rate / 50;
    let lookahead = Limiter::latency(rate as f32);
    let mut bus_l = Vec::new();
    let mut bus_r = Vec::new();
    let mut out_l = Vec::new();
    let mut out_r = Vec::new();
    for _ in 0..(attack_frames + lookahead).div_ceil(BLOCK) {
        let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
        engine.process(&mut left, &mut right);
        out_l.extend(left);
        out_r.extend(right);
        bus_l.extend_from_slice(engine.output_buffer(2, 0).unwrap());
        bus_r.extend_from_slice(engine.output_buffer(2, 1).unwrap());
    }
    // At the test level the limiter must preserve both waveforms exactly.
    for (out, bus) in [(&out_l, &bus_l), (&out_r, &bus_r)] {
        assert!(out[..lookahead].iter().all(|&x| x == 0.0));
        assert_eq!(out[lookahead..], bus[..bus.len() - lookahead]);
    }
    let magnitude: Vec<_> = bus_l
        .iter()
        .zip(&bus_r)
        .take(attack_frames)
        .map(|(l, r)| l.abs().max(r.abs()))
        .collect();
    let peak = magnitude.iter().copied().fold(0.0, f32::max);
    let onset = |threshold| magnitude.iter().position(|&x| x >= threshold).unwrap();
    let first_nonzero = magnitude.iter().position(|&x| x != 0.0).unwrap();
    (first_nonzero, onset(FLOOR), onset(peak * 0.1))
}

/// Frames kept after the impulse: past the deepest limiter lookahead.
const TAIL: usize = 8 * BLOCK;
/// −40 dBFS: small enough that every curve and the limiter stay linear.
const IMPULSE: f32 = 0.01;

/// The left output of insert `id` (defaults, then `changes`) for an impulse
/// on both inputs, from the impulse on, and the latency the module reports.
fn impulse_response(rate: usize, id: &str, changes: &[(&str, f32)]) -> (Vec<f32>, usize) {
    let mut module = confu_modules::create(id).unwrap();
    let d = module.descriptor();
    let mut params: Vec<_> = d.params.iter().map(|p| p.default).collect();
    for &(param, value) in changes {
        params[d.params.iter().position(|p| p.id == param).unwrap()] = value;
    }
    module.prepare(&PrepareContext {
        sample_rate: rate as f32,
        max_block: BLOCK,
    });
    module.reset(&params);
    let latency = module.latency_frames();
    let mut input = [0.0; BLOCK];
    let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
    let mut events_out = EventQueue::new();
    let mut transport = Transport {
        sample_rate: rate as f64,
        ..Transport::default()
    };
    let mut process = |input: &[f32], left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]| {
        module.process(&mut ProcessContext {
            connected_inputs: 0b11,
            frames: BLOCK,
            params: &params,
            events: &[],
            events_out: &mut events_out,
            transport: &transport,
            inputs: &[input, input],
            outputs: &mut [left, right],
        });
        transport.frame += BLOCK as u64;
    };
    // Let any bias or DC-blocker startup transient decay before the impulse.
    for _ in (0..rate).step_by(BLOCK) {
        process(&input, &mut left, &mut right);
    }
    let mut response = Vec::with_capacity(TAIL);
    input[0] = IMPULSE;
    while response.len() < TAIL {
        process(&input, &mut left, &mut right);
        assert_eq!(left, right);
        response.extend_from_slice(&left);
        input[0] = 0.0;
    }
    (response, latency)
}

/// Index of the largest magnitude.
fn peak(response: &[f32]) -> usize {
    (0..response.len())
        .max_by(|&a, &b| response[a].abs().total_cmp(&response[b].abs()))
        .unwrap()
}

#[test]
fn instrument_onsets_and_master_lookahead_across_sample_rates() {
    // Master timing contract: 4 ms of lookahead plus the detector's slack.
    assert_eq!(Limiter::latency(48_000.0), 216);
    for rate in RATES {
        for (module, params, stereo, onset_range) in [
            ("confu.osc", r#"{"waveform":1,"level":0.1}"#, false, 16..=16),
            ("confu.acid", r#"{"voicing":1}"#, false, 39..=42),
            ("confu.mono", "{}", false, 39..=44),
            ("confu.poly", "{}", true, 15..=19),
            ("confu.piano", "{}", true, 1..=2),
            ("confu.strings", "{}", true, 12..=32),
        ] {
            let (first_nonzero, onset, attack) = note_to_bus(rate, module, params, stereo);
            println!(
                "{rate} {module}: first nonzero {first_nonzero}, onset {onset}, attack {attack}"
            );
            assert!(
                onset_range.contains(&onset),
                "{rate} {module}: onset {onset}"
            );
            if module == "confu.osc" {
                assert_eq!(first_nonzero, Osc::LATENCY);
            }
        }
    }
}

#[test]
fn engine_latency_whole_samples() {
    for rate in RATES {
        // A dry path through the 4× oversampler is linear phase: it peaks
        // at the reported latency and mirrors about it, which a half-frame
        // centre could not.
        for module in ["confu.saturator", "confu.fuzz"] {
            let (response, latency) = impulse_response(rate, module, &[("mix", 0.0)]);
            assert_eq!(peak(&response), latency, "{rate} {module}");
            for k in 1..=8 {
                let (before, after) = (response[latency - k], response[latency + k]);
                assert!(
                    (before - after).abs() <= 1.0e-9,
                    "{rate} {module}: ±{k} taps {before} and {after}"
                );
            }
        }
        // The limiter below its ceiling is a pure delay of its latency.
        let (response, latency) = impulse_response(rate, "confu.limiter", &[]);
        assert_eq!(latency, Limiter::latency(rate as f32));
        for (n, &y) in response.iter().enumerate() {
            assert_eq!(y, if n == latency { IMPULSE } else { 0.0 }, "{rate} at {n}");
        }
    }
}

#[test]
fn oversampled_insert_impulse_peaks_across_sample_rates() {
    for rate in RATES {
        // The wet paths add their tone filters and the curves' own
        // smoothing, so they peak at or just past the reported latency.
        // The saturator is level-matched, so its 0.01 impulse comes back
        // near unity; the two drives add gain.
        for (module, floor) in [
            ("confu.overdrive", 0.01),
            ("confu.distortion", 0.01),
            ("confu.saturator", 0.005),
            ("confu.fuzz", 0.005),
        ] {
            let (response, latency) = impulse_response(rate, module, &[]);
            let peak = peak(&response);
            println!(
                "{rate} {module}: peak at {peak}, value {:.6}",
                response[peak]
            );
            assert!(response[peak].abs() > floor, "{rate} {module}");
            assert!(
                (latency..=latency + 3).contains(&peak),
                "{rate} {module}: peak {peak}, latency {latency}"
            );
        }
    }
}

#[test]
fn wet_only_parallel_return_preserves_the_direct_path_and_delays_the_send() {
    let patch = Patch::from_json(
        r#"{"tempo":120,"modules":[
            {"slot":0,"type":"confu.osc","params":{"waveform":1,"level":0.1}},
            {"slot":1,"type":"confu.mixer","params":{"ch1_send_a":1}},
            {"slot":2,"type":"confu.delay","params":{"time":1,"mix":1,"feedback":0,"dry":0}},
            {"slot":3,"type":"confu.master"}
        ],"cables":[
            {"from":[0,"out"],"to":[1,"ch1"]},
            {"from":[1,"l"],"to":[3,"l"]},{"from":[1,"r"],"to":[3,"r"]},
            {"from":[1,"send_a"],"to":[2,"in"]},
            {"from":[2,"l"],"to":[3,"return_a_l"]},{"from":[2,"r"],"to":[3,"return_a_r"]}
        ],"output":[3,"l","r"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    for rate in RATES {
        let mut engine = Engine::with_patch(&confu_modules::MODULES, rate as f32, BLOCK, &patch);
        let echo = rate / 4; // An eighth note at 120 BPM.
        let mut send = Vec::new();
        let mut return_l = Vec::new();
        let mut return_r = Vec::new();
        let mut dry_l = Vec::new();
        let mut master_l = Vec::new();
        for _ in 0..(2 * echo + 4 * BLOCK).div_ceil(BLOCK) {
            let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
            engine.process(&mut left, &mut right);
            send.extend_from_slice(engine.output_buffer(1, 2).unwrap());
            return_l.extend_from_slice(engine.output_buffer(2, 0).unwrap());
            return_r.extend_from_slice(engine.output_buffer(2, 1).unwrap());
            dry_l.extend_from_slice(engine.output_buffer(1, 0).unwrap());
            master_l.extend(left);
        }
        assert!(send.iter().any(|&x| x.abs() > FLOOR));
        assert!(return_l[..echo].iter().all(|&x| x == 0.0));
        assert!(return_r[..2 * echo].iter().all(|&x| x == 0.0));
        assert_eq!(return_l[echo..], send[..send.len() - echo]);
        assert_eq!(return_r[2 * echo..], send[..send.len() - 2 * echo]);
        assert_eq!(master_l[..echo], dry_l[..echo]);
        for ((master, dry), wet) in master_l.iter().zip(&dry_l).zip(&return_l) {
            assert_eq!(*master, dry + wet);
        }
    }
}
