//! Hostile input: every module survives silence, an impulse, full-scale
//! noise at param corners, notes at the ends of the MIDI range, every
//! block size and every rate a host may hand it; the engine turns
//! non-finite params into clean ones.
//!
//! Surviving means finite output; at default params, a peak under +24 dBFS
//! per stereo input summed (a bus adds its inputs); at param corners, where
//! stacked boosts are legitimately huge, a tail that does not grow past
//! that bound once the input stops (instability grows by itself); a tail that never turns
//! subnormal (B1: decaying state snaps first); and the same bits at every
//! block size (B8).

use std::sync::Arc;

use crate::support::{bind, on_every_core};

use confu_assets::Sample;
use confu_dsp::noise;
use confu_engine::{Engine, Patch};
use confu_sdk::{Event, EventKind, Module, ModuleDescriptor, NoteId, PrepareContext, Transport};

/// +24 dBFS: far above any musical level, far below a blow-up.
const BOUND: f32 = 16.0;

/// The bound for a module: a bus may sum every stereo input at full gain.
fn bound(d: &ModuleDescriptor) -> f32 {
    BOUND * (d.inputs.len() / 2).max(1) as f32
}
const RATES: [f32; 4] = [44_100.0, 48_000.0, 96_000.0, 192_000.0];

/// What a module is fed.
struct Stimulus<'a> {
    /// Input sample at a frame.
    input: &'a (dyn Fn(u64) -> f32 + Sync),
    /// (frame, on, pitch in octaves from C4, velocity).
    notes: &'a [(u64, bool, f32, f32)],
}

fn silence(_: u64) -> f32 {
    0.0
}

fn impulse(frame: u64) -> f32 {
    if frame == 0 { 1.0 } else { 0.0 }
}

/// Full-scale white noise.
fn noise_input(frame: u64) -> f32 {
    (noise::counter(0x0405_711e, frame) >> 40) as f32 / (1u64 << 23) as f32 - 1.0
}

/// MIDI 0, two mid notes and MIDI 127 together, loud and soft, released
/// at frame `off`.
fn extremes(off: u64) -> [(u64, bool, f32, f32); 8] {
    let top = 127.0 / 12.0 - 5.0;
    [
        (0, true, -5.0, 1.0),
        (0, true, 0.0, 1.0 / 127.0),
        (0, true, 0.75, 1.0),
        (0, true, top, 1.0),
        (off, false, -5.0, 0.0),
        (off, false, 0.0, 0.0),
        (off, false, 0.75, 0.0),
        (off, false, top, 0.0),
    ]
}

const ONE_NOTE: &[(u64, bool, f32, f32)] = &[(0, true, 0.0, 1.0), (12_000, false, 0.0, 0.0)];

/// Renders every output port of `module`, interleaved per frame.
fn render(
    module: &mut dyn Module,
    params: &[f32],
    stimulus: &Stimulus,
    rate: f32,
    block: usize,
    frames: usize,
) -> Vec<f32> {
    let d = module.descriptor();
    module.prepare(&PrepareContext {
        sample_rate: rate,
        max_block: block,
    });
    module.reset(params);
    let mut events_out = PrepareContext {
        sample_rate: rate,
        max_block: block,
    }
    .event_queue();
    let mut scratch = vec![vec![0.0_f32; block]; d.outputs.len()];
    let mut input = vec![0.0_f32; block];
    let mut out = Vec::with_capacity(frames * d.outputs.len());
    let mut done = 0;
    while done < frames {
        let n = (frames - done).min(block);
        for (k, v) in input[..n].iter_mut().enumerate() {
            *v = (stimulus.input)((done + k) as u64);
        }
        let events: Vec<Event> = stimulus
            .notes
            .iter()
            .filter(|(at, ..)| (done as u64..(done + n) as u64).contains(at))
            .map(|&(at, on, pitch, velocity)| {
                let id = NoteId::live(pitch);
                let kind = if on {
                    EventKind::NoteOn {
                        id,
                        pitch,
                        velocity,
                    }
                } else {
                    EventKind::NoteOff { id, pitch }
                };
                Event::new((at - done as u64) as u32, kind)
            })
            .collect();
        let transport = Transport {
            playing: true,
            sample_rate: f64::from(rate),
            frame: done as u64,
            restarted: done == 0,
            ..Transport::default()
        };
        let inputs: Vec<&[f32]> = d.inputs.iter().map(|_| &input[..n]).collect();
        let mut outputs: Vec<&mut [f32]> = scratch.iter_mut().map(|b| &mut b[..n]).collect();
        events_out.clear();
        module.process(&mut confu_sdk::ProcessContext {
            connected_inputs: (1 << d.inputs.len()) - 1,
            frames: n,
            params,
            events: &events,
            events_out: &mut events_out,
            transport: &transport,
            inputs: &inputs,
            outputs: &mut outputs,
        });
        for k in 0..n {
            out.extend(scratch.iter().map(|b| b[k]));
        }
        done += n;
    }
    out
}

fn defaults(d: &ModuleDescriptor) -> Vec<f32> {
    d.params.iter().map(|p| p.default).collect()
}

/// Peak of `out`, asserting every sample is finite.
fn peak(out: &[f32], what: &str) -> f32 {
    out.iter().fold(0.0_f32, |m, &v| {
        assert!(v.is_finite(), "{what}: non-finite output");
        m.max(v.abs())
    })
}

/// A second of full-scale stereo noise at 48 kHz, bound to every module
/// that plays samples.
fn sample() -> Arc<Sample> {
    let frames = 48_000_u32;
    let mut bytes = b"CFP1".to_vec();
    for word in [48_000, 2, frames] {
        bytes.extend(word.to_le_bytes());
    }
    for n in 0..2 * u64::from(frames) {
        bytes.extend(noise_input(n).to_le_bytes());
    }
    Arc::new(Sample::from_canonical(&bytes).unwrap())
}

