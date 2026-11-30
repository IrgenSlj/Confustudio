//! Morphing between two scenes with one control.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::layout::Slot;
use crate::song::{Song, descriptor};
use crate::sync::EngineOp;

/// The param values at morph position `x` (`0` = scene `a`, `1` = scene
/// `b`), as engine ops. Only params that either scene holds move; one that
/// only one scene holds morphs from (or to) its song value. Interpolation
/// runs along each param's control curve, so a cutoff sweeps evenly in pitch
/// and a stepped param steps through its positions. Out-of-range scene indices count as
/// empty scenes.
pub fn morph(song: &Song, a: usize, b: usize, x: f64) -> Vec<EngineOp> {
    let x = x.clamp(0.0, 1.0) as f32;
    let empty = BTreeMap::new();
    let scene = |i: usize| song.scenes.get(i).map_or(&empty, |s| &s.params);
    let (pa, pb) = (scene(a), scene(b));
    let mut targets: BTreeMap<(u32, &String), ()> = BTreeMap::new();
    for m in [pa, pb] {
        for (slot, ids) in m {
            for id in ids.keys() {
                targets.insert((*slot, id), ());
            }
        }
    }
    let mut ops = Vec::with_capacity(targets.len());
    for (slot, id) in targets.into_keys() {
        let Some(d) = Slot::module_type(slot).and_then(descriptor) else {
            continue;
        };
        let Some(index) = d.param_index(id) else {
            continue;
        };
        let p = &d.params[index];
        let base = song.param(slot, id).unwrap_or(f64::from(p.default)) as f32;
        let at = |m: &BTreeMap<u32, BTreeMap<String, f64>>| {
            m.get(&slot)
                .and_then(|ids| ids.get(id))
                .map_or(base, |&v| v as f32)
        };
        let (na, nb) = (p.to_normalized(at(pa)), p.to_normalized(at(pb)));
        let value = p.from_normalized(na + (nb - na) * x);
        ops.push(EngineOp::Param {
            slot,
            index: index as u32,
            value: f64::from(value),
        });
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Scene};
    use alloc::borrow::ToOwned;
    use alloc::boxed::Box;

    fn scene(pairs: &[(u32, &str, f64)]) -> Box<Scene> {
        let mut s = Scene::default();
        for &(slot, id, v) in pairs {
            s.params.entry(slot).or_default().insert(id.to_owned(), v);
        }
        Box::new(s)
    }

    fn value(ops: &[EngineOp], slot: u32, id: &str) -> f64 {
        let d = descriptor(Slot::module_type(slot).unwrap()).unwrap();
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
        let mut song = Song::factory();
        let set = |index, scene| Command::SetScene { index, scene };
        set(
            0,
            scene(&[(Slot::BASS, "cutoff", 100.0), (Slot::DELAY, "time", 0.0)]),
        )
        .apply(&mut song)
        .unwrap();
        set(
            1,
            scene(&[(Slot::BASS, "cutoff", 1_600.0), (Slot::REVERB, "size", 1.0)]),
        )
        .apply(&mut song)
        .unwrap();
        let at = |x| morph(&song, 0, 1, x);
        // Ends are the scenes; the song's value fills what a scene lacks.
        assert!((value(&at(0.0), Slot::BASS, "cutoff") - 100.0).abs() < 1e-3);
        assert!((value(&at(1.0), Slot::BASS, "cutoff") - 1_600.0).abs() < 0.1);
        assert_eq!(value(&at(0.0), Slot::REVERB, "size"), 0.7f32 as f64);
        assert_eq!(value(&at(1.0), Slot::DELAY, "time"), 2.0);
        // Exponential cutoff: half way is the geometric mean (400 Hz).
        assert!((value(&at(0.5), Slot::BASS, "cutoff") - 400.0).abs() < 1.0);
        // Only scene params move.
        assert_eq!(at(0.3).len(), 3);
        assert!(morph(&song, 5, 6, 0.5).is_empty());
    }

    #[test]
    fn scenes_are_validated_and_undoable() {
        let mut song = Song::factory();
        let bad = Command::SetScene {
            index: 0,
            scene: scene(&[(Slot::DRUMS, "nope", 1.0)]),
        };
        assert!(bad.apply(&mut song).is_err());
        let c = Command::SetScene {
            index: 7,
            scene: scene(&[(Slot::MIXER, "ch1_gain", -6.0)]),
        };
        let inverse = c.apply(&mut song).unwrap();
        assert_eq!(Song::from_json(&song.to_json()).as_ref(), Ok(&song));
        inverse.apply(&mut song).unwrap();
        assert_eq!(song, Song::factory());
    }
}
