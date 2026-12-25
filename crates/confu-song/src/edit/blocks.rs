//! Edits of what stands in a chain: inserts, their keys, and the pedals on the return channels.

use alloc::format;
use alloc::vec;

use super::params::{forget_params, forget_send};
use super::{invalid, not_found};
use crate::project::Project;
use crate::topology::Return;
use crate::{Block, BlockId, Chain, KeySource, ProjectError};

type Done = Result<(), ProjectError>;

fn insert_mut(project: &mut Project, id: BlockId) -> Result<&mut Block, ProjectError> {
    (project.topology.chains_mut())
        .flat_map(|chain| chain.iter_mut())
        .find(|effect| effect.id == id)
        .ok_or_else(|| not_found(format!("no insert {id}")))
}

pub(super) fn set_bypass(project: &mut Project, id: BlockId, bypass: bool) -> Done {
    insert_mut(project, id)?.bypass = bypass;
    Ok(())
}

pub(super) fn set_trails(project: &mut Project, id: BlockId, trails: bool) -> Done {
    let effect = insert_mut(project, id)?;
    if trails && !crate::compile::has_trails(effect.module) {
        return Err(invalid(format!("{} has no tail", effect.module)));
    }
    effect.trails = trails;
    Ok(())
}

pub(super) fn set_key(project: &mut Project, id: BlockId, key: Option<KeySource>) -> Done {
    insert_mut(project, id)?.key = key;
    Ok(())
}

/// Takes out an insert or a modulator.
pub(super) fn remove(project: &mut Project, id: BlockId) -> Done {
    let modulators = &mut project.topology.modulators;
    match modulators.iter().position(|m| m.block.id == id) {
        Some(at) => drop(modulators.remove(at)),
        None => drop(take(project, id)?),
    }
    forget_params(project, id);
    project.topology.missing.remove(&id);
    Ok(())
}

pub(super) fn move_to(project: &mut Project, id: BlockId, chain: Chain, index: usize) -> Done {
    let effect = take(project, id)?;
    insert(project, chain, index, effect)
}

pub(super) fn insert(project: &mut Project, chain: Chain, index: usize, effect: Block) -> Done {
    let list = project
        .topology
        .chain_mut(chain)
        .ok_or_else(|| not_found(format!("no chain {chain:?}")))?;
    if index > list.len() {
        return Err(not_found(format!("no position {index} in {chain:?}")));
    }
    list.insert(index, effect);
    Ok(())
}

fn take(project: &mut Project, id: BlockId) -> Result<Block, ProjectError> {
    for list in project.topology.chains_mut() {
        if let Some(index) = list.iter().position(|effect| effect.id == id) {
            return Ok(list.remove(index));
        }
    }
    Err(invalid(format!("block {id} is not an insert")))
}

pub(super) fn add_return(project: &mut Project, send: usize, pedal: Block) -> Done {
    if project.topology.return_on(send).is_some() {
        return Err(invalid(format!("send {send} already has a return")));
    }
    let returns = &mut project.topology.returns;
    let at = returns.partition_point(|r| r.send < send);
    let effects = vec![pedal];
    returns.insert(at, Return { send, effects });
    Ok(())
}

pub(super) fn remove_return(project: &mut Project, send: usize) -> Done {
    let returns = &mut project.topology.returns;
    let at = (returns.iter().position(|r| r.send == send))
        .ok_or_else(|| not_found(format!("no return on send {send}")))?;
    for pedal in returns.remove(at).effects {
        forget_params(project, pedal.id);
        project.topology.missing.remove(&pedal.id);
    }
    forget_send(project, send);
    Ok(())
}
