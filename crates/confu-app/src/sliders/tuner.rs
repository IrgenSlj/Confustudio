//! The key beside the tuner's slider: a plain tone to tune by.

use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::epaint::StrokeKind;
use egui::{Align2, FontFamily, FontId, Id, Rect, Role, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};

use super::{RIM, draw};
use crate::action::Action;
use crate::asks::{Asks, near, pressed, tip};

/// The key's height, and from its top the middle of its wave, its word and
/// its pitch.
const KEY: f32 = 100.0;
const WAVE: f32 = 30.0;
const WORD: f32 = 62.0;
const PITCH: f32 = 82.0;
/// The wave's half width and height, and the two sizes of type.
const SWING: [f32; 2] = [36.0, 12.0];
const TYPE: [f32; 2] = [13.0, 11.0];
const WAVES: f32 = 2.0;
const POINTS: usize = 48;

/// The key TONE at the top of `area`, lit while the tone is `on`: what it
/// asks for sounds as long as the key shows.
pub(super) fn tone(ui: &Ui, area: Rect, on: bool, tokens: &Tokens, asks: &mut Asks) {
    asks.tone = on;
    let c = &tokens.colours;
    let key = area.with_max_y(area.top() + KEY);
    let r = ui.interact(key, Id::unique("tuner tone"), Sense::click());
    near(ui, &r);
    let name = Text::TunerTone.name();
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
    if pressed(ui, &r) {
        asks.actions.push(Action::Tone);
    }
    let (fill, ink) = if on {
        (c.led, c.screen)
    } else {
        (c.screen_tile_shade, c.led)
    };
    let (fill, ink) = (colour(fill), colour(ink));
    let painter = ui.painter();
    painter.rect_filled(key, 2.0, fill);
    if !on {
        let rim = Stroke::new(1.0, colour(c.milk_100).gamma_multiply(RIM));
        painter.rect_stroke(key, 2.0, rim, StrokeKind::Inside);
    }
    let at = |y: f32| pos2(key.center().x, key.top() + y);
    let wave = (0..=POINTS).map(|i| {
        let along = i as f32 / POINTS as f32 * 2.0 - 1.0;
        let up = (along * WAVES * core::f32::consts::PI).sin();
        at(WAVE) + vec2(along * SWING[0], -up * SWING[1])
    });
    painter.line(wave.collect(), Stroke::new(2.0, ink));
    let words = [
        (WORD, name.to_uppercase(), FontFamily::Proportional),
        (
            PITCH,
            Text::TunerPitch.name().to_owned(),
            FontFamily::Monospace,
        ),
    ];
    for ((y, word, family), size) in words.into_iter().zip(TYPE) {
        let font = FontId::new(size, family);
        painter.text(at(y), Align2::CENTER_CENTER, word, font, ink);
    }
    if r.has_focus() {
        draw::focus(painter, key, 2.into(), colour(c.led));
    }
    tip(r, Text::TunerTone);
}
