//! Transport and tempo controls on the groovebox.

use confu_session::{Input, Session, State};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use confu_widgets::vector::{Icon, Icons};
use egui::epaint::{CornerRadius, StrokeKind};
use egui::{Rect, Response, Sense, Stroke, Ui, WidgetInfo, vec2};

use crate::action::{Action, Panels};
use crate::asks::{pressed, tip};
use crate::black;
use crate::chassis::{Chassis, KEYS};

/// A key's icon stands half its width tall, at most this.
const ICON_MOST: f32 = 56.0;
const KEY_CORNER: u8 = 2;
/// The keys' outer corners, at the column's ends, and the rest.
const KEY_END: u8 = 6;
/// The line round a key that is held.
const OUTLINE: f32 = 2.0;

/// One of the screen's keys: its icon and name, lit when `on`.
pub(crate) struct Button<'a> {
    pub icon: &'a Icon,
    pub text: Text,
    pub on: bool,
    pub tone: Tone,
}

/// A screen key's colours.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tone {
    /// The screen's black with a light icon; on, all of it is lit like a
    /// black key.
    Glass,
    /// Red with a light icon, on or not: the instrument key.
    Red,
}

/// The transport keys down the screen's left: Play or Pause, on while
/// playing, Stop, Record, on while armed, and the instrument key.
/// Returns the instrument key's id.
pub(crate) fn transport(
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
            key(&icons.record, Text::Record, armed, Tone::Glass),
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

/// A transport key: a tile on the screen's own black with a light icon in
/// its [`Tone`], lit whole while on, and a grey line round it while held.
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
    let held = r.is_pointer_button_down_on();
    let painter = ui.painter();
    let ink = tile(painter, rect, index, (tone, on, held), tokens);
    let tall = ICON_MOST.min(0.49 * (rect.width() - 2.0));
    let view = icon.view;
    let size = vec2(tall * view.width() / view.height(), tall);
    let at = Rect::from_center_size(rect.center(), size);
    icon.paint(painter, at, ink);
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

/// The screen's key `index` bare: `on` it is lit, `held` its line is
/// thicker. Returns its icon's colour.
pub(crate) fn tile(
    painter: &egui::Painter,
    rect: Rect,
    index: usize,
    (tone, on, held): (Tone, bool, bool),
    tokens: &Tokens,
) -> egui::Color32 {
    let c = &tokens.colours;
    let corners = corners(index);
    if on && tone == Tone::Glass {
        painter.rect_filled(rect, corners, colour(c.strip_lit));
        black::light(painter, rect, corners, tokens);
        return colour(c.pad_ink);
    }
    let (face, edge, ink) = if tone == Tone::Red {
        (c.screen_key_fixed, c.red_tile_line, c.milk_50)
    } else {
        (c.screen, c.screen_tile_line, c.screen_icon)
    };
    painter.rect_filled(rect, corners, colour(face));
    // The instrument key keeps its red, and has the line while on.
    let (wide, line) = match on || held {
        false => (1.0, edge),
        true => (OUTLINE, c.screen_key_on_line),
    };
    let line = Stroke::new(wide, colour(line));
    painter.rect_stroke(rect, corners, line, StrokeKind::Inside);
    colour(ink)
}
