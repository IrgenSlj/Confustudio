//! What the automation view draws: what it is over, a tab a curve and the
//! keys that add one, and the glass with the curve on its grid.

use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::accesskit;
use egui::epaint::{CornerRadius, Mesh, StrokeKind};
use egui::{Align2, EventFilter, FontFamily, FontId, Key, Modifiers, Sense, Stroke, WidgetInfo};

use super::line::{Line, rests};
use super::*;
use crate::bar::Look;
use crate::black;
use crate::chassis::SPACE;
use crate::keys;
use crate::seq::light;

const WELL: CornerRadius = CornerRadius::same(8);
const GLASS: CornerRadius = CornerRadius::same(4);
/// The heights of the bar of tabs, of a row of tools, and the ruler's.
const BAR: f32 = 50.0;
const ROW: f32 = 50.0;
const RULER: f32 = 18.0;
/// The widths of the values' names, of a tab at the most and the least, of
/// the keys that add a curve and of those that turn to the next, and of the
/// dial that says what the curves are over.
const NAMES: f32 = 60.0;
const TAB: f32 = 112.0;
const NARROW: f32 = 84.0;
const ADD: f32 = 68.0;
const TURN: f32 = 32.0;
const OVER: f32 = 96.0;
/// The curve keeps this far from the glass's edges.
const INSET: f32 = 12.0;
/// How much of the ink the grid's lines take: a step, a beat and a level.
const STEP_LINE: f32 = 0.07;
const BEAT_LINE: f32 = 0.3;
const LEVEL_LINE: f32 = 0.12;
const HEAD: f32 = 0.16;
/// Lines of steps and of beats nearer each other than these are left out.
const STEPS_APART: f32 = 6.0;
const BARS_APART: f32 = 5.0;
/// How much of the light the control's own way takes where nothing is drawn.
const BENEATH: f32 = 0.45;
/// The curve's line, what fills it, and its points.
const LINE: f32 = 2.0;
const FILL: f32 = 0.12;
const DOT: f32 = 6.0;
const BENDER: f32 = 4.0;
/// Points of the window between two of the curve's.
const FINENESS: f32 = 3.0;
const CAPTION: f32 = 10.0;
pub(super) fn show(
    ui: &mut Ui,
    middle: Rect,
    (cx, track): (&Cx, Option<&Track>),
    state: &mut State,
    asks: &mut Asks,
) {
    let tokens = cx.tokens;
    let c = &tokens.colours;
    paint::rounded_box(ui.painter(), middle, WELL, c.recess, &tokens.shadows.well);
    let inner = middle.shrink(SPACE);
    let bar = inner.with_max_y(inner.top() + BAR);
    let mut glass = inner.with_min_y(bar.bottom() + SPACE);
    black::ribbon(ui.painter(), bar, tokens);
    let Some(track) = track else {
        ui.painter().rect_filled(glass, GLASS, colour(c.screen));
        says(ui, glass, Text::AutomationNeedsTrack, 0.0, cx);
        return;
    };
    let look = Look {
        tokens,
        led: light(track.focus.track, tokens)[1],
        ribbon: bar,
    };
    tabs(ui, bar, track, state, &look, asks);
    let Some(tab) = state.tab else {
        ui.painter().rect_filled(glass, GLASS, colour(c.screen));
        says(ui, glass, Text::AutomationHint, -10.0, cx);
        says(ui, glass, Text::AutomationHintMore, 10.0, cx);
        return;
    };
    let mut row = || {
        let row = glass.with_min_y(glass.bottom() - ROW);
        glass = glass.with_max_y(row.top() - SPACE);
        row
    };
    let (foot, lines) = (row(), row());
    let on = |ribbon| Look { ribbon, ..look };
    if let Tab::Lfo(id) = tab {
        let row = row();
        tools::clock(ui, row, track, id, &on(row), asks);
    }
    let room = glass
        .with_min_x(glass.left() + NAMES)
        .with_min_y(glass.top() + RULER);
    let place = Place {
        tab,
        glass: room.shrink(INSET),
        kind: track.kind(tab),
        snap: match tab {
            Tab::Lane(_) => tools::grid(track, state.grid).0,
            Tab::Lfo(_) => PART,
        },
    };
    state.place = Some(place);
    let points = track.points(tab);
    grid(ui, (glass, room), track, place, cx);
    curve(ui, room, (track, &points), place, state, &look, asks);
    tools::line(ui, lines, (track, &points), place, state, &on(lines), asks);
    tools::tools(ui, foot, (track, &points), place, state, &on(foot), asks);
}

