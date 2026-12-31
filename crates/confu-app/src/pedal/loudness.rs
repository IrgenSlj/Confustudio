//! The program's loudness on the limiter, the last stage: over 400 ms, over
//! 3 s and since Play, as the engine measures it after EBU R 128.

use confu_engine::status::SILENCE_LUFS;
use confu_widgets::strings::Text;
use egui::accesskit::Role;
use egui::{Align, Color32, Id, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::asks::Asks;
use crate::fittings::{CONSOLE, Pen, figures, white, words};
use crate::mode::Cx;

/// The screen's left, width and height.
const SCREEN: [f32; 3] = [10.5, 261.5, 40.0];
/// The baselines of its words and its numbers, and their type.
const ROWS: [f32; 2] = [15.0, 33.0];
const TYPES: [f32; 2] = [11.8, 16.5];

/// Draws the three readings on the pedal, `at` its left at their top, the
/// numbers in `light`, and asks the engine to measure them.
pub fn show(
    ui: &mut Ui,
    (at, u, clip): (Pos2, f32, Rect),
    (cx, light): (&Cx, Color32),
    asks: &mut Asks,
) {
    let [x, width, height] = SCREEN;
    let glass = Rect::from_min_size(at + vec2(x, 0.0) * u, vec2(width, height) * u);
    if !glass.intersect(clip).is_positive() {
        return;
    }
    asks.loudness = true;
    let painter = ui.painter_at(clip);
    let pen = Pen {
        painter: &painter,
        u,
    };
    pen.glass(glass);
    let heard = cx.engine.and_then(|status| status.loudness);
    let readings = [
        (
            Text::LoudnessNow,
            Text::LoudnessMomentary,
            heard.map(|l| l.momentary),
        ),
        (
            Text::LoudnessShort,
            Text::LoudnessShortTerm,
            heard.map(|l| l.short_term),
        ),
        (
            Text::LoudnessSincePlay,
            Text::LoudnessIntegrated,
            heard.map(|l| l.integrated),
        ),
    ];
    let wide = glass.width() / readings.len() as f32;
    for (n, (short, what, lufs)) in (0u8..).zip(readings) {
        let lufs = lufs.filter(|&lufs| lufs > SILENCE_LUFS as f32);
        let left = glass.left() + f32::from(n) * wide;
        let column = Rect::from_x_y_ranges(left..=left + wide, glass.y_range());
        let spot = |y: f32| pos2(column.center().x, glass.top() + y * u);
        if n > 0 {
            let line = Stroke::new(u, white(0.18));
            painter.vline(left, glass.shrink(8.0 * u).y_range(), line);
        }
        let title = (short.name(), words(TYPES[0] * u));
        pen.say(spot(ROWS[0]), Align::Center, title, CONSOLE);
        let number = lufs.map_or_else(|| "–".to_owned(), |lufs| format!("{lufs:.1}"));
        let number = (number.replace('-', "−"), figures(TYPES[1] * u));
        pen.say(spot(ROWS[1]), Align::Center, number, light);
        let said = lufs.map(|lufs| format!("{lufs:.1} LUFS"));
        let r = ui.interact(column.intersect(clip), Id::unique(what), Sense::hover());
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_role(Role::Meter);
            node.set_label(Text::LoudnessOf.with(what.name()));
            node.set_min_numeric_value(SILENCE_LUFS);
            node.set_max_numeric_value(0.0);
            let lufs = lufs.map_or(SILENCE_LUFS, f64::from);
            node.set_numeric_value((lufs * 10.0).round() / 10.0);
            node.set_value(said.unwrap_or_else(|| Text::NoSound.name().to_owned()));
        });
    }
}
