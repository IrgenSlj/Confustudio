//! Turning a control while recording (A5): the hand's path is played back
//! by the engine, in one undo with the rest of the take.

use super::lanes::{Lane, draw, drawn};
use super::*;
use confu_song::automation::{Breakpoint, lane_at};

/// Frames of the engine in a thirtieth of a second: two of the screen's.
const BEAT: usize = 1_600;

/// The factory song at 120 BPM, with the bass's lanes as `lanes`.
pub(super) fn song(lanes: Vec<Lane>) -> Project {
    let mut project = Project::factory();
    let song = confu_song::SongId(0);
    let tempo = Command::SetTempo { song, tempo: 120.0 };
    tempo.apply(&mut project).expect("120 BPM");
    let bass = project.tracks().iter().find(|t| t.name == "Bass");
    let block = bass.expect("a bass").target;
    draw(&mut project, block, PatternId(0), &lanes);
    project
}

pub(super) fn lanes(d: &Driver) -> Vec<Lane> {
    let project = d.app.session().project();
    let bass = project.tracks()[d.track("Bass")].target;
    drawn(project, bass, PatternId(0))
}

/// Steps from the song's start.
pub(super) fn step(d: &Driver) -> f64 {
    d.engine.position() / 240.0
}

/// The cutoff the engine plays, of its range; none unless a curve or
/// something else moves it.
pub(super) fn plays(d: &Driver) -> Option<f64> {
    let project = d.app.session().project();
    let bass = &project.tracks()[d.track("Bass")];
    let slot = confu_song::slot_of(project, bass.target)? as usize;
    let mut pairs = [[0.0; 2]; 8];
    let count = d.engine.modulated(slot, &mut pairs);
    let descriptor = d.engine.descriptor(slot)?;
    let cutoff = descriptor.param_index("cutoff")?;
    let pair = pairs[..count].iter().find(|p| p[0] == cutoff as f32)?;
    Some(descriptor.params[cutoff].to_normalized(pair[1]).into())
}

/// Where the song has the cutoff's own value, of its range.
pub(super) fn base(d: &Driver) -> f64 {
    let project = d.app.session().project();
    let bass = &project.tracks()[d.track("Bass")];
    let descriptor = bass.target_descriptor();
    let param = &descriptor.params[descriptor.param_index("cutoff").expect("a cutoff")];
    let own = project.param(bass.target, "cutoff");
    let own = own.unwrap_or_else(|| project.parameter_default(bass.target, param));
    param.to_normalized(own as f32).into()
}

/// The engine runs for two frames of the screen, `finger` moves as they
/// pass, and the engine reports. The app's clock and the engine's agree
/// at the finger, as they do on a page.
pub(super) fn beat(d: &mut Driver, finger: Option<(Phase, Pos2)>) {
    let (mut left, mut right) = ([0.0; 32], [0.0; 32]);
    for _ in 0..BEAT / 32 {
        d.engine.process(&mut left, &mut right);
    }
    let finger = finger.map(|(phase, at)| (1, phase, at));
    d.fingers(finger.as_slice());
    let (frame, playing) = (d.engine.frame(), d.engine.playing());
    d.app.clock(frame, 48_000.0, playing);
    d.hear(0);
}

pub(super) fn until(d: &mut Driver, end: f64) {
    assert!(d.engine.playing());
    while step(d) < end {
        beat(d, None);
    }
}

/// Arms, plays and counts in: a bar later the song is at its start.
pub(super) fn roll(d: &mut Driver) {
    d.focus_track("Bass");
    d.tap(Text::Record.name());
    d.tap(Text::Play.name());
    for _ in 0..70 {
        if d.app.session().transport().recording() {
            return;
        }
        beat(d, None);
    }
    panic!("it never counted in");
}

