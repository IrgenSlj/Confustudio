//! Offline rendering, WAV I/O, measurement and the module quality suite.
//!
//! Everything that turns "it sounds right" into a number lives here.

pub mod loudness;
pub mod measure;
pub mod quality;
pub mod report;
pub mod spectrum;
pub mod wav;

use confu_engine::Engine;
use confu_sdk::{Module, ProcessContext};

/// Renders `frames` of mono audio from an engine.
pub fn render_engine(engine: &mut Engine, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames];
    engine.process(&mut out);
    out
}

/// Renders `frames` from a single prepared module with fixed params, feeding
/// silence to any inputs. Returns the first output port only.
pub fn render_module(
    module: &mut dyn Module,
    params: &[f32],
    frames: usize,
    max_block: usize,
) -> Vec<f32> {
    let descriptor = module.descriptor();
    let silence = vec![0.0; max_block];
    let inputs: Vec<&[f32]> = descriptor.inputs.iter().map(|_| &silence[..]).collect();
    let mut scratch: Vec<Vec<f32>> = descriptor
        .outputs
        .iter()
        .map(|_| vec![0.0; max_block])
        .collect();
    let mut out = Vec::with_capacity(frames);
    let mut done = 0;
    while done < frames {
        let n = (frames - done).min(max_block);
        {
            let mut outputs: Vec<&mut [f32]> = scratch.iter_mut().map(|b| &mut b[..n]).collect();
            let mut ctx = ProcessContext {
                frames: n,
                params,
                events: &[],
                inputs: &inputs,
                outputs: &mut outputs,
            };
            module.process(&mut ctx);
        }
        if let Some(first) = scratch.first() {
            out.extend_from_slice(&first[..n]);
        } else {
            out.resize(out.len() + n, 0.0);
        }
        done += n;
    }
    out
}
