//! A small flat key on a pedal's plate or screen: lit while it is on.

use confu_song::Command;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{Rgba, Tokens};
use egui::{Align2, Color32, Id, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo};

use super::font;
use crate::action::Action;
use crate::asks::{Asks, pressed};

const TYPE: f32 = 12.0;

/// One key: what is printed on it, what it is called, whether it is on
/// and the edit a press makes, if it makes one.
pub struct Key {
    pub words: String,
    pub label: String,
    pub on: bool,
    pub edit: Option<Command>,
}

impl Key {
    /// Draws it over `rect`, lit in `light`, or in outline in `ink`, and
    /// returns whether it was pressed.
    pub fn show(
        self,
        ui: &Ui,
        (rect, u, clip): (Rect, f32, Rect),
        (id, role): (Id, Role),
        (light, ink, tokens): (Rgba, Color32, &Tokens),
        asks: &mut Asks,
    ) -> bool {
        let hit = rect.intersect(clip);
        if !hit.is_positive() {
            return false;
        }
        let r = ui.interact(hit, id, Sense::click());
        r.widget_info(|| WidgetInfo::selected(role, true, self.on, &self.label));
        let painter = ui.painter_at(clip);
        let corner = round(tokens.sizes.radius_sm * u);
        let (fill, ink, edge) = if self.on {
            let ink = colour(crate::side::ink(light, tokens));
            (colour(light), ink, Color32::TRANSPARENT)
        } else {
            (Color32::TRANSPARENT, ink, ink.gamma_multiply(0.3))
        };
        painter.rect(rect, corner, fill, Stroke::new(u, edge), StrokeKind::Inside);
        let (centre, font) = (rect.center(), font(TYPE * u));
        painter.text(centre, Align2::CENTER_CENTER, self.words, font, ink);
        if r.has_focus() {
            let focus = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus_led));
            painter.rect_stroke(rect, corner, focus, StrokeKind::Outside);
        }
        let pressed = pressed(ui, &r);
        if pressed {
            asks.actions.extend(self.edit.map(Action::Edit));
        }
        pressed
    }
}
