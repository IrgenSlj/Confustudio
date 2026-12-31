//! How the screen's sliders and digital knobs look: a dark well whose
//! segments light in the setting's colour and rise to amber.

use confu_widgets::paint;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Colours, Layer, Rgba, Tokens};
use egui::epaint::{CornerRadius, Mesh, StrokeKind};
use egui::{Color32, FontFamily, FontId, Painter, Pos2, Rect, Stroke, pos2, vec2};

use crate::seq::mix;

/// A well's corners, the lower right the big one.
const WELL: CornerRadius = CornerRadius {
    nw: 2,
    ne: 2,
    sw: 2,
    se: 8,
};
/// A pill's corners round a name, and a bank's tab's.
pub(crate) const PILL: CornerRadius = CornerRadius {
    nw: 2,
    ne: 2,
    sw: 2,
    se: 7,
};
/// Segments: this far from the well's sides and foot, this tall, one each
/// so many points.
const SIDE: f32 = 6.0;
const FOOT: f32 = 7.5;
const TALL: f32 = 9.0;
const EVERY: f32 = 12.2;
/// How far lit segments glow, and how strongly.
const GLOW: f32 = 6.0;
const GLOW_OPACITY: f32 = 0.45;
/// A two-way slider's middle, past the segments.
const MIDDLE: f32 = 2.0;
/// The names' and values' type, and its least.
const TYPE: f32 = 13.0;
const TRACKING: f32 = 0.04;
/// Round a pill's name, and how tall it is.
const PILL_SIDE: f32 = 7.0;
const PILL_TALL: f32 = 20.0;
/// A knob's cap and its ring of segments, as parts of its half width; the
/// gap between two segments, in turns of a circle from its lower left,
/// clockwise.
const CAP: f32 = 0.5;
const RING: [f32; 2] = [0.58, 0.9];
const SEGMENTS: usize = 12;
const SWEEP: f32 = 0.75;
const FROM: f32 = 0.375;
const BETWEEN: f32 = 0.012;
/// A knob's pointer: from and to its middle, and its width, as parts too;
/// how much of the knob's colour its well takes on.
const POINTER: [f32; 2] = [0.12, 0.42];
const POINTER_WIDE: f32 = 0.13;
const TINT: f32 = 0.22;

/// The height a slider's travel spans in `well`.
pub(crate) fn reach(well: Rect) -> f32 {
    segments(well) as f32 * EVERY
}

/// The segments `well` holds.
fn segments(well: Rect) -> usize {
    ((well.height() - FOOT) / EVERY) as usize
}

/// The colour of a segment `up` its scale, which goes from `foot` to `top`:
/// grey while its `light` is out, so a slider at rest still looks like one.
fn segment(c: &Colours, [foot, top]: [Rgba; 2], up: f32, light: f32) -> Rgba {
    mix(c.ink_600, mix(foot, top, up), light)
}

/// How much of segment `n` of `count` is lit at `travel`: whole ones up to
/// it and a part of the last; both ways from the middle when `bipolar`.
fn lit(n: usize, count: usize, travel: f32, bipolar: bool) -> f32 {
    let (at, level) = (n as f32, travel * count as f32);
    if !bipolar {
        return (level - at).clamp(0.0, 1.0);
    }
    let middle = count as f32 / 2.0;
    if at >= middle {
        (level - at).clamp(0.0, 1.0)
    } else {
        (at + 1.0 - level).clamp(0.0, 1.0)
    }
}

/// A slider's well, its segments lit up to `travel`, or from its middle,
/// in colours that rise from the `scale`'s first to its last.
pub(crate) fn slider(
    painter: &Painter,
    well: Rect,
    (travel, bipolar): (f32, bool),
    (scale, fade): ([Rgba; 2], f32),
    tokens: &Tokens,
) {
    let c = &tokens.colours;
    paint::rounded_box(painter, well, WELL, c.ink_900, &[]);
    let count = segments(well);
    let foot = well.bottom() - FOOT;
    let mut mesh = Mesh::default();
    let mut glows = Rect::NOTHING;
    for n in 0..count {
        let share = lit(n, count, travel, bipolar);
        let bottom = foot - n as f32 * EVERY;
        let rect = Rect::from_x_y_ranges(
            well.left() + SIDE..=well.right() - SIDE,
            bottom - TALL..=bottom,
        );
        if share > 0.0 {
            glows = glows.union(rect);
        }
        let up = n as f32 / (count - 1).max(1) as f32;
        let ink = colour(segment(c, scale, up, share)).gamma_multiply(fade);
        mesh.add_colored_rect(rect, ink);
    }
    if glows.is_positive() {
        let glow = Layer {
            inset: false,
            offset: [0.0, 0.0],
            blur: GLOW,
            spread: 0.0,
            colour: Rgba {
                a: (f32::from(scale[0].a) * GLOW_OPACITY * fade) as u8,
                ..scale[0]
            },
        };
        paint::rounded_box(painter, glows, CornerRadius::ZERO, c.ink_900, &[glow]);
    }
    painter.add(mesh);
    if bipolar {
        let y = foot - (count as f32 * EVERY - (EVERY - TALL)) / 2.0;
        let line = Stroke::new(MIDDLE, colour(c.grey_400).gamma_multiply(fade));
        painter.hline(well.shrink2(vec2(MIDDLE, 0.0)).x_range(), y, line);
    }
}