/// A finger goes along `path` from step `from`, up and down the cutoff's
/// slider, and lets go after `lasts` steps. Returns where the cutoff stood
/// each time, at the place in the song the hand heard: the program latency
/// behind the engine's.
fn hand(d: &mut Driver, from: f64, lasts: f64) -> Vec<Breakpoint> {
    until(d, from);
    let home = d.centre("Cutoff");
    beat(d, Some((Phase::Down, home)));
    let (begun, own) = (step(d), base(d));
    let mut path = Vec::new();
    let mut at = home;
    while step(d) < begun + lasts {
        let gone = step(d) - begun;
        at.y = home.y - 60.0 * (gone * 0.7).sin() as f32;
        beat(d, Some((Phase::Move, at)));
        // A finger that only rests has not turned it yet.
        if path.is_empty() && base(d) == own {
            continue;
        }
        path.push(Breakpoint {
            at: d.engine.playhead() / 240.0,
            value: base(d),
            tension: 0.0,
        });
    }
    beat(d, Some((Phase::Up, at)));
    path
}

/// A recorded path plays back within 0.015 of the control's range of
/// where the hand had it, on the engine's own clock; outside it the control
/// stands as it did; and one undo takes the take back.
#[test]
fn perform_record_knob_moves_play_back_as_the_hand_made_them() {
    let point = |at, value, tension| Breakpoint { at, value, tension };
    let old = Lane {
        param: "cutoff".into(),
        points: vec![point(0.0, 0.6, 0.0), point(15.0, 0.75, 0.0)],
    };
    for old in [vec![], vec![old]] {
        let mut d = Driver::with(song(old.clone()), vec2(1440.0, 900.0));
        roll(&mut d);
        let (before, own) = (d.app.session().project().to_json(), base(&d));
        let path = hand(&mut d, 3.0, 8.0);
        let widest = |f: fn(f64, f64) -> f64| path.iter().map(|p| p.value).reduce(f).unwrap();
        assert!(widest(f64::max) - widest(f64::min) > 0.2, "{path:?}");
        let (first, last) = (path[0].at, path[path.len() - 1].at);
        assert_eq!(lanes(&d).len(), 1);
        assert_eq!(base(&d), own, "the control's own value stays");
        // The curve that played has the control when the hand takes it.
        let had = old
            .first()
            .map_or(own, |l| lane_at(&l.points, first).unwrap());
        // Its next moves go on from there.
        assert!((path[1].value - path[0].value).abs() < 0.12, "{path:?}");
        assert!(
            (path[0].value - had).abs() < 0.05,
            "{} from {had}",
            path[0].value
        );

        until(&mut d, 16.0);
        d.tap(Text::Record.name());
        let mut checked = 0;
        while step(&d) < 32.0 {
            beat(&mut d, None);
            let Some(shown) = plays(&d) else { continue };
            // What the last 32 frames played.
            let at = step(&d) - 16.0 - 32.0 / 6_000.0;
            let expected = if at > first && at < last {
                lane_at(&path, at).unwrap()
            } else if (at - first).abs() < 0.5 || (at - last).abs() < 0.5 || at > 15.9 {
                continue;
            } else if let Some(old) = old.first() {
                lane_at(&old.points, at).unwrap()
            } else if at < first {
                own
            } else {
                path[path.len() - 1].value
            };
            assert!(
                (shown - expected).abs() < 0.015,
                "{shown} for {expected} at {at}"
            );
            checked += 1;
        }
        assert!(checked > 40, "{checked}");
        d.key("KeyZ", Modifiers::COMMAND);
        assert_eq!(d.app.session().project().to_json(), before);
        assert!(!d.can_undo());
    }
}

/// While the hand is on the control the sound follows it, over the curve;
/// letting go, it goes on from the curve just written with no step back.
#[test]
fn perform_record_knob_moves_are_heard_as_they_are_made() {
    let mut d = Driver::with(song(Vec::new()), vec2(1440.0, 900.0));
    roll(&mut d);
    let loads = d.loads;
    let path = hand(&mut d, 2.0, 5.0);
    let end = path[path.len() - 1].value;
    assert_eq!(d.freed, [loads + 1], "let go once the curve is there");
    for _ in 0..8 {
        beat(&mut d, None);
        let shown = plays(&d).expect("a curve");
        assert!((shown - end).abs() < 0.01, "{shown} after {end}");
    }
    // A second time round, with the curve playing.
    until(&mut d, 16.0);
    until(&mut d, 20.0);
    let home = d.centre("Cutoff");
    beat(&mut d, Some((Phase::Down, home)));
    for n in 1..20 {
        let at = home - vec2(0.0, 3.0 * n as f32);
        beat(&mut d, Some((Phase::Move, at)));
        beat(&mut d, None);
        if n > 3 {
            let (shown, stands) = (plays(&d).expect("a curve"), base(&d));
            assert!((shown - stands).abs() < 0.01, "{shown} for {stands}");
        }
    }
    beat(&mut d, Some((Phase::Up, home)));
    assert_eq!(lanes(&d).len(), 1);
}

