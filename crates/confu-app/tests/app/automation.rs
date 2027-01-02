//! The automation view: a curve and an LFO drawn, moved, bent, shaped, taken
//! away and undone, and where its glass, lanes, pads and keys stand.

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

/// Where the node named `name` lies in the window.
fn bounds(d: &Driver, name: &str) -> Rect {
    let b = d.node(name).bounds().expect("bounds");
    let k = d.scale();
    Rect::from_min_max(
        pos2(b.x0 as f32 * k, b.y0 as f32 * k),
        pos2(b.x1 as f32 * k, b.y1 as f32 * k),
    )
}

fn curve(d: &Driver) -> Rect {
    bounds(d, Text::AutomationCurve.name())
}

/// Where the glass has the place `to`: along the curve's length and down
/// from its highest value to its lowest, as shares.
fn place(d: &Driver, to: Vec2) -> Pos2 {
    let glass = curve(d);
    let u = glass.width() / 814.8;
    let rows = glass.with_min_y(glass.top() + 24.9 * u);
    let room = rows.shrink2(vec2(10.5 * u, rows.height() / 22.0));
    room.min + room.size() * to
}

/// Taps points on the glass, each a gesture of its own.
fn taps(d: &mut Driver, points: &[Vec2]) {
    for &to in points {
        d.tap_at(place(d, to));
        d.later(1000.0);
    }
}

/// Two points: low at the start and higher in the middle.
fn two(d: &mut Driver) {
    taps(d, &[vec2(0.0, 0.7), vec2(0.5, 0.4)]);
    assert_eq!(lanes(d)[0].points.len(), 2);
}

fn press(d: &mut Driver, text: Text) {
    d.tap(text.name());
    d.frame(Vec::new());
}

/// Taps the first pad for a control called `name`.
fn pick(d: &mut Driver, name: &str) {
    let ends = format!(" {name}");
    let all = d.nodes.iter().filter_map(|(_, n)| d.name(n));
    let pad = all
        .into_iter()
        .find(|n| n.ends_with(&ends) && !n.contains(':'));
    d.tap(&pad.unwrap_or_else(|| panic!("no pad for {name}")));
    d.frame(Vec::new());
}

