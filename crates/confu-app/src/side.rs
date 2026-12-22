//! The side tabs out past the device's right edge, design round 3: the
//! Project tab beside the screen, then Sequencer, Mixer, Roll and
//! Automation beside the strip and the pads, Automation greyed until its
//! view comes, then the FX key, F over X on red, which opens
//! the effects rack. Each tab is hatched in fine relief lines; the one
//! whose view shows is dark with an accent line down its inner edge. Past
//! the left edge two square keys are sunk in: the next deck of the same
//! kind beside the screen, and select or play beside the track keys.

use core::f32::consts::FRAC_PI_2;

use confu_widgets::paint;
use confu_widgets::print::Hatched;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};
use egui::epaint::{CornerRadius, StrokeKind, TextShape};
use egui::{Color32, FontFamily, FontId, Painter, Pos2, Rect, Sense, Stroke, Ui, WidgetInfo, vec2};

use crate::app::Action;
use crate::chassis::{Chassis, SIDE, SIDE_WIDTH};
use crate::mode::Area;
use crate::panel::Panels;
use crate::product::Change;
use crate::stage::Shows;
use crate::view::{pressed, tip};

/// The tabs, top to bottom, and the view each brings up: none yet for
/// the greyed ones.
const TABS: [(Option<Area>, Text); SIDE - 1] = [
    (Some(Area::Project), Text::ShowProject),
    (Some(Area::Sequencer), Text::ShowSequencer),
    (Some(Area::Roll), Text::ShowRoll),
    (Some(Area::Mixer), Text::ShowMixer),
    (None, Text::ShowAutomation),
];
/// Square where a tab meets the device, the large fillet at its bottom
/// right, as on the keys.
const CORNERS: CornerRadius = CornerRadius {
    nw: 0,
    sw: 0,
    ne: 3,
    se: 12,
};
/// A tab's name: 14 points, its letters this much of that apart.
pub(crate) const NAME: f32 = 14.0;
pub(crate) const TRACKING: f32 = 0.08;
/// A greyed tab's name.
const GREYED: f32 = 0.4;
/// The accent line down a lit tab's inner edge, and the dark one down the
/// FX key's while the rack is open.
const LINE: f32 = 2.5;
/// The FX key's white letters, a line of this many letters apart.
const LETTER: f32 = 23.0;
const LEADING: f32 = 0.9;

/// Draws the side tabs; a tab pressed brings up its view, the FX key
/// opens or shuts the rack. Returns the FX key's id.
pub fn show(
    ui: &Ui,
    chassis: &Chassis,
    (area, open): (Area, Panels),
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) -> egui::Id {
    let keys = chassis.side();
    for ((view, text), rect) in TABS.into_iter().zip(keys) {
        if tab(ui, rect, text, (view.is_some(), view == Some(area)), tokens)
            && let Some(view) = view
        {
            actions.push(Action::Area(view));
        }
    }
    let r = fx(ui, keys[SIDE - 1], open.effects, tokens);
    if pressed(ui, &r) {
        actions.push(Action::Panels(Panels {
            effects: !open.effects,
            ..open
        }));
    }
    r.id
}

/// The recessed key left of the track pads: whether a track key selects
/// its track or plays it too.
pub fn track_pads(
    ui: &Ui,
    chassis: &Chassis,
    play: bool,
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) {
    let name = Text::PlayTrackPads;
    let title = if play { "PLAY" } else { "SELECT" };
    let at = left_of(chassis, chassis.strip);
    let r = recessed(ui, ("track pads", at), title, play, tokens);
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, play, name.name()));
    if pressed(ui, &r) {
        actions.push(Action::TrackPadMode);
    }
}

