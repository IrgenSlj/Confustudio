//! A small flat key on a pedal's plate or screen: lit while it is on.

use confu_song::Command;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::Tokens;
use egui::{Color32, Id, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo};

use crate::action::Action;
use crate::asks::{Asks, pressed};
use crate::fittings::knob::Make;
use crate::fittings::{Pen, key};

/// One key: what is printed on it, what it is called, whether it is on
/// and the edit a press makes, if it makes one.
pub struct Key {
    pub words: String,
    pub label: String,
    pub on: bool,
    pub edit: Option<Command>,
}

impl Key {
    /// Draws it over `rect`, `inset` units into where it is pressed, on in
    /// `lit`, its fill and ink, its type `size`,
    /// and returns whether it was pressed.
    pub fn show(
        self,
        ui: &Ui,
        (rect, u, clip): (Rect, f32, Rect),
        inset: f32,
        (id, role): (Id, Role),
        (lit, size, tokens): ((Color32, Color32), f32, &Tokens),
        asks: &mut Asks,
    ) -> bool {
        let hit = rect.intersect(clip);
        if !hit.is_positive() {
            return false;
        }
        let r = ui.interact(hit, id, Sense::click());
        r.widget_info(|| WidgetInfo::selected(role, true, self.on, &self.label));
        let rect = rect.shrink(inset * u);
        let painter = ui.painter_at(clip);
        let pen = Pen {
            painter: &painter,
            u,
        };
        let on = self.on.then_some(lit);
        key::key(pen, (rect, Make::Pedal), (&self.words, size), on);
        if r.has_focus() {
            let focus = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus_led));
            let corner = round(tokens.sizes.radius_sm * u);
            painter.rect_stroke(rect, corner, focus, StrokeKind::Outside);
        }
        let pressed = pressed(ui, &r);
        if pressed {
            asks.actions.extend(self.edit.map(Action::Edit));
        }
        pressed
    }
}
