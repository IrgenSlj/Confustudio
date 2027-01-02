//! The gain-reduction lamps on the pedals that turn the sound down: ten on
//! a raised plate, lit from the left as far as the engine reports; or six
//! for each of the bands a pedal turns down apart.

use confu_song::{Block, slot_of};
use confu_widgets::strings::Text;
use egui::accesskit::Role;
use egui::{Align, Color32, Id, Pos2, Rect, Sense, Ui, vec2};

use crate::fittings::{INK, Pen, figures, white, words};
use crate::mode::Cx;

/// The decibels a lamp stands for, and on the limiter.
const STEPS: [f32; 2] = [2.0, 1.0];
/// The plate's left, width and height, and its side margins.
const PLATE: [f32; 3] = [10.5, 261.5, 54.0];
const MARGIN: f32 = 10.0;
/// The words' baseline, the lamps' middle and their scale's baseline.
const ROWS: [f32; 3] = [16.5, 27.5, 45.0];
const TYPES: [f32; 3] = [12.6, 12.0, 11.5];
const LAMPS: usize = 10;
/// The first lamp's middle, and the room between the first and the last.
const FIRST: f32 = 21.8;
/// A lamp's radius and its hole's.
const LAMP: [f32; 2] = [4.2, 6.0];

/// The lamps of a band, the decibels each stands for, the room between two,
/// and a lamp's radius and its hole's.
const BAND_LAMPS: usize = 6;
const BAND_STEP: u8 = 2;
const BAND_APART: f32 = 11.4;
const BAND_LAMP: [f32; 2] = [3.5, 5.0];
/// From a band's middle to the ends of its words; their baseline and the
/// lamps' middle; and the top and bottom of the lines between the bands.
const BAND_HALF: f32 = 34.0;
const BAND_ROWS: [f32; 2] = [18.0, 35.0];
const BAND_LINE: [f32; 2] = [8.0, 46.0];

/// Draws `block`'s lamps in `light`, `at` the left of its pedal at their
/// top. A pedal that is off turns nothing down.
pub fn show(
    ui: &mut Ui,
    (at, u, clip): (Pos2, f32, Rect),
    (cx, block, name): (&Cx, &Block, &str),
    light: Color32,
) {
    let step = STEPS[usize::from(block.module == "confu.limiter")];
    let plate = Rect::from_min_size(at + vec2(PLATE[0], 0.0) * u, vec2(PLATE[1], PLATE[2]) * u);
    let shown = plate.intersect(clip);
    if !shown.is_positive() {
        return;
    }
    let slot = slot_of(cx.session.project(), block.id).and_then(|slot| u16::try_from(slot).ok());
    let gain = match (cx.engine, slot) {
        (Some(status), Some(slot)) if !block.bypass => status.gains.of(slot),
        _ => 1.0,
    };
    let down = reduction(gain, step);
    let said = format!("{down:.1} dB");

    let painter = ui.painter_at(clip);
    let pen = Pen {
        painter: &painter,
        u,
    };
    pen.raised(plate);
    let spot = |x: f32, y: f32| plate.min + vec2(x, y) * u;
    let [title, value, scale] = TYPES.map(|size| size * u);
    let title = (Text::GainReduction.name(), words(title));
    pen.say(spot(MARGIN, ROWS[0]), Align::Min, title, INK);
    let right = spot(PLATE[1] - MARGIN, ROWS[0]);
    pen.say(right, Align::Max, (&*said, figures(value)), INK);
    let apart = (PLATE[1] - 2.0 * FIRST) / (LAMPS - 1) as f32;
    let lit = lit(down, step);
    for n in 0..LAMPS {
        let x = FIRST + n as f32 * apart;
        let at = spot(x, ROWS[1]);
        pen.disc(at + vec2(0.0, 0.8 * u), LAMP[1] + 0.2, white(0.7));
        let on = if n < lit { 1.0 } else { 0.0 };
        pen.light(at, LAMP, (light, on));
        if n % 2 == 1 {
            let mark = format!("{}", (n + 1) as f32 * step);
            let font = figures(scale);
            pen.say(spot(x, ROWS[2]), Align::Center, (mark, font), INK);
        }
    }

    let r = ui.interact(shown, Id::unique(("lamps", block.id)), Sense::hover());
    let label = Text::GainReductionOf.with(name);
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_role(Role::Meter);
        node.set_label(label);
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(f64::from(LAMPS as f32 * step));
        node.set_numeric_value(f64::from((down * 10.0).round() / 10.0));
        node.set_value(said);
    });
}

