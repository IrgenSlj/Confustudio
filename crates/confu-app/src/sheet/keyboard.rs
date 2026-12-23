//! The settings' key list.

use super::*;
use crate::keys::Preset;

/// A heading's height, in pixels.
const HEADING: f32 = 28.0;

/// The presets along the top of `body`, the one in use lit, and the key
/// list under them. Pressing one puts its keys in place of all.
pub(super) fn keyboard(
    ui: &mut Ui,
    body: Rect,
    device: &Device<'_>,
    (keys, listening): (&Keys<'_>, Option<Command>),
    actions: &mut Vec<Action>,
) {
    let s = &keys.tokens.sizes;
    let (row, gap) = (s.touch_min * keys.point, s.space_3 * keys.point);
    let count = Preset::ALL.len() as f32;
    let wide = (body.width() - gap * (count - 1.0)) / count;
    let worn = Preset::of(&device.settings.keys);
    for (i, preset) in Preset::ALL.into_iter().enumerate() {
        let at = body.min + vec2(i as f32 * (wide + gap), 0.0);
        let on = worn == Some(preset);
        let cap = Rect::from_min_size(at, vec2(wide, row));
        if keys
            .keyed(ui, cap, (preset.text(), None), Some(on))
            .clicked()
            && !on
        {
            actions.push(Action::Settings(Settings {
                keys: preset.keymap(),
                ..device.settings.clone()
            }));
        }
    }
    let list = body.with_min_y(body.top() + row + gap);
    key_list(ui, list, device, (keys, listening), actions);
}

/// Every command with its keys, under its group's heading, scrolled in
/// `rect`: pressing one listens for its new key.
fn key_list(
    ui: &mut Ui,
    rect: Rect,
    device: &Device<'_>,
    (keys, listening): (&Keys<'_>, Option<Command>),
    actions: &mut Vec<Action>,
) {
    let (c, s) = (&keys.tokens.colours, &keys.tokens.sizes);
    let px = |v: f32| v * keys.point;
    let row = px(s.touch_min);
    let font = FontId::new(
        px(keys.tokens.styles.label_11.size),
        FontFamily::Proportional,
    );
    let muted = colour(c.ink).gamma_multiply(MUTED);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        egui::ScrollArea::vertical()
            .max_height(rect.height())
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, px(s.space_2));
                let width = ui.available_width();
                let mut group = None;
                for command in Command::all() {
                    if group != Some(command.group()) {
                        group = Some(command.group());
                        let (head, _) =
                            ui.allocate_exact_size(vec2(width, px(HEADING)), Sense::hover());
                        let name = command.group().name().to_uppercase();
                        let at = head.left_bottom() + vec2(px(s.space_3), -px(s.space_2));
                        ui.painter()
                            .text(at, Align2::LEFT_BOTTOM, name, font.clone(), muted);
                    }
                    let (at, _) = ui.allocate_exact_size(vec2(width, row), Sense::hover());
                    let combos: Vec<String> = device
                        .settings
                        .keys
                        .combos(command)
                        .map(|c| c.label())
                        .collect();
                    let shown = if listening == Some(command) {
                        Text::PressAKey.name().to_owned()
                    } else if combos.is_empty() {
                        Text::NoKey.name().to_owned()
                    } else {
                        combos.join(", ")
                    };
                    let name = command.name();
                    if keys.binding(ui, at, command, (&name, &shown)).clicked() {
                        let next = Page::Keyboard {
                            listening: Some(command),
                        };
                        actions.push(Action::Sheet(Some(Sheet::Settings(next))));
                    }
                }
            });
    });
}

impl Keys<'_> {
    /// A command's row in the key list: its name at the left and its keys
    /// at the right, on a key that listens for a new one.
    fn binding(
        &self,
        ui: &Ui,
        rect: Rect,
        command: Command,
        (name, keys): (&str, &str),
    ) -> Response {
        let (c, s) = (&self.tokens.colours, &self.tokens.sizes);
        let px = |v: f32| v * self.point;
        let r = ui.interact(rect, ui.make_persistent_id(command.id()), Sense::click());
        let label = format!("{name}: {keys}. {}", Text::Change.name());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        in_sight(&r);
        let pressed = r.is_pointer_button_down_on();
        let face = rect.translate(vec2(0.0, if pressed { px(SINK) } else { 0.0 }));
        let corners = CornerRadius::same(round(px(s.radius_edge)));
        let shadow = if pressed {
            &self.tokens.shadows.press
        } else {
            &self.tokens.shadows.raise
        };
        let painter = ui.painter();
        paint::rounded_box(
            painter,
            face,
            corners,
            c.raised,
            &scaled(shadow, self.point),
        );
        let font = FontId::new(
            px(self.tokens.styles.label_11.size),
            FontFamily::Proportional,
        );
        let ink = colour(c.ink);
        let inside = face.shrink2(vec2(px(s.space_3), 0.0));
        let mono = FontId::new(px(self.tokens.styles.value_11.size), FontFamily::Monospace);
        let name = painter.layout_no_wrap(name.to_uppercase(), font, ink);
        let keys = painter.layout_no_wrap(keys.to_uppercase(), mono, ink);
        // Side by side, or on two lines where they would run into each other.
        let fits = name.size().x + px(s.space_3) + keys.size().x <= inside.width();
        let apart = |tall: f32| if fits { 0.0 } else { tall / 2.0 };
        let left = inside.left_center() - vec2(0.0, name.size().y / 2.0 + apart(name.size().y));
        let right =
            inside.right_center() - vec2(keys.size().x, keys.size().y / 2.0 - apart(keys.size().y));
        painter.galley(left, name, ink);
        painter.galley(right, keys, ink);
        if r.has_focus() {
            let ring = Stroke::new(px(s.stroke_bold), colour(c.focus));
            painter.rect_stroke(face.expand(px(ON_RING)), corners, ring, StrokeKind::Outside);
        }
        r
    }
}
