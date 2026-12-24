//! The automation view: a lane and an LFO drawn, moved, bent, taken away
//! and undone.

use super::lanes::{Lane, drawn};
use super::*;
use confu_song::automation::Breakpoint;
use confu_song::modulators::{Modulator, Route};

/// The factory song with its bass in focus and the view on show.
fn open() -> Driver {
    let mut d = Driver::with(Project::legacy_factory(), vec2(1024.0, 768.0));
    d.focus_track("Bass");
    d.tap(Text::ShowAutomation.name());
    d.frame(Vec::new());
    d
}

fn lanes(d: &Driver) -> Vec<Lane> {
    let session = d.app.session();
    let track = session.selection().track().expect("a track");
    let project = session.project();
    let track = project.tracks().iter().find(|t| t.seq == track);
    let block = track.expect("in the song").target;
    drawn(project, block, session.selection().pattern())
}

fn waves(d: &Driver) -> (Vec<Modulator>, Vec<Route>) {
    let topology = d.app.session().project().topology();
    (topology.modulators.clone(), topology.routes.clone())
}

fn curve(d: &Driver) -> Rect {
    let b = d
        .node(Text::AutomationCurve.name())
        .bounds()
        .expect("bounds");
    let k = d.scale();
    Rect::from_min_max(
        pos2(b.x0 as f32 * k, b.y0 as f32 * k),
        pos2(b.x1 as f32 * k, b.y1 as f32 * k),
    )
}

/// Where the point numbered `n` stands.
fn point(d: &Driver, n: usize) -> Pos2 {
    d.centre(&Text::AutomationPoint.with(n))
}

fn undo(d: &mut Driver) {
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
}

/// Every point is in order and none stands on another.
fn rising(points: &[Breakpoint]) -> bool {
    points.windows(2).all(|w| w[0].at < w[1].at)
}

#[test]
fn automation_lane_draws_bends_and_undoes() {
    let mut d = open();
    assert!(d.shows(Text::AutomationHint.name()), "empty, it says how");
    d.tap(Text::AddLane.name());
    d.frame(Vec::new());
    let first = lanes(&d);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].param, "cutoff");
    assert_eq!(first[0].points.len(), 2);
    assert!(!d.shows(Text::AutomationHint.name()));

    // A tap on an empty place writes a point, and the drag from it goes on.
    let at = curve(&d).min + curve(&d).size() * vec2(0.75, 0.25);
    d.down(at);
    d.moved(at + vec2(0.0, 40.0));
    d.up(at + vec2(0.0, 40.0));
    let drawn = lanes(&d)[0].points.clone();
    assert_eq!(drawn.len(), 3);
    assert_eq!(drawn[2].at, 12.0, "three quarters of sixteen steps");
    assert!(rising(&drawn));
    undo(&mut d);
    assert_eq!(lanes(&d), first, "a gesture is one step");
    d.key("KeyZ", Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(lanes(&d)[0].points, drawn);

    // Dragged past its neighbour a point stops beside it.
    let from = point(&d, 3);
    d.down(from);
    d.moved(from - vec2(20.0, 0.0));
    d.moved(pos2(curve(&d).left(), from.y));
    d.up(pos2(curve(&d).left(), from.y));
    let squeezed = lanes(&d)[0].points.clone();
    assert!(rising(&squeezed) && squeezed[2].at < 9.0);
    undo(&mut d);

    // The middle of a line bends it and leaves its ends.
    let middle = point(&d, 1).lerp(point(&d, 2), 0.5);
    d.down(middle);
    d.moved(middle - vec2(0.0, 8.0));
    d.moved(middle - vec2(0.0, 16.0));
    d.up(middle - vec2(0.0, 16.0));
    let bent = lanes(&d)[0].points.clone();
    assert!(bent[0].tension < 0.0, "up on a rising line rises early");
    assert_eq!((bent[0].at, bent[0].value), (drawn[0].at, drawn[0].value));
    assert_eq!(bent[1..], drawn[1..]);

    // Two taps at once take a point away, and the last one stays.
    for _ in 0..2 {
        let at = point(&d, 1);
        d.tap_at(at);
        d.tap_at(at);
        d.later(1000.0);
    }
    assert_eq!(lanes(&d)[0].points.len(), 1);
    assert!(!d.enabled(Text::RemovePoint.name()));

    d.tap(Text::RemoveLane.name());
    assert!(lanes(&d).is_empty());
    undo(&mut d);
    assert_eq!(lanes(&d).len(), 1);
}

