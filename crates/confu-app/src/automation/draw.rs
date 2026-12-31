//! What the page draws: its parts, and the glass with the picked curve on
//! the piano roll's rows, its points and their rings.

use confu_song::Pages;
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit;
use egui::epaint::{CornerRadius, StrokeKind};
use egui::{
    Align2, Color32, EventFilter, FontFamily, FontId, Key, Modifiers, Painter, Response, Sense,
    Shape, Stroke, WidgetInfo,
};

use super::curve::Style;
use super::line::rests;
use super::*;
use crate::bar::Look;
use crate::black::page as shared;
use crate::chassis::SPACE;
use crate::curved::{Curved, Curves};
use crate::seq::light;
use crate::{black, control, hues, keys, pads};
use confu_sdk::curve::HOLD;

const WELL: CornerRadius = CornerRadius::same(8);
const GLASS: CornerRadius = CornerRadius::same(3);
/// The ribbon's width on the design's device, which every length here is of.
const WIDE: f32 = 916.1;
/// Between the glass and the column, and between it and the lanes.
const GAP: f32 = 3.4;
const OVER_LANES: f32 = 2.6;
/// The height of the LFO's dials.
const DIALS: f32 = 55.6;
/// What the glass keeps free at its sides.
pub(super) const INNER: f32 = 10.5;
/// The ruler: its height, its numbers, how far they stand from their line,
/// its dots, and the least two numbers are apart.
pub(super) const RULER: f32 = 24.9;
const NUMBER: f32 = 12.4;
const NUMBER_IN: f32 = 4.6;
const RULER_DOT: f32 = 1.45;
const RULER_DOT_INK: f32 = 0.6;
const APART: f32 = 60.0;
/// A section's block on the ruler: its height, from the top, between two,
/// its corners, its name, and the least width that has one.
const BLOCK: (f32, f32, f32) = (17.0, 4.0, 2.0);
const BLOCK_CORNERS: CornerRadius = CornerRadius {
    nw: 2,
    ne: 2,
    sw: 2,
    se: 6,
};
const BLOCK_NAME: f32 = 11.1;
const BLOCK_NAMED: f32 = 29.0;
/// The rows, and how much of the track's light every other one takes, and
/// the one where the control itself stands.
const ROWS: usize = 11;
const ROW: f32 = 0.085;
const OWN_ROW: f32 = 0.24;
const ROW_LINE: u8 = 0x0d;
/// The lines of a bar and of a beat, and the least two of them are apart.
const BAR_LINE: f32 = 0.53;
const BEAT_LINE: u8 = 0x17;
const BEATS_APART: f32 = 8.0;
const BARS_APART: f32 = 5.0;
/// The curve, its points, and its rings.
const LINE: f32 = 4.6;
const FILL: f32 = 0.36;
const FILL_WAITS: f32 = 0.16;
const DOT: f32 = 8.2;
const HELD: f32 = 13.9;
const HOLLOW: f32 = 0.45;
const PICKED: f32 = 11.1;
const RING: (f32, f32) = (4.6, 2.3);
/// The tag with a value: its height, its type, how far over its point.
const TAG: (f32, f32, f32) = (30.0, 17.0, 32.0);
const TAG_CORNERS: CornerRadius = CornerRadius {
    nw: 3,
    ne: 3,
    sw: 3,
    se: 10,
};
const TAG_IN: f32 = 9.0;
/// The dotted line where the control stands, and what is said there.
const DOTTED: (f32, f32) = (2.0, 7.9);
const DOTTED_LINE: f32 = 2.0;
const SAYS: f32 = 19.6;
/// The step that plays, and the line on it.
const HEAD: f32 = 0.2;
const HEAD_LINE: f32 = 2.0;

/// Points to one of the design's.
pub(super) fn unit(ribbon: Rect) -> f32 {
    ribbon.width() / WIDE
}

/// The page's parts in the middle.
pub(super) struct Layout {
    pub(super) ribbon: Rect,
    pub(super) glass: Rect,
    /// The lanes, or the LFO's dials.
    under: Option<Rect>,
    pub(super) tray: Rect,
}

