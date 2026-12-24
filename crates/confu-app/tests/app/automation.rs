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
fn automation_four_lanes_each_move_another_control() {
    let mut d = open();
    for n in 1..=4 {
        assert!(d.enabled(Text::AddLane.name()), "room for lane {n}");
        d.tap(Text::AddLane.name());
        d.frame(Vec::new());
    }
    assert!(!d.enabled(Text::AddLane.name()));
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