#[test]
fn automation_two_fingers_draw_apart_in_one_step() {
    let mut d = open();
    d.tap(Text::AddLane.name());
    d.frame(Vec::new());
    let before = lanes(&d);
    let (a, b) = (point(&d, 1), point(&d, 2));
    let down = vec2(0.0, 30.0);
    d.fingers(&[(5, Phase::Down, a), (6, Phase::Down, b)]);
    d.fingers(&[(5, Phase::Move, a - down), (6, Phase::Move, b + down)]);
    d.fingers(&[(5, Phase::Up, a - down), (6, Phase::Up, b + down)]);
    let after = lanes(&d);
    assert!(after[0].points[0].value > before[0].points[0].value);
    assert!(after[0].points[1].value < before[0].points[1].value);
    undo(&mut d);
    assert_eq!(lanes(&d), before);
}

#[test]
fn automation_lanes_each_move_another_control() {
    let mut d = open();
    for _ in 1..=4 {
        d.tap(Text::AddLane.name());
        d.frame(Vec::new());
    }
    assert!(d.enabled(Text::AddLane.name()), "any control can have one");
    let mut params: Vec<String> = lanes(&d).into_iter().map(|l| l.param).collect();
    d.assist(Text::CurveTarget.name(), Action::Increment, None);
    let turned: Vec<String> = lanes(&d).into_iter().map(|l| l.param).collect();
    assert_ne!(turned[3], params[3], "the target turns to another control");
    params.extend(turned);
    let used: std::collections::BTreeSet<_> = params[4..].iter().collect();
    assert_eq!(used.len(), 4, "no two lanes on one control");
}

#[test]
fn automation_lfo_adds_shapes_and_undoes() {
    let mut d = open();
    let none = waves(&d);
    d.tap(Text::AddLfo.name());
    d.frame(Vec::new());
    let (modulators, routes) = waves(&d);
    assert_eq!(modulators.len(), none.0.len() + 1);
    let made = modulators.last().expect("an LFO").clone();
    let route = routes.iter().find(|r| r.from == made.block.id);
    let route = route.expect("it moves something").clone();
    assert_eq!(route.param, "cutoff");

    d.tap(Text::WaveSquare.name());
    let square = waves(&d).0.pop().expect("it").shape;
    assert_ne!(square, made.shape);
    assert!(rising(&square));

    d.assist(Text::LfoDepth.name(), Action::Increment, None);
    let depth = |d: &Driver| {
        let routes = waves(d).1;
        routes.iter().find(|r| r.from == made.block.id).cloned()
    };
    assert!(depth(&d).expect("a route").amount > route.amount);
    d.assist(Text::CurveTarget.name(), Action::Increment, None);
    let moved = depth(&d).expect("a route");
    assert_ne!(moved.param, route.param);
    let ends = waves(&d)
        .1
        .iter()
        .filter(|r| r.from == made.block.id)
        .count();
    assert_eq!(ends, 1, "the old route went");

    d.assist(Text::LfoRate.name(), Action::Increment, None);
    let rate = |d: &Driver| d.app.session().project().param(made.block.id, "rate");
    assert_eq!(rate(&d), Some(32.0));
    undo(&mut d);
    assert_ne!(rate(&d), Some(32.0));

    for _ in 0..4 {
        undo(&mut d);
    }
    assert_eq!(waves(&d), none, "each edit was one step");
}

#[test]
fn automation_keys_reach_every_point() {
    let mut d = open();
    d.tap(Text::AddLane.name());
    d.frame(Vec::new());
    let before = lanes(&d)[0].points.clone();
    d.focus_on(&Text::AutomationPoint.with(2));
    d.key("ArrowUp", Modifiers::NONE);
    d.key("ArrowRight", Modifiers::NONE);
    let after = lanes(&d)[0].points.clone();
    assert!(after[1].value > before[1].value);
    assert_eq!(after[1].at, before[1].at + 0.25);
    // What the arrows move is picked.
    d.tap(Text::RemovePoint.name());
    assert_eq!(lanes(&d)[0].points.len(), 1);
}