/// A line of words in the middle of `glass`, `down` from it.
fn says(ui: &Ui, glass: Rect, text: Text, down: f32, cx: &Cx) {
    let at = glass.center() + vec2(0.0, down);
    let font = FontId::new(cx.tokens.styles.ui_13.size, FontFamily::Proportional);
    let ink = colour(cx.tokens.colours.screen_ink);
    let painter = ui.painter();
    let rect = painter.text(at, Align2::CENTER_CENTER, text.name(), font, ink);
    let r = ui.interact(rect, Id::unique(("automation says", text)), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, text.name()));
}

/// What the curves are over, a tab a curve, then the keys that add a lane
/// and an LFO. Where the tabs find no room, two keys turn to the curves
/// before and after.
fn tabs(ui: &Ui, bar: Rect, track: &Track, state: &mut State, look: &Look, asks: &mut Asks) {
    tools::over(
        ui,
        black::inset(bar.with_max_x(bar.left() + OVER)),
        track,
        state,
        look,
        asks,
    );
    let mut room = bar
        .with_min_x(bar.left() + OVER)
        .with_max_x(bar.right() - 2.0 * ADD);
    let all = track.tabs();
    let now = (all.iter()).position(|tab| state.tab == Some(*tab));
    let now = now.unwrap_or(0);
    let mut lined = Vec::new();
    let mut shown = all.len().max(1);
    if shown as f32 * NARROW > room.width() {
        let turns = [
            (Text::CurveBefore, "‹", now.checked_sub(1)),
            (Text::CurveAfter, "›", Some(now + 1)),
        ];
        for (i, (text, face, to)) in turns.into_iter().enumerate() {
            let left = bar.left() + OVER + i as f32 * TURN;
            let rect = Rect::from_x_y_ranges(left..=left + TURN, bar.y_range());
            let to = to.and_then(|i| all.get(i));
            let at = (rect, Id::unique(("automation turn", i)));
            lined.push(rect);
            if black::key(ui, at, (text, face), to.is_some(), look).clicked() {
                state.show_tab(to.copied());
            }
        }
        room = room.with_min_x(room.left() + 2.0 * TURN);
        shown = ((room.width() / NARROW) as usize).max(1);
    }
    let wide = (room.width() / shown as f32).min(TAB);
    let first = now / shown * shown;
    for (i, tab) in all.iter().copied().skip(first).take(shown).enumerate() {
        let left = room.left() + i as f32 * wide;
        let rect = Rect::from_x_y_ranges(left..=left + wide, bar.y_range());
        let (text, face) = match tab {
            Tab::Lane(_) => {
                let name = track.target(tab).map(|p| Track::control_name(&p));
                (Text::LaneOf, name.unwrap_or("--").to_uppercase())
            }
            Tab::Lfo(_) => {
                let n = first + i + 1 - track.lanes.len();
                (Text::LfoOf, format!("LFO {n}"))
            }
        };
        let on = state.tab == Some(tab);
        let at = (rect, Id::unique(("automation tab", tab)));
        lined.push(rect);
        let r = black::switch(ui, at, (text, &face), (true, on), look);
        let label = text.with(track.said(tab));
        r.widget_info(|| WidgetInfo::selected(egui::Role::Tab, true, on, &label));
        if r.clicked() {
            state.show_tab(Some(tab));
        }
    }
    let adds = [
        (Text::AddLane, "+ LANE", track.add_lane(state.touched)),
        (Text::AddLfo, "+ LFO", track.add_lfo()),
    ];
    for (i, (text, face, add)) in adds.into_iter().enumerate() {
        let right = bar.right() - (1 - i) as f32 * ADD;
        let rect = Rect::from_x_y_ranges(right - ADD..=right, bar.y_range());
        let at = (rect, Id::unique(("automation add", i)));
        lined.push(rect);
        let r = black::key(ui, at, (text, face), add.is_some(), look);
        if let Some((tab, command)) = add.filter(|_| r.clicked()) {
            asks.actions.push(Action::Edit(command));
            state.show_tab(Some(tab));
        }
    }
    black::parted(ui.painter(), &lined, look.tokens);
}

