//! Sheets that open over the device, one at a time, at their own size in
//! pixels whatever the zoom: a sheet is read, so it never shrinks with a
//! device fitted to a phone. The device waits under the sheet's shade;
//! Close, Escape or a tap on the shade closes it.

use egui::epaint::{CornerRadius, StrokeKind};
use egui::{
    Align2, FontFamily, FontId, Id, Rect, Response, RichText, Role, Sense, Stroke, Ui, WidgetInfo,
    pos2, vec2,
};

use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{Layer, Rgba, Tokens};

use crate::app::Action;
use crate::settings::Settings;
use crate::view::tip;

/// A sheet over the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    /// The device's own settings.
    Settings,
}

/// A sheet's widest, and the least room it leaves at the window's sides,
/// in pixels.
const WIDTH: f32 = 420.0;
const SIDES: f32 = 12.0;
/// Its corners.
const CORNER: f32 = 12.0;
/// The shade over the device under it.
const SHADE: Rgba = Rgba::hex(0x0d_0b_09_aa);
/// The Close key's width.
const CLOSE: f32 = 96.0;
/// How far a pressed key sinks.
const SINK: f32 = 3.0;
/// How far an on key's ring stands outside it.
const ON_RING: f32 = 2.0;

/// Shows `sheet` over the device, a pixel being `point` points.
pub fn show(
    ui: &Ui,
    sheet: Sheet,
    settings: &Settings,
    (tokens, point): (&Tokens, f32),
    actions: &mut Vec<Action>,
) {
    let Sheet::Settings = sheet;
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let px = |v: f32| v * point;
    let gap = px(s.space_3);
    let room = ui.ctx().content_rect().width() - 2.0 * px(SIDES);
    let width = px(WIDTH).min(room);
    // A row a finger's height: the title with Close, then a row a setting.
    let (row, rows) = (px(s.touch_min), 2.0);
    let size = vec2(width, rows * row + (rows + 1.0) * gap);
    let shown = egui::Modal::new(Id::unique("sheet"))
        .frame(egui::Frame::NONE)
        .backdrop_color(colour(SHADE))
        .show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let raise = scaled(&tokens.shadows.raise, point);
            let corners = CornerRadius::same(round(px(CORNER)));
            paint::rounded_box(ui.painter(), rect, corners, c.body, &raise);
            let inner = rect.shrink(gap);
            let head = Rect::from_min_size(inner.min, vec2(inner.width(), row));
            let title = RichText::new(Text::ShowSettings.name())
                .size(px(tokens.styles.title_20.size))
                .family(FontFamily::Proportional)
                .color(colour(c.ink));
            // The title starts where the rows' words start.
            let words =
                Rect::from_min_size(head.min, vec2(head.width() - px(CLOSE), head.height()))
                    .shrink2(vec2(px(s.space_3), 0.0));
            let line = egui::Layout::left_to_right(egui::Align::Center);
            ui.scope_builder(egui::UiBuilder::new().max_rect(words).layout(line), |ui| {
                ui.add(egui::Label::new(title).selectable(false));
            });
            let close = Rect::from_min_max(pos2(head.right() - px(CLOSE), head.top()), head.max);
            let keys = Keys { tokens, point };
            let closed = keys.key(ui, close, Text::Close, None).clicked();
            let row = head.translate(vec2(0.0, head.height() + gap));
            let r = keys.key(ui, row, Text::CpuOnScreen, Some(settings.cpu));
            if r.clicked() {
                actions.push(Action::Settings(Settings { cpu: !settings.cpu }));
            }
            closed
        });
    if shown.inner || shown.should_close() {
        actions.push(Action::Sheet(None));
    }
}

/// The text keys on a sheet: their look, and the sheet's pixel.
struct Keys<'a> {
    tokens: &'a Tokens,
    point: f32,
}

impl Keys<'_> {
    /// A key named `text` over `rect`: a plain key, or a switch showing
    /// whether it is `on` at its right end. It sinks while pressed, and a
    /// switch that is on stays down, ringed.
    fn key(&self, ui: &Ui, rect: Rect, text: Text, on: Option<bool>) -> Response {
        let (c, s) = (&self.tokens.colours, &self.tokens.sizes);
        let px = |v: f32| v * self.point;
        let r = ui.interact(rect, ui.make_persistent_id(text), Sense::click());
        r.widget_info(|| match on {
            Some(on) => WidgetInfo::selected(Role::CheckBox, true, on, text.name()),
            None => WidgetInfo::labeled(Role::Button, true, text.name()),
        });
        let r = tip(r, text);
        let pressed = r.is_pointer_button_down_on();
        let down = pressed || on == Some(true);
        let shadow = if down {
            &self.tokens.shadows.press
        } else {
            &self.tokens.shadows.raise
        };
        let face = rect.translate(vec2(0.0, if pressed { px(SINK) } else { 0.0 }));
        let edge = round(px(s.radius_edge));
        let corners = CornerRadius {
            nw: edge,
            ne: edge,
            sw: edge,
            se: round(px(s.radius_sm)),
        };
        let painter = ui.painter();
        paint::rounded_box(
            painter,
            face,
            corners,
            c.raised,
            &scaled(shadow, self.point),
        );
        if on == Some(true) {
            let ring = Stroke::new(px(ON_RING), colour(c.focus));
            painter.rect_stroke(face, corners, ring, StrokeKind::Outside);
        }
        let label = &self.tokens.styles.label_11;
        let font = FontId::new(px(label.size), FontFamily::Proportional);
        let ink = colour(c.ink);
        let inside = face.shrink2(vec2(px(s.space_3), 0.0));
        let (at, align) = match on {
            Some(_) => (inside.left_center(), Align2::LEFT_CENTER),
            None => (inside.center(), Align2::CENTER_CENTER),
        };
        painter.text(at, align, text.name().to_uppercase(), font.clone(), ink);
        if let Some(on) = on {
            let state = if on { Text::On } else { Text::Off };
            painter.text(
                inside.right_center(),
                Align2::RIGHT_CENTER,
                state.name().to_uppercase(),
                font,
                ink,
            );
        }
        if r.has_focus() {
            let ring = Stroke::new(px(s.stroke_bold), colour(c.focus));
            let around = face.expand(px(ON_RING));
            painter.rect_stroke(around, corners, ring, StrokeKind::Outside);
        }
        r
    }
}

/// `layers` at a pixel being `point` points.
fn scaled(layers: &[Layer], point: f32) -> Vec<Layer> {
    let by = |v: f32| v * point;
    (layers.iter())
        .map(|l| Layer {
            offset: l.offset.map(by),
            blur: by(l.blur),
            spread: by(l.spread),
            ..*l
        })
        .collect()
}
