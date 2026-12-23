//! What the strip holds while recording (A5): the push of the stick plays
//! back as it was heard, in one undo with the rest of the take.

use super::moves::{base, beat, lanes, plays, roll, song, step, until};
use super::perform::STICK;
use super::*;
use confu_song::automation::{Breakpoint, Lane, lane_at};
use confu_song::stick::{Push, Stick};

/// The bass's song with `lanes`, its stick on the cutoff up and down and on
/// the resonance to the right.
fn routed(lanes: Vec<Lane>) -> Project {
    let mut project = song(lanes);
    let bass = project.tracks().iter().find(|t| t.name == "Bass");
    let track = bass.expect("a bass").seq;
    let push = |param: &str, amount| {
        let param = param.into();
        Some(Push { param, amount })
    };
    let ways = [
        push("cutoff", 0.4),
        push("cutoff", -0.4),
        None,
        push("resonance", 0.5),
    ];
    let stick = Some(Stick(ways));
    let set = Command::SetStick { track, stick };
    set.apply(&mut project).expect("a stick");
    project
}

/// How far the cutoff is pushed now.
fn pushed(d: &Driver) -> f64 {
    let pushes = d.pushes();
    let cutoff = pushes.iter().find(|p| p.0 == "cutoff");
    cutoff.map_or(0.0, |p| f64::from(p.1))
}

/// A finger swings the stick up and down from step `from` and lets go after
/// `lasts` steps. Returns the push at each place the hand heard.
fn swing(d: &mut Driver, from: f64, lasts: f64) -> Vec<Breakpoint> {
    until(d, from);
    let home = d.centre(STICK);
    let reach = 44.0 * d.scale();
    beat(d, Some((Phase::Down, home)));
    let begun = step(d);
    let mut path = Vec::new();
    let mut at = home;
    while step(d) < begun + lasts {
        let gone = step(d) - begun;
        at.y = home.y - reach * (0.2 + 0.7 * (gone * 0.9).sin() as f32);
        beat(d, Some((Phase::Move, at)));
        path.push(Breakpoint {
            at: d.engine.playhead() / 240.0,
            value: pushed(d),
            tension: 0.0,
        });
    }
    beat(d, Some((Phase::Up, at)));
    path
}

/// The push is a curve over what played, which the song goes back to where
/// the stick was let go; the control's own value stays and one undo takes
/// it all back.
#[test]
fn perform_record_held_effects_a_push_on_a_track_plays_back() {
    let point = |at, value| Breakpoint {
        at,
        value,
        tension: 0.0,
    };
    let old = Lane {
        param: "cutoff".into(),
        points: vec![point(0.0, 0.45), point(15.0, 0.55)],
    };
    for old in [vec![], vec![old]] {
        let mut d = Driver::with(routed(old.clone()), vec2(1440.0, 900.0));
        roll(&mut d);
        let (before, own) = (d.app.session().project().to_json(), base(&d));
        let under = |at| match old.first() {
            Some(lane) => lane_at(&lane.points, at).unwrap(),
            None => own,
        };
        let path = swing(&mut d, 3.0, 8.0);
        assert_eq!((pushed(&d), base(&d)), (0.0, own));
        let widest = |f: fn(f64, f64) -> f64| path.iter().map(|p| p.value).reduce(f).unwrap();
        assert!(widest(f64::max) - widest(f64::min) > 0.3, "{path:?}");
        assert_eq!(lanes(&d).len(), 1);
        let (first, last) = (path[0].at, path[path.len() - 1].at);

        until(&mut d, 16.0);
        d.tap(Text::Record.name());
        let mut checked = 0;
        while step(&d) < 32.0 {
            beat(&mut d, None);
            let Some(shown) = plays(&d) else { continue };
            let at = step(&d) - 16.0 - 32.0 / 6_000.0;
            if (at - first).abs() < 0.5 || (at - last).abs() < 0.5 || at > 15.9 {
                continue;
            }
            let held = at > first && at < last;
            let push = if held {
                lane_at(&path, at).unwrap()
            } else {
                0.0
            };
            let expected = (under(at) + push).clamp(0.0, 1.0);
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

/// Two ways at once are two curves in one undo; a take's end with the stick
/// held writes them and leaves the push to the hand; not recording, a push
/// changes nothing.
#[test]
fn perform_record_held_effects_only_in_a_take() {
    let mut d = Driver::with(routed(Vec::new()), vec2(1440.0, 900.0));
    d.focus_track("Bass");
    let before = d.app.session().project().to_json();
    d.tap(Text::Play.name());
    swing(&mut d, 1.0, 2.0);
    assert_eq!(d.app.session().project().to_json(), before);
    assert!(!d.can_undo());

    let mut d = Driver::with(routed(Vec::new()), vec2(1440.0, 900.0));
    roll(&mut d);
    let home = d.centre(STICK);
    let away = 40.0 * d.scale();
    until(&mut d, 2.0);
    beat(&mut d, Some((Phase::Down, home)));
    for _ in 0..12 {
        beat(&mut d, Some((Phase::Move, home + vec2(away, -away))));
    }
    assert!(lanes(&d).is_empty(), "written when it is let go");
    d.key("KeyR", Modifiers::SHIFT);
    assert!(!d.app.session().transport().recording());
    beat(&mut d, None);
    let written = lanes(&d);
    let mut names: Vec<_> = written.iter().map(|l| l.param.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["cutoff", "resonance"]);
    assert!(pushed(&d) > 0.0, "still pushed");
    beat(&mut d, Some((Phase::Up, home)));
    assert_eq!((lanes(&d), pushed(&d)), (written, 0.0));
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.app.session().project().to_json(), before);
}

/// Another track picked with the stick held: each track has the part of the
/// push that was its own.
#[test]
fn perform_record_held_effects_follow_the_selected_track() {
    let mut d = Driver::with(routed(Vec::new()), vec2(1440.0, 900.0));
    roll(&mut d);
    let up = d.centre(STICK) - vec2(0.0, 40.0 * d.scale());
    until(&mut d, 2.0);
    beat(&mut d, Some((Phase::Down, up + vec2(0.0, 40.0))));
    for _ in 0..8 {
        beat(&mut d, Some((Phase::Move, up)));
    }
    d.focus_track("Lead");
    for _ in 0..8 {
        beat(&mut d, Some((Phase::Move, up)));
    }
    beat(&mut d, Some((Phase::Up, up)));
    let bass = lanes(&d);
    let [cutoff] = bass.as_slice() else {
        panic!("{bass:?}");
    };
    assert_eq!(cutoff.param, "cutoff");
    let project = d.app.session().project();
    let lead = project.tracks()[d.track("Lead")].seq;
    let lead = &project.sequence(lead, PatternId(0)).expect("one").lanes;
    let names: Vec<_> = lead.iter().map(|l| l.param.as_str()).collect();
    assert_eq!(names, ["bend"], "the lead's own way up");
    let highest = |lane: &Lane| {
        let top = lane
            .points
            .iter()
            .max_by(|a, b| a.value.total_cmp(&b.value));
        top.expect("a point").at
    };
    assert!(highest(cutoff) < highest(&lead[0]));
}
