//! What the automation view draws: a tab a curve and the keys that add
//! one, the glass with the curve on its grid, and the dials and waves under
//! it.

use confu_sdk::Curve;
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::accesskit;
use egui::epaint::{CornerRadius, Mesh, StrokeKind};
use egui::{
    Align2, EventFilter, FontFamily, FontId, Key, Modifiers, Painter, Sense, Stroke, WidgetInfo,
};

use super::*;
use crate::bar::{self, Lamp, Look};
use crate::chassis::SPACE;
use crate::dial::{self, Dial};
use crate::keys;
use crate::seq::light;

const WELL: CornerRadius = CornerRadius::same(8);
const GLASS: CornerRadius = CornerRadius::same(4);
/// The heights of the bar of tabs and of a row of dials, and the ruler's.
const BAR: f32 = 48.0;
const ROW: f32 = 56.0;
const RULER: f32 = 18.0;
/// The widths of the values' names, of a tab at the most, of the keys that
/// add a curve, and of the dial that says what it moves.
const NAMES: f32 = 60.0;
const TAB: f32 = 112.0;
const ADD: f32 = 72.0;
const AIM: f32 = 128.0;
/// The curve keeps this far from the glass's edges.
const INSET: f32 = 12.0;
/// How much of the ink the grid's lines take: a step, a beat and a level.
const STEP_LINE: f32 = 0.07;
const BEAT_LINE: f32 = 0.3;
const LEVEL_LINE: f32 = 0.12;
const HEAD: f32 = 0.16;
/// The curve's line, what fills it, and its points.
const LINE: f32 = 2.0;
const FILL: f32 = 0.12;
const DOT: f32 = 6.0;
const BENDER: f32 = 4.0;
/// Points of the window between two of the curve's.
const FINENESS: f32 = 3.0;
const CAPTION: f32 = 10.0;
/// Points of drag that turn a dial of many places by one, and of a few.
const MANY: f32 = 2.0;
const FEW: f32 = 14.0;

/// The lengths of a wave the rate dial offers, in steps.
const RATES: [(f64, &str); 7] = [
    (1.0, "1/16"),
    (2.0, "1/8"),
    (4.0, "1/4"),
    (8.0, "1/2"),
    (16.0, "1 BAR"),
    (32.0, "2 BAR"),
    (64.0, "4 BAR"),
];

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
    let glass = inner.with_min_y(bar.bottom() + SPACE);
    ui.painter().rect_filled(bar, WELL, colour(c.key_bar));
    let Some(track) = track else {
        ui.painter().rect_filled(glass, GLASS, colour(c.screen));
        says(ui, glass, Text::AutomationNeedsTrack, 0.0, cx);
        return;
    };
    let look = Look {
        tokens,
        led: light(track.focus.track, c)[1],
    };
    tabs(ui, bar, track, state, &look, asks);
    let Some(tab) = state.tab else {
        ui.painter().rect_filled(glass, GLASS, colour(c.screen));
        says(ui, glass, Text::AutomationHint, -10.0, cx);
        says(ui, glass, Text::AutomationHintMore, 10.0, cx);
        return;
    };
    let foot = glass.with_min_y(glass.bottom() - ROW);
    let mut glass = glass.with_max_y(foot.top() - SPACE);
    if let Tab::Lfo(id) = tab {
        let row = glass.with_min_y(glass.bottom() - ROW);
        glass = glass.with_max_y(row.top() - SPACE);
        clock(ui, row, track, id, &look, asks);
    }
    let room = glass
        .with_min_x(glass.left() + NAMES)
        .with_min_y(glass.top() + RULER);
    let (end, low, snap) = match tab {
        Tab::Lane(_) => (track.focus.length() as f64, 0.0, STEP),
        Tab::Lfo(_) => (1.0, -1.0, PART),
    };
    let place = Place {
        tab,
        glass: room.shrink(INSET),
        end,
        low,
        snap,
    };
    state.place = Some(place);
    grid(ui, (glass, room), track, place, cx);
    curve(ui, room, track, place, state, &look, asks);
    tools(ui, foot, track, place, state, &look, asks);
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