impl Layout {
    fn of(middle: Rect, under: f32) -> Self {
        let ribbon = pads::Grid::of(middle).bar;
        let u = unit(ribbon);
        let room = middle.shrink(SPACE).with_min_y(ribbon.bottom() + SPACE);
        let tray = shared::part(ribbon, ribbon::ENDS[1]);
        let tray = Rect::from_x_y_ranges(tray.x_range(), room.y_range());
        let glass = room.with_max_x(tray.left() - GAP * u);
        let foot = glass.bottom() - under * u;
        Self {
            ribbon,
            glass: glass.with_max_y(if under > 0.0 {
                foot - OVER_LANES * u
            } else {
                foot
            }),
            under: (under > 0.0).then(|| glass.with_min_y(foot)),
            tray,
        }
    }
}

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
    let tabs = track.map_or(Vec::new(), Track::tabs);
    let under = match state.tab {
        Some(Tab::Lfo(_)) => DIALS,
        _ if tabs.len() > 1 => lanes::LANE * tabs.len().min(lanes::MOST) as f32,
        _ => 0.0,
    };
    let parts = Layout::of(middle, under);
    black::ribbon(ui.painter(), parts.ribbon, tokens);
    let Some((track, tab)) = track.zip(state.tab) else {
        ui.painter()
            .rect_filled(parts.glass, GLASS, colour(c.screen));
        says(ui, parts.glass, Text::AutomationNeedsTrack.name(), cx);
        return;
    };
    let look = Look {
        tokens,
        led: light(track.focus.track, tokens)[1],
        ribbon: parts.ribbon,
    };
    ribbon::show(ui, (cx, track), &tabs, state, &look, asks);
    if state.sheet.is_some() {
        let room = parts
            .under
            .map_or(parts.glass, |under| parts.glass.union(under));
        sheet::show(ui, room, (cx, track), tab, state, asks);
    } else {
        glass(ui, parts.glass, (cx, track), tab, state, &look, asks);
        if let Some(under) = parts.under {
            match tab {
                Tab::Lfo(id) => dials::show(ui, under, track, id, &look, asks),
                Tab::Lane(..) => lanes::show(ui, under, (track, &tabs), state, &look, &asks.curves),
            }
        }
    }
    column::show(ui, parts.tray, (cx, track), tab, state, asks);
}

/// Whether the curve `tab` waits while the hand has its control.
pub(super) fn waits(track: &Track, tab: Tab, curves: &Curves) -> bool {
    let target = track.target(tab).filter(|_| matches!(tab, Tab::Lane(..)));
    target.is_some_and(|p| curves.on(&control::Target::Param(p)) == Some(Curved::Waits))
}

/// A line of words in the middle of `glass`.
fn says(ui: &Ui, glass: Rect, text: &str, cx: &Cx) {
    let u = glass.width() / WIDE;
    let ink = colour(cx.tokens.colours.screen_ink);
    let sentence = format!("{text}.");
    let job = crate::bar::word(&sentence, FontFamily::Proportional, SAYS * u, 0.0, ink);
    let galley = ui.painter().layout_job(job);
    let rect = Align2::CENTER_CENTER.anchor_size(glass.center(), galley.size());
    ui.painter().galley(rect.min, galley, ink);
    let r = ui.interact(rect, Id::unique("automation says"), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, text));
}

/// Whether what lies under the glass's empty curve goes anywhere but where
/// the control stands.
fn moves(ways: &[impl Fn(f64) -> f64], place: &Place, stands: Option<f64>) -> bool {
    let away = |v: f64| stands.is_some_and(|s| (v - s).abs() > 1e-3);
    let spots = |s: &super::page::Stretch| {
        (0..16)
            .map(|i| f64::from(i) / 16.0 * s.kind.end)
            .collect::<Vec<_>>()
    };
    let mut each = ways.iter().zip(&place.stretches);
    each.any(|(way, s)| spots(s).into_iter().any(|at| away(way(at))))
}

/// The steps between the places a point falls on, and what the key says of
/// them: finest first.
pub(super) const GRIDS: [&str; 5] = ["FREE", "1/32", "1/16", "1/8", "1/4"];
pub(super) const SONG_GRIDS: [&str; 5] = ["FREE", "\u{bd} BAR", "1 BAR", "2 BARS", "4 BARS"];

fn snap(track: &Track, tab: Tab, grid: usize) -> f64 {
    let bar = track.pages(Over::Song).bar() as f64;
    let grid = grid.min(GRIDS.len() - 1);
    match tab {
        Tab::Lfo(_) => 1.0 / 64.0,
        Tab::Lane(_, Over::Pattern) => [1.0 / 16.0, 0.5, 1.0, 2.0, 4.0][grid],
        Tab::Lane(_, Over::Song) => [0.25, bar / 2.0, bar, 2.0 * bar, 4.0 * bar][grid],
    }
}

