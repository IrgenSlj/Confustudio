//! The realtime engine.
//!
//! M0 scope: a fixed chain of one `confu.osc` module, mono out. This is enough
//! to prove the native/WASM/allocation constraints end to end. The slot graph,
//! transport, event routing and arena allocator arrive in M2 (`docs/PLAN.md`).

use confu_sdk::{Module, ModuleDescriptor, PrepareContext, ProcessContext};

/// Default largest block, matching the Web Audio render quantum.
pub const DEFAULT_MAX_BLOCK: usize = 128;

/// The engine.
pub struct Engine {
    module: Box<dyn Module>,
    params: Vec<f32>,
    max_block: usize,
}

impl Engine {
    /// Builds an engine. Allocates; call off the realtime path.
    ///
    /// `max_block` is clamped to at least 1.
    pub fn new(sample_rate: f32, max_block: usize) -> Self {
        let max_block = max_block.max(1);
        let mut module = confu_modules::create("confu.osc").expect("confu.osc is registered");
        module.prepare(&PrepareContext {
            sample_rate,
            max_block,
        });
        let params: Vec<f32> = module
            .descriptor()
            .params
            .iter()
            .map(|p| p.default)
            .collect();
        module.reset(&params);
        Self {
            module,
            params,
            max_block,
        }
    }

    /// Descriptor of the module this engine is running.
    pub fn descriptor(&self) -> &'static ModuleDescriptor {
        self.module.descriptor()
    }

    /// Current param values, in descriptor order.
    pub fn params(&self) -> &[f32] {
        &self.params
    }

    /// Sets a param by index; the value is clamped to its range. Returns
    /// `false` if the index does not exist.
    pub fn set_param(&mut self, index: usize, value: f32) -> bool {
        match self.module.descriptor().params.get(index) {
            Some(p) => {
                self.params[index] = p.clamp(value);
                true
            }
            None => false,
        }
    }

    /// Sets a param by id. Returns `false` if the id does not exist.
    pub fn set_param_by_id(&mut self, id: &str, value: f32) -> bool {
        match self.module.descriptor().param_index(id) {
            Some(index) => self.set_param(index, value),
            None => false,
        }
    }

    /// Clears module state and jumps to the current params without smoothing.
    pub fn reset(&mut self) {
        self.module.reset(&self.params);
    }

    /// Fills `out` with mono audio. Realtime-safe: never allocates.
    pub fn process(&mut self, out: &mut [f32]) {
        for block in out.chunks_mut(self.max_block) {
            let frames = block.len();
            let mut outputs = [block];
            let mut ctx = ProcessContext {
                frames,
                params: &self.params,
                events: &[],
                inputs: &[],
                outputs: &mut outputs,
            };
            self.module.process(&mut ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    #[test]
    fn output_does_not_depend_on_how_the_host_slices_blocks() {
        let mut whole = Engine::new(SR, DEFAULT_MAX_BLOCK);
        let mut sliced = Engine::new(SR, DEFAULT_MAX_BLOCK);
        whole.set_param_by_id("freq", 1_000.0);
        sliced.set_param_by_id("freq", 1_000.0);

        let mut a = vec![0.0; 4_000];
        whole.process(&mut a);

        let mut b = vec![0.0; 4_000];
        for chunk in b.chunks_mut(37) {
            sliced.process(chunk);
        }
        assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
    }

    #[test]
    fn params_are_clamped_and_unknown_ones_rejected() {
        let mut engine = Engine::new(SR, DEFAULT_MAX_BLOCK);
        assert!(engine.set_param_by_id("freq", 1.0e9));
        assert_eq!(engine.params()[0], 20_000.0);
        assert!(!engine.set_param(99, 1.0));
        assert!(!engine.set_param_by_id("nope", 1.0));
    }

    #[test]
    fn reset_restarts_the_waveform() {
        let mut engine = Engine::new(SR, DEFAULT_MAX_BLOCK);
        let mut first = vec![0.0; 512];
        engine.process(&mut first);
        engine.reset();
        let mut again = vec![0.0; 512];
        engine.process(&mut again);
        assert_eq!(first, again);
    }
}