/// The glass: a line a step and a beat or a quarter of the wave, the
/// values at the side, and the playhead.
fn grid(ui: &Ui, (glass, room): (Rect, Rect), track: &Track, place: Place, cx: &Cx) {
    let c = &cx.tokens.colours;
    let painter = ui.painter();
    painter.rect_filled(glass, GLASS, colour(c.screen));
    let ink = |share: f32| colour(c.screen_ink).gamma_multiply(share);
    let amber = colour(c.led);
    let font = FontId::new(CAPTION, FontFamily::Monospace);
    let ruler = glass.top() + RULER / 2.0;
    let upright = |at: f64, name: Option<String>| {
        let x = place.spot(at, 0.0).x;
        let line = match name {
            Some(_) => amber.gamma_multiply(BEAT_LINE),
            None => ink(STEP_LINE),
        };
        painter.vline(x, room.y_range(), Stroke::new(1.0, line));
        if let Some(name) = name {
            painter.text(
                pos2(x, ruler),
                Align2::CENTER_CENTER,
                name,
                font.clone(),
                amber,
            );
        }
    };
    match place.tab {
        Tab::Lane(_) => {
            let wide = place.glass.width() / place.kind.end as f32;
            if let Some(step) = cx.engine.and_then(|s| track.playing(place.tab, s)) {
                let left = place.spot(step, 0.0).x;
                let head = Rect::from_x_y_ranges(left..=left + wide, room.y_range());
                let light = amber.gamma_multiply(HEAD);
                painter.rect_filled(head, 0.0, light);
            }
            // Beats too near each other to be named keep every other's, or
            // every fourth's.
            let mut last = f32::NEG_INFINITY;
            let pages = track.pages();
            let bars = 1 + (BARS_APART / (wide * pages.bar() as f32)) as usize;
            for step in 0..place.kind.end.ceil() as usize {
                let x = place.spot(step as f64, 0.0).x;
                let beat = pages.beat(step);
                let first = beat.is_some_and(|(bar, beat)| beat == 1 && (bar - 1) % bars == 0);
                let apart = if beat.is_some() {
                    STEPS_APART / 4.0
                } else {
                    STEPS_APART
                };
                if !first && wide < apart {
                    continue;
                }
                let named = beat.filter(|_| x - last >= 3.5 * CAPTION);
                if named.is_some() {
                    last = x;
                }
                upright(
                    step as f64,
                    named.map(|(bar, beat)| format!("{bar}.{beat}")),
                );
            }
        }
        Tab::Lfo(_) => {
            for (i, name) in ["0", "1/4", "1/2", "3/4", "1"].into_iter().enumerate() {
                upright(i as f64 / 4.0, Some(name.to_owned()));
            }
        }
    }
    let param = track.target(place.tab);
    for (i, value) in [1.0, (1.0 + place.kind.low) / 2.0, place.kind.low]
        .into_iter()
        .enumerate()
    {
        let y = place.spot(0.0, value).y;
        painter.hline(
            room.x_range(),
            y.round() + 0.5,
            Stroke::new(1.0, ink(LEVEL_LINE)),
        );
        let name = match (place.tab, param) {
            (Tab::Lane(_), Some(p)) => {
                p.reads(f64::from(p.descriptor.from_normalized(value as f32)))
            }
            _ => ["+", "0", "−"][i].to_owned(),
        };
        let at = pos2(room.left() - 2.0, y);
        painter.text(at, Align2::RIGHT_CENTER, name, font.clone(), ink(0.8));
    }
}