/// The picked curve on its rows: the glass, and the zone for fingers.
fn glass(
    ui: &Ui,
    glass: Rect,
    (cx, track): (&Cx, &Track),
    tab: Tab,
    state: &mut State,
    look: &Look<'_>,
    asks: &mut Asks,
) {
    let c = &look.tokens.colours;
    let u = unit(look.ribbon);
    let rows = glass.with_min_y(glass.top() + RULER * u);
    let row = rows.height() / ROWS as f32;
    let place = Place {
        tab,
        glass: rows.shrink2(vec2(INNER * u, row / 2.0)),
        stretches: track.stretches(tab),
        snap: snap(track, tab, state.grid),
        rows,
        u,
    };
    if place.stretches.is_empty() {
        return;
    }
    let target = track.target(tab);
    let project = cx.session.project();
    let stands = target
        .map(|p| p.travel(project))
        .filter(|_| !place.kind().cycle);
    let led = colour(look.led);
    let painter = &ui.painter().with_clip_rect(glass);
    painter.rect_filled(glass, GLASS, colour(c.screen));
    let own = stands.map(|v| ROWS - 1 - (v * (ROWS - 1) as f64).round() as usize);
    for i in 0..ROWS {
        let top = rows.top() + i as f32 * row;
        let rect = Rect::from_x_y_ranges(rows.x_range(), top..=top + row);
        let share = match own == Some(i) {
            true => OWN_ROW,
            false if i % 2 == 0 => ROW,
            false => 0.0,
        };
        painter.rect_filled(rect, 0.0, led.gamma_multiply(share));
        let line = Stroke::new(0.7, Color32::from_white_alpha(ROW_LINE));
        painter.hline(rows.x_range(), top, line);
    }
    let head = cx.engine.and_then(|s| track.playing(tab, s));
    if let Some(step) = head {
        let [from, to] = [step, step + 1.0].map(|at| place.spot(at, 0.0).x);
        let rect = Rect::from_x_y_ranges(from..=to, rows.y_range());
        painter.rect_filled(rect, 0.0, led.gamma_multiply(HEAD));
    }
    ruler(painter, glass, track, &place, (look.tokens, u));
    uprights(painter, glass, track, &place, look.tokens);

    let points = track.all(tab);
    asks.zones.push((zone().value(), glass));
    let waits = waits(track, tab, &asks.curves) || track.off(tab);
    let ink = if waits { colour(c.grey_400) } else { led };
    let middle = place.kind().cycle || target.is_some_and(|p| p.bipolar());
    let style = Style {
        ink,
        line: LINE * u,
        fill: if waits { FILL_WAITS } else { FILL },
        foot: if middle {
            place.glass.center().y
        } else {
            rows.bottom()
        },
    };
    let ways: Vec<_> = (place.stretches.iter())
        .map(|s| track.beneath(tab, s))
        .collect();
    let faint = Stroke::new(1.5 * u, led.gamma_multiply(0.45));
    let none = points.iter().all(Vec::is_empty);
    let under = |n: usize, at| ways[n](at);
    let song = matches!(tab, Tab::Lane(_, Over::Song));
    let own = (!none || song).then_some((faint, &under as curve::Way));
    curve::paint(painter, &place, &points, style, own);
    // The patterns' own curves may move it where the song has none.
    let moved = song && none && moves(&ways, &place, stands);
    if let Some(v) = stands.filter(|_| waits || none && !moved) {
        let ends = [0.0, place.kind().end].map(|at| place.spot(at, v));
        let line = Stroke::new(DOTTED_LINE * u, colour(c.screen_ink));
        painter.extend(Shape::dashed_line(&ends, line, DOTTED.0 * u, DOTTED.1 * u));
    }
    let name = target.map_or("--", |p| Track::control_name(&p));
    if none {
        let text = match moved {
            true => Text::DrawHere.name().to_owned(),
            false => Text::StandsStill.with(name),
        };
        // Clear of the line it stands on.
        let line = stands.map_or(rows.top(), |v| place.spot(0.0, v).y);
        let near = (line - glass.center().y).abs() < row;
        let up = if near { 1.5 * row } else { 0.0 };
        says(ui, glass.translate(vec2(0.0, -up)), &text, cx);
    }
    let r = ui.interact(glass, zone(), Sense::hover());
    let label = Text::AutomationCurve.name();
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Group, true, label));
    let count: usize = points.iter().map(Vec::len).sum();
    let round = match tab {
        Tab::Lfo(_) => Text::LfoRate,
        Tab::Lane(_, Over::Pattern) => Text::LengthPattern,
        Tab::Lane(_, Over::Song) => Text::LengthSong,
    };
    let said = format!("{}, {count} points, {}", track.said(tab), round.name());
    ui.ctx()
        .accesskit_node_builder(r.id, |node| node.set_value(said));

    let brush = Brush {
        painter,
        look,
        u,
        ink,
    };
    if let Some(at) = head {
        state.follows(at);
    }
    if let Some((_, path)) = state.writes() {
        let line = path.iter().map(|p| place.spot(p.at, p.value)).collect();
        painter.line(line, Stroke::new(LINE * u, colour(c.strip_lit)));
    }
    range::show(ui, painter, track, (&place, &points), state, look, asks);
    dots(ui, &brush, track, (&place, &points), state, asks);
    if let Some(step) = head {
        let x = place.spot(step, 0.0).x;
        let line = Stroke::new(HEAD_LINE * u, colour(c.milk_50));
        painter.vline(x, glass.y_range(), line);
    }
    tag(&brush, glass, track, (&place, &points), state);
    drop(ways);
    state.place = Some(place);
}

