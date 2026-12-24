//! The program's loudness on the limiter, the last stage: over 400 ms, over
//! 3 s and since Play, as the engine measures it after EBU R 128.

use confu_engine::status::SILENCE_LUFS;
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use egui::accesskit::Role;
use egui::{Align2, FontFamily, FontId, Id, Pos2, Rect, Sense, Ui, pos2, vec2};

use crate::asks::Asks;
use crate::mode::Cx;

/// The well's left, top, width and height, and its side margins.
const WELL: [f32; 4] = [10.5, 122.0, 261.5, 96.0];
const MARGIN: f32 = 14.0;
/// The middles of its rows.
const ROWS: [f32; 3] = [20.0, 48.0, 76.0];
const WORDS: f32 = 12.0;
const NUMBERS: f32 = 16.0;

/// Draws the three readings on the pedal whose top left is at `at`, and
/// asks the engine to measure them.
pub fn show(ui: &mut Ui, (at, u, clip): (Pos2, f32, Rect), cx: &Cx, asks: &mut Asks) {
    let [x, y, width, height] = WELL;
    let well = Rect::from_min_size(at + vec2(x, y) * u, vec2(width, height) * u);
    let shown = well.intersect(clip);
    if !shown.is_positive() {
        return;
    }
    asks.loudness = true;
    let c = &cx.tokens.colours;
    let (ink, painter) = (colour(c.ink_muted), ui.painter_at(clip));
    let corner = round(cx.tokens.sizes.radius_sm * u).into();
    paint::rounded_box(&painter, well, corner, c.well, &cx.tokens.shadows.well);
    let heard = cx.engine.and_then(|status| status.loudness);
    let readings = [
        (Text::LoudnessMomentary, heard.map(|l| l.momentary)),
        (Text::LoudnessShortTerm, heard.map(|l| l.short_term)),
        (Text::LoudnessIntegrated, heard.map(|l| l.integrated)),
    ];
    for ((what, lufs), row) in readings.into_iter().zip(ROWS) {
        let lufs = lufs.filter(|&lufs| lufs > SILENCE_LUFS as f32);
        let said = lufs.map(|lufs| format!("{lufs:.1} LUFS"));
        let middle = well.top() + row * u;
        painter.text(
            pos2(well.left() + MARGIN * u, middle),
            Align2::LEFT_CENTER,
            what.name(),
            super::font(WORDS * u),
            ink,
        );
        painter.text(
            pos2(well.right() - MARGIN * u, middle),
            Align2::RIGHT_CENTER,
            said.as_deref().unwrap_or("–"),
            FontId::new(NUMBERS * u, FontFamily::Monospace),
            ink,
        );
        let line = Rect::from_x_y_ranges(well.x_range(), middle - 14.0 * u..=middle + 14.0 * u);
        let r = ui.interact(line.intersect(clip), Id::unique(what), Sense::hover());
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