/// The recessed key left of the screen, as tall: it brings up the deck in
/// tab `to`, the next of the same kind, called `name`. Its foot is a part
/// of its own, which shows two of the kind side by side, a `pair`, and
/// then one again.
pub fn switch(
    ui: &Ui,
    chassis: &Chassis,
    (to, name): (u8, &str),
    pair: bool,
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) {
    let says = Text::SwitchTo.with(name);
    let at = left_of(chassis, chassis.screen);
    let (at, foot) = at.split_top_bottom_at_y(at.bottom() - tokens.sizes.touch_min);
    let r = recessed(ui, ("switch", at), &says.to_uppercase(), false, tokens);
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &says));
    if pressed(ui, &r) {
        actions.push(Action::Set(Change::Show(to)));
    }
    let foot = foot.with_min_y(foot.top() + 1.0);
    let name = Text::ShowPair;
    let r = recessed(ui, ("pair", foot), "", pair, tokens);
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, pair, name.name()));
    // What a press gives: two consoles, or one.
    let ink = Stroke::new(1.5, colour(ink(tokens.colours.key_bar, tokens)));
    let one = Rect::from_center_size(foot.center(), vec2(9.0, 13.0));
    let shifts: &[f32] = if pair { &[0.0] } else { &[-6.5, 6.5] };
    for &by in shifts {
        let one = one.translate(vec2(by, 0.0));
        ui.painter().rect_stroke(one, 1.0, ink, StrokeKind::Middle);
    }
    if pressed(ui, &tip(r, name)) {
        actions.push(Action::SwitchBench(Shows::Pair));
    }
}

/// The place beside `band` against the device's left edge, as wide as a
/// side tab.
fn left_of(chassis: &Chassis, band: Rect) -> Rect {
    let right = chassis.device.left();
    Rect::from_x_y_ranges(right - SIDE_WIDTH..=right, band.y_range())
}

/// The square black key `id` sunk in at the device's left edge, its
/// `title` down it, with the accent line down its inner edge while `lit`.
fn recessed(
    ui: &Ui,
    (id, rect): (&str, Rect),
    title: &str,
    lit: bool,
    tokens: &Tokens,
) -> egui::Response {
    let c = &tokens.colours;
    // Past its outer edge for a thumb, never over the device.
    let mut reach = rect;
    reach.min.x = reach.min.x.min(rect.max.x - tokens.sizes.touch_min);
    let id = egui::Id::unique(("left key", id));
    let r = ui.interact(reach, id, Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let square = CornerRadius::ZERO;
        paint::rounded_box(painter, rect, square, c.key_bar, &tokens.shadows.well);
        if lit {
            let line = rect.with_min_x(rect.right() - LINE);
            painter.rect_filled(line, 0, colour(c.accent));
        }
        down(
            painter,
            rect,
            title.to_owned(),
            colour(ink(c.key_bar, tokens)),
        );
        ring(ui, &r, (rect, square), tokens);
    }
    r
}

/// `title` down the middle of `rect`: a quarter turn clockwise about its
/// top left, so it reads downwards.
fn down(painter: &Painter, rect: Rect, title: String, ink: Color32) {
    let galley = painter.layout_job(name(title, NAME, ink));
    // The spacing after the last letter does not count.
    let size = galley.size() - vec2(TRACKING * NAME, 0.0);
    let at = rect.center() + vec2(size.y, -size.x) / 2.0;
    painter.add(TextShape::new(at, galley, ink).with_angle(FRAC_PI_2));
}

/// A view's tab, its name down the tab; greyed with no view. Says
/// whether it was pressed.
fn tab(ui: &Ui, rect: Rect, text: Text, (enabled, lit): (bool, bool), tokens: &Tokens) -> bool {
    let c = &tokens.colours;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let r = ui.interact(
        reach(rect, tokens),
        egui::Id::unique(("side key", text)),
        sense,
    );
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, enabled, lit, text.name()));
    let r = tip(r, text);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let face = match text {
            _ if lit => c.key_bar,
            Text::ShowProject => c.project_tab,
            _ => c.tab,
        };
        paint_face(painter, (rect, CORNERS), face, tokens);
        if lit {
            let line = rect.with_max_x(rect.left() + LINE);
            painter.rect_filled(line, 0, colour(c.accent));
        }
        let ink = colour(ink(face, tokens)).gamma_multiply(if enabled { 1.0 } else { GREYED });
        down(painter, rect, text.name().to_uppercase(), ink);
        ring(ui, &r, (rect, CORNERS), tokens);
    }
    pressed(ui, &r)
}