/// Playing without recording, a control is only turned; a take's end takes
/// the control from the hand.
#[test]
fn perform_record_knob_moves_only_in_a_take() {
    let mut d = Driver::with(song(Vec::new()), vec2(1440.0, 900.0));
    d.focus_track("Bass");
    let own = base(&d);
    d.tap(Text::Play.name());
    hand(&mut d, 1.0, 2.0);
    assert!(lanes(&d).is_empty());
    assert_ne!(base(&d), own);

    let mut d = Driver::with(song(Vec::new()), vec2(1440.0, 900.0));
    roll(&mut d);
    let before = d.app.session().project().to_json();
    let home = d.centre("Cutoff");
    until(&mut d, 1.0);
    beat(&mut d, Some((Phase::Down, home)));
    for n in 1..10 {
        beat(
            &mut d,
            Some((Phase::Move, home - vec2(0.0, 5.0 * n as f32))),
        );
    }
    assert!(lanes(&d).is_empty(), "written when it is let go");
    d.key("KeyR", Modifiers::SHIFT);
    assert!(!d.app.session().transport().recording());
    beat(&mut d, None);
    assert_eq!((lanes(&d).len(), base(&d)), (1, own));
    beat(&mut d, Some((Phase::Move, home)));
    beat(&mut d, Some((Phase::Up, home)));
    assert_eq!((lanes(&d).len(), base(&d)), (1, own));
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.app.session().project().to_json(), before);
}

/// On the Automation page a finger on the glass is the hand: the control
/// stands as high as it is, and the take keeps that, in few points, and
/// what was drawn before and after.
#[test]
fn automation_a_finger_on_the_glass_writes_in_a_take() {
    let point = |at, value, tension| Breakpoint { at, value, tension };
    let old = Lane {
        param: "cutoff".to_owned(),
        points: vec![point(0.0, 0.3, 0.0), point(15.0, 0.3, 0.0)],
    };
    let mut d = Driver::with(song(vec![old]), vec2(1440.0, 900.0));
    d.focus_track("Bass");
    d.tap(Text::ShowAutomation.name());
    roll(&mut d);
    let (before, own) = (d.app.session().project().to_json(), base(&d));
    let bounds = d.node(Text::AutomationCurve.name()).bounds().expect("one");
    let (left, top, foot) = (bounds.x0 as f32, bounds.y0 as f32, bounds.y1 as f32);
    let k = d.scale();
    let place = |down: f32| pos2(left + 60.0, top + (foot - top) * down) * k;

    until(&mut d, 4.0);
    beat(&mut d, Some((Phase::Down, place(0.6))));
    let begun = step(&d);
    let mut stood = Vec::new();
    while step(&d) < begun + 6.0 {
        let gone = ((step(&d) - begun) / 6.0) as f32;
        beat(&mut d, Some((Phase::Move, place(0.6 - 0.4 * gone))));
        stood.push(plays(&d).expect("a value"));
    }
    let end = step(&d);
    beat(&mut d, Some((Phase::Up, place(0.2))));
    assert!(stood[stood.len() - 1] - stood[0] > 0.3, "{stood:?}");
    assert_eq!(base(&d), own, "the control's own value stays");

    let points = lanes(&d)[0].points.clone();
    let reads = |at| lane_at(&points, at).expect("a line");
    for at in [0.5, 3.0, end + 1.0, 15.5] {
        assert!((reads(at) - 0.3).abs() < 0.01, "at {at}: {points:?}");
    }
    let rise = reads(end - 0.5) - reads(begun + 0.5);
    assert!(rise > 0.3, "{rise}: {points:?}");
    assert!(points.len() <= 2 + 8, "an even move: {points:?}");
    until(&mut d, 16.0);
    d.tap(Text::Record.name());
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.app.session().project().to_json(), before);
}

