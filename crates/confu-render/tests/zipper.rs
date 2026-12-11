//! Zipper: a continuous param stepped from one end of its range to the other
//! sounds no rougher than the module held at either end, or swept across the
//! same values in 50 ms. Roughness is the largest second difference of the
//! output, which a click, a jump in frequency or a stair-stepped control
//! raises far above any 1 kHz tone (A4). The held renders keep a decaying
//! note fair: a step that arrives sooner is louder sooner, not rougher.

mod support;

use std::sync::Arc;

use confu_assets::Sample;
use confu_dsp::math;
use confu_sdk::{
    Curve, Event, EventKind, Module, ModuleDescriptor, ModuleKind, NoteId, PrepareContext,
};
use confu_sdk::{ProcessContext, Transport};

const SR: f32 = 48_000.0;
const BLOCK: usize = 16;
/// The step lands here, after the sound has settled.
const STEP: usize = 24_000;
/// The sweep it is held against: 50 ms, a fast hand on a knob.
const SWEEP: usize = 2_400;
/// Frames measured from the step.
const WINDOW: usize = 12_000;
/// A step may be this much rougher than the smoothest reference.
const RATIO: f32 = 2.0;
/// Below this second difference (−60 dBFS) a step is inaudible anyway.
const FLOOR: f32 = 1e-3;

/// −6 dBFS at 1 kHz.
fn tone(frame: usize) -> f32 {
    0.5 * math::sin(math::TAU * 1_000.0 * frame as f32 / SR)
}

/// The tone as a stereo sample, for the modules that play one.
fn sample() -> Arc<Sample> {
    let frames = 96_000_u32;
    let mut bytes = b"CFP1".to_vec();
    for word in [48_000, 2, frames] {
        bytes.extend(word.to_le_bytes());
    }
    for n in 0..frames as usize {
        bytes.extend(tone(n).to_le_bytes());
        bytes.extend(tone(n).to_le_bytes());
    }
    Arc::new(Sample::from_canonical(&bytes).unwrap())
}

/// Renders every output, interleaved, with the params of each block,
/// playing `pitch`.
fn render(module: &mut dyn Module, pitch: f32, params: impl Fn(usize) -> Vec<f32>) -> Vec<f32> {
    let d = module.descriptor();
    let prepare = PrepareContext {
        sample_rate: SR,
        max_block: BLOCK,
    };
    module.prepare(&prepare);
    module.reset(&params(0));
    let mut events_out = prepare.event_queue();
    let mut scratch = vec![[0.0_f32; BLOCK]; d.outputs.len()];
    let frames = STEP + WINDOW;
    let mut out = Vec::with_capacity(frames * d.outputs.len());
    // A note at the start and one shortly before the step, for sounds
    // that decay.
    let hits = [0, STEP - SWEEP];
    for start in (0..frames).step_by(BLOCK) {
        let input: Vec<f32> = (start..start + BLOCK).map(tone).collect();
        let events: Vec<Event> = hits
            .iter()
            .filter(|&&at| (start..start + BLOCK).contains(&at))
            .map(|&at| {
                let kind = EventKind::NoteOn {
                    id: NoteId::live(pitch),
                    pitch,
                    velocity: 1.0,
                };
                Event::new((at - start) as u32, kind)
            })
            .collect();
        let transport = Transport {
            playing: true,
            sample_rate: f64::from(SR),
            frame: start as u64,
            restarted: start == 0,
            ..Transport::default()
        };
        let inputs: Vec<&[f32]> = d.inputs.iter().map(|_| &input[..]).collect();
        let mut outputs: Vec<&mut [f32]> = scratch.iter_mut().map(|b| &mut b[..]).collect();
        events_out.clear();
        module.process(&mut ProcessContext {
            connected_inputs: (1 << d.inputs.len()) - 1,
            frames: BLOCK,
            params: &params(start),
            events: &events,
            events_out: &mut events_out,
            transport: &transport,
            inputs: &inputs,
            outputs: &mut outputs,
        });
        for k in 0..BLOCK {
            out.extend(scratch.iter().map(|b| b[k]));
        }
    }
    out
}

/// Largest second difference of any output from the step on.
fn roughness(out: &[f32], channels: usize) -> f32 {
    (0..channels)
        .map(|c| {
            let y: Vec<f32> = out.iter().skip(c).step_by(channels).copied().collect();
            (STEP..STEP + WINDOW)
                .map(|n| (y[n] - 2.0 * y[n - 1] + y[n - 2]).abs())
                .fold(0.0, f32::max)
        })
        .fold(0.0, f32::max)
}

fn continuous(d: &ModuleDescriptor) -> impl Iterator<Item = usize> + '_ {
    d.params
        .iter()
        .enumerate()
        .filter(|(_, p)| !matches!(p.curve, Curve::Stepped(_)) && p.labels.is_empty())
        .map(|(i, _)| i)
}

#[test]
fn pattern_a4_a_step_change_stays_under_the_zipper_threshold() {
    let sample = sample();
    let failures: Vec<String> = std::thread::scope(|scope| {
        let runs: Vec<_> = confu_modules::REGISTRY
            .iter()
            .filter(|d| !d.outputs.is_empty())
            .map(|&d| {
                let sample = sample.clone();
                scope.spawn(move || {
                    let mut module = confu_modules::create(d.id).unwrap();
                    module.bind_sample(sample);
                    let defaults: Vec<f32> = d.params.iter().map(|p| p.default).collect();
                    let mut failures = Vec::new();
                    // Instruments play one note at a time on each of five
                    // keys: every drum voice, and a synth's low register.
                    let pitches: &[f32] = if d.kind == ModuleKind::Instrument {
                        &[0.0, 1.0 / 12.0, 2.0 / 12.0, 3.0 / 12.0, 4.0 / 12.0]
                    } else {
                        &[0.0]
                    };
                    let steps = continuous(d).flat_map(|i| {
                        let p = &d.params[i];
                        pitches.iter().flat_map(move |&pitch| {
                            [(i, pitch, p.min, p.max), (i, pitch, p.max, p.min)]
                        })
                    });
                    let channels = d.outputs.len();
                    for (i, pitch, from, to) in steps {
                        let p = &d.params[i];
                        let with = |v: f32| {
                            let mut params = defaults.clone();
                            params[i] = v;
                            params
                        };
                        let mut rough = |params: &dyn Fn(usize) -> Vec<f32>| {
                            roughness(&render(module.as_mut(), pitch, params), channels)
                        };
                        let step = rough(&|f| with(if f < STEP { from } else { to }));
                        let sweep = rough(&|f| {
                            let t = (f + BLOCK).saturating_sub(STEP) as f32 / SWEEP as f32;
                            with(from + (to - from) * t.min(1.0))
                        });
                        let held = rough(&|_| with(from)).max(rough(&|_| with(to)));
                        if step > RATIO * sweep.max(held) + FLOOR {
                            failures.push(format!(
                                "{} {} {from} -> {to} at pitch {pitch:.3}: step {step:.2e}, sweep {sweep:.2e}, held {held:.2e}",
                                d.id, p.id
                            ));
                        }
                    }
                    failures
                })
            })
            .collect();
        runs.into_iter().flat_map(|r| r.join().unwrap()).collect()
    });
    assert!(failures.is_empty(), "zipper:\n{}", failures.join("\n"));
}
