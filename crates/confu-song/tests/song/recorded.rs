//! A knob's recorded moves, kept as a lane, play back as the hand made them.

use confu_engine::{Engine, Patch};
use confu_modules::MODULES;
use confu_song::automation::{
    Breakpoint, MAX_POINTS, kept, lane_at, overdub, overdub_held, simplify,
};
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
    let points = simplify(&path, TOLERANCE, MAX_POINTS);
    assert!(
        points.len() < 16,
        "{} points for 128 readings",
        points.len()
    );

    let mut project = Project::factory();
    let cue = Cue::first(&project);
    let bass = project.tracks().iter().find(|t| t.name == "Bass").unwrap();
    let target = bass.target;
    let cutoff = project.drawable(target, "cutoff").unwrap();
    Command::SetCurve {
        block: target,
        param: "cutoff".into(),
        over: project.patterns()[0].id.into(),
        points: Some(kept(cutoff, &points).into()),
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
    let points = simplify(&path, 0.001, MAX_POINTS);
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
        assert_eq!(simplify(&still(readings), 0.0, MAX_POINTS).len(), kept);
    }
}

/// Whatever the lane held, wherever the hand came and left and however
/// often the loop went round, the steps it was on play its newest pass and
/// the others play on as they did.
#[test]
fn perform_record_knob_moves_go_over_the_lane_only_where_the_hand_was() {
    let point = |at, value, tension| Breakpoint { at, value, tension };
    let olds = [
        vec![],
        vec![point(0.0, 0.5, 0.0)],
        vec![point(1.0, 0.1, 0.0), point(9.0, 0.9, 0.0)],
        vec![
            point(0.0, 0.2, 0.7),
            point(8.0, 1.0, -0.6),
            point(15.0, 0.0, 0.0),
        ],
    ];
    let rest = 0.35;
    // A slow wave, read 60 times a second at 120 BPM.
    let wave = |at: f64| 0.5 + 0.4 * (at * 0.6).sin();
    let edge = 2.0 / 32.0;
    for old in &olds {
        for (from, lasts) in [
            (0.0, 3.0),
            (4.3, 5.0),
            (9.0, 4.0),
            (4.3, 11.69),
            (12.6, 6.0),
            (13.0, 15.8),
            (3.0, 40.0),
            (15.99, 0.2),
            (7.0, 0.0),
        ] {
            let count = (lasts / 0.133) as u32;
            let mut path: Vec<_> = (0..=count)
                .map(|n| from + f64::from(n) * 0.133)
                .map(|at| point(at, wave(at), 0.0))
                .collect();
            let to = path[path.len() - 1].at;
            path.dedup_by(|b, a| b.at <= a.at);
            let lane = overdub(old, &path, 16.0, rest);
            let case = format!("{from} for {lasts} over {old:?}: {lane:?}");
            assert!(lane.len() <= MAX_POINTS, "{case}");
            assert!(lane.windows(2).all(|w| w[0].at < w[1].at), "{case}");
            assert!(
                lane[0].at >= 0.0 && lane[lane.len() - 1].at < 16.0,
                "{case}"
            );
            for n in 0..512 {
                let at = f64::from(n) / 32.0;
                // The newest time the hand was on this step.
                let on = (0..4).rev().map(|lap| at + 16.0 * f64::from(lap));
                let on = on.clone().find(|&t| t <= to).filter(|&t| t >= from);
                let near = |t: f64| (t - at).rem_euclid(16.0);
                let edges = [near(from), near(to)];
                if edges.iter().any(|&d| d <= edge || d >= 16.0 - edge) || at >= 15.9 {
                    continue;
                }
                let expected = match on {
                    Some(t) => wave(t),
                    None => lane_at(old, at).unwrap_or(if at < from && to < 16.0 {
                        rest
                    } else {
                        path[path.len() - 1].value
                    }),
                };
                let plays = lane_at(&lane, at).unwrap();
                let most = if on.is_some() { 0.012 } else { 0.02 };
                assert!(
                    (plays - expected).abs() < most,
                    "{plays} for {expected} at {at}: {case}"
                );
            }
        }
    }
    assert_eq!(overdub(&olds[2], &[], 16.0, rest), olds[2]);
    // At rest for more than a loop: every step plays where it stood.
    let still = [point(5.0, 0.8, 0.0), point(45.0, 0.8, 0.0)];
    let lane = overdub(&olds[2], &still, 16.0, rest);
    for n in 0..16 {
        let plays = lane_at(&lane, f64::from(n)).unwrap();
        assert!((plays - 0.8).abs() < 1e-6, "{plays} at {n}: {lane:?}");
    }
}

/// A switch's or a choice's `path` over `old` in a loop of 16, as
/// `(at, value)`.
fn held(old: &[(f64, f64)], path: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let points = |list: &[(f64, f64)]| -> Vec<_> {
        let flat = |&(at, value)| Breakpoint {
            at,
            value,
            tension: 0.0,
        };
        list.iter().map(flat).collect()
    };
    let lane = overdub_held(&points(old), &points(path), 16.0, 0.0);
    lane.iter().map(|p| (p.at, p.value)).collect()
}

/// What is held for a time plays for that time, over what was there, and
/// jumps: no value between two is ever written.
#[test]
fn perform_record_held_effects_a_held_choice_keeps_its_values() {
    let on = [(4.0, 1.0), (6.0, 1.0)];
    assert_eq!(held(&[], &on), [(0.0, 0.0), (4.0, 1.0), (6.0, 0.0)]);
    let old = [(0.0, 0.0), (5.0, 0.4), (10.0, 0.0)];
    let over = [(0.0, 0.0), (4.0, 1.0), (6.0, 0.4), (10.0, 0.0)];
    assert_eq!(held(&old, &on), over);
    // A change while it is held.
    let two = [(4.0, 0.2), (5.0, 0.8), (6.0, 0.8)];
    let both = [(0.0, 0.0), (4.0, 0.2), (5.0, 0.8), (6.0, 0.0)];
    assert_eq!(held(&[], &two), both);
    // Over the loop's end, and for longer than the loop: the newest counts.
    let round = [(14.0, 1.0), (18.0, 1.0)];
    assert_eq!(held(&[], &round), [(0.0, 1.0), (2.0, 0.0), (14.0, 1.0)]);
    let long = [(4.0, 1.0), (10.0, 0.5), (30.0, 0.5)];
    assert_eq!(held(&[], &long), [(0.0, 0.5)]);
    let late = [(4.0, 1.0), (18.0, 0.5), (24.0, 0.5)];
    assert_eq!(held(&[], &late), [(0.0, 1.0), (2.0, 0.5), (8.0, 1.0)]);
    assert_eq!(held(&old, &[]), old);
    // A lane that starts late holds its first value from the loop's start.
    assert_eq!(held(&[(8.0, 1.0)], &on), [(0.0, 1.0)]);
}

/// More changes than a lane has points: the shortest go, the rest stay.
#[test]
fn perform_record_held_effects_a_flutter_fits_a_lane() {
    let mut path = Vec::new();
    for i in 0..20 {
        let at = f64::from(i) * 0.75;
        let on = if i == 7 { 0.01 } else { 0.3 };
        path.extend([(at, 1.0), (at + on, 0.0)]);
    }
    let lane = held(&[], &path);
    assert!(lane.len() <= MAX_POINTS, "{}", lane.len());
    assert!(!lane.iter().any(|p| p.0 == 7.0 * 0.75), "{lane:?}");
    assert!(lane.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 != w[1].1));
}
