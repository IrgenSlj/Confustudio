//! What a song keeps of a block beside the block itself: its values, the
//! scenes', its curves, routes and sound.

use alloc::format;
use alloc::vec::Vec;

use crate::BlockId;
use crate::project::Project;

/// Forgets everything stored under a block that has gone or changed.
pub(super) fn forget_params(project: &mut Project, id: BlockId) {
    project.topology.unroute(id);
    project.samplers.remove(&id);
    forget(project, id, &|_| true);
}

/// Forgets the params of `block` that `gone` names wherever the song keeps
/// something of them: their values, the scenes' and the routes that move
/// them. What has the block's channel or send next starts clean.
fn forget(project: &mut Project, block: BlockId, gone: &dyn Fn(&str) -> bool) {
    let routes = &mut project.topology.routes;
    routes.retain(|r| r.to != block || !gone(&r.param));
    (project.knobs).retain(|_, to| to.block != Some(block) || !gone(&to.param));
    for drawn in project.drawn_mut() {
        if let Some(curves) = drawn.get_mut(&block) {
            curves.retain(|id, _| !gone(id));
            if curves.is_empty() {
                drawn.remove(&block);
            }
        }
    }
    for params in core::iter::once(&mut project.params)
        .chain(project.scenes.iter_mut().map(|scene| &mut scene.params))
    {
        if let Some(overrides) = params.get_mut(&block) {
            overrides.retain(|id, _| !gone(id));
            if overrides.is_empty() {
                params.remove(&block);
            }
        }
    }
}

/// Gives `to` the values, the scenes' and the curves of `from`.
pub(super) fn copy_params(project: &mut Project, from: BlockId, to: BlockId) {
    if let Some(sound) = project.sound_of(from) {
        project.samplers.insert(to, sound);
    }
    for drawn in project.drawn_mut() {
        if let Some(curves) = drawn.get(&from).cloned() {
            drawn.insert(to, curves);
        }
    }
    for params in core::iter::once(&mut project.params)
        .chain(project.scenes.iter_mut().map(|scene| &mut scene.params))
    {
        if let Some(values) = params.get(&from).cloned() {
            params.insert(to, values);
        }
    }
}

pub(super) fn copy_channel(project: &mut Project, from: usize, to: usize) {
    forget_channel(project, to);
    let mixer = project.topology.mixer;
    let (source, target) = (format!("ch{}_", from + 1), format!("ch{}_", to + 1));
    let renamed = |id: &str| Some(format!("{target}{}", id.strip_prefix(&source)?));
    for drawn in project.drawn_mut() {
        if let Some(curves) = drawn.get_mut(&mixer) {
            let copies: Vec<_> = (curves.iter())
                .filter_map(|(id, knots)| Some((renamed(id)?, knots.clone())))
                .collect();
            curves.extend(copies);
        }
    }
    for params in core::iter::once(&mut project.params)
        .chain(project.scenes.iter_mut().map(|scene| &mut scene.params))
    {
        if let Some(overrides) = params.get_mut(&mixer) {
            let copies: Vec<_> = overrides
                .iter()
                .filter_map(|(id, v)| Some((renamed(id)?, *v)))
                .collect();
            overrides.extend(copies);
        }
    }
}

/// Clears every level on a send: each channel's, with where it leaves, each
/// group's and the return's level on the master.
pub(super) fn forget_send(project: &mut Project, send: usize) {
    let letter = confu_modules::mixer::SEND_LETTERS[send];
    let (channel, group, level) = (
        format!("_send_{letter}"),
        format!("send_{letter}"),
        format!("return_{letter}"),
    );
    let (mixer, bus) = (project.topology.mixer, project.topology.bus);
    let strips: Vec<BlockId> = project.topology.groups.iter().map(|g| g.strip.id).collect();
    let point = format!("{channel}_pre");
    forget(project, mixer, &|id| {
        id.ends_with(&channel) || id.ends_with(&point)
    });
    for strip in strips {
        forget(project, strip, &|id| id == group);
    }
    forget(project, bus, &|id| id == level);
}

pub(super) fn forget_channel(project: &mut Project, channel: usize) {
    let prefix = format!("ch{}_", channel + 1);
    forget(project, project.topology.mixer, &|id| {
        id.starts_with(&prefix)
    });
}