/// A digital knob in `round`: a cap in its colour with a dark pointer, its
/// ring lit up to `travel`, or from the gap at its top, on a well tinted in
/// the same colour.
pub(super) fn knob(
    painter: &Painter,
    round: Rect,
    (travel, bipolar): (f32, bool),
    (scale, fade): ([Rgba; 2], f32),
    tokens: &Tokens,
) {
    let c = &tokens.colours;
    let (centre, half) = (round.center(), round.width() / 2.0);
    let of = |ink: Rgba| colour(ink).gamma_multiply(fade);
    painter.circle_filled(centre, half, of(mix(c.ink_900, scale[0], TINT)));
    painter.circle_filled(centre, half * CAP, of(scale[0]));
    let along = |turn: f32| {
        let a = (FROM + turn) * core::f32::consts::TAU;
        vec2(a.cos(), a.sin())
    };
    let each = SWEEP / SEGMENTS as f32;
    let mut mesh = Mesh::default();
    for n in 0..SEGMENTS {
        let from = n as f32 * each + BETWEEN / 2.0;
        let share = lit(n, SEGMENTS, travel, bipolar);
        let up = n as f32 / (SEGMENTS - 1) as f32;
        let ink = colour(segment(c, scale, up, share)).gamma_multiply(fade);
        // Four sides follow the ring closely enough.
        let sides = 3u32;
        let first = mesh.vertices.len() as u32;
        for i in 0..=sides {
            let to = along(from + (each - BETWEEN) * i as f32 / sides as f32);
            for r in RING {
                mesh.colored_vertex(centre + to * r * half, ink);
            }
            if i > 0 {
                let at = first + 2 * i;
                mesh.add_triangle(at - 2, at - 1, at);
                mesh.add_triangle(at - 1, at, at + 1);
            }
        }
    }
    painter.add(mesh);
    let to = along(travel * SWEEP);
    let ends = POINTER.map(|at| centre + to * at * half);
    painter.line_segment(ends, Stroke::new(POINTER_WIDE * half, of(c.ink_950)));
}

/// `words` in the sliders' face, centred at `at` and no wider than `wide`;
/// `solid`, on a pill of its own colour.
pub(crate) fn words(
    painter: &Painter,
    (at, wide): (Pos2, f32),
    words: String,
    (ink, on): (Color32, Color32),
    solid: bool,
) {
    let font = FontId::new(TYPE, FontFamily::Proportional);
    let set = if solid { on } else { ink };
    let room = if solid { wide - 2.0 * PILL_SIDE } else { wide };
    let text = spaced(painter, words, (font, set), room);
    let size = text.size() - vec2(TRACKING * TYPE, 0.0);
    if solid {
        let pill = Rect::from_center_size(at, vec2(size.x + 2.0 * PILL_SIDE, PILL_TALL));
        painter.rect_filled(pill, PILL, ink);
    }
    painter.galley(at - size / 2.0, text, set);
}

/// `words` spaced as a label is, smaller where they would not fit.
pub(super) fn spaced(
    painter: &Painter,
    words: String,
    (font, ink): (FontId, Color32),
    wide: f32,
) -> std::sync::Arc<egui::Galley> {
    let set = |size: f32| {
        let format = egui::TextFormat {
            font_id: FontId::new(size, font.family.clone()),
            extra_letter_spacing: TRACKING * size,
            color: ink,
            ..Default::default()
        };
        painter.layout_job(egui::text::LayoutJob::single_section(words.clone(), format))
    };
    let text = set(font.size);
    let over = text.size().x - TRACKING * font.size;
    if over <= wide {
        return text;
    }
    set(font.size * wide / over)
}

/// The ring round what the keys move.
pub(crate) fn focus(painter: &Painter, rect: Rect, corners: CornerRadius, ink: Color32) {
    let ring = Stroke::new(2.0, ink);
    painter.rect_stroke(rect.expand(2.0), corners, ring, StrokeKind::Outside);
}

/// A chevron at `centre` pointing the way `by` goes.
pub(super) fn chevron(painter: &Painter, centre: Pos2, by: f32, ink: Color32) {
    let arm = vec2(4.5, 10.5);
    let points = [
        pos2(centre.x - by * arm.x, centre.y - arm.y),
        pos2(centre.x + by * arm.x, centre.y),
        pos2(centre.x - by * arm.x, centre.y + arm.y),
    ];
    painter.line(points.to_vec(), Stroke::new(4.0, ink));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A segment that is off still shows on its well, and one that is on
    /// stands out from it.
    #[test]
    fn a_slider_at_rest_still_shows_its_segments() {
        let tokens = Tokens::built_in(confu_widgets::tokens::STUDIO).unwrap();
        let c = &tokens.colours;
        for ink in [c.led, c.marine_led, c.band_low] {
            let off = segment(c, [ink, c.led], 0.5, 0.0);
            let on = segment(c, [ink, c.led], 0.5, 1.0);
            assert!(
                off.contrast(c.ink_900) > 1.25,
                "{}",
                off.contrast(c.ink_900)
            );
            assert!(on.contrast(off) > 1.8, "{}", on.contrast(off));
        }
    }

    #[test]
    fn segments_light_from_the_foot_or_both_ways_from_the_middle() {
        let shown =
            |travel, bipolar| -> Vec<f32> { (0..4).map(|n| lit(n, 4, travel, bipolar)).collect() };
        assert_eq!(shown(0.0, false), [0.0; 4]);
        assert_eq!(shown(0.625, false), [1.0, 1.0, 0.5, 0.0]);
        assert_eq!(shown(0.5, true), [0.0; 4]);
        assert_eq!(shown(0.75, true), [0.0, 0.0, 1.0, 0.0]);
        assert_eq!(shown(0.125, true), [0.5, 1.0, 0.0, 0.0]);
    }
}