/// What the points are painted with.
struct Brush<'a> {
    painter: &'a Painter,
    look: &'a Look<'a>,
    u: f32,
    ink: Color32,
}

/// Where the bars begin on `place`, and its beats: every bar, or as many as
/// keep `apart`.
fn bars(pages: Pages, place: &Place, apart: f32) -> impl Iterator<Item = (f64, usize, usize)> {
    let end = place.kind().end;
    let step = place.glass.width() / end as f32;
    let every = (apart / (step * pages.bar() as f32)).ceil().max(1.0) as usize;
    (0..end.ceil() as usize).filter_map(move |at| {
        let (bar, beat) = pages.beat(at)?;
        ((bar - 1) % every == 0).then_some((at as f64, bar, beat))
    })
}

/// The lines of the bars, the beats, the sections or the quarters of a wave
/// over `rect`.
pub(super) fn uprights(
    painter: &Painter,
    rect: Rect,
    track: &Track,
    place: &Place,
    tokens: &Tokens,
) {
    let amber = Stroke::new(
        1.0,
        colour(tokens.colours.strip_lit).gamma_multiply(BAR_LINE),
    );
    let faint = Stroke::new(1.0, Color32::from_white_alpha(BEAT_LINE));
    let line = |at: f64, stroke| painter.vline(place.spot(at, 0.0).x, rect.y_range(), stroke);
    match place.tab {
        Tab::Lfo(_) => {
            line(0.0, amber);
            for quarter in 1..4 {
                line(f64::from(quarter) / 4.0, faint);
            }
        }
        Tab::Lane(_, Over::Song) => {
            for stretch in &place.stretches {
                line(stretch.from, amber);
            }
        }
        Tab::Lane(_, Over::Pattern) => {
            let pages = track.pages(Over::Pattern);
            let step = place.glass.width() / place.kind().end as f32;
            // A lane has no beats, and a glass none too near each other.
            let glass = rect.height() > 2.0 * lanes::LANE;
            let beat = (1..=pages.bar()).find(|&at| pages.beat(at).is_some());
            let beats = glass && step * beat.unwrap_or(1) as f32 >= BEATS_APART;
            for (at, _, beat) in bars(pages, place, BARS_APART) {
                if beat == 1 {
                    line(at, amber);
                } else if beats {
                    line(at, faint);
                }
            }
            // Over a single beat its steps have the lines.
            let end = place.kind().end as usize;
            if glass && beat.is_some_and(|beat| end <= beat) {
                for at in 1..end {
                    line(at as f64, faint);
                }
            }
        }
    }
}

