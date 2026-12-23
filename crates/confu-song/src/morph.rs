//! Morphing between two scenes with one control.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use confu_sdk::{Curve, ParamDescriptor, Unit, fader_gain};

use crate::BlockId;
use crate::project::{Project, Scene};

/// A param the fader moves: its block, its name and its value now.
pub type Morphed = (BlockId, &'static str, f32);

/// What the fader at `x` (`0` = scene `a`, `1` = scene `b`) makes of the
/// params either scene holds. One that only one scene holds morphs from (or
/// to) its song value, and at the other end it is left out: the song's own
/// plays. Interpolation runs along each param's control curve, so a cutoff
/// sweeps evenly in pitch and a stepped param steps through its positions.
/// A level that one side has off or full fades with equal power instead
/// ([`faded`]), so two tracks that trade places never dip on the way.
/// Out-of-range scene indices count as empty scenes.
pub fn morph(project: &Project, [a, b]: [usize; 2], x: f32) -> Vec<Morphed> {
    let x = if x.is_finite() {
        x.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let empty = Scene::default();
    let [from, to] = [a, b].map(|i| project.scenes.get(i).unwrap_or(&empty));
    let held: BTreeSet<(BlockId, &String)> = [from, to]
        .into_iter()
        .flat_map(|scene| &scene.params)
        .flat_map(|(block, ids)| ids.keys().map(|id| (*block, id)))
        .collect();
    let morphed = |(block, id): (BlockId, &String)| {
        let d = project.block_descriptor(block)?;
        let p = &d.params[d.param_index(id)?];
        let locks = [from, to].map(|scene| scene.lock(block, id));
        if (x == 0.0 && locks[0].is_none()) || (x == 1.0 && locks[1].is_none()) {
            return None;
        }
        let song = || {
            let own = project.param(block, id);
            own.unwrap_or_else(|| project.parameter_default(block, p))
        };
        let ends = locks.map(|lock| p.clamp(lock.unwrap_or_else(song) as f32));
        let value = if p.curve == Curve::Fader && ends.iter().any(|&v| v <= p.min || v >= p.max) {
            faded(p, ends, x)
        } else {
            let [na, nb] = ends.map(|v| p.to_normalized(v));
            p.from_normalized(na + (nb - na) * x)
        };
        Some((block, p.id, value))
    };
    held.into_iter().filter_map(morphed).collect()
}

/// The level `p` at `x` from one of its values to the other, by a quarter
/// turn: each side's gain follows a cosine or a sine, whose squares add up
/// to one, and their powers add.
fn faded(p: &ParamDescriptor, [a, b]: [f32; 2], x: f32) -> f32 {
    if x <= 0.0 || x >= 1.0 {
        return if x <= 0.0 { a } else { b };
    }
    let db = p.unit == Unit::Db;
    let gain = |v| if db { fader_gain(v) } else { v };
    let turn = x * core::f32::consts::FRAC_PI_2;
    let (from, to) = (gain(a) * libm::cosf(turn), gain(b) * libm::sinf(turn));
    let level = libm::sqrtf(from * from + to * to);
    p.clamp(if db {
        20.0 * libm::log10f(level)
    } else {
        level
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, End, SCENES, Slot};
    use alloc::borrow::ToOwned;

    fn lock(index: usize, block: BlockId, id: &str, value: Option<f64>) -> Command {
        Command::LockScene {
            index,
            block,
            id: id.to_owned(),
            value,
        }
    }

    /// The value of `block`'s param `id`, if the fader moves it.
    fn value(moved: &[Morphed], block: BlockId, id: &str) -> Option<f32> {
        (moved.iter())
            .find(|m| (m.0, m.1) == (block, id))
            .map(|m| m.2)
    }

    #[test]
    fn morph_moves_along_the_curve_from_scene_to_scene() {
        let mut project = Project::factory();
        for command in [
            lock(0, Slot::BASS, "cutoff", Some(100.0)),
            lock(0, Slot::DELAY, "time", Some(0.0)),
            lock(1, Slot::BASS, "cutoff", Some(1_600.0)),
            lock(1, Slot::REVERB, "size", Some(1.0)),
        ] {
            command.admit(&mut project).unwrap();
        }
        let at = |x| morph(&project, [0, 1], x);
        let cutoff = |x| value(&at(x), Slot::BASS, "cutoff").unwrap();
        // The ends are the scenes.
        assert!((cutoff(0.0) - 100.0).abs() < 1e-3);
        assert!((cutoff(1.0) - 1_600.0).abs() < 0.1);
        // Exponential cutoff: half way is the geometric mean (400 Hz).
        assert!((cutoff(0.5) - 400.0).abs() < 1.0);
        // The song's value fills what one scene lacks, and at that scene's
        // end the param is the song's again.
        let size = |x| value(&at(x), Slot::REVERB, "size");
        assert!((size(0.5).unwrap() - 0.85).abs() < 1e-3);
        assert_eq!((size(0.0), size(1.0)), (None, Some(1.0)));
        assert_eq!(value(&at(1.0), Slot::DELAY, "time"), None);
        // Only scene params move, and two empty scenes move none.
        assert_eq!(at(0.3).len(), 3);
        assert!(morph(&project, [5, 6], 0.5).is_empty());
    }

    #[test]
    fn perform_scene_level_fade_a_level_off_or_full_fades_with_equal_power() {
        let mut project = Project::factory();
        let gain = |db: f64| 10.0_f64.powf(db / 20.0);
        // Each side's gain a quarter of the way: cosine and sine of 22.5°.
        let (near, far) = (0.923_879_5, 0.382_683_4);
        let own = project.param(Slot::MIXER, "ch1_gain").unwrap_or(0.0);
        for (id, from, to, want) in [
            ("ch1_gain", None, Some(-60.0), gain(own) * near),
            ("ch2_gain", Some(-60.0), Some(-6.0), gain(-6.0) * far),
            ("ch3_gain", Some(12.0), Some(-60.0), gain(12.0) * near),
            ("ch1_send_a", Some(0.0), Some(0.5), 0.5 * far),
            ("ch2_send_b", Some(1.0), Some(0.0), near),
        ] {
            for (index, value) in [(0, from), (1, to)] {
                (lock(index, Slot::MIXER, id, value).admit(&mut project)).unwrap();
            }
            let at = |x| f64::from(value(&morph(&project, [0, 1], x), Slot::MIXER, id).unwrap());
            let heard = at(0.25);
            let heard = if id.ends_with("gain") {
                gain(heard)
            } else {
                heard
            };
            assert!((heard - want).abs() < 1e-3, "{id}: {heard}, not {want}");
            assert_eq!(at(1.0), to.unwrap(), "{id}");
        }
        // Between two levels that both sound, the fader's own travel.
        for (index, db) in [(0, -10.0), (1, 0.0)] {
            (lock(index, Slot::MIXER, "ch4_gain", Some(db)).admit(&mut project)).unwrap();
        }
        let half = value(&morph(&project, [0, 1], 0.5), Slot::MIXER, "ch4_gain").unwrap();
        assert!((half + 5.0).abs() < 1e-3, "{half}");
    }

    #[test]
    fn a_lock_sets_one_value_of_a_scene_and_undoes_whole() {
        let mut project = Project::factory();
        assert!(
            lock(0, Slot::DRUMS, "nope", Some(1.0))
                .apply(&mut project)
                .is_err()
        );
        assert!(
            lock(SCENES, Slot::MIXER, "ch1_gain", Some(0.0))
                .apply(&mut project)
                .is_err()
        );
        // A client keeps to the param's range.
        assert!(
            lock(0, Slot::MIXER, "ch1_gain", Some(1e6))
                .admit(&mut project)
                .is_err()
        );
        let first = lock(15, Slot::MIXER, "ch1_gain", Some(-6.0));
        let undo = first.admit(&mut project).unwrap();
        lock(15, Slot::BASS, "cutoff", Some(500.0))
            .admit(&mut project)
            .unwrap();
        assert_eq!(
            project.scenes()[15].lock(Slot::MIXER, "ch1_gain"),
            Some(-6.0)
        );
        assert_eq!(project.param(Slot::MIXER, "ch1_gain"), {
            Project::factory().param(Slot::MIXER, "ch1_gain")
        });
        project.validate().unwrap();
        // Letting the last one go leaves nothing behind.
        let mut bare = project.clone();
        for (block, id) in [(Slot::MIXER, "ch1_gain"), (Slot::BASS, "cutoff")] {
            lock(15, block, id, None).admit(&mut bare).unwrap();
        }
        assert_eq!(bare, Project::factory());
        // The first lock's undo takes back every lock since, so a hold's
        // locks are one step.
        undo.apply(&mut project).unwrap();
        assert_eq!(project, Project::factory());
    }

    #[test]
    fn sixteen_scenes_and_the_two_on_the_fader_are_saved_when_used() {
        let mut project = Project::factory();
        let plain = project.to_json();
        assert_eq!((project.scenes().len(), project.ends()), (16, [0, 1]));
        // What the first formats could say is said as they said it.
        assert!(!plain.contains("sceneEnds"));
        assert_eq!(plain.matches(r#"{"params":{}}"#).count(), 8);
        let assign = |end, index| Command::AssignScene { end, index };
        assert!(assign(End::A, SCENES).apply(&mut project).is_err());
        let undo = assign(End::B, 15).admit(&mut project).unwrap();
        lock(15, Slot::BASS, "cutoff", Some(500.0))
            .admit(&mut project)
            .unwrap();
        let saved = project.to_json();
        assert!(saved.contains(r#""minReader":22"#));
        assert_eq!(Project::from_json(&saved).as_ref(), Ok(&project));
        assert_eq!(project.ends(), [0, 15]);
        undo.apply(&mut project).unwrap();
        assert_eq!(project.ends(), [0, 1]);
        for (was, now) in [
            (r#""sceneEnds":[0,15]"#, r#""sceneEnds":[0]"#),
            (r#""sceneEnds":[0,15]"#, r#""sceneEnds":[0,16]"#),
        ] {
            assert!(saved.contains(was));
            assert!(Project::from_json(&saved.replace(was, now)).is_err());
        }
    }
}
