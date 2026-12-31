//! All curves of the track, one lane each, under the glass: three show, the
//! rest come by a drag up or down or by the wheel. A tap picks one.

use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::epaint::CornerRadius;
use egui::{Color32, FontFamily, Id, Painter, Rect, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};

use super::curve::{self, Style};
use super::draw::{self, INNER};
use super::page::{Tab, Track};
use super::place::Place;
use super::{State, zone};
use crate::bar::{Look, word};
use crate::curved::Curves;
use crate::{fonts, pull, wheel};

/// A lane's height, on the design's device, and the most that show.
pub(super) const LANE: f32 = 43.2;
pub(super) const MOST: usize = 3;
const CORNERS: CornerRadius = CornerRadius::same(3);
/// A lane's name: its size, its place, and the ground round it, which keeps
/// a line behind from touching it.
const NAME: f32 = 11.8;
const NAME_AT: (f32, f32) = (8.5, 11.8);
const NAME_GROUND: f32 = 3.0;
/// The line between two lanes; what the picked one's ground takes of the
/// track's light; the bar at the right and its place.
const PARTED: u8 = 0x26;
const PICKED: f32 = 0.2;
const BAR: (f32, f32) = (3.3, 2.6);
/// A curve in a lane, and the picked one: its line, how strong that is, and
/// how much fills it.
const CURVE: [(f32, f32, f32); 2] = [(2.6, 0.8, 0.16), (3.3, 1.0, 0.3)];
/// How much of a lane's height its curve keeps free, above and below.
const FREE: f32 = 0.18;
/// The part of a lane that goes by in a frame as they settle.
const SETTLES: f32 = 0.35;

/// How far the lanes are scrolled, in lanes.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Scroll {
    at: f32,
    /// Where a drag took hold.
    held: f32,
    /// The curve that was picked, and how many there were, a frame ago: a
    /// new one comes into view.
    seen: Option<(Tab, usize)>,
}

impl Scroll {
    /// Has the `picked`th of `many` lanes come into view.
    fn see(&mut self, tab: Tab, picked: usize, many: usize) {
        if self.seen.replace((tab, many)) != Some((tab, many)) {
            let first = (picked + 1).saturating_sub(MOST) as f32;
            self.at = self.at.round().clamp(first, picked as f32);
        }
    }
}

/// Draws the lanes of `tabs` in `rect`.
pub(super) fn show(
    ui: &Ui,
    rect: Rect,
    (track, tabs): (&Track, &[Tab]),
    state: &mut State,
    look: &Look<'_>,
    curves: &Curves,
) {
    let c = &look.tokens.colours;
    let u = draw::unit(look.ribbon);
    let tall = rect.height() / tabs.len().min(MOST) as f32;
    let reach = tabs.len().saturating_sub(MOST) as f32;
    let picked = tabs.iter().position(|tab| state.tab == Some(*tab));
    if let Some((tab, picked)) = state.tab.zip(picked) {
        state.lanes.see(tab, picked, tabs.len());
    }
    let board = ui.interact(rect, zone().with("lanes"), Sense::DRAG);
    let name = Text::CurveLanes.name();
    board.widget_info(|| WidgetInfo::labeled(egui::Role::Group, true, name));
    slide(ui, &board, (tall, reach), state);
    let at = state.lanes.at.clamp(0.0, reach);

    ui.painter().rect_filled(rect, CORNERS, colour(c.screen));
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    for (i, &tab) in tabs.iter().enumerate() {
        let top = rect.top() + (i as f32 - at) * tall;
        let lane = Rect::from_x_y_ranges(rect.x_range(), top..=top + tall);
        let seen = lane.intersect(rect);
        if seen.height() <= 1.0 {
            continue;
        }
        let on = state.tab == Some(tab);
        let r = ui.interact(seen, Id::unique(("automation lane", tab)), Sense::CLICK);
        let label = Text::LaneOf.with(track.said(tab));
        r.widget_info(|| WidgetInfo::selected(egui::Role::Tab, true, on, &label));
        if r.clicked() {
            state.show_tab(Some(tab));
        }
        let waits = draw::waits(track, tab, curves) || track.off(tab);
        draw_lane(&painter, lane, (track, tab), (on, waits), (look, u));
        if i > 0 {
            let line = Stroke::new(1.0, Color32::from_white_alpha(PARTED));
            painter.hline(lane.x_range(), lane.top(), line);
        }
        if r.has_focus() {
            let ring = Stroke::new(look.tokens.sizes.stroke_bold, colour(c.focus));
            painter.rect_stroke(seen, CORNERS, ring, egui::StrokeKind::Inside);
        }
    }
    if reach > 0.0 {
        let room = rect.shrink(BAR.1 * u);
        let long = room.height() * MOST as f32 / tabs.len() as f32;
        let top = room.top() + (room.height() - long) * at / reach;
        let bar = Rect::from_min_size(pos2(room.right() - BAR.0 * u, top), vec2(BAR.0 * u, long));
        painter.rect_filled(bar, BAR.0 * u / 2.0, colour(c.screen_ink));
    }
}

