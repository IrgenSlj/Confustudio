//! Helpers shared by the integration tests.

use confu_engine::Engine;
use confu_song::{Cue, EngineOp, Project};

/// The patch the first song and pattern play.
pub fn compile(project: &Project) -> confu_song::Patch {
    confu_song::compile(project, Cue::first(project))
}

/// Applies document ops to a real engine, as the browser host does with the
/// binary records `confu-doc-web` encodes from them.
pub fn send(engine: &mut Engine, ops: &[EngineOp]) {
    for op in ops {
        match op {
            EngineOp::Tempo(bpm) => engine.set_tempo(*bpm),
            EngineOp::Meter(meter) => engine.set_meter(**meter),
            EngineOp::Bypass { slot, mode } => {
                let mode = confu_engine::BypassMode::from_code(*mode).expect("known mode");
                assert!(engine.set_bypass(*slot as usize, mode));
            }
            EngineOp::Fine { slot, cents } => {
                assert!(engine.set_fine(*slot as usize, *cents as f32));
            }
            EngineOp::Param { slot, index, value } => {
                assert!(engine.set_param(*slot as usize, *index as usize, *value as f32));
            }
            EngineOp::Data {
                slot,
                offset,
                values,
            } => {
                let values: Vec<f32> = values.iter().map(|&v| v as f32).collect();
                assert!(engine.write_data(*slot as usize, *offset as usize, &values));
            }
        }
    }
}