/// The bar numbers and the beats' dots over the glass, or the sections.
fn ruler(
    painter: &Painter,
    glass: Rect,
    track: &Track,
    place: &Place,
    (tokens, u): (&Tokens, f32),
) {
    let c = &tokens.colours;
    let amber = colour(c.led);
    let y = glass.top() + RULER * u / 2.0;
    let font = FontId::new(NUMBER * u, FontFamily::Monospace);
    let number = |at: f64, name: String| {
        let at = pos2(place.spot(at, 0.0).x + NUMBER_IN * u, y);
        painter.text(at, Align2::LEFT_CENTER, name, font.clone(), amber);
    };
    let dot = |at: f64| {
        let at = pos2(place.spot(at, 0.0).x, y);
        painter.circle_filled(at, RULER_DOT * u, amber.gamma_multiply(RULER_DOT_INK));
    };
    match place.tab {
        Tab::Lfo(_) => {
            for (i, name) in ["0", "1/4", "1/2", "3/4"].into_iter().enumerate() {
                number(i as f64 / 4.0, name.to_owned());
            }
        }
        Tab::Lane(_, Over::Pattern) => {
            for (at, bar, beat) in bars(track.pages(Over::Pattern), place, APART * u) {
                if beat == 1 {
                    number(at, format!("{bar}.1"));
                } else {
                    dot(at);
                }
            }
        }
        Tab::Lane(_, Over::Song) => {
            let project = track.session.project();
            let rows = track.song().map_or(&[][..], |song| &song.rows);
            for (stretch, row) in place.stretches.iter().zip(rows) {
                let ends = [stretch.from, stretch.from + stretch.kind.end];
                let [left, right] = ends.map(|at| place.spot(at, 0.0).x);
                let top = glass.top() + BLOCK.1 * u;
                let right = (right - BLOCK.2 * u).max(left + 1.0);
                let rect = Rect::from_x_y_ranges(left..=right, top..=top + BLOCK.0 * u);
                let index = project.patterns().iter().position(|p| p.id == row.pattern);
                let hue = hues::pattern(index.unwrap_or(0), tokens);
                painter.rect_filled(rect, BLOCK_CORNERS, colour(hue));
                if rect.width() >= BLOCK_NAMED * u {
                    let name = index.map_or("", |i| &project.patterns()[i].name);
                    let at = pos2(rect.left() + NUMBER_IN * u, rect.center().y);
                    let font = FontId::new(BLOCK_NAME * u, FontFamily::Monospace);
                    let inside = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
                    inside.text(at, Align2::LEFT_CENTER, name, font, colour(c.pad_ink));
                }
            }
        }
    }
}

/// The points and the rings of the lines between them, each point a key of
/// its own for the keyboard.
fn dots(
    ui: &Ui,
    brush: &Brush<'_>,
    track: &Track,
    (place, points): (&Place, &Points),
    state: &mut State,
    asks: &mut Asks,
) {
    let c = &brush.look.tokens.colours;
    let (painter, u) = (brush.painter, brush.u);
    let screen = colour(c.screen);
    for spot in spots(points) {
        let (n, i) = spot;
        if let Some(at) = place.bender(n, &points[n], i) {
            painter.circle(at, RING.0 * u, screen, Stroke::new(RING.1 * u, brush.ink));
        }
    }
    let on = spots(points).filter(|&(n, i)| points[n][i].at < place.stretches[n].kind.end);
    for (k, spot) in on.enumerate() {
        let (n, i) = spot;
        let p = points[n][i];
        let at = place.at(n, p);
        let picked = state.picked == Some(spot);
        let (fill, r) = match picked {
            true => (colour(c.strip_lit), PICKED * u),
            false => (colour(c.milk_50), DOT * u),
        };
        if p.tension as f32 == HOLD {
            let side = HELD * u * r / (DOT * u);
            painter.rect_filled(Rect::from_center_size(at, Vec2::splat(side)), 0.0, fill);
        } else {
            painter.circle_filled(at, r, fill);
        }
        if rests(&p) {
            painter.circle_filled(at, r * HOLLOW, screen);
        }
        if reach(ui, (k, spot, at), track, (place, points), state, asks) {
            let ring = Rect::from_center_size(at, Vec2::splat(3.0 * PICKED * u));
            let line = Stroke::new(brush.look.tokens.sizes.stroke_bold, colour(c.focus));
            painter.rect_stroke(ring, GLASS, line, StrokeKind::Inside);
        }
    }
}

