//! Offline rendering, WAV I/O, measurement and the module quality suite.
//!
//! Everything that turns "it sounds right" into a number lives here.

#![forbid(unsafe_code)]

pub mod loudness;
pub mod measure;
mod mixdown;
pub mod quality;
pub mod report;
pub mod spectrum;
pub mod wav;

pub use mixdown::Mixdown;

use confu_assets::{Key, Sample};
use confu_engine::Engine;
use confu_sdk::{Event, EventKind, EventQueue, Module, ProcessContext, Transport};

/// Binds the recordings to an offline engine before rendering.
///
/// # Errors
/// They exceed the engine's budget or the patch asks for missing recordings.
pub fn bind_samples(engine: &mut Engine, samples: Vec<(Key, Sample)>) -> Result<(), String> {
    for (key, sample) in samples {
        if !engine.install_sample(key, sample) {
            return Err("the song's recordings do not fit the engine".into());
        }
    }
    match engine.missing_samples() {
        0 => Ok(()),
        n => Err(format!("{n} of the song's recordings are not in the file")),
    }
}

/// Renders `frames` of stereo audio from an engine: `(left, right)`.
pub fn render_engine(engine: &mut Engine, frames: usize) -> (Vec<f32>, Vec<f32>) {
    let mut left = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    engine.process(&mut left, &mut right);
    (left, right)
}

/// Interleaves two channels.
pub fn interleave(left: &[f32], right: &[f32]) -> Vec<f32> {
    left.iter().zip(right).flat_map(|(&l, &r)| [l, r]).collect()
}

/// Amplitude of the test tone fed to every input by [`render_module`].
pub const TEST_INPUT_LEVEL: f32 = 0.25;

/// Renders `frames` from a single prepared module with fixed params under a
/// playing transport. Every input gets a 220 Hz sine at
/// [`TEST_INPUT_LEVEL`]; a note (C4, full velocity) starts at frame 0 and is
/// released halfway. Returns the first output port only.
pub fn render_module(
    module: &mut dyn Module,
    params: &[f32],
    frames: usize,
    max_block: usize,
) -> Vec<f32> {
    render_outputs(module, params, frames, max_block, 48_000.0, 1)
        .into_iter()
        .next()
        .unwrap_or_else(|| vec![0.0; frames])
}

/// Renders the diagnostic fixture and retains one buffer per output port.
fn render_outputs(
    module: &mut dyn Module,
    params: &[f32],
    frames: usize,
    max_block: usize,
    sample_rate: f64,
    output_count: usize,
) -> Vec<Vec<f32>> {
    let descriptor = module.descriptor();
    let mut scratch: Vec<Vec<f32>> = descriptor
        .outputs
        .iter()
        .map(|_| vec![0.0; max_block])
        .collect();
    let mut tone = vec![0.0; max_block];
    let mut events_out = EventQueue::new();
    let release = frames / 2;
    let mut out: Vec<_> = descriptor
        .outputs
        .iter()
        .take(output_count)
        .map(|_| Vec::with_capacity(frames))
        .collect();
    let mut done = 0;
    while done < frames {
        let n = (frames - done).min(max_block);
        for (i, t) in tone[..n].iter_mut().enumerate() {
            let phase = ((done + i) as f64 * 220.0 / sample_rate).fract();
            *t = TEST_INPUT_LEVEL * (std::f64::consts::TAU * phase).sin() as f32;
        }
        let mut events = Vec::new();
        if done == 0 {
            events.push(Event::new(
                0,
                EventKind::NoteOn {
                    id: confu_sdk::NoteId(0),
                    pitch: 0.0,
                    velocity: 1.0,
                },
            ));
        }
        if (done..done + n).contains(&release) {
            events.push(Event::new(
                (release - done) as u32,
                EventKind::NoteOff {
                    id: confu_sdk::NoteId(0),
                    pitch: 0.0,
                },
            ));
        }
        let transport = Transport {
            playing: true,
            sample_rate,
            frame: done as u64,
            restarted: done == 0,
            ..Transport::default()
        };
        {
            let inputs: Vec<&[f32]> = descriptor.inputs.iter().map(|_| &tone[..n]).collect();
            let mut outputs: Vec<&mut [f32]> = scratch.iter_mut().map(|b| &mut b[..n]).collect();
            events_out.clear();
            let mut ctx = ProcessContext {
                connected_inputs: 0,
                frames: n,
                params,
                events: &events,
                events_out: &mut events_out,
                transport: &transport,
                inputs: &inputs,
                outputs: &mut outputs,
            };
            module.process(&mut ctx);
        }
        for (port, block) in out.iter_mut().zip(&scratch) {
            port.extend_from_slice(&block[..n]);
        }
        done += n;
    }
    out
}
