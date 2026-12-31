//! A block given a whole sound at once: a kit, a preset.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{BlockId, Command, Project};

impl Project {
    /// What gives `block` the sound `params`, by their ids: each that
    /// differs set to its value, in range, or back to its default where the
    /// sound names none. Nothing when it sounds so already.
    pub fn dress(&self, block: BlockId, params: &BTreeMap<String, f64>) -> Option<Command> {
        let module = self.block_descriptor(block)?;
        let commands: Vec<Command> = (module.params.iter())
            .filter_map(|p| {
                let default = f64::from(p.default);
                let want = (params.get(p.id))
                    .map(|&v| v.clamp(f64::from(p.min), f64::from(p.max)))
                    .filter(|&v| v != default);
                let have = self.param(block, p.id).filter(|&v| v != default);
                (want != have).then(|| Command::SetParam {
                    block,
                    id: p.id.to_owned(),
                    value: want,
                })
            })
            .collect();
        (!commands.is_empty()).then_some(Command::Batch(commands))
    }

    /// What takes the settings of `block` that `of` picks by their ids back
    /// to their defaults. Nothing when they are there already.
    pub fn undress(&self, block: BlockId, of: impl Fn(&str) -> bool) -> Option<Command> {
        let module = self.block_descriptor(block)?;
        let commands: Vec<Command> = (module.params.iter())
            .filter(|p| of(p.id))
            .filter(|p| {
                self.param(block, p.id)
                    .is_some_and(|v| v != f64::from(p.default))
            })
            .map(|p| Command::SetParam {
                block,
                id: p.id.to_owned(),
                value: None,
            })
            .collect();
        (!commands.is_empty()).then_some(Command::Batch(commands))
    }
}