/// A tab a curve, then the keys that add a lane and an LFO.
fn tabs(ui: &Ui, bar: Rect, track: &Track, state: &mut State, look: &Look, asks: &mut Asks) {
    let all = track.tabs();
    let room = bar.width() - 2.0 * (ADD + SPACE);
    let wide = (room / all.len().max(1) as f32 - SPACE).min(TAB);
    for (i, tab) in all.iter().copied().enumerate() {
        let left = bar.left() + i as f32 * (wide + SPACE);
        let rect = Rect::from_x_y_ranges(left..=left + wide, bar.y_range());
        let name = track.target(tab).map_or("--", |p| p.descriptor.name);
        let (text, face) = match tab {
            Tab::Lane(_) => (Text::LaneOf, name.to_uppercase()),
            Tab::Lfo(_) => (Text::LfoOf, format!("LFO {}", i + 1 - track.lanes.len())),
        };
        let on = state.tab == Some(tab);
        let lamp = Some(Lamp {
            lit: on,
            latched: on,
        });
        let at = (rect, Id::unique(("automation tab", tab)));
        let r = bar::lamp_key(ui, at, (text, &face), true, lamp, look);
        let label = text.with(name);
        r.widget_info(|| WidgetInfo::selected(egui::Role::Tab, true, on, &label));
        if r.clicked() {
            state.show_tab(Some(tab));
        }
    }
    let adds = [
        (Text::AddLane, "+ LANE", track.add_lane()),
        (Text::AddLfo, "+ LFO", track.add_lfo()),
    ];
    for (i, (text, face, add)) in adds.into_iter().enumerate() {
        let right = bar.right() - (1 - i) as f32 * (ADD + SPACE);
        let rect = Rect::from_x_y_ranges(right - ADD..=right, bar.y_range());
        let at = (rect, Id::unique(("automation add", i)));
        let r = bar::key(ui, at, (text, face), add.is_some(), look);
        if let Some((tab, command)) = add.filter(|_| r.clicked()) {
            asks.actions.push(Action::Edit(command));
            state.show_tab(Some(tab));
        }
    }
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
            let wide = place.glass.width() / place.end as f32;
            if let Some(step) = cx.playing() {
                let left = place.spot(step as f64, 0.0).x;
                let head = Rect::from_x_y_ranges(left..=left + wide, room.y_range());
                let light = amber.gamma_multiply(HEAD);
                painter.rect_filled(head, 0.0, light);
            }
            // Beats too near each other to be named keep every other's, or
            // every fourth's.
            let mut last = f32::NEG_INFINITY;
            for step in 0..track.focus.length() {
                let x = place.spot(step as f64, 0.0).x;
                let beat = track.focus.pages.beat(step);
                let named = beat.filter(|_| x - last >= 3.5 * CAPTION);
                if named.is_some() {
                    last = x;
                }
                if beat.is_some() || wide >= 6.0 {
                    let name = named.map(|(bar, beat)| format!("{bar}.{beat}"));
                    upright(step as f64, name);
                }
            }
        }
        Tab::Lfo(_) => {
            for (i, name) in ["0", "1/4", "1/2", "3/4", "1"].into_iter().enumerate() {
                upright(i as f64 / 4.0, Some(name.to_owned()));
            }
        }
    }
    let param = track.target(place.tab);
    for (i, value) in [1.0, (1.0 + place.low) / 2.0, place.low]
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
    track: &Track,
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
    let points = track.points(place.tab);
    if points.is_empty() {
        return;
    }
    let painter = &ui.painter().with_clip_rect(room);
    let led = colour(look.led);
    // A lane fills down to its foot, a wave to its middle.
    let zero = place.spot(0.0, 0.0).y;
    let n = (place.glass.width() / FINENESS) as usize;
    let mut spots: Vec<f64> = (0..=n).map(|i| i as f64 / n as f64 * place.end).collect();
    // A steep edge falls where its points stand, not between two spots.
    spots.extend(points.iter().map(|p| p.at).filter(|at| *at < place.end));
    spots.sort_by(f64::total_cmp);
    let line: Vec<Pos2> = (spots.into_iter())
        .map(|at| {
            // A wave's end is its start again; the line stops before it.
            let read = at.min(place.end * (1.0 - 1e-6));
            place.spot(at, place.reads(points, read))
        })
        .collect();
    // One mesh, so that no seam shows between its strips.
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
    let focused = colour(c.focus);
    for (i, &p) in points.iter().enumerate().filter(|(_, p)| p.at < place.end) {
        if let Some(at) = place.bender(points, i) {
            painter.circle(at, BENDER, colour(c.screen), Stroke::new(1.5, led));
        }
        let at = place.at(p);
        let picked = state.picked == Some(i);
        let fill = if picked { colour(c.milk_50) } else { led };
        painter.circle(at, DOT, fill, Stroke::new(1.5, colour(c.screen)));
        if picked {
            painter.circle_stroke(at, DOT + 3.0, Stroke::new(1.5, led));
        }
        if reach(ui, (i, at, picked), track, place, state, asks) {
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
    track: &Track,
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
            let mut points = track.points(place.tab).to_vec();
            let mut to = points[i];
            to.at += on * place.snap;
            to.value = (to.value + up * FINE).clamp(place.low, 1.0);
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

/// The row under the glass: what the curve moves, the waves it can start
/// from, the picked point's dials, and the keys that take away.
fn tools(
    ui: &Ui,
    row: Rect,
    track: &Track,
    place: Place,
    state: &mut State,
    look: &Look,
    asks: &mut Asks,
) {
    let mut left = row.left();
    let mut next = |wide: f32| {
        let rect = Rect::from_x_y_ranges(left..=left + wide, row.y_range());
        left += wide + SPACE;
        rect
    };
    aim(ui, next(AIM), track, place.tab, look, asks);
    // The rest share what is left: five waves, three dials, two keys.
    let wide = (row.width() - AIM - 10.0 * SPACE) / 10.0;
    for wave in Wave::ALL {
        let text = match wave {
            Wave::Sine => Text::WaveSine,
            Wave::Triangle => Text::WaveTriangle,
            Wave::Saw => Text::WaveSaw,
            Wave::Square => Text::WaveSquare,
            Wave::Steps => Text::WaveSteps,
        };
        let points = match place.tab {
            Tab::Lane(_) => wave.lane(place.end),
            Tab::Lfo(_) => wave.shape(),
        };
        let rect = next(wide);
        let at = (rect, Id::unique(("automation wave", text)));
        let r = bar::key(ui, at, (text, ""), true, look);
        glyph(ui.painter(), rect, wave, look);
        if r.clicked() {
            state.picked = None;
            let command = track.set(place.tab, points);
            asks.actions.push(Action::Edit(command));
        }
    }
    let cells = [next(wide), next(wide), next(wide)];
    picked(ui, cells, track, place, state, look, asks);
    let (text, face) = match place.tab {
        Tab::Lane(_) => (Text::RemoveLane, "− LANE"),
        Tab::Lfo(_) => (Text::RemoveLfo, "− LFO"),
    };
    let removal = state.removal(track.session);
    let at = (next(wide), Id::unique("automation remove point"));
    let label = (Text::RemovePoint, "− POINT");
    let r = bar::key(ui, at, label, removal.is_some(), look);
    if let Some(command) = removal.filter(|_| r.clicked()) {
        state.picked = None;
        asks.actions.push(Action::Edit(command));
    }
    let at = (next(wide), Id::unique("automation remove"));
    if bar::key(ui, at, (text, face), true, look).clicked() {
        let command = track.remove(place.tab);
        asks.actions.push(Action::Edit(command));
    }
}

/// A wave's picture on its key.
fn glyph(painter: &Painter, key: Rect, wave: Wave, look: &Look) {
    let room = Rect::from_center_size(key.center(), vec2(26.0, 14.0));
    let place = Place {
        tab: Tab::Lfo(0),
        glass: room,
        end: 1.0,
        low: -1.0,
        snap: PART,
    };
    let shape = wave.shape();
    let line = (0..=52).map(|i| {
        let at = f64::from(i) / 52.0;
        place.spot(at, place.reads(&shape, at.min(0.9999)))
    });
    let ink = colour(look.tokens.colours.dark_key_ink);
    painter.line(line.collect(), Stroke::new(1.5, ink));
}

/// The dial that says what the curve moves.
fn aim(ui: &Ui, rect: Rect, track: &Track, tab: Tab, look: &Look, asks: &mut Asks) {
    let all = track.targets(Some(tab));
    let now = track.target(tab);
    let at = now.and_then(|p| all.iter().position(|id| *id == p.descriptor.id));
    let at = at.unwrap_or(0) as i32;
    let project = track.session.project();
    let name = |i: i32| {
        let id = all.get(i as usize).copied().unwrap_or_default();
        let param = Param::of(project, track.focus.track.target, id);
        // One it cannot turn back to shows as it is.
        let param = if i == at { now.or(param) } else { param };
        param.map_or("--", |p| p.descriptor.name)
    };
    let dial = Dial {
        name: Text::CurveTarget,
        caption: Text::TargetBox,
        value: (!all.is_empty()).then_some(at),
        range: 0..=all.len().saturating_sub(1) as i32,
        unit: FEW,
        stride: 4,
        shown: &|i| (name(i).to_uppercase(), name(i).to_owned()),
        dim: false,
    };
    let turn = |to: i32| {
        let id = all.get(to as usize).filter(|_| to != at)?;
        Some(track.aim(tab, id))
    };
    let at = (rect, Id::unique("automation target"));
    dial::show(ui, at, &dial, &turn, look, asks);
}

/// The edit a dial's place makes.
type Turn<'a> = &'a dyn Fn(i32) -> Option<Command>;

/// The picked point's value, place and bend.
fn picked(
    ui: &Ui,
    cells: [Rect; 3],
    track: &Track,
    place: Place,
    state: &State,
    look: &Look,
    asks: &mut Asks,
) {
    let points = track.points(place.tab);
    let on = state.picked.filter(|&i| i < points.len());
    let p = on.map(|i| points[i]);
    let whole = |v: f64| v.round() as i32;
    let param = track.target(place.tab).filter(|_| place.low == 0.0);
    let value = |v: i32| {
        let v = f64::from(v) * FINE;
        let percent = format!("{:.0}%", v * 100.0);
        let said = param.map(|p| p.reads(f64::from(p.descriptor.from_normalized(v as f32))));
        (percent.clone(), said.unwrap_or(percent))
    };
    let step = |v: i32| {
        let at = f64::from(v) * place.snap;
        let text = match place.tab {
            Tab::Lane(_) => format!("{}", at + 1.0),
            Tab::Lfo(_) => format!("{:.0}%", at * 100.0),
        };
        (text.clone(), text)
    };
    let bend = |v: i32| (format!("{v}%"), format!("{v}%"));
    let edit = |change: &dyn Fn(&mut Breakpoint)| {
        let i = on?;
        let mut points = points.to_vec();
        let mut to = points[i];
        change(&mut to);
        points[i].tension = to.tension;
        moved(&mut points, i, to, &place);
        Some(track.set(place.tab, points))
    };
    let dials: [(Dial, Turn); 3] = [
        (
            Dial {
                name: Text::PointValue,
                caption: Text::ValueBox,
                value: p.map(|p| whole(p.value / FINE)),
                range: whole(place.low / FINE)..=100,
                unit: MANY,
                stride: 10,
                shown: &value,
                dim: false,
            },
            &|v| edit(&|p| p.value = f64::from(v) * FINE),
        ),
        (
            Dial {
                name: Text::PointPlace,
                caption: Text::PlaceBox,
                value: p.map(|p| whole(p.at / place.snap)),
                range: 0..=whole(place.end / place.snap) - 1,
                unit: 2.0 * MANY,
                stride: 4,
                shown: &step,
                dim: false,
            },
            &|v| edit(&|p| p.at = f64::from(v) * place.snap),
        ),
        (
            Dial {
                name: Text::PointBend,
                caption: Text::BendBox,
                value: p.map(|p| whole(p.tension / FINE)),
                range: -100..=100,
                unit: MANY,
                stride: 10,
                shown: &bend,
                dim: false,
            },
            &|v| edit(&|p| p.tension = f64::from(v) * FINE),
        ),
    ];
    for (rect, (dial, turn)) in cells.into_iter().zip(&dials) {
        let at = (rect, Id::unique(("automation dial", dial.name)));
        dial::show(ui, at, dial, *turn, look, asks);
    }
}

/// The LFO's own dials: its clock, rate and depth, where it starts and
/// what starts it again, and how it comes in.
fn clock(ui: &Ui, row: Rect, track: &Track, lfo: BlockId, look: &Look, asks: &mut Asks) {
    let project = track.session.project();
    let param = |id: &str| Param::of(project, lfo, id);
    let synced = param("sync").is_none_or(|p| p.value(project) >= 0.5);
    let rate = if synced { "rate" } else { "hz" };
    let cells = [
        (Text::LfoSync, Text::SyncBox, "sync"),
        (Text::LfoRate, Text::RateBox, rate),
        (Text::LfoDepth, Text::DepthBox, ""),
        (Text::LfoPhase, Text::PhaseBox, "phase"),
        (Text::LfoRestart, Text::RestartBox, "restart"),
        (Text::LfoFade, Text::FadeBox, "fade"),
        (Text::LfoSlew, Text::SlewBox, "slew"),
    ];
    let n = cells.len() as f32;
    let wide = (row.width() - (n - 1.0) * SPACE) / n;
    for (i, (name, caption, id)) in cells.into_iter().enumerate() {
        let left = row.left() + i as f32 * (wide + SPACE);
        let rect = Rect::from_x_y_ranges(left..=left + wide, row.y_range());
        let at = (rect, Id::unique(("automation lfo", name)));
        let Some(param) = param(id) else {
            depth(ui, at, track, lfo, look, asks);
            continue;
        };
        let scale = Scale::of(&param);
        let dial = Dial {
            name,
            caption,
            value: Some(scale.place(&param, param.value(project))),
            range: 0..=scale.last(),
            unit: if scale.last() < 20 { FEW } else { MANY },
            stride: 10,
            shown: &|v| {
                let read = scale.reads(&param, v);
                (read.to_uppercase(), read)
            },
            dim: false,
        };
        let turn = |v: i32| Some(param.set(scale.value(&param, v)));
        dial::show(ui, at, &dial, &turn, look, asks);
    }
}

fn depth(ui: &Ui, at: (Rect, Id), track: &Track, lfo: BlockId, look: &Look, asks: &mut Asks) {
    let route = track.route(lfo);
    let percent = |v: i32| (format!("{v}%"), format!("{v}%"));
    let dial = Dial {
        name: Text::LfoDepth,
        caption: Text::DepthBox,
        value: route.map(|r| (r.amount / FINE).round() as i32),
        range: -100..=100,
        unit: MANY,
        stride: 10,
        shown: &percent,
        dim: false,
    };
    let turn = |v: i32| {
        let route = route?;
        Some(Command::SetRoute {
            from: lfo,
            output: route.output,
            to: route.to,
            param: route.param.clone(),
            amount: Some(f64::from(v) * FINE),
        })
    };
    dial::show(ui, at, &dial, &turn, look, asks);
}

/// The places a dial of an LFO's param has.
#[derive(Clone, Copy)]
enum Scale {
    /// One a choice.
    Choices(i32),
    /// The [`RATES`].
    Rates,
    /// One a whole number up to this.
    Whole(i32),
    /// A hundredth of its travel each.
    Travel,
}

impl Scale {
    fn of(param: &Param) -> Self {
        let d = param.descriptor;
        match d.curve {
            Curve::Stepped(n) => Self::Choices(n as i32 - 1),
            _ if d.id == "rate" => Self::Rates,
            _ if d.id == "fade" => Self::Whole(d.max as i32),
            _ => Self::Travel,
        }
    }

    fn last(self) -> i32 {
        match self {
            Self::Choices(last) | Self::Whole(last) => last,
            Self::Rates => RATES.len() as i32 - 1,
            Self::Travel => 100,
        }
    }

    /// The place nearest `value`.
    fn place(self, param: &Param, value: f64) -> i32 {
        match self {
            Self::Choices(_) | Self::Whole(_) => {
                (value - f64::from(param.descriptor.min)).round() as i32
            }
            Self::Rates => {
                let off = |r: &(f64, &str)| (r.0.max(value) / r.0.min(value)).abs();
                let near =
                    (0..RATES.len()).min_by(|&a, &b| off(&RATES[a]).total_cmp(&off(&RATES[b])));
                near.unwrap_or(0) as i32
            }
            Self::Travel => (param.descriptor.to_normalized(value as f32) * 100.0).round() as i32,
        }
    }

    fn value(self, param: &Param, place: i32) -> f64 {
        match self {
            Self::Choices(_) | Self::Whole(_) => f64::from(param.descriptor.min) + f64::from(place),
            Self::Rates => RATES[(place.max(0) as usize).min(RATES.len() - 1)].0,
            Self::Travel => f64::from(param.descriptor.from_normalized(place as f32 / 100.0)),
        }
    }

    fn reads(self, param: &Param, place: i32) -> String {
        match self {
            Self::Rates => RATES[(place.max(0) as usize).min(RATES.len() - 1)]
                .1
                .to_owned(),
            _ => param.reads(self.value(param, place)),
        }
    }
}
