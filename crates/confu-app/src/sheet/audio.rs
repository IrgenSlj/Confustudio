//! The settings' audio and MIDI page: the output the sound plays on, the
//! rate and the delay, the MIDI devices, and last the routing a standalone
//! app will have.

use super::settings::scrolled;
use super::*;
use egui::Rangef;

/// The page over `body`.
pub(super) fn audio(
    ui: &mut Ui,
    body: Rect,
    device: &Device<'_>,
    keys: &Keys<'_>,
    actions: &mut Vec<Action>,
) {
    let s = &keys.tokens.sizes;
    let (row, gap) = (s.touch_min * keys.point, s.space_3 * keys.point);
    let head = row / 2.0;
    // The output with its note and its figures; the routing's two
    // rows; and a heading over each part but the first.
    let devices = midi::tall(device, (row, gap));
    let tall = 5.0 * (row + gap) + 2.0 * (head + gap) + devices;
    scrolled(ui, body, keys, tall, &mut |ui, at| {
        let mut top = at.y;
        let mut line = |tall: f32| {
            let rect = Rect::from_min_size(pos2(at.x, top), vec2(body.width(), tall));
            top = rect.bottom() + gap;
            rect
        };
        output(ui, [line(row), line(row)], device, keys, actions);
        let now = device.outputs;
        let known = |known: bool, value: String| if known { value } else { "--".to_owned() };
        let rate = known(now.rate > 0.0, format!("{} kHz", now.rate / 1000.0));
        let delay = known(now.delay > 0.0, format!("{:.0} ms", now.delay));
        let [left, right] = keys.halves(line(row));
        fact(ui, left, keys, (Text::SampleRate, &rate));
        fact(ui, right, keys, (Text::AudioDelay, &delay));

        heading(ui, line(head), keys, Text::Midi, "");
        midi::midi(ui, line(devices), device, keys, actions);

        let later = Text::RoutingLater.name();
        heading(ui, line(head), keys, Text::Routing, later);
        for pair in [
            [
                (Text::MainOut, Text::FirstPair),
                (Text::PhonesOut, Text::SecondPair),
            ],
            [
                (Text::AudioIns, Text::FirstPair),
                (Text::BufferSize, Text::Auto),
            ],
        ] {
            for (rect, key) in keys.halves(line(row)).into_iter().zip(pair) {
                keys.later(ui, rect, key);
            }
        }
    });
}

/// The key that picks the output, and under it what stands in its way.
fn output(
    ui: &Ui,
    [key, note]: [Rect; 2],
    device: &Device<'_>,
    keys: &Keys<'_>,
    actions: &mut Vec<Action>,
) {
    let (now, chosen) = (device.outputs, &device.settings.output);
    if !now.chooses {
        fact(
            ui,
            key,
            keys,
            (Text::AudioOut, &Text::SystemOutput.name().to_uppercase()),
        );
        keys.note(ui, note, Text::OutputFixed);
        return;
    }
    let name = now.name(chosen).unwrap_or(Text::SystemOutput.name());
    let pressed = keys.keyed(ui, key, (Text::AudioOut, Some(name)), None);
    let unnamed = now.list.is_empty();
    let says = if unnamed {
        Text::OutputAsk
    } else {
        Text::OutputNext
    };
    keys.note(ui, note, says);
    if !pressed.clicked() {
    } else if unnamed {
        actions.push(Action::Page(Ask::Outputs(true)));
    } else {
        let output = now.after(chosen);
        actions.push(Action::Settings(Settings {
            output,
            ..device.settings.clone()
        }));
    }
}

/// What a part of the page is called, over it, with a `note` at the right
/// end of its line.
fn heading(ui: &Ui, rect: Rect, keys: &Keys<'_>, text: Text, note: &str) {
    let muted = keys.tokens.colours.ink_muted;
    let (name, right) = ends(ui, rect, keys, (text.name(), note), muted);
    let gap = keys.tokens.sizes.space_3 * keys.point;
    let line = Rangef::new(name.right() + gap, right.left() - gap);
    let ink = colour(muted).gamma_multiply(0.4);
    let stroke = Stroke::new(keys.tokens.sizes.stroke * keys.point, ink);
    ui.painter().hline(line, rect.center().y, stroke);
    let r = ui.interact(rect, ui.make_persistent_id(text), Sense::hover());
    let label = format!("{} {note}", text.name());
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, label.trim_end()));
}

/// Something the page only tells: its name, and its `value` at the right.
fn fact(ui: &Ui, rect: Rect, keys: &Keys<'_>, (text, value): (Text, &str)) {
    ends(
        ui,
        rect,
        keys,
        (text.name(), value),
        keys.tokens.colours.ink,
    );
    let r = ui.interact(rect, ui.make_persistent_id(text), Sense::hover());
    let label = format!("{}: {value}", text.name());
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &label));
    tip(r, text);
}

/// A name at the left end of `rect` and `right` at its right end, in `ink`;
/// where each stands.
fn ends(
    ui: &Ui,
    rect: Rect,
    keys: &Keys<'_>,
    (name, right): (&str, &str),
    ink: Rgba,
) -> (Rect, Rect) {
    let size = keys.tokens.styles.label_11.size * keys.point;
    let font = FontId::new(size, FontFamily::Proportional);
    let inside = rect.shrink2(vec2(keys.tokens.sizes.space_3 * keys.point, 0.0));
    let write =
        |at, align, words: String| (ui.painter()).text(at, align, words, font.clone(), colour(ink));
    (
        write(
            inside.left_center(),
            Align2::LEFT_CENTER,
            name.to_uppercase(),
        ),
        write(
            inside.right_center(),
            Align2::RIGHT_CENTER,
            right.to_owned(),
        ),
    )
}
