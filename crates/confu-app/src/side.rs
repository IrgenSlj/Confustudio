//! The side keys out past the device's right edge: a tab a middle view,
//! dark while its view shows, then the FX key, F over X on red, which
//! opens the effects rack. One height, from the under band's top to the
//! middle's bottom.

use core::f32::consts::FRAC_PI_2;

use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};
use egui::epaint::{CornerRadius, StrokeKind, TextShape};
use egui::{Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, WidgetInfo, vec2};

use crate::app::Action;
use crate::chassis::Chassis;
use crate::mode::Area;
use crate::panel::Panels;
use crate::view::{pressed, tip};

/// The tabs, top to bottom, and the view each brings up.
const TABS: [(Area, Text); 3] = [
    (Area::Sequencer, Text::ShowSequencer),
    (Area::Mixer, Text::ShowMixer),
    (Area::Project, Text::ShowProject),
];
/// Square where a key meets the device, round outside.
const CORNERS: CornerRadius = CornerRadius {
    nw: 0,
    sw: 0,
    ne: 12,
    se: 12,
};
/// A tab's name, and the amber line down a lit tab's inner edge.
const NAME: f32 = 13.0;
/// A key takes a finger this far past its outer edge, wide enough for a
/// thumb.
const REACH: f32 = 10.0;
const LINE: f32 = 3.0;
/// The FX key: red with a lighter edge, and white letters this big, a
/// line of this many letters apart.
const RED: Rgba = Rgba::hex(0xb5_27_29_ff);
const RED_EDGE: Rgba = Rgba::hex(0xfe_8f_76_ff);
/// The line down the FX key's inner edge while the rack is open.
const RED_PRESSED: Rgba = Rgba::hex(0x25_0f_0f_ff);
const PRESSED: f32 = 4.0;
const LETTER: f32 = 30.0;
const LEADING: f32 = 0.8;

/// Draws the side keys; a tab pressed brings up its view, the FX key
/// opens or shuts the rack. Returns the FX key's id.
pub fn show(
    ui: &Ui,
    chassis: &Chassis,
    (area, open): (Area, Panels),
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) -> egui::Id {
    let keys: [Rect; TABS.len() + 1] = chassis.side();
    for ((view, text), rect) in TABS.into_iter().zip(keys) {
        if tab(ui, rect, text, view == area, tokens) {
            actions.push(Action::Area(view));
        }
    }
    let r = fx(ui, keys[TABS.len()], open.effects, tokens);
    if pressed(ui, &r) {
        actions.push(Action::Panels(Panels {
            effects: !open.effects,
            ..open
        }));
    }
    r.id
}

/// A view's tab, its name down the key. Says whether it was pressed.
fn tab(ui: &Ui, rect: Rect, text: Text, lit: bool, tokens: &Tokens) -> bool {
    let c = &tokens.colours;
    let r = ui.interact(
        reach(rect),
        egui::Id::unique(("side key", text)),
        Sense::click(),
    );
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, lit, text.name()));
    let r = tip(r, text);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let (face, ink) = if lit {
            (c.ink_900, c.milk_50)
        } else {
            (c.raised, c.ink)
        };
        paint::rounded_box(painter, rect, CORNERS, face, &tokens.shadows.raise);
        if lit {
            let line = Rect::from_min_size(rect.min, vec2(LINE, rect.height()));
            painter.rect_filled(line, 0, colour(c.accent_led));
        }
        let name = text.name().to_uppercase();
        let galley = painter.layout_no_wrap(name, FontId::proportional(NAME), colour(ink));
        // A quarter turn clockwise about its top left: it reads downwards.
        let size = galley.size();
        let at = rect.center() + vec2(size.y, -size.x) / 2.0;
        painter.add(TextShape::new(at, galley, colour(ink)).with_angle(FRAC_PI_2));
        ring(ui, &r, rect, tokens);
    }
    pressed(ui, &r)
}

/// The effects key, pressed while the rack is `open`.
fn fx(ui: &Ui, rect: Rect, open: bool, tokens: &Tokens) -> egui::Response {
    let r = ui.interact(reach(rect), egui::Id::unique("fx key"), Sense::click());
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, open, Text::Fx.name()));
    let r = tip(r, Text::Fx);
    if !ui.is_rect_visible(rect) {
        return r;
    }
    let painter = ui.painter();
    paint::rounded_box(painter, rect, CORNERS, RED, &tokens.shadows.raise);
    // The edge on three sides: the fourth meets the device.
    let mut outer = rect;
    outer.min.x += 1.0;
    let edge = Stroke::new(1.0, colour(RED_EDGE));
    (painter.with_clip_rect(outer)).rect_stroke(rect, CORNERS, edge, StrokeKind::Inside);
    if open {
        let line = Rect::from_min_size(rect.min, vec2(PRESSED, rect.height()));
        painter.rect_filled(line, 0, colour(RED_PRESSED));
    }
    for (letter, at) in ["F", "X"].into_iter().zip(letters(rect.center())) {
        let font = FontId::proportional(LETTER);
        let galley = painter.layout_no_wrap(letter.to_owned(), font, Color32::WHITE);
        painter.galley(at - galley.size() / 2.0, galley, Color32::WHITE);
    }
    ring(ui, &r, rect, tokens);
    r
}

/// Where a side key at `rect` takes a finger.
fn reach(mut rect: Rect) -> Rect {
    rect.max.x += REACH;
    rect
}

/// The FX key's letters' centres about the key's: F over X.
fn letters(centre: Pos2) -> [Pos2; 2] {
    let half = vec2(0.0, LEADING * LETTER / 2.0);
    [centre - half, centre + half]
}

/// The focus ring round a side key.
fn ring(ui: &Ui, r: &egui::Response, rect: Rect, tokens: &Tokens) {
    if r.has_focus() {
        let ring = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus));
        (ui.painter()).rect_stroke(rect.expand(2.0), CORNERS, ring, StrokeKind::Outside);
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