/// Runs `f` on a fresh instance of every module, one thread each.
fn each_module(f: impl Fn(&'static ModuleDescriptor, &mut dyn Module) + Sync) {
    let sample = sample();
    std::thread::scope(|scope| {
        for &d in confu_modules::REGISTRY {
            let (f, sample) = (&f, sample.clone());
            scope.spawn(move || {
                let mut module = confu_modules::create(d.id).unwrap();
                bind(module.as_mut(), sample);
                f(d, module.as_mut());
            });
        }
    });
}

#[test]
fn safety_hostile_input_suite_silence_and_impulse_decay_cleanly() {
    each_module(|d, module| {
        for rate in RATES {
            for (name, stimulus) in [
                (
                    "silence",
                    Stimulus {
                        input: &silence,
                        notes: &[],
                    },
                ),
                (
                    "impulse",
                    Stimulus {
                        input: &impulse,
                        notes: ONE_NOTE,
                    },
                ),
            ] {
                let frames = (rate * 12.0) as usize;
                let what = format!("{} {name} @ {rate}", d.id);
                let out = render(module, &defaults(d), &stimulus, rate, 128, frames);
                let peak = peak(&out, &what);
                assert!(peak <= bound(d), "{what}: peak {peak}");
                let tail = &out[out.len() - d.outputs.len() * rate as usize..];
                let subnormal = tail.iter().filter(|v| v.is_subnormal()).count();
                assert_eq!(subnormal, 0, "{what}: subnormal tail");
            }
        }
    });
}

/// Corner `k` of the ranges: all low, all high, then seeded mixes of the two.
fn corner(d: &ModuleDescriptor, k: u64) -> Vec<f32> {
    d.params
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let high = match k {
                0 => false,
                1 => true,
                _ => noise::counter(k, i as u64) & 1 == 1,
            };
            if high { p.max } else { p.min }
        })
        .collect()
}

#[test]
fn safety_hostile_input_suite_param_corners_and_extreme_notes() {
    const CORNERS: u64 = 18;
    let sample = sample();
    let runs: Vec<_> = confu_modules::REGISTRY
        .iter()
        .flat_map(|&d| (0..CORNERS).map(move |k| (d, k)))
        .collect();
    let peaks = on_every_core(&runs, |&(d, k)| {
        let mut module = confu_modules::create(d.id).unwrap();
        bind(module.as_mut(), sample.clone());
        let params = corner(d, k);
        let mut worst = (0.0_f32, 0.0_f32);
        for rate in [44_100.0, 192_000.0] {
            let what = format!("{} corner {k} @ {rate}", d.id);
            // Half a second of noise and notes, then two of silence.
            let drive = (rate * 0.5) as u64;
            let notes = extremes(drive);
            let input = |frame| {
                if frame < drive {
                    noise_input(frame)
                } else {
                    0.0
                }
            };
            let stimulus = Stimulus {
                input: &input,
                notes: &notes,
            };
            let frames = (rate * 2.5) as usize;
            let out = render(module.as_mut(), &params, &stimulus, rate, 128, frames);
            // Instability grows by itself. The last half second may hold
            // a designed self-oscillation under the bound, but may not
            // pass both the bound and what came before (a free-running
            // source wobbles a little).
            let split = (rate * 2.0) as usize * d.outputs.len();
            let (driven, tail) = (peak(&out[..split], &what), peak(&out[split..], &what));
            let limit = (1.05 * driven).max(bound(d));
            assert!(tail <= limit, "{what}: tail grows from {driven} to {tail}");
            worst = (worst.0.max(driven), worst.1.max(tail));
        }
        worst
    });
    for (d, peaks) in confu_modules::REGISTRY
        .iter()
        .zip(peaks.chunks(CORNERS as usize))
    {
        let (driven, tail) = peaks
            .iter()
            .fold((0.0_f32, 0.0_f32), |w, p| (w.0.max(p.0), w.1.max(p.1)));
        println!("{:<16} peak {driven:>12.2}  tail {tail:>12.2}", d.id);
    }
}

#[test]
fn safety_hostile_input_suite_every_block_size_renders_the_same_bits() {
    let stimulus = Stimulus {
        input: &noise_input,
        notes: ONE_NOTE,
    };
    each_module(|d, module| {
        let params = defaults(d);
        let reference = render(module, &params, &stimulus, 48_000.0, 128, 24_000);
        for block in [1, 7, 61, 1024] {
            let out = render(module, &params, &stimulus, 48_000.0, block, 24_000);
            let same = out
                .iter()
                .zip(&reference)
                .all(|(a, b)| a.to_bits() == b.to_bits());
            assert!(same, "{} differs at block {block}", d.id);
        }
    });
}

#[test]
fn safety_hostile_input_suite_non_finite_params_become_clean() {
    for d in confu_modules::REGISTRY {
        let json = format!(r#"{{"modules": [{{"slot": 0, "type": "{}"}}]}}"#, d.id);
        let patch = Patch::from_json(&json, &confu_modules::MODULES).unwrap();
        let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
        for (index, p) in d.params.iter().enumerate() {
            for (value, expect) in [
                (f32::NAN, p.default),
                (f32::INFINITY, p.max),
                (f32::NEG_INFINITY, p.min),
            ] {
                assert!(engine.set_param(0, index, value));
                assert_eq!(
                    engine.params(0).unwrap()[index],
                    expect,
                    "{} {}",
                    d.id,
                    p.id
                );
            }
        }
        assert!(!engine.schedule(0, 0, 1.0, f64::NAN) || d.params.is_empty());
    }
}
