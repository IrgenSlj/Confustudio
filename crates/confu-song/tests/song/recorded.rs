//! A knob's recorded moves, kept as a lane, play back as the hand made them.

use confu_engine::{Engine, Patch};
use confu_modules::MODULES;
use confu_song::automation::{Breakpoint, Lane, MAX_POINTS, simplify};
use confu_song::{Command, Cue, Project, compile};

const TOLERANCE: f64 = 0.01;

/// A bar of a hand on a knob, read 60 times a second or so: up, a hold, a
/// jump down and a slow way back, never quite still.
fn hand() -> Vec<Breakpoint> {
    let at = |step: f64| match step {
        s if s < 4.0 => 0.2 + 0.15 * s,
        s if s < 7.0 => 0.8,
        s if s < 7.5 => 0.8 - 1.3 * (s - 7.0),
        s => 0.15 + 0.004 * (s - 7.5) * (s - 7.5),
    };
    (0..128)
        .map(|i| {
            let step = f64::from(i) / 8.0;
            let shake = 0.003 * (f64::from(i) * 2.4).sin();
            Breakpoint {
                at: step,
                value: at(step) + shake,
                tension: 0.0,
            }
        })
        .collect()
}

/// The path at `step`, straight between its readings.
fn read(path: &[Breakpoint], step: f64) -> f64 {
    let next = path.partition_point(|p| p.at <= step);
    let from = path[next - 1];
    path.get(next).map_or(from.value, |to| {
        from.value + (to.value - from.value) * (step - from.at) / (to.at - from.at)
    })
}

#[test]
fn pattern_a5_a_recorded_path_plays_back_within_its_tolerance() {
    let path = hand();
    let points = simplify(&path, TOLERANCE);
    assert!(
        points.len() < 16,
        "{} points for 128 readings",
        points.len()
    );

    let mut project = Project::factory();
    let cue = Cue::first(&project);
    let bass = project.tracks().iter().find(|t| t.name == "Bass").unwrap();
    let (track, target) = (bass.seq, bass.target);
    let lanes = vec![Lane {
        param: "cutoff".into(),
        points,
    }];
    let pattern = project.patterns()[0].id;
    Command::SetLanes {
        track,
        pattern,
        lanes,
    }
    .apply(&mut project)
    .unwrap();
    project.validate().unwrap();

    let patch = compile(&project, cue);
    let slot = patch.slots[&target] as usize;
    let patch = Patch::from_json(&patch.to_json(), &MODULES).unwrap();
    let mut engine = Engine::with_patch(&MODULES, 48_000.0, 32, &patch);
    let param = engine
        .descriptor(slot)
        .unwrap()
        .param_index("cutoff")
        .unwrap();
    engine.play();
    let (mut left, mut right) = ([0.0; 32], [0.0; 32]);
    let mut worst: f64 = 0.0;
    loop {
        // The engine reads its lanes at the start of each 32 frames.
        let step = engine.position() / 240.0;
        if step >= 16.0 {
            break;
        }
        engine.process(&mut left, &mut right);
        let mut pairs = [[0.0; 2]; 8];
        let count = engine.modulated(slot, &mut pairs);
        let value = pairs[..count]
            .iter()
            .find(|p| p[0] == param as f32)
            .unwrap()[1];
        let heard = engine.descriptor(slot).unwrap().params[param].to_normalized(value);
        worst = worst.max((f64::from(heard) - read(&path, step)).abs());
    }
    assert!(worst <= TOLERANCE + 1e-5, "off by {worst}");
    assert!(worst > 0.0, "the shake is smoothed away");
}

#[test]
fn pattern_a5_a_path_too_busy_for_a_lane_keeps_its_widest_moves() {
    // Eight wide swings with narrow ones between: more than a lane holds.
    let path: Vec<Breakpoint> = (0..128)
        .map(|i| Breakpoint {
            at: f64::from(i) / 8.0,
            value: match i % 16 {
                8 => 0.9,
                2 | 5 | 11 | 14 => 0.55,
                _ => 0.5,
            },
            tension: 0.0,
        })
        .collect();
    let points = simplify(&path, 0.001);
    assert_eq!(points.len(), MAX_POINTS);
    assert!(points.windows(2).all(|w| w[0].at < w[1].at));
    assert_eq!((points[0], points[MAX_POINTS - 1]), (path[0], path[127]));
    let off = path.iter().map(|p| (read(&points, p.at) - p.value).abs());
    let worst = off.fold(0.0, f64::max);
    assert!(worst < 0.06, "only narrow moves are left out: {worst}");
}

#[test]
fn pattern_a5_a_still_hand_needs_no_more_than_its_ends() {
    let still = |n: u32| -> Vec<Breakpoint> {
        (0..n)
            .map(|i| Breakpoint {
                at: f64::from(i),
                value: 0.4,
                tension: 0.0,
            })
            .collect()
    };
    for (readings, kept) in [(0, 0), (1, 1), (2, 2), (16, 2)] {
        assert_eq!(simplify(&still(readings), 0.0).len(), kept);
    }
}