/// Draws one level point for the control called `name`.
fn add(d: &mut Driver, name: &str) {
    press(d, Text::AddCurve);
    pick(d, name);
    taps(d, &[vec2(0.25, 0.5)]);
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

/// A control with no curve says so; a tap writes the first point, and a
/// drag from it goes on.
#[test]
fn automation_lane_draws_bends_and_undoes() {
    let mut d = open();
    let still = Text::StandsStill.with("Cutoff");
    assert!(d.shows(&still), "empty, it says how");
    assert!(!d.enabled(Text::RemoveCurve.name()));
    two(&mut d);
    let first = lanes(&d);
    assert_eq!((first.len(), first[0].param.as_str()), (1, "cutoff"));
    assert!(!d.shows(&still));

    let at = place(&d, vec2(0.75, 0.25));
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
    let last = point(&d, 1);
    d.tap_at(last);
    d.later(1000.0);
    assert!(!d.enabled(Text::RemovePoint.name()));

    // Let go again, the key takes the whole curve, once it is sure.
    d.tap_at(last);
    d.later(1000.0);
    press(&mut d, Text::RemoveCurve);
    assert_eq!(lanes(&d).len(), 1);
    press(&mut d, Text::ConfirmRemove);
    assert!(lanes(&d).is_empty() && d.shows(&still));
    undo(&mut d);
    assert_eq!(lanes(&d).len(), 1);
}

#[test]
fn automation_two_fingers_draw_apart_in_one_step() {
    let mut d = open();
    two(&mut d);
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

/// The plus shows the controls on the pads: a curve starts on any of them,
/// and a copy goes to another.
#[test]
fn automation_lanes_each_move_another_control() {
    let mut d = open();
    two(&mut d);
    let drawn = lanes(&d)[0].points.clone();
    for name in ["Resonance", "Attack"] {
        add(&mut d, name);
        assert!(!d.on(Text::AddCurve.name()), "the glass is back");
    }
    let params = |d: &Driver| -> std::collections::BTreeSet<String> {
        lanes(d).into_iter().map(|l| l.param).collect()
    };
    assert_eq!(params(&d).len(), 3, "no two lanes on one control");
    d.tap(&Text::CurveNamed.with("Cutoff"));
    d.frame(Vec::new());
    press(&mut d, Text::CopyCurve);
    pick(&mut d, "Decay");
    assert_eq!(params(&d).len(), 4);
    let copied = |d: &Driver| {
        let all = lanes(d);
        all.iter().filter(|l| l.points == drawn).count()
    };
    assert_eq!(copied(&d), 2, "point for point");
    undo(&mut d);
    assert_eq!(params(&d).len(), 3, "in one step");
}

#[test]
fn automation_lfo_adds_shapes_and_undoes() {
    let mut d = open();
    let none = waves(&d);
    press(&mut d, Text::AddCurve);
    press(&mut d, Text::AddLfo);
    let (modulators, routes) = waves(&d);
    assert_eq!(modulators.len(), none.0.len() + 1);
    let made = modulators.last().expect("an LFO").clone();
    let route = routes.iter().find(|r| r.from == made.block.id);
    let route = route.expect("it moves something").clone();
    assert_eq!(route.param, "cutoff");

    press(&mut d, Text::CurveShapes);
    press(&mut d, Text::ShapePulse);
    let square = waves(&d).0.pop().expect("it").shape;
    assert_ne!(square, made.shape);
    assert!(rising(&square));

    d.assist(Text::LfoDepth.name(), Action::Increment, None);
    let depth = |d: &Driver| {
        let routes = waves(d).1;
        routes.iter().find(|r| r.from == made.block.id).cloned()
    };
    assert!(depth(&d).expect("a route").amount > route.amount);
    press(&mut d, Text::AimLfo);
    pick(&mut d, "Resonance");
    let moved = depth(&d).expect("a route");
    assert_eq!(moved.param, "resonance");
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
    two(&mut d);
    let before = lanes(&d)[0].points.clone();
    d.focus_on(&Text::AutomationPoint.with(2));
    d.key("ArrowUp", Modifiers::NONE);
    d.key("ArrowRight", Modifiers::NONE);
    let after = lanes(&d)[0].points.clone();
    assert!(after[1].value > before[1].value);
    assert_eq!(after[1].at, before[1].at + 1.0, "a place of the grid");
    // What the arrows move is picked.
    d.tap(Text::RemovePoint.name());
    assert_eq!(lanes(&d)[0].points.len(), 1);
}

/// A finger that goes from `from` through `rest`, shares of the glass.
fn draws(d: &mut Driver, from: Vec2, rest: &[Vec2]) {
    d.down(place(d, from));
    let mut was = from;
    for &to in rest {
        for n in 1..=8 {
            d.moved(place(d, was + (to - was) * (n as f32 / 8.0)));
        }
        was = to;
    }
    d.up(place(d, was));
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
    two(&mut d);
    let before = lanes(&d);
    let peak = [vec2(0.5, 0.02), vec2(0.6, 0.9)];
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

    draws(&mut d, vec2(0.3, 0.02), &[vec2(0.7, 0.02), vec2(0.5, 0.9)]);
    let lane = lanes(&d)[0].clone();
    assert!(reads(&lane, 5.5) > 0.9, "as first drawn");
    assert!(reads(&lane, 8.2) < 0.4, "as last drawn");
}

/// DRAW set to steps, a drag leaves one held value for each place of the
/// grid it went over.
#[test]
fn automation_a_finger_draws_steps() {
    let mut d = open();
    d.tap(&format!("{}: LINE", Text::CurveDraw.name()));
    d.frame(Vec::new());
    assert!(d.shows(&format!("{}: STEPS", Text::CurveDraw.name())));
    draws(&mut d, vec2(0.0, 0.9), &[vec2(1.0, 0.1)]);
    let lane = lanes(&d)[0].clone();
    assert!(lane.points.len() >= 12, "{:?}", lane.points);
    for n in 0..15 {
        let step = f64::from(n);
        let [from, to] = [0.1, 0.9].map(|at| reads(&lane, step + at));
        assert!((from - to).abs() < 1e-6, "level over step {step}");
        assert!(reads(&lane, step + 1.5) > from, "and up to the next");
    }
}

/// What a point does till the next, and what the pads make of a line: the
/// first eight start it over and close, the others change it and stay.
#[test]
fn automation_points_hold_or_let_go_and_pads_shape_the_line() {
    let mut d = open();
    two(&mut d);
    let low = lanes(&d)[0].points[0].value;
    d.tap_at(point(&d, 1));
    d.later(1000.0);
    let after = |now: Text| format!("{}: {}", Text::PointAfter.name(), now.name());
    d.tap(&after(Text::AfterLine));
    d.frame(Vec::new());
    let lane = lanes(&d)[0].clone();
    assert!((reads(&lane, 7.9) - low).abs() < 1e-3, "it holds");

    press(&mut d, Text::CurveShapes);
    press(&mut d, Text::FlipLine);
    let flipped = reads(&lanes(&d)[0], 1.0);
    assert!((flipped - (1.0 - low)).abs() < 1e-3);
    press(&mut d, Text::ReverseLine);
    assert!((reads(&lanes(&d)[0], 15.0) - flipped).abs() < 1e-3);
    undo(&mut d);
    undo(&mut d);
    assert_eq!(lanes(&d)[0], lane);
    press(&mut d, Text::FasterLine);
    let twice = lanes(&d)[0].clone();
    assert_eq!(reads(&twice, 3.9), reads(&lane, 7.8));
    assert_eq!(reads(&twice, 12.5), reads(&lane, 9.0));
    assert!(d.on(Text::CurveShapes.name()), "the pads stay");
    undo(&mut d);
    press(&mut d, Text::ShapeRise);
    let rise = lanes(&d)[0].clone();
    assert!(reads(&rise, 0.1) < 0.02 && reads(&rise, 15.9) > 0.98);
    assert!(!d.on(Text::CurveShapes.name()), "the glass is back");
    undo(&mut d);

    // The second point lets go: the knob rules from there.
    d.tap_at(point(&d, 2));
    d.later(1000.0);
    for now in [Text::AfterLine, Text::AfterHold] {
        d.tap(&after(now));
        d.frame(Vec::new());
    }
    let let_go = confu_song::automation::lane_at(&lanes(&d)[0].points, 12.0);
    assert_eq!(let_go, None);
}

/// While nothing is drawn, the glass is for the control last turned.
#[test]
fn automation_the_glass_takes_the_control_last_turned() {
    let mut d = open();
    d.wheel(d.centre("Resonance"), vec2(0.0, 40.0));
    d.frame(Vec::new());
    assert!(d.shows(&Text::StandsStill.with("Resonance")));
    taps(&mut d, &[vec2(0.25, 0.5)]);
    assert_eq!(lanes(&d)[0].param, "resonance");
    // Now that it has one, a turn of another control leaves it on show.
    d.wheel(d.centre("Cutoff"), vec2(0.0, 40.0));
    d.frame(Vec::new());
    assert!(d.on(&Text::CurveNamed.with("Resonance")));
}

/// One curve has the whole glass; up to three lie under it in lanes, and
/// the wheel brings the others by. A tap on a lane picks its curve, and
/// everything keeps its place.
#[test]
fn automation_every_curve_has_its_lane() {
    let mut d = open();
    two(&mut d);
    let lanes_name = Text::CurveLanes.name();
    assert!(!d.shows(lanes_name), "one alone needs none");
    // Its own key lets the point go that was written last.
    d.tap(&Text::CurveNamed.with("Cutoff"));
    d.frame(Vec::new());
    let whole = curve(&d);
    let remove = bounds(&d, Text::RemoveCurve.name());
    assert!((whole.bottom() - remove.bottom()).abs() < 1.5);
    d.tap(Text::UndoEdit.name());
    d.frame(Vec::new());
    let redo = bounds(&d, Text::RedoEdit.name());
    d.tap(Text::RedoEdit.name());
    d.frame(Vec::new());
    assert!((remove.left() - redo.left()).abs() < 1.5, "under REDO");
    assert!((remove.right() - redo.right()).abs() < 1.5);

    let mut heights = Vec::new();
    for name in ["Resonance", "Attack", "Decay", "Sustain"] {
        add(&mut d, name);
        d.idle(400.0);
        let (glass, lanes) = (curve(&d), bounds(&d, lanes_name));
        heights.push(lanes.height());
        assert_eq!((glass.min, glass.right()), (whole.min, whole.right()));
        assert_eq!((lanes.left(), lanes.right()), (glass.left(), glass.right()));
        assert!((lanes.bottom() - remove.bottom()).abs() < 1.5);
        assert!(lanes.top() > glass.bottom() && lanes.top() < glass.bottom() + 6.0);
    }
    assert!(heights[0] < heights[1], "{heights:?}");
    assert!((heights[1] - heights[3]).abs() < 0.5, "three at most");

    // The lanes in view are those whose tabs lie inside.
    let seen = |d: &Driver| {
        let room = bounds(d, lanes_name);
        let tabs = d.nodes.iter().filter(|(_, n)| n.role() == Role::Tab);
        let tabs = tabs.filter_map(|(_, n)| d.name(n));
        let all: Vec<String> = tabs.filter(|n| n.starts_with("Lane: ")).collect();
        let inside = |n: &String| room.expand(1.0).contains(d.centre(n));
        all.into_iter().filter(inside).collect::<Vec<_>>()
    };
    let last = seen(&d);
    assert_eq!(last.len(), 3, "{last:?}");
    let on = bounds(&d, lanes_name).center();
    for _ in 0..5 {
        d.wheel(on, vec2(0.0, 40.0));
        d.idle(400.0);
    }
    let first = seen(&d);
    assert_eq!(first.len(), 3);
    assert_ne!(first, last, "the wheel brought the others");
}

/// ASK waits until the studio can reach an agent.
#[test]
fn automation_ask_says_there_is_no_agent() {
    let mut d = open();
    two(&mut d);
    assert!(!d.enabled(Text::CurveAsk.name()));
}

/// Where the ruler over the glass has the share `along` of the length.
fn ruler(d: &Driver, along: f32) -> Pos2 {
    let glass = curve(d);
    let y = glass.top() + 12.0 * glass.width() / 814.8;
    pos2(place(d, vec2(along, 0.0)).x, y)
}

/// Picks the range between two shares of the length.
fn range(d: &mut Driver, from: f32, to: f32) {
    let ends = [from, to].map(|at| ruler(d, at));
    d.down(ends[0]);
    d.moved(ends[1]);
    d.up(ends[1]);
    d.frame(Vec::new());
}

/// A drag along the ruler picks a range; its handles, the shapes and the
/// keys work on it alone, each one undo step, and a tap lets it go.
#[test]
fn automation_a_range_tilts_repeats_and_goes_alone() {
    let mut d = open();
    taps(&mut d, &[vec2(0.0, 0.5), vec2(0.25, 0.5), vec2(0.9, 0.5)]);
    let level = lanes(&d);
    range(&mut d, 0.25, 0.5);
    assert!(d.on(Text::CurveRange.name()));
    assert_eq!(lanes(&d), level, "a pick is no edit");

    // The end goes up; what is outside stays.
    let at = d.centre(Text::TiltEnd.name());
    let up = vec2(
        0.0,
        0.25 * place(&d, vec2(0.0, 1.0)).y - 0.25 * place(&d, vec2(0.0, 0.0)).y,
    );
    d.down(at);
    d.moved(at - up);
    d.up(at - up);
    let tilted = lanes(&d)[0].clone();
    for (step, value) in [(3.0, 0.5), (4.0, 0.5), (6.0, 0.62), (7.9, 0.74), (8.1, 0.5)] {
        let is = reads(&tilted, step);
        assert!((is - value).abs() < 0.02, "at {step}: {is}, not {value}");
    }
    undo(&mut d);
    assert_eq!(lanes(&d), level, "the same points again");

    // A shape fills it, and REPEAT plays it up to the end.
    press(&mut d, Text::CurveShapes);
    press(&mut d, Text::ShapeRise);
    press(&mut d, Text::RepeatRange);
    let again = lanes(&d)[0].clone();
    for (step, value) in [
        (2.0, 0.5),
        (6.0, 0.5),
        (7.0, 0.75),
        (10.0, 0.5),
        (15.0, 0.75),
    ] {
        let is = reads(&again, step);
        assert!((is - value).abs() < 0.02, "at {step}: {is}, not {value}");
    }
    undo(&mut d);
    undo(&mut d);
    assert_eq!(lanes(&d), level);

    // REMOVE takes its point, no more.
    press(&mut d, Text::RemoveRange);
    let less = lanes(&d)[0].points.clone();
    assert!(!less.iter().any(|p| p.at > 4.0 && p.at < 8.0), "{less:?}");
    undo(&mut d);

    // A tap on an empty place lets it go and writes nothing.
    taps(&mut d, &[vec2(0.7, 0.9)]);
    assert!(!d.on(Text::CurveRange.name()));
    assert_eq!(lanes(&d), level);
    range(&mut d, 0.5, 1.0);
    assert!(d.on(Text::CurveRange.name()));
    let at = ruler(&d, 0.6);
    d.tap_at(at);
    assert!(!d.on(Text::CurveRange.name()));
    assert!(!d.shows(Text::TiltEnd.name()));
}

/// The keyboard picks a range on the ruler, moves it and pulls a handle.
#[test]
fn automation_keys_pick_and_pull_a_range() {
    let mut d = open();
    two(&mut d);
    let before = lanes(&d);
    let press = |d: &mut Driver, name: &str, key: &str| {
        d.focus_on(name);
        d.key(key, Modifiers::NONE);
        d.frame(Vec::new());
    };
    press(&mut d, Text::CurveRange.name(), "Enter");
    assert!(d.on(Text::CurveRange.name()));
    press(&mut d, Text::MoveRange.name(), "ArrowUp");
    let moved = lanes(&d);
    assert!((reads(&moved[0], 1.0) - reads(&before[0], 1.0) - 0.01).abs() < 1e-3);
    press(&mut d, Text::CurveRange.name(), "Enter");
    assert!(!d.on(Text::CurveRange.name()));
}

/// Over the song one line crosses its sections: each keeps its own part, in
/// one undo step, and the pattern's curve stays.
#[test]
fn automation_draws_over_the_sections_of_the_song() {
    let mut project = Project::legacy_factory();
    let song = project.songs()[0].clone();
    let pattern = project.patterns()[0].id;
    let rows = vec![
        confu_song::Row::new(pattern, 1),
        confu_song::Row::new(pattern, 3),
    ];
    let set = confu_song::Command::SetRows {
        song: song.id,
        rows,
    };
    set.apply(&mut project).expect("two sections");
    let mut d = Driver::with(project, vec2(1024.0, 768.0));
    d.focus_track("Bass");
    press(&mut d, Text::ShowAutomation);
    two(&mut d);
    let looped = lanes(&d);
    press(&mut d, Text::LengthSong);
    assert!(d.on(Text::LengthSong.name()));
    assert!(
        d.shows(Text::DrawHere.name()),
        "the patterns' curves move it there"
    );

    let sections = |d: &Driver| {
        let project = d.app.session().project();
        let bass = project.tracks()[d.track("Bass")].target;
        let p = project.drawable(bass, "cutoff").expect("a control");
        [0, 1].map(|row| {
            let span = confu_song::Span::Section { song: song.id, row };
            let knots = project.curve(span, bass, "cutoff");
            knots.map(|d| confu_song::automation::traced(p, &d.points))
        })
    };
    assert_eq!(sections(&d), [None, None]);
    // From the middle of the first to the middle of the whole song.
    draws(&mut d, vec2(0.125, 1.0), &[vec2(0.5, 0.0)]);
    let [first, second] = sections(&d).map(|points| points.expect("its part"));
    let at = |points: &[Breakpoint], step| {
        confu_song::automation::lane_at(points, step).expect("a line")
    };
    // A third of the way up at the border, 16 of 64 steps in.
    let border = [at(&first, 15.9), at(&second, 0.0)];
    for there in border {
        assert!((there - 1.0 / 3.0).abs() < 0.05, "{border:?}");
    }
    assert!(at(&second, 15.9) > 0.95);
    assert!(first.iter().all(|p| p.at < 16.0));
    assert_eq!(lanes(&d), looped, "the pattern's stays");
    undo(&mut d);
    assert_eq!(sections(&d), [None, None], "one undo step");

    // A shape runs once over all of it.
    press(&mut d, Text::CurveShapes);
    press(&mut d, Text::ShapeRise);
    let [first, second] = sections(&d).map(|points| points.expect("its part"));
    assert!(at(&first, 0.0) < 0.02 && (at(&first, 15.9) - 0.25).abs() < 0.02);
    assert!((at(&second, 0.0) - 0.25).abs() < 0.02 && at(&second, 47.0) > 0.95);
}

/// How the bass's one curve is kept in the pattern in focus.
fn kept(d: &Driver) -> confu_song::automation::Drawing {
    let project = d.app.session().project();
    let bass = project.tracks()[d.track("Bass")].target;
    let curves = &project.patterns()[0].curves[&bass];
    curves.values().next().expect("one").clone()
}

/// BEAT and BAR have the curve go round that often, as the same shape; the
/// key of the curve turns it off and on again.
#[test]
fn automation_a_curve_goes_round_each_beat_and_goes_off() {
    use confu_song::automation::Every;
    let mut d = open();
    two(&mut d);
    let (looped, whole) = (lanes(&d), kept(&d));
    let shape = |d: &Driver, by: f64| -> Vec<_> {
        let points = lanes(d)[0].points.clone().into_iter();
        points.map(|p| (p.at * by, p.value)).collect()
    };
    let first = shape(&d, 1.0);

    for (key, every, by) in [
        (Text::LengthBeat, Every::Beat, 4.0),
        (Text::LengthBar, Every::Bar, 1.0),
    ] {
        press(&mut d, key);
        assert!(d.on(key.name()) && !d.on(Text::LengthPattern.name()));
        assert_eq!((kept(&d).every, shape(&d, by)), (every, first.clone()));
        // What is drawn now is drawn on that length.
        taps(&mut d, &[vec2(0.75, 0.2)]);
        let last = *lanes(&d)[0].points.last().expect("a point");
        assert!((last.at * by - 12.0).abs() < 0.6, "{last:?}");
        assert_eq!(kept(&d).every, every);
        undo(&mut d);
    }
    press(&mut d, Text::LengthPattern);
    assert_eq!((kept(&d), lanes(&d)), (whole.clone(), looped));

    let switch = |d: &mut Driver, word: &str| {
        let key = format!("{}: {word}", Text::CurveSwitch.name());
        d.tap(&key);
        d.frame(Vec::new());
    };
    switch(&mut d, "ON");
    assert!(kept(&d).off);
    assert_eq!(kept(&d).points, whole.points);
    switch(&mut d, "OFF");
    assert_eq!(kept(&d), whole, "on, off, on changes nothing");
}