/// Draws the lamps of `block`'s low, mid and high in `light`, each under its
/// knob, whose middles are `over`; `at` the left of its pedal at their top.
pub fn bands(
    ui: &mut Ui,
    (at, u, clip): (Pos2, f32, Rect),
    (cx, block, name): (&Cx, &Block, &str),
    over: [f32; 3],
    light: Color32,
) {
    let plate = Rect::from_min_size(at + vec2(PLATE[0], 0.0) * u, vec2(PLATE[1], PLATE[2]) * u);
    if !plate.intersects(clip) {
        return;
    }
    let slot = slot_of(cx.session.project(), block.id).and_then(|slot| u16::try_from(slot).ok());
    let cuts = match (cx.engine, slot) {
        (Some(status), Some(slot)) if !block.bypass => status.gains.cuts(slot),
        _ => [0; 3],
    };
    let painter = ui.painter_at(clip);
    let pen = Pen {
        painter: &painter,
        u,
    };
    pen.raised(plate);
    let spot = |x: f32, y: f32| at + vec2(x, y) * u;
    for pair in over.windows(2) {
        let x = f32::midpoint(pair[0], pair[1]);
        let line = [spot(x, BAND_LINE[0]), spot(x, BAND_LINE[1])];
        painter.line_segment(line, (u, INK.gamma_multiply(0.35)));
        let lip = line.map(|p| p + vec2(u, 0.0));
        painter.line_segment(lip, (u, white(0.7)));
    }
    let said_by = [Text::SlLow, Text::SlMid, Text::SlHigh];
    for ((x, cut), band) in over.into_iter().zip(cuts).zip(said_by) {
        let said = format!("{cut} dB");
        let title = (band.name(), words(TYPES[0] * u));
        pen.say(spot(x - BAND_HALF, BAND_ROWS[0]), Align::Min, title, INK);
        let value = (&*said, figures(TYPES[1] * u));
        pen.say(spot(x + BAND_HALF, BAND_ROWS[0]), Align::Max, value, INK);
        for n in 0..BAND_LAMPS {
            let off = n as f32 - (BAND_LAMPS - 1) as f32 / 2.0;
            let at = spot(x + off * BAND_APART, BAND_ROWS[1]);
            pen.disc(at + vec2(0.0, 0.8 * u), BAND_LAMP[1] + 0.2, white(0.7));
            let on = if n < usize::from(cut / BAND_STEP) {
                1.0
            } else {
                0.0
            };
            pen.light(at, BAND_LAMP, (light, on));
        }
        let middle = spot(x, PLATE[2] / 2.0);
        let part = Rect::from_center_size(middle, vec2(2.0 * BAND_HALF, PLATE[2]) * u);
        let id = Id::unique(("lamps", block.id, band.name()));
        let r = ui.interact(part.intersect(clip), id, Sense::hover());
        let label = format!("{}, {}", Text::GainReductionOf.with(name), band.name());
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_role(Role::Meter);
            node.set_label(label);
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(f64::from(BAND_LAMPS as u8 * BAND_STEP));
            node.set_numeric_value(f64::from(cut));
            node.set_value(said);
        });
    }
}

/// How many decibels `gain` takes away, as far as the lamps go.
fn reduction(gain: f32, step: f32) -> f32 {
    let down = 20.0 * gain.clamp(1.0e-6, 1.0).recip().log10();
    down.min(LAMPS as f32 * step)
}

/// The lamps lit at `down` decibels: each once its whole step is reached.
fn lit(down: f32, step: f32) -> usize {
    (down / step) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lamp_lights_once_its_whole_step_is_taken_away() {
        assert_eq!(reduction(1.0, 2.0), 0.0);
        assert_eq!(reduction(0.0, 2.0), 20.0, "no further than the lamps go");
        assert!((reduction(0.5, 1.0) - 6.02).abs() < 0.01);
        assert_eq!(
            [0.0, 1.9, 2.0, 5.9, 20.0].map(|db| lit(db, 2.0)),
            [0, 0, 1, 2, 10]
        );
    }
}
