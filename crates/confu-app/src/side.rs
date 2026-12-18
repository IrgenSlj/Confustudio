//! The side tabs out past the device's right edge, design round 3: the
//! Project tab beside the screen, then Sequencer, Mixer, Roll and
//! Automation beside the strip and the pads, Roll and Automation greyed
//! until their views come, then the FX key, F over X on red, which opens
//! the effects rack. Each tab is hatched in fine relief lines; the one
//! whose view shows is dark with an accent line down its inner edge.

use core::f32::consts::FRAC_PI_2;

use confu_widgets::paint;
use confu_widgets::print::Hatched;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};
use egui::epaint::{CornerRadius, StrokeKind, TextShape};
use egui::{Color32, FontFamily, FontId, Painter, Pos2, Rect, Sense, Stroke, Ui, WidgetInfo, vec2};

use crate::app::Action;
use crate::chassis::{Chassis, SIDE};
use crate::mode::Area;
use crate::panel::Panels;
use crate::view::{pressed, tip};

/// The tabs, top to bottom, and the view each brings up: none yet for
/// the greyed ones.
const TABS: [(Option<Area>, Text); SIDE - 1] = [
    (Some(Area::Project), Text::ShowProject),
    (Some(Area::Sequencer), Text::ShowSequencer),
    (Some(Area::Mixer), Text::ShowMixer),
    (None, Text::ShowRoll),
    (None, Text::ShowAutomation),
];
/// Square where a tab meets the device, the large fillet at its bottom
/// right, as on the keys.
pub(crate) const CORNERS: CornerRadius = CornerRadius {
    nw: 0,
    sw: 0,
    ne: 3,
    se: 12,
};
/// A tab's name: 11 points, a tenth of that apart.
pub(crate) const NAME: f32 = 11.0;
pub(crate) const TRACKING: f32 = 0.1;
/// A greyed tab's name.
const GREYED: f32 = 0.4;
/// The accent line down a lit tab's inner edge, and the dark one down the
/// FX key's while the rack is open.
const LINE: f32 = 2.5;
/// The FX key's white letters, a line of this many letters apart.
const LETTER: f32 = 19.0;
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
        if tab(ui, rect, (text, view), view == Some(area), tokens)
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

/// A view's tab, its name down the tab; greyed with no view. Says
/// whether it was pressed.
fn tab(
    ui: &Ui,
    rect: Rect,
    (text, view): (Text, Option<Area>),
    lit: bool,
    tokens: &Tokens,
) -> bool {
    let c = &tokens.colours;
    let sense = if view.is_some() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let r = ui.interact(
        reach(rect, tokens),
        egui::Id::unique(("side key", text)),
        sense,
    );
    let enabled = view.is_some();
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, enabled, lit, text.name()));
    let r = tip(r, text);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let face = match view {
            _ if lit => c.key_bar,
            Some(Area::Project) => c.project_tab,
            _ => c.tab,
        };
        paint_face(painter, (rect, CORNERS), face, tokens);
        if lit {
            let line = Rect::from_min_size(rect.min, vec2(LINE, rect.height()));
            painter.rect_filled(line, 0, colour(c.accent));
        }
        let ink = colour(ink(face, tokens)).gamma_multiply(if enabled { 1.0 } else { GREYED });
        let galley = painter.layout_job(name(text.name().to_uppercase(), NAME, ink));
        // A quarter turn clockwise about its top left: it reads downwards.
        // The spacing after the last letter does not count.
        let size = galley.size() - vec2(TRACKING * NAME, 0.0);
        let at = rect.center() + vec2(size.y, -size.x) / 2.0;
        painter.add(TextShape::new(at, galley, ink).with_angle(FRAC_PI_2));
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
