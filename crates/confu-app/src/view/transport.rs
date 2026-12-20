//! Transport and tempo controls on the groovebox.

use super::*;

/// One transport key: its icon and name, lit amber when `on`.
struct Button<'a> {
    icon: &'a Icon,
    text: Text,
    on: bool,
    tone: Tone,
}

/// A transport key's colours.
#[derive(Clone, Copy, PartialEq)]
enum Tone {
    /// On the glass.
    Glass,
    /// On the glass, its edge and icon red: recording armed.
    Armed,
    /// Red with a white icon, lit or not: the instrument key.
    Red,
}

/// The transport keys down the screen's left: Play or Pause, lit while
/// playing, Stop, Record, red while armed, and the instrument key.
/// The transport keys. Returns the instrument key's id.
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
    let record = if armed { Tone::Armed } else { Tone::Glass };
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
            key(&icons.record, Text::Record, false, record),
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

/// A transport key: an icon on the glass, amber while held or on, or in
/// its [`Tone`].
fn transport_key(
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
    let (end, rest) = (KEY_END, KEY_CORNER);
    let corners = match index {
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
    };
    let lit = on || r.is_pointer_button_down_on();
    let (face, edge) = match (tone, lit) {
        (Tone::Red, _) => (KEY_RED, KEY_RED_EDGE),
        (_, true) => (KEY_LIT, c.led),
        (Tone::Armed, false) => (KEY_FACE, c.led_red),
        (Tone::Glass, false) => (KEY_FACE, KEY_EDGE),
    };
    let ink = match tone {
        Tone::Glass => c.grey_200,
        Tone::Armed => c.led_red,
        Tone::Red => KEY_RED_INK,
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        corners,
        colour(face),
        Stroke::new(1.0, colour(edge)),
        StrokeKind::Inside,
    );
    let tall = ICON_MOST.min(0.49 * (rect.width() - 2.0));
    let view = icon.view;
    let size = vec2(tall * view.width() / view.height(), tall);
    icon.paint(
        painter,
        Rect::from_center_size(rect.center(), size),
        colour(ink),
    );
    if r.has_focus() {
        let ring = Stroke::new(s.stroke_bold, colour(c.focus_led));
        painter.rect_stroke(rect.expand(3.0), corners, ring, StrokeKind::Outside);
    }
    r
}

/// The tempo, and undo and redo until the speaker takes them.
pub(super) fn tempo(ui: &mut Ui, session: &Session, actions: &mut Vec<Action>) {
    {
        let project = session.project();
        let song = session.cue().song;
        if let Some(mut tempo) = project.song(song).map(|s| s.tempo) {
            let label = ui.label(Text::Tempo.name());
            let r = ui
                .add(
                    egui::DragValue::new(&mut tempo)
                        .range(TEMPO_RANGE.0..=TEMPO_RANGE.1)
                        .speed(0.5)
                        .fixed_decimals(1)
                        .suffix(" BPM"),
                )
                .labelled_by(label.id);
            let r = tip(r, Text::Tempo);
            actions.extend(edit(&r, || Command::SetTempo { song, tempo }));
            // The wheel steps it a whole beat a minute a notch.
            let steps = wheel::steps(ui, &r);
            if steps != 0 {
                let to = (tempo.round() + f64::from(steps)).clamp(TEMPO_RANGE.0, TEMPO_RANGE.1);
                let command = Command::SetTempo { song, tempo: to };
                actions.push(Action::Turn {
                    id: r.id.value(),
                    command,
                });
            }
        }
        if tip(ui.button(Text::Undo.name()), Text::Undo).clicked() {
            actions.push(Action::Undo);
        }
        if tip(ui.button(Text::Redo.name()), Text::Redo).clicked() {
            actions.push(Action::Redo);
        }
    }
}