/// Slides the lanes with a finger or the wheel; let go, they settle on
/// whole ones.
fn slide(ui: &Ui, board: &egui::Response, (tall, reach): (f32, f32), state: &mut State) {
    let lanes = &mut state.lanes;
    let pull = pull::of(ui, board);
    if pull.is_some_and(|p| p.began) {
        lanes.held = lanes.at;
    }
    if let Some(pull) = pull.filter(|p| p.slides) {
        lanes.at = lanes.held - pull.gone.y / tall;
    } else {
        lanes.at += (lanes.at.round() - lanes.at) * SETTLES;
        if (lanes.at - lanes.at.round()).abs() < 0.01 {
            lanes.at = lanes.at.round();
        } else {
            ui.ctx().request_repaint();
        }
        let by = if reach > 0.0 {
            wheel::pages(ui, board)
        } else {
            0
        };
        if by != 0 {
            lanes.at = lanes.at.round() + by as f32;
        }
    }
    lanes.at = lanes.at.clamp(0.0, reach);
}

/// One lane: the curve over its own whole length, with its bars' or its
/// sections' lines, and its name.
fn draw_lane(
    painter: &Painter,
    lane: Rect,
    (track, tab): (&Track, Tab),
    (on, waits): (bool, bool),
    (look, u): (&Look<'_>, f32),
) {
    let c = &look.tokens.colours;
    let led = colour(look.led);
    let ground = if on {
        led.gamma_multiply(PICKED)
    } else {
        Color32::TRANSPARENT
    };
    painter.rect_filled(lane, 0.0, ground);
    let place = Place {
        tab,
        glass: lane.shrink2(vec2(INNER * u, FREE * lane.height())),
        stretches: track.stretches(tab),
        snap: 1.0,
        rows: lane,
        u,
    };
    draw::uprights(painter, lane, track, &place, look.tokens);
    let (line, strong, fill) = CURVE[usize::from(on)];
    let middle = place.kind().cycle || track.target(tab).is_some_and(|p| p.bipolar());
    let style = Style {
        ink: if waits { colour(c.grey_400) } else { led }.gamma_multiply(strong),
        line: line * u,
        fill,
        foot: if middle {
            place.glass.center().y
        } else {
            lane.bottom()
        },
    };
    curve::paint(painter, &place, &track.all(tab), style, None);
    let mut name = track.short(tab);
    if matches!(tab, Tab::Lfo(_)) {
        name.push_str("  LFO");
    }
    let ink = colour(if on { c.led } else { c.screen_ink });
    let family = FontFamily::Name(fonts::DISPLAY.into());
    let galley = painter.layout_job(word(&name, family, NAME * u, 0.0, ink));
    let at = lane.min + vec2(NAME_AT.0 * u, NAME_AT.1 * u - galley.size().y / 2.0);
    let under = Rect::from_min_size(at, galley.size()).expand2(vec2(NAME_GROUND * u, 0.0));
    painter.rect_filled(under, 2.0, colour(c.screen));
    painter.rect_filled(under, 2.0, ground);
    painter.galley(at, galley, ink);
}