/// A finger that goes from `from` through `rest`, shares of the glass.
fn draws(d: &mut Driver, from: Vec2, rest: &[Vec2]) {
    let glass = curve(d);
    let at = |v: Vec2| glass.min + glass.size() * v;
    d.down(at(from));
    let mut was = from;
    for &to in rest {
        for n in 1..=8 {
            d.moved(at(was + (to - was) * (n as f32 / 8.0)));
        }
        was = to;
    }
    d.up(at(was));
}

/// What the lane says at `step`.
fn reads(lane: &Lane, step: f64) -> f64 {
    confu_song::automation::lane_at(&lane.points, step).expect("a line")
}

/// A drag from an empty place draws a line, tidied into a few points, and
/// leaves the rest of the curve; a finger that comes back draws over it.
#[test]
fn automation_a_finger_draws_a_line() {
    let mut d = open();
    d.tap(Text::AddLane.name());
    d.frame(Vec::new());
    let before = lanes(&d);
    let peak = [vec2(0.5, 0.05), vec2(0.6, 0.9)];
    draws(&mut d, vec2(0.4, 0.9), &peak);
    let lane = lanes(&d)[0].clone();
    assert!(rising(&lane.points));
    assert!(lane.points.len() < 12, "tidy: {}", lane.points.len());
    assert!(reads(&lane, 8.0) > 0.9 && reads(&lane, 6.6) < 0.35);
    for step in [1.0, 4.0, 11.0, 15.0] {
        let (now, was) = (reads(&lane, step), reads(&before[0], step));
        assert!((now - was).abs() < 0.01, "step {step}: {now}, not {was}");
    }
    undo(&mut d);
    assert_eq!(lanes(&d), before, "one undo step");

    draws(&mut d, vec2(0.3, 0.05), &[vec2(0.7, 0.05), vec2(0.5, 0.9)]);
    let lane = lanes(&d)[0].clone();
    assert!(reads(&lane, 5.5) > 0.9, "as first drawn");
    assert!(reads(&lane, 8.2) < 0.4, "as last drawn");
}

/// What a point does till the next, and what the keys make of a line.
#[test]
fn automation_points_hold_or_let_go_and_keys_shape_the_line() {
    let mut d = open();
    d.tap(Text::AddLane.name());
    d.frame(Vec::new());
    let knob = lanes(&d)[0].points[0].value;
    let first = point(&d, 1);
    d.tap_at(first);
    d.frame(Vec::new());
    let after = Text::PointAfter.name();
    d.assist(after, Action::Increment, None);
    let lane = lanes(&d)[0].clone();
    assert!((reads(&lane, 7.9) - knob).abs() < 1e-3, "it holds");
    d.tap(Text::FlipLine.name());
    let flipped = reads(&lanes(&d)[0], 1.0);
    assert!((flipped - (1.0 - knob)).abs() < 1e-3);
    d.tap(Text::ReverseLine.name());
    assert!((reads(&lanes(&d)[0], 15.0) - flipped).abs() < 1e-3);
    undo(&mut d);
    undo(&mut d);
    assert_eq!(lanes(&d)[0], lane);
    d.tap(Text::TwiceLine.name());
    let twice = lanes(&d)[0].clone();
    assert_eq!(reads(&twice, 3.9), reads(&lane, 7.8));
    assert_eq!(reads(&twice, 12.5), reads(&lane, 9.0));
    undo(&mut d);
    // The second point lets go: the knob rules from there.
    d.tap_at(point(&d, 2));
    d.frame(Vec::new());
    d.assist(after, Action::SetValue, Some(ActionData::NumericValue(2.0)));
    let let_go = confu_song::automation::lane_at(&lanes(&d)[0].points, 12.0);
    assert_eq!(let_go, None);
}

