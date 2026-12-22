//! Transport and tempo controls on the groovebox.

use super::*;

/// One of the screen's keys: its icon and name, its colours swapped when
/// `on`.
pub(crate) struct Button<'a> {
    pub icon: &'a Icon,
    pub text: Text,
    pub on: bool,
    pub tone: Tone,
}

/// A screen key's colours.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tone {
    /// Dark with a light icon.
    Glass,
    /// Its icon red while on: Record.
    Record,
    /// Red with a light icon, on or not: the instrument key.
    Red,
}

/// The transport keys down the screen's left: Play or Pause, on while
/// playing, Stop, Record, on while armed, and the instrument key.
/// Returns the instrument key's id.
pub(super) fn transport(
    ui: &mut Ui,
    chassis: &Chassis,
    (session, open): (&Session, Panels),
    tokens: &Tokens,
    icons: &Icons,
    actions: &mut Vec<Action>,
) -> egui::Id {
    let transport = session.transport();
    let playing = !matches!(transport.state(), State::Stopped);
    let armed = transport.armed();
    let (icon, text) = if playing {
        (&icons.pause, Text::Pause)
    } else {
        (&icons.play, Text::Play)
    };
    let key = |icon, text, on, tone| Button {
        icon,
        text,
        on,
        tone,
    };
    let keys: [_; KEYS] = [
        (
            key(icon, text, playing, Tone::Glass),
            Some(Input::PlayPause),
        ),
        (
            key(&icons.stop, Text::Stop, false, Tone::Glass),
            Some(Input::Stop),
        ),
        (
            key(&icons.record, Text::Record, armed, Tone::Record),
            Some(Input::Arm(!armed)),
        ),
        (
            key(&icons.keys, Text::InstrumentKey, open.instrument, Tone::Red),
            None,
        ),
    ];
    let rects = chassis.keys();
    let mut instrument = egui::Id::NULL;
    for (index, (key, input)) in keys.into_iter().enumerate() {
        let r = transport_key(ui, rects[index], index, &key, tokens);
        match input {
            Some(input) if pressed(ui, &r) => actions.push(Action::Transport(input)),
            Some(_) => {}
            None => {
                // A switch for assistive tools: pressed while its panel is open.
                r.widget_info(|| {
                    WidgetInfo::selected(egui::Role::Button, true, open.instrument, key.text.name())
                });
                if pressed(ui, &r) {
                    actions.push(Action::Panels(Panels {
                        instrument: !open.instrument,
                        ..open
                    }));
                }
                instrument = r.id;
            }
        }
    }
    instrument
}

/// A transport key: a dark tile with a light icon, the two swapped while
/// held or on, in its [`Tone`].
pub(crate) fn transport_key(
    ui: &mut Ui,
    rect: Rect,
    index: usize,
    key: &Button<'_>,
    tokens: &Tokens,
) -> Response {
    let Button {
        icon,
        text,
        on,
        tone,
    } = *key;
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let r = ui.interact(
        rect,
        ui.make_persistent_id(("transport key", index)),
        Sense::click(),
    );
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, text.name()));
    let r = tip(r, text);
    if !ui.is_rect_visible(rect) {
        return r;
    }
    let lit = on || r.is_pointer_button_down_on();
    let painter = ui.painter();
    let ink = tile(painter, rect, index, (tone, lit), tokens);
    let tall = ICON_MOST.min(0.49 * (rect.width() - 2.0));
    let view = icon.view;
    let size = vec2(tall * view.width() / view.height(), tall);
    icon.paint(painter, Rect::from_center_size(rect.center(), size), ink);
    if r.has_focus() {
        let ring = Stroke::new(s.stroke_bold, colour(c.focus_led));
        painter.rect_stroke(rect.expand(3.0), corners(index), ring, StrokeKind::Outside);
    }
    r
}

/// The corners of the screen's key `index`: rounder at the column's ends.
fn corners(index: usize) -> CornerRadius {
    let (end, rest) = (KEY_END, KEY_CORNER);
    match index {
        0 => CornerRadius {
            nw: end,
            ne: end,
            sw: rest,
            se: rest,
        },
        i if i == KEYS - 1 => CornerRadius {
            nw: rest,
            ne: rest,
            sw: end,
            se: end,
        },
        _ => CornerRadius::same(rest),
    }
}

/// The screen's key `index` bare, lit or not. Returns its icon's colour.
pub(crate) fn tile(
    painter: &egui::Painter,
    rect: Rect,
    index: usize,
    (tone, lit): (Tone, bool),
    tokens: &Tokens,
) -> egui::Color32 {
    let c = &tokens.colours;
    let corners = corners(index);
    let (face, foot, edge, ink) = match (tone, lit) {
        (Tone::Red, _) => {
            let red = c.screen_key_fixed;
            (red, red, c.red_tile_line, c.milk_50)
        }
        (_, false) => {
            let line = c.screen_tile_line;
            (c.screen_tile, c.screen_tile_shade, line, c.screen_icon)
        }
        (tone, true) => {
            let on = c.screen_key_on;
            let ink = if tone == Tone::Record {
                c.screen_key_rec
            } else {
                c.screen_key_on_ink
            };
            (on, on, on, ink)
        }
    };
    let round = colour(face).lerp_to_gamma(colour(foot), 0.5);
    painter.rect_filled(rect, corners, round);
    shaded(
        painter,
        rect.shrink2(vec2(1.0, f32::from(KEY_END))),
        face,
        foot,
    );
    let line = Stroke::new(1.0, colour(edge));
    painter.rect_stroke(rect, corners, line, StrokeKind::Inside);
    colour(ink)
}

/// Fills `rect` from `top` down to `foot`.
fn shaded(painter: &egui::Painter, rect: Rect, top: Rgba, foot: Rgba) {
    let mut mesh = egui::Mesh::default();
    for (y, shade) in [(rect.top(), top), (rect.bottom(), foot)] {
        mesh.colored_vertex(egui::pos2(rect.left(), y), colour(shade));
        mesh.colored_vertex(egui::pos2(rect.right(), y), colour(shade));
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(mesh);
}
