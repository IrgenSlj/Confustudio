//! Morphing between two scenes with one control.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use crate::project::Project;
use crate::sync::EngineOp;

/// The param values at morph position `x` (`0` = scene `a`, `1` = scene
/// `b`), as engine ops. Only params that either scene holds move; one that
/// only one scene holds morphs from (or to) its song value. Interpolation
/// runs along each param's control curve, so a cutoff sweeps evenly in pitch
/// and a stepped param steps through its positions. Out-of-range scene indices count as
/// empty scenes.
pub fn morph(project: &Project, a: usize, b: usize, x: f64) -> Vec<EngineOp> {
    let x = if x.is_finite() {
        x.clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let slots = crate::compile::slots(project);
    let empty = BTreeMap::new();
    let scene = |i: usize| project.scenes.get(i).map_or(&empty, |s| &s.params);
    let (pa, pb) = (scene(a), scene(b));
    let targets: BTreeSet<(u32, &String)> = [pa, pb]
        .into_iter()
        .flat_map(|m| {
            m.iter()
                .flat_map(|(block, ids)| ids.keys().map(|id| (*block, id)))
        })
        .collect();
    let mut ops = Vec::with_capacity(targets.len());
    for (block, id) in targets {
        let Some(d) = project.block_descriptor(block) else {
            continue;
        };
        let Some(index) = d.param_index(id) else {
            continue;
        };
        let p = &d.params[index];
        let base = project
            .param(block, id)
            .unwrap_or_else(|| project.parameter_default(block, p)) as f32;
        let at = |m: &BTreeMap<u32, BTreeMap<String, f64>>| {
            m.get(&block)
                .and_then(|ids| ids.get(id))
                .map_or(base, |&v| v as f32)
        };
        let (na, nb) = (p.to_normalized(at(pa)), p.to_normalized(at(pb)));
        let value = p.from_normalized(na + (nb - na) * x);
        ops.push(EngineOp::Param {
            slot: slots[&block],
            index: index as u32,
            value: f64::from(value),
        });
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Scene, Slot};
    use alloc::borrow::ToOwned;
    use alloc::boxed::Box;

    fn scene(pairs: &[(u32, &str, f64)]) -> Box<Scene> {
        let mut s = Scene::default();
        for &(slot, id, v) in pairs {
            s.params.entry(slot).or_default().insert(id.to_owned(), v);
        }
        Box::new(s)
    }

    /// The morphed value of block `block`'s param `id`, found at the
    /// engine slot the song compiles that block to.
    fn value(ops: &[EngineOp], block: u32, id: &str) -> f64 {
        let project = Project::factory();
        let slot = crate::compile::slots(&project)[&block];
        let d = project.block_descriptor(block).unwrap();
        let index = d.param_index(id).unwrap() as u32;
        ops.iter()
            .find_map(|op| match op {
                EngineOp::Param {
                    slot: s,
                    index: i,
                    value,
                } if *s == slot && *i == index => Some(*value),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn morph_moves_along_the_curve_from_scene_to_scene() {
        let mut project = Project::factory();
        let set = |index, scene| Command::SetScene { index, scene };
        set(
            0,
            scene(&[(Slot::BASS, "cutoff", 100.0), (Slot::DELAY, "time", 0.0)]),
        )
        .apply(&mut project)
        .unwrap();
        set(
            1,
            scene(&[(Slot::BASS, "cutoff", 1_600.0), (Slot::REVERB, "size", 1.0)]),
        )
        .apply(&mut project)
        .unwrap();
        let at = |x| morph(&project, 0, 1, x);
        // Ends are the scenes; the song's value fills what a scene lacks.
        assert!((value(&at(0.0), Slot::BASS, "cutoff") - 100.0).abs() < 1e-3);
        assert!((value(&at(1.0), Slot::BASS, "cutoff") - 1_600.0).abs() < 0.1);
        assert_eq!(value(&at(0.0), Slot::REVERB, "size"), 0.7f32 as f64);
        assert_eq!(value(&at(1.0), Slot::DELAY, "time"), 2.0);
        // Exponential cutoff: half way is the geometric mean (400 Hz).
        assert!((value(&at(0.5), Slot::BASS, "cutoff") - 400.0).abs() < 1.0);
        // Only scene params move.
        assert_eq!(at(0.3).len(), 3);
        assert!(morph(&project, 5, 6, 0.5).is_empty());
    }

    #[test]
    fn scenes_are_validated_and_undoable() {
        let mut project = Project::factory();
        let bad = Command::SetScene {
            index: 0,
            scene: scene(&[(Slot::DRUMS, "nope", 1.0)]),
        };
        assert!(bad.apply(&mut project).is_err());
        let c = Command::SetScene {
            index: 7,
            scene: scene(&[(Slot::MIXER, "ch1_gain", -6.0)]),
        };
        let inverse = c.apply(&mut project).unwrap();
        assert_eq!(
            Project::from_json(&project.to_json()).as_ref(),
            Ok(&project)
        );
        inverse.apply(&mut project).unwrap();
        assert_eq!(project, Project::factory());
    }
}