/// A hand still turning as the pattern it cued begins leaves a curve in
/// each, each an undo step of its own, as notes do.
#[test]
fn perform_record_knob_moves_go_into_the_pattern_that_plays() {
    let mut project = song(Vec::new());
    let add = Command::AddPattern {
        pattern: PatternId(9),
        name: "P9".into(),
        copy: Some(PatternId(0)),
        at: 1,
    };
    add.apply(&mut project).expect("a pattern");
    let mut d = Driver::with(project, vec2(1440.0, 900.0));
    roll(&mut d);
    let before = d.app.session().project().to_json();
    let own = base(&d);
    until(&mut d, 8.0);
    d.key("BracketRight", Modifiers::NONE);
    hand(&mut d, 12.0, 8.0);
    let curves = |d: &Driver| {
        let project = d.app.session().project();
        let bass = project.tracks()[d.track("Bass")].target;
        [PatternId(0), PatternId(9)].map(|p| {
            let lanes = drawn(project, bass, p);
            lanes
                .first()
                .map(|l| (l.points[0].at, l.points.last().unwrap().at))
        })
    };
    let [Some(old), Some(new)] = curves(&d) else {
        panic!("a curve in each: {:?}", curves(&d));
    };
    assert!(old.1 > 15.0, "to the end of the first: {old:?}");
    assert!(new.0 < 0.5 && (3.0..6.0).contains(&new.1), "{new:?}");
    assert_eq!(base(&d), own);
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(matches!(curves(&d), [Some(_), None]), "{:?}", curves(&d));
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.app.session().project().to_json(), before);
}

/// The mouse's wheel turns a control as a finger does: once it rests, its
/// moves are the take's.
#[test]
fn perform_record_knob_moves_by_the_wheel() {
    let mut d = Driver::with(song(Vec::new()), vec2(1440.0, 900.0));
    roll(&mut d);
    let (before, own) = (d.app.session().project().to_json(), base(&d));
    until(&mut d, 2.0);
    let at = d.centre("Cutoff");
    for _ in 0..12 {
        d.wheel(at, vec2(0.0, 20.0));
        beat(&mut d, None);
    }
    assert_ne!(base(&d), own);
    until(&mut d, 14.0);
    assert_eq!((lanes(&d).len(), base(&d)), (1, own));
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.app.session().project().to_json(), before);
}

/// Notes and turns in one take are one undo step, in whichever order they
/// came, and one redo brings them all back.
#[test]
fn perform_record_knob_moves_and_notes_are_one_undo() {
    let mut d = Driver::with(song(Vec::new()), vec2(1440.0, 900.0));
    d.focus_track("Bass");
    let pads = d.pads();
    d.tap(Text::ChromaticPads.name());
    roll(&mut d);
    let before = d.app.session().project().to_json();
    let pad = pads[12];
    let strike = |d: &mut Driver| {
        beat(d, Some((Phase::Down, pad)));
        beat(d, None);
        beat(d, Some((Phase::Up, pad)));
        beat(d, None);
    };
    strike(&mut d);
    let one = d.app.session().project().to_json();
    assert_ne!(one, before, "a note");
    // The other hand plays while the first one turns.
    let home = d.centre("Cutoff");
    beat(&mut d, Some((Phase::Down, home)));
    for n in 1..12 {
        beat(
            &mut d,
            Some((Phase::Move, home - vec2(0.0, 4.0 * n as f32))),
        );
        match n {
            4 => d.fingers(&[(2, Phase::Down, pads[13])]),
            7 => d.fingers(&[(2, Phase::Up, pads[13])]),
            _ => {}
        }
    }
    beat(&mut d, Some((Phase::Up, home)));
    let two = d.app.session().project().to_json();
    assert_eq!(lanes(&d).len(), 1);
    until(&mut d, 9.0);
    strike(&mut d);
    let all = d.app.session().project().to_json();
    assert_ne!(all, two, "another note");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.app.session().project().to_json(), before);
    assert!(!d.can_undo());
    d.key("KeyZ", Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(d.app.session().project().to_json(), all);
}
