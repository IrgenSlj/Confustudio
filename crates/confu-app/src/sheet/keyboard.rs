//! The settings' key list.

use super::*;

/// A heading's height, in pixels.
const HEADING: f32 = 28.0;

/// The key list over `body`, and under it Reset keys.
pub(super) fn keyboard(
    ui: &mut Ui,
    body: Rect,
    device: &Device<'_>,
    (keys, listening): (&Keys<'_>, Option<Command>),
    actions: &mut Vec<Action>,
) {
    let s = &keys.tokens.sizes;
    let (row, gap) = (s.touch_min * keys.point, s.space_3 * keys.point);
    let reset = body.with_min_y(body.bottom() - row);
    let list = body.with_max_y(reset.top() - gap);
    key_list(ui, list, device, (keys, listening), actions);
    if keys.key(ui, reset, Text::ResetKeys, None).clicked() {
        actions.push(Action::Settings(Settings {
            keys: crate::keys::Keymap::defaults(),
            ..device.settings.clone()
        }));
    }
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
        painter.text(
            inside.left_center(),
            Align2::LEFT_CENTER,
            name.to_uppercase(),
            font.clone(),
            ink,
        );
        let mono = FontId::new(px(self.tokens.styles.value_11.size), FontFamily::Monospace);
        painter.text(
            inside.right_center(),
            Align2::RIGHT_CENTER,
            keys.to_uppercase(),
            mono,
            ink,
        );
        if r.has_focus() {
            let ring = Stroke::new(px(s.stroke_bold), colour(c.focus));
            painter.rect_stroke(face.expand(px(ON_RING)), corners, ring, StrokeKind::Outside);
        }
        r
    }
}