/// The value of the picked point, or of the place under the finger that
/// draws, on a tag over it.
fn tag(
    brush: &Brush<'_>,
    glass: Rect,
    track: &Track,
    (place, points): (&Place, &Points),
    state: &State,
) {
    let drawn = state.drags.last().and_then(|d| match &d.grab {
        Grab::Line(path, now) if path.len() > 1 => {
            let p = place.through(*now);
            Some((place.spot(p.at, p.value), p.value))
        }
        Grab::Hand(value, path) => {
            let at = path.last().map_or(0.0, |p| p.at);
            Some((place.spot(at, *value), *value))
        }
        _ => None,
    });
    let picked = state.picked.filter(|&spot| has(points, spot));
    let picked = picked.map(|(n, i)| (place.at(n, points[n][i]), points[n][i].value));
    let Some((at, value)) = drawn.or(picked) else {
        return;
    };
    let param = track.target(place.tab).filter(|_| !place.kind().cycle);
    let text = param.map_or_else(
        || format!("{:.0}%", value * 100.0),
        |p| p.reads(f64::from(p.descriptor.from_normalized(value as f32))),
    );
    let (tokens, u) = (brush.look.tokens, brush.u);
    let ink = colour(tokens.colours.pad_ink);
    let font = FontId::new(TAG.1 * u, FontFamily::Monospace);
    let galley = brush.painter.layout_no_wrap(text, font, ink);
    let size = vec2(galley.size().x + 2.0 * TAG_IN * u, TAG.0 * u);
    let over = at.y - TAG.2 * u;
    let under = over - size.y / 2.0 < glass.top();
    let y = if under { at.y + TAG.2 * u } else { over };
    let half = size.x / 2.0;
    let x = at.x.clamp(
        glass.left() + half,
        (glass.right() - half).max(glass.left() + half),
    );
    let rect = Rect::from_center_size(pos2(x, y), size);
    brush
        .painter
        .rect_filled(rect, TAG_CORNERS, colour(tokens.colours.strip_lit));
    let place = rect.center() - galley.size() / 2.0;
    brush.painter.galley(place, galley, ink);
}

/// How often the keyboard pressed `r`, and how far its arrows went up and to
/// the right: Shift with them ten times as far.
pub(super) fn pressed(ui: &Ui, r: &Response) -> (usize, f64, f64) {
    let click = accesskit::Action::Click;
    ui.ctx()
        .accesskit_node_builder(r.id, |node| node.add_action(click));
    let presses = ui.input(|i| i.num_accesskit_action_requests(r.id, click));
    if !r.has_focus() {
        return (presses, 0.0, 0.0);
    }
    let filter = EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..EventFilter::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
    ui.input_mut(|i| {
        let presses = presses + keys::presses(i);
        let mut taken = |up: Key, down: Key| {
            let mut by = |m| keys::take(i, m, up) as i32 - keys::take(i, m, down) as i32;
            f64::from(by(Modifiers::SHIFT) * 10 + by(Modifiers::NONE))
        };
        let up = taken(Key::ArrowUp, Key::ArrowDown);
        (presses, up, taken(Key::ArrowRight, Key::ArrowLeft))
    })
}

/// The point `spot`, the `k`th of all, for the keyboard: Enter picks it, the
/// arrows move it. Returns whether it has the focus.
fn reach(
    ui: &Ui,
    (k, spot, at): (usize, Spot, Pos2),
    track: &Track,
    (place, points): (&Place, &Points),
    state: &mut State,
    asks: &mut Asks,
) -> bool {
    let picked = state.picked == Some(spot);
    let rect = Rect::from_center_size(at, Vec2::splat(2.0 * DOT));
    let id = Id::unique(("automation point", k));
    let r = ui.interact(rect, id, Sense::focusable_noninteractive());
    let label = Text::AutomationPoint.with(k + 1);
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, picked, &label));
    let (presses, up, on) = pressed(ui, &r);
    if up != 0.0 || on != 0.0 {
        let (n, i) = spot;
        let mut points = points.clone();
        let mut to = points[n][i];
        to.at += on * place.snap;
        to.value = (to.value + up * FINE).clamp(place.kind().low, 1.0);
        place.moved(&mut points, spot, to);
        state.picked = Some(spot);
        let edit = track.set(place.tab, vec![(n, points.swap_remove(n))]);
        asks.actions.extend(edit.map(Action::Edit));
    }
    if presses > 0 {
        state.picked = (!picked).then_some(spot);
    }
    r.has_focus()
}