/// A tab's face: `fill` in relief lines, raised, with `corners`. The
/// set's tabs share it.
pub(crate) fn paint_face(
    painter: &Painter,
    (rect, corners): (Rect, CornerRadius),
    fill: Rgba,
    tokens: &Tokens,
) {
    paint::rounded_box(painter, rect, corners, fill, &tokens.shadows.raise);
    hatch(tokens).paint(painter, (rect, corners), rect.min);
}

/// A tab's name in `ink`, `size` points tall, its letters spaced.
pub(crate) fn name(text: String, size: f32, ink: Color32) -> egui::text::LayoutJob {
    egui::text::LayoutJob::single_section(
        text,
        egui::TextFormat {
            font_id: FontId::new(size, FontFamily::Proportional),
            extra_letter_spacing: TRACKING * size,
            color: ink,
            ..egui::TextFormat::default()
        },
    )
}

/// The tabs' relief lines.
fn hatch(tokens: &Tokens) -> Hatched {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    Hatched {
        period: s.hatch_period,
        line: s.hatch_line,
        light: c.hatch_light,
        shade: c.hatch_shade,
    }
}

/// Milk or ink on `face`, whichever reads better, so a recoloured tab
/// keeps its name.
pub(crate) fn ink(face: Rgba, tokens: &Tokens) -> Rgba {
    let c = &tokens.colours;
    if face.contrast(c.milk_50) >= face.contrast(c.ink) {
        c.milk_50
    } else {
        c.ink
    }
}

/// The effects key, pressed while the rack is `open`.
fn fx(ui: &Ui, rect: Rect, open: bool, tokens: &Tokens) -> egui::Response {
    let c = &tokens.colours;
    let r = ui.interact(
        reach(rect, tokens),
        egui::Id::unique("fx key"),
        Sense::click(),
    );
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, open, Text::Fx.name()));
    let r = tip(r, Text::Fx);
    if !ui.is_rect_visible(rect) {
        return r;
    }
    let painter = ui.painter();
    paint_face(painter, (rect, CORNERS), c.red, tokens);
    if open {
        let line = Rect::from_min_size(rect.min, vec2(LINE, rect.height()));
        painter.rect_filled(line, 0, colour(c.ink));
    }
    for (letter, at) in ["F", "X"].into_iter().zip(letters(rect.center())) {
        let font = FontId::proportional(LETTER);
        let galley = painter.layout_no_wrap(letter.to_owned(), font, Color32::WHITE);
        painter.galley(at - galley.size() / 2.0, galley, Color32::WHITE);
    }
    ring(ui, &r, (rect, CORNERS), tokens);
    r
}

/// Where a side key at `rect` takes a finger: past its outer edge, as
/// wide as the least touch target, for a thumb.
fn reach(mut rect: Rect, tokens: &Tokens) -> Rect {
    rect.max.x = rect.max.x.max(rect.min.x + tokens.sizes.touch_min);
    rect
}

/// The FX key's letters' centres about the key's: F over X.
fn letters(centre: Pos2) -> [Pos2; 2] {
    let half = vec2(0.0, LEADING * LETTER / 2.0);
    [centre - half, centre + half]
}

/// The focus ring round a tab at `rect` with `corners`.
pub(crate) fn ring(
    ui: &Ui,
    r: &egui::Response,
    (rect, corners): (Rect, CornerRadius),
    tokens: &Tokens,
) {
    if r.has_focus() {
        let ring = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus));
        (ui.painter()).rect_stroke(rect.expand(2.0), corners, ring, StrokeKind::Outside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fx_key_stacks_f_over_x() {
        let [f, x] = letters(egui::pos2(900.0, 700.0));
        assert_eq!(f.x, x.x, "on one axis");
        assert!(x.y - f.y > LETTER / 2.0, "X below the middle of F");
    }
}
