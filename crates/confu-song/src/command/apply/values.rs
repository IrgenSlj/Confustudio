//! The values of controls: their own, the scenes', their curves and the
//! modulators on them.

use super::*;
use crate::project::{draw, no_curve};

/// Sets a block's param, or returns it to its default.
pub(super) fn set_param(
    project: &mut Project,
    client: bool,
    block: BlockId,
    id: String,
    value: Option<f64>,
) -> Result<Command, ProjectError> {
    project
        .check_param(block, &id, value.unwrap_or(0.0))
        .map_err(invalid)?;
    if client
        && let Some(v) = value
        && project.param(block, &id) != Some(v)
        && let Some(d) = project.block_descriptor(block)
    {
        check_range(d, &id, v).map_err(out_of_range)?;
    }
    let old = match value {
        Some(v) => project
            .params
            .entry(block)
            .or_default()
            .insert(id.clone(), v),
        None => {
            let map = project.params.get_mut(&block);
            let old = map.and_then(|m| m.remove(&id));
            if project.params.get(&block).is_some_and(|m| m.is_empty()) {
                project.params.remove(&block);
            }
            old
        }
    };
    Ok(Command::SetParam {
        block,
        id,
        value: old,
    })
}

/// Draws a control's curve, or takes it away.
pub(super) fn set_curve(
    project: &mut Project,
    block: BlockId,
    param: String,
    over: Span,
    points: Option<Drawing>,
) -> Result<Command, ProjectError> {
    let p = (project.drawable(block, &param)).ok_or_else(|| not_found(no_curve(block, &param)))?;
    let points = points.map(|points| fitted(p, points));
    if let Some(points) = &points {
        check_curve(p, points, over.steps()).map_err(invalid)?;
        check_fills(project, block, &param, over, points.points.len())?;
    }
    let curves = project.curves_mut(over).ok_or_else(|| match over {
        Span::Pattern(id) => not_found(format!("no pattern {id}")),
        Span::Section { song, row } => not_found(format!("no row {row} in song {song}")),
    })?;
    let points = draw(curves, block, &param, points);
    Ok(Command::SetCurve {
        block,
        param,
        over,
        points,
    })
}

/// Joins a modulator's output to a param, or takes that away.
pub(super) fn set_route(
    project: &mut Project,
    (from, output): (BlockId, &'static str),
    (to, param): (BlockId, String),
    amount: Option<f64>,
) -> Result<Command, ProjectError> {
    let route = |amount| Route {
        from,
        output,
        to,
        param: param.clone(),
        amount,
    };
    let routes = &mut project.topology.routes;
    let at = routes.binary_search_by(|r| r.ends().cmp(&route(0.0).ends()));
    let was = at.ok().map(|at| routes.remove(at).amount);
    if let Some(amount) = amount {
        let at = at.unwrap_or_else(|at| at);
        routes.insert(at, route(amount));
        if let Err(why) = project.topology.check_modulators() {
            let routes = &mut project.topology.routes;
            match was {
                Some(was) => routes[at].amount = was,
                None => drop(routes.remove(at)),
            }
            return Err(invalid(why));
        }
    }
    Ok(Command::SetRoute {
        from,
        output,
        to,
        param,
        amount: was,
    })
}

/// Replaces a scene.
pub(super) fn set_scene(
    project: &mut Project,
    client: bool,
    index: usize,
    mut scene: Box<Scene>,
) -> Result<Command, ProjectError> {
    if index >= SCENES {
        return Err(not_found(format!("no scene {index}")));
    }
    // A missing pedal can't be captured: it keeps its values.
    for id in project.topology.missing.keys() {
        match project.scenes[index].params.get(id) {
            Some(kept) => scene.params.insert(*id, kept.clone()),
            None => scene.params.remove(id),
        };
    }
    for (slot, m) in scene
        .params
        .iter()
        .filter(|(slot, _)| !project.topology.missing.contains_key(slot))
    {
        if m.is_empty() {
            return Err(invalid(format!("scene {index}: empty slot {slot}")));
        }
        for (id, v) in m {
            project.check_param(*slot, id, *v).map_err(invalid)?;
            let stored = project.scenes[index].params.get(slot);
            if client
                && project.param(*slot, id) != Some(*v)
                && stored.and_then(|m| m.get(id)) != Some(v)
                && let Some(d) = project.block_descriptor(*slot)
            {
                check_range(d, id, *v).map_err(out_of_range)?;
            }
        }
    }
    core::mem::swap(&mut project.scenes[index], &mut *scene);
    Ok(Command::SetScene { index, scene })
}

/// Sets one param's value in a scene.
pub(super) fn lock_scene(
    project: &mut Project,
    client: bool,
    index: usize,
    (block, id): (BlockId, String),
    value: Option<f64>,
) -> Result<Command, ProjectError> {
    let Some(scene) = project.scenes.get(index) else {
        return Err(not_found(format!("no scene {index}")));
    };
    let was = scene.clone();
    project
        .check_param(block, &id, value.unwrap_or(0.0))
        .map_err(invalid)?;
    if client
        && let Some(v) = value
        && was.lock(block, &id) != Some(v)
        && let Some(d) = project.block_descriptor(block)
    {
        check_range(d, &id, v).map_err(out_of_range)?;
    }
    project.scenes[index].set(block, id, value);
    // The whole scene, as a step's edits put back the whole
    // step: a gesture may lock one param after another.
    Ok(Command::SetScene {
        index,
        scene: Box::new(was),
    })
}

/// Whether the song of `over` has room for `new` points of FILL there.
fn check_fills(
    project: &Project,
    block: BlockId,
    param: &str,
    over: Span,
    new: usize,
) -> Result<(), ProjectError> {
    let (Span::Section { song, row }, true) = (
        over,
        block == project.topology.mixer && param == crate::FILL,
    ) else {
        return Ok(());
    };
    let rows = project.song(song).map_or(&[][..], |s| &s.rows);
    let others = (rows.iter().enumerate())
        .filter(|&(at, _)| at != row)
        .filter_map(|(_, r)| Some(r.curves.get(&block)?.get(param)?.points.len()));
    if others.sum::<usize>() + new > SONG_FILLS {
        return Err(invalid(format!(
            "a song's sections draw at most {SONG_FILLS} points of `{param}`"
        )));
    }
    Ok(())
}