/// The curve, its points and its lines' dots; the glass's zone for fingers,
/// and each point a key of its own for the keyboard.
fn curve(
    ui: &Ui,
    room: Rect,
    (track, points): (&Track, &[Breakpoint]),
    place: Place,
    state: &mut State,
    look: &Look,
    asks: &mut Asks,
) {
    let c = &look.tokens.colours;
    asks.zones.push((zone().value(), room));
    let r = ui.interact(room, zone(), Sense::hover());
    let name = Text::AutomationCurve.name();
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Group, true, name));
    if points.is_empty() {
        return;
    }
    let painter = &ui.painter().with_clip_rect(room);
    let led = colour(look.led);
    // A lane fills down to its foot, a wave to its middle.
    let zero = place.spot(0.0, 0.0).y;
    let end = place.kind.end;
    // A wave's end is its start again; the line stops before it.
    let hair = end * 1e-6;
    let n = (place.glass.width() / FINENESS) as usize;
    let mut spots: Vec<f64> = (0..=n).map(|i| i as f64 / n as f64 * end).collect();
    // A steep edge falls where its points stand, not between two spots.
    let edges = points.iter().map(|p| p.at).filter(|at| *at < end);
    spots.extend(edges.flat_map(|at| [at, (at - hair).max(0.0)]));
    confu_json::few::sort_by(&mut spots, f64::total_cmp);
    let line = Line::of(points, place.kind);
    let read = |at: f64| Some(place.spot(at, line.read(at.min(end - hair))?));
    let runs: Vec<_> = spots.iter().map(|&at| (at, read(at))).collect();
    // Where nothing is drawn the control goes its own way, faintly shown.
    let own = match place.tab {
        Tab::Lane(control) if points.iter().any(rests) => Some(track.beneath(control)),
        _ => None,
    };
    let faint = Stroke::new(1.5, led.gamma_multiply(BENEATH));
    // One mesh a run, so that no seam shows between its strips.
    for run in runs.chunk_by(|a, b| a.1.is_some() == b.1.is_some()) {
        let line: Vec<Pos2> = run.iter().filter_map(|r| r.1).collect();
        if line.is_empty() {
            if let Some(own) = &own {
                let way = run.iter().map(|&(at, _)| place.spot(at, own(at)));
                painter.line(way.collect(), faint);
            }
            continue;
        }
        let mut body = Mesh::default();
        for (i, p) in (0..).zip(&line) {
            body.colored_vertex(*p, led.gamma_multiply(FILL));
            body.colored_vertex(pos2(p.x, zero), led.gamma_multiply(FILL));
            if i > 0 {
                body.add_triangle(2 * i - 2, 2 * i - 1, 2 * i);
                body.add_triangle(2 * i - 1, 2 * i, 2 * i + 1);
            }
        }
        painter.add(body);
        painter.line(line, Stroke::new(LINE, led));
    }
    let focused = colour(c.focus);
    for (i, &p) in points.iter().enumerate().filter(|(_, p)| p.at < end) {
        if let Some(at) = place.bender(points, i) {
            painter.circle(at, BENDER, colour(c.screen), Stroke::new(1.5, led));
        }
        let at = place.at(p);
        let picked = state.picked == Some(i);
        let fill = match picked {
            true => colour(c.milk_50),
            false if rests(&p) => colour(c.screen),
            false => led,
        };
        // One that lets go is a ring.
        let rim = if rests(&p) { led } else { colour(c.screen) };
        painter.circle(at, DOT, fill, Stroke::new(1.5, rim));
        if picked {
            painter.circle_stroke(at, DOT + 3.0, Stroke::new(1.5, led));
        }
        if reach(ui, (i, at, picked), (track, points), place, state, asks) {
            let ring = Rect::from_center_size(at, vec2(4.0 * DOT, 4.0 * DOT));
            painter.rect_stroke(ring, GLASS, Stroke::new(2.0, focused), StrokeKind::Inside);
        }
    }
}

/// The point `i` for the keyboard: Enter picks it, the arrows move it,
/// Shift with them ten times as far. Returns whether it has the focus.
fn reach(
    ui: &Ui,
    (i, at, picked): (usize, Pos2, bool),
    (track, points): (&Track, &[Breakpoint]),
    place: Place,
    state: &mut State,
    asks: &mut Asks,
) -> bool {
    let rect = Rect::from_center_size(at, vec2(2.0 * DOT, 2.0 * DOT));
    let id = Id::unique(("automation point", i));
    let r = ui.interact(rect, id, Sense::focusable_noninteractive());
    let label = Text::AutomationPoint.with(i + 1);
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, picked, &label));
    let click = accesskit::Action::Click;
    ui.ctx()
        .accesskit_node_builder(id, |node| node.add_action(click));
    let mut presses = ui.input(|i| i.num_accesskit_action_requests(id, click));
    if r.has_focus() {
        presses += ui.input_mut(keys::presses);
        let filter = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
        let taken = |up: Key, down: Key| {
            ui.input_mut(|i| {
                let mut by = |m| keys::take(i, m, up) as i32 - keys::take(i, m, down) as i32;
                f64::from(by(Modifiers::SHIFT) * 10 + by(Modifiers::NONE))
            })
        };
        let up = taken(Key::ArrowUp, Key::ArrowDown);
        let on = taken(Key::ArrowRight, Key::ArrowLeft);
        if up != 0.0 || on != 0.0 {
            let mut points = points.to_vec();
            let mut to = points[i];
            to.at += on * place.snap;
            to.value = (to.value + up * FINE).clamp(place.kind.low, 1.0);
            moved(&mut points, i, to, &place);
            state.picked = Some(i);
            let command = track.set(place.tab, points);
            asks.actions.push(Action::Edit(command));
        }
    }
    if presses > 0 {
        state.picked = (!picked).then_some(i);
    }
    r.has_focus()
}