/// A new lane moves the control last turned, on any part; its dials take the
/// line to another part and control.
#[test]
fn automation_a_lane_takes_the_control_last_turned() {
    let mut d = open();
    d.wheel(d.centre("Resonance"), vec2(0.0, 40.0));
    d.frame(Vec::new());
    d.tap(Text::AddLane.name());
    d.frame(Vec::new());
    assert_eq!(lanes(&d)[0].param, "resonance");
    let points = lanes(&d)[0].points.len();
    d.assist(Text::CurvePart.name(), Action::Increment, None);
    d.frame(Vec::new());
    assert!(lanes(&d).is_empty(), "it left the sound");
    let session = d.app.session();
    let project = session.project();
    let pattern = project.pattern(session.selection().pattern());
    let curves = &pattern.expect("a pattern").curves;
    assert_eq!(curves.len(), 1, "one curve all the same");
    let (block, of) = curves.first_key_value().expect("it");
    let bass = &project.tracks()[d.track("Bass")];
    let (param, knots) = of.first_key_value().expect("it");
    assert!(project.owns(bass, *block, param) && *block != bass.target);
    assert_eq!(knots.len(), points);
}

/// More curves than the bar has room for: two keys turn to the rest.
#[test]
fn automation_every_curve_has_its_tab() {
    let mut d = open();
    for _ in 0..14 {
        d.tap(Text::AddLane.name());
        d.frame(Vec::new());
    }
    assert_eq!(lanes(&d).len(), 14);
    let tabs: Vec<String> = (lanes(&d).iter())
        .map(|l| {
            let session = d.app.session();
            let bass = &session.project().tracks()[d.track("Bass")];
            let p = session.project().drawable(bass.target, &l.param);
            Text::LaneOf.with(p.expect("a control").name)
        })
        .collect();
    let on = |d: &mut Driver| {
        let shown: Vec<_> = tabs.iter().filter(|t| d.shows(t)).cloned().collect();
        assert!(shown.len() < tabs.len(), "no room for all");
        let tab = shown.into_iter().find(|t| d.on(t));
        tab.expect("a tab that is on")
    };
    let mut seen = std::collections::BTreeSet::new();
    while d.enabled(Text::CurveBefore.name()) {
        d.tap(Text::CurveBefore.name());
        d.frame(Vec::new());
    }
    loop {
        assert!(seen.insert(on(&mut d)));
        if !d.enabled(Text::CurveAfter.name()) {
            break;
        }
        d.tap(Text::CurveAfter.name());
        d.frame(Vec::new());
    }
    assert_eq!(seen.len(), 14, "each came by");
}

/// The page draws over a section of the song too: its curve goes in the
/// section, and a loop that is pasted there goes round to its end.
#[test]
fn automation_draws_over_a_section_of_the_song() {
    let mut project = Project::legacy_factory();
    let song = project.songs()[0].clone();
    let pattern = project.patterns()[0].id;
    let rows = vec![
        confu_song::Row::new(pattern, 1),
        confu_song::Row::new(pattern, 4),
    ];
    let set = confu_song::Command::SetRows {
        song: song.id,
        rows,
    };
    set.apply(&mut project).expect("two sections");
    let mut d = Driver::with(project, vec2(1024.0, 768.0));
    d.focus_track("Bass");
    d.tap(Text::ShowAutomation.name());
    d.frame(Vec::new());
    d.tap(Text::AddLane.name());
    d.frame(Vec::new());
    let looped = lanes(&d)[0].clone();
    d.tap(Text::CopyLine.name());

    let over = Text::CurvesOver.name();
    d.assist(over, Action::SetValue, Some(ActionData::NumericValue(2.0)));
    d.frame(Vec::new());
    d.tap(Text::AddLane.name());
    d.frame(Vec::new());
    d.tap(Text::PasteLine.name());
    d.frame(Vec::new());
    assert_eq!(
        lanes(&d),
        std::slice::from_ref(&looped),
        "the pattern's stays"
    );
    let project = d.app.session().project();
    let bass = project.tracks()[d.track("Bass")].target;
    let span = confu_song::Span::Section {
        song: song.id,
        row: 1,
    };
    let knots = project.curve(span, bass, "cutoff").expect("a curve");
    let p = project.drawable(bass, "cutoff").expect("a control");
    let points = confu_song::automation::traced(p, knots);
    for at in [4.0, 20.0, 36.0, 52.0] {
        let there = confu_song::automation::lane_at(&points, at).expect("a line");
        assert!((there - reads(&looped, 4.0)).abs() < 1e-3, "at {at}");
    }
    assert!(points.iter().all(|p| p.at < 64.0));
    assert!(points.last().expect("one").at > 48.0, "to the end");
}
