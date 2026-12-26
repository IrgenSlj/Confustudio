//! `doc.preset`: blocks given one of the sounds that come with their module.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::vec::Vec;

use confu_sdk::ModuleDescriptor;
use confu_song::{BlockId, Command, Project};

use crate::controls::block_id;
use crate::envelope::{MAX_BATCH, Params};
use crate::error::{Code, Error};

/// What `doc.preset` takes.
pub(crate) const FIELDS: [&str; 3] = ["expectedRevision", "blocks", "name"];

/// The names of the sounds that come with `module`.
pub(crate) fn names(module: &str) -> Vec<&'static str> {
    let sounds = confu_modules::sounds(module).into_iter();
    sounds.map(|(name, _)| name).collect()
}

/// The commands that give each of the blocks the call lists the sound it
/// names.
pub(crate) fn commands(project: &Project, p: &Params) -> Result<Vec<Command>, Error> {
    let name = Params::need("name", p.string("name")?)?;
    let blocks = Params::need("blocks", p.get("blocks"))?;
    let blocks = blocks.as_array().filter(|b| !b.is_empty());
    let blocks = blocks.ok_or_else(|| Error::params("blocks", "a list of blocks' IDs"))?;
    if blocks.len() > MAX_BATCH {
        return Err(Error::new(Code::OutOfRange, format!("at most {MAX_BATCH}")).at("blocks"));
    }
    let mut commands = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        let at = format!("blocks.{i}");
        let block = block_id(block).map_err(|e| e.at(at.clone()))?;
        let module = project.block_descriptor(block).ok_or_else(|| {
            Error::new(Code::NotFound, format!("the project has no block {block}")).at(at)
        })?;
        let sounds = confu_modules::sounds(module.id);
        let sound = sounds.iter().find(|s| s.0.eq_ignore_ascii_case(name));
        let (_, knobs) = sound.ok_or_else(|| unknown(block, module, name))?;
        let knob = |&(id, value): &(&str, f32)| (id.to_owned(), f64::from(value));
        commands.extend(project.dress(block, &knobs.iter().map(knob).collect()));
    }
    Ok(commands)
}

/// `name` is no sound of `module`: which ones there are.
fn unknown(block: BlockId, module: &ModuleDescriptor, name: &str) -> Error {
    let (kind, has) = (module.name, names(module.id));
    let message = if has.is_empty() {
        format!("block {block}, a {kind}, comes with no sounds")
    } else {
        format!("a {kind} has no sound `{name}`; it has {}", has.join(", "))
    };
    Error::new(Code::NotFound, message).at("name")
}
