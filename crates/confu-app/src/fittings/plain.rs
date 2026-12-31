//! What the faces without a print share, and the plain sections of an
//! instrument without a face: paper decals, and names in the face's ink.

use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{Rgba, Tokens};
use egui::{Align2, Color32, Painter, Pos2, Rect, Stroke, pos2, vec2};

use super::words as font;

/// The room before a decal's words.
const DECAL_PAD: f32 = 7.0;
/// A knob's legend: below its body, its height and type size.
const LEGEND_GAP: f32 = 2.5;
const LEGEND: f32 = 23.0;
const LEGEND_TYPE: f32 = 11.0;

/// The ink printed on paper and light metal: the same in both looks,
/// because it is printed.
pub const fn print_ink(tokens: &Tokens) -> Rgba {
    tokens.colours.ink_900
}

/// `words` on a paper decal `tall` units high with its top left at `at`,
/// in `size` type.
pub fn decal(
    painter: &Painter,
    (at, words): (Pos2, String),
    (u, size, tall): (f32, f32, f32),
    tokens: &Tokens,
) -> Rect {
    let ink = colour(print_ink(tokens));
    let galley = painter.layout_no_wrap(words, font(size * u), ink);
    let rect = Rect::from_min_size(at, vec2(galley.size().x + 2.0 * DECAL_PAD * u, tall * u));
    let corner = round(5.0 * u);
    painter.rect_filled(
        rect.translate(vec2(0.0, 2.0 * u)),
        corner,
        Color32::from_black_alpha(51),
    );
    painter.rect_filled(rect, corner, colour(tokens.pedal.paper));
    let text = pos2(
        rect.left() + DECAL_PAD * u,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley(text, galley, ink);
    rect
}

/// A screw `across` points wide at `centre`, its slot `turned` degrees.
pub fn screw(
    painter: &Painter,
    (centre, across, turned): (Pos2, f32, f32),
    u: f32,
    tokens: &Tokens,
) {
    painter.circle(
        centre,
        across / 2.0,
        colour(tokens.pedal.nut),
        Stroke::new(0.5 * u, colour(tokens.pedal.chrome_edge)),
    );
    let slot = Stroke::new(u.max(1.0) * 1.2, colour(tokens.colours.ink_800));
    let way = vec2(turned.to_radians().cos(), turned.to_radians().sin()) * across * 0.31;
    painter.line_segment([centre - way, centre + way], slot);
}

/// `words` as the legend of `body`: `inverted` on a pill of its own ink
/// while the held scene has a lock on it.
pub fn legend_of(
    painter: &Painter,
    (body, words, inverted): (Rect, &str, bool),
    u: f32,
    (ink, tokens): (Color32, &Tokens),
) {
    if !inverted {
        return under(painter, (body, words), u, ink);
    }
    let at = pos2(
        body.center().x,
        body.bottom() + (LEGEND_GAP + LEGEND / 2.0) * u,
    );
    self::inverted(painter, (at, words), u, (ink, tokens));
}

/// What reads on a fill of `ink`.
pub fn against(ink: Color32, tokens: &Tokens) -> Color32 {
    let light = egui::Rgba::from(ink).intensity() > 0.5;
    let c = &tokens.colours;
    colour(if light { c.ink_900 } else { c.milk_50 })
}

/// `words` centred at `at` on a pill of `ink`: locked in the held scene.
pub fn inverted(
    painter: &Painter,
    (at, words): (Pos2, &str),
    u: f32,
    (ink, tokens): (Color32, &Tokens),
) {
    let on = against(ink, tokens);
    let text = painter.layout_no_wrap(words.to_owned(), font(LEGEND_TYPE * u), on);
    let pill = Rect::from_center_size(at, text.size() + vec2(2.0 * DECAL_PAD, 1.0) * u);
    painter.rect_filled(pill, round(2.0 * u), ink);
    painter.galley(at - text.size() / 2.0, text, on);
}

/// `words` under `body`, as a knob's legend.
pub fn under(painter: &Painter, (body, words): (Rect, &str), u: f32, ink: Color32) {
    let below = pos2(
        body.center().x,
        body.bottom() + (LEGEND_GAP + LEGEND / 2.0) * u,
    );
    let font = font(LEGEND_TYPE * u);
    painter.text(below, Align2::CENTER_CENTER, words, font, ink);
}
