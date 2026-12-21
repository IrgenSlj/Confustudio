//! Instrument-face previews derived from the modules' own DSP models.

use confu_modules::poly::chorus_delay_sweep;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::{Rect, Shape, Stroke, Ui, pos2};

/// Draws both channels on the same 0–6 ms scale for every chorus mode.
pub(super) fn chorus(ui: &mut Ui, screen: Rect, clip: Rect, u: f32, setting: f32, tokens: &Tokens) {
    const POINTS: usize = 33;
    const DELAY_MS: f32 = 6.0;
    let label = "Chorus delay preview";
    let figure = crate::sliders::node(ui, screen.intersect(clip), label, (Role::Figure, label));
    let painter = figure.painter_at(clip);
    let plot = screen.shrink(8.0 * u);
    let (mut left, mut right) = ([0.0; POINTS], [0.0; POINTS]);
    chorus_delay_sweep(setting, &mut left, &mut right);
    let c = &tokens.colours;
    for (delays, ink, width) in [(left, c.led, 3.0), (right, c.milk_100, 1.5)] {
        let points = delays
            .into_iter()
            .enumerate()
            .map(|(i, delay)| {
                let x = i as f32 / (POINTS - 1) as f32;
                pos2(
                    plot.left() + x * plot.width(),
                    plot.bottom() - delay / DELAY_MS * plot.height(),
                )
            })
            .collect();
        painter.add(Shape::line(points, Stroke::new(width * u, colour(ink))));
    }
}
