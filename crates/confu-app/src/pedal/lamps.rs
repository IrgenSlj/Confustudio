//! The gain-reduction lamps on the pedals that turn the sound down: ten in
//! a sunk well, lit from the left as far as the engine reports.

use confu_song::{Block, slot_of};
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{Layer, Rgba};
use egui::accesskit::Role;
use egui::{Align2, FontFamily, FontId, Id, Pos2, Rect, Sense, Ui, pos2, vec2};

use crate::mode::Cx;
use crate::seq::mix;

/// The pedals with lamps: the well's top and the decibels a lamp stands for.
const WELLS: [(&str, f32, f32); 2] = [
    ("confu.compressor", 308.5, 2.0),
    ("confu.limiter", 343.5, 1.0),
];
/// The well's left, width and height, and its side margins.
const WELL: [f32; 3] = [10.5, 261.5, 54.0];
const MARGIN: f32 = 10.0;
/// The middles of its three rows: the words, the lamps and their scale.
const ROWS: [f32; 3] = [14.0, 29.0, 42.5];
const TYPE: f32 = 11.0;
const LAMPS: usize = 10;
const LAMP: f32 = 8.0;
/// An unlit lamp: how much of its light shows, over what.
const UNLIT: f32 = 0.22;
const SOCKET: Rgba = Rgba::hex(0x1a12_10ff);
/// A lit lamp's glow.
const GLOW: f32 = 6.0;

/// Draws `block`'s lamps in `light` if its pedal, its top left at `at`, has
/// any. A pedal that is off turns nothing down.
pub fn show(
    ui: &mut Ui,
    (at, u, clip): (Pos2, f32, Rect),
    (cx, block, name): (&Cx, &Block, &str),
    light: Rgba,
) {
    let Some(&(_, top, step)) = WELLS.iter().find(|(module, ..)| *module == block.module) else {
        return;
    };
    let well = Rect::from_min_size(at + vec2(WELL[0], top) * u, vec2(WELL[1], WELL[2]) * u);
    let shown = well.intersect(clip);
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

    let (c, painter) = (&cx.tokens.colours, ui.painter_at(clip));
    let ink = colour(c.ink_muted);
    let sunk = &cx.tokens.shadows.well;
    paint::rounded_box(
        &painter,
        well,
        round(cx.tokens.sizes.radius_sm * u).into(),
        c.well,
        sunk,
    );
    let row = |n: usize| well.top() + ROWS[n] * u;
    let (left, right) = (well.left() + MARGIN * u, well.right() - MARGIN * u);
    let mono = FontId::new(TYPE * u, FontFamily::Monospace);
    let words = Text::GainReduction.name();
    let title = super::font(TYPE * u);
    painter.text(pos2(left, row(0)), Align2::LEFT_CENTER, words, title, ink);
    painter.text(
        pos2(right, row(0)),
        Align2::RIGHT_CENTER,
        &said,
        mono.clone(),
        ink,
    );
    let column = (right - left) / LAMPS as f32;
    let lit = lit(down, step);
    for n in 0..LAMPS {
        let x = left + (n as f32 + 0.5) * column;
        let lamp = Rect::from_center_size(pos2(x, row(1)), vec2(LAMP, LAMP) * u);
        let corner = round(LAMP / 2.0 * u).into();
        if n < lit {
            let glow = Layer {
                inset: false,
                offset: [0.0, 0.0],
                blur: GLOW * u,
                spread: 0.0,
                colour: light,
            };
            paint::rounded_box(&painter, lamp, corner, light, &[glow]);
        } else {
            let off = colour(mix(SOCKET, light, UNLIT));
            painter.rect_filled(lamp, corner, off);
        }
        if n % 2 == 1 {
            let mark = format!("{}", (n + 1) as f32 * step);
            painter.text(
                pos2(x, row(2)),
                Align2::CENTER_CENTER,
                mark,
                mono.clone(),
                ink,
            );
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
