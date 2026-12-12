//! Paint for the device's own parts, as the sheets draw them: a box with
//! its shadows, and a screw.
//!
//! A sheet's shadow is a CSS box shadow. Its outer layers are blurred
//! rounded boxes under the box. egui has no inner shadow, so the inset
//! layers the sheets use are drawn in three kinds:
//! - a line, an offset with no blur or spread: the layer's colour over a
//!   band at the edge it comes from, then the box's own fill over the box
//!   moved by the offset, inside that band; it keeps the box's corners;
//! - a soft line, the same with the moved box blurred;
//! - a ring, a spread with no offset or blur: a stroke inside the edge.
//!
//! The band trick wants an opaque fill and bands that do not overlap: at
//! most one band layer from each edge, which the sheets keep (tested).

use egui::epaint::{CornerRadius, Mesh, RectShape, Shape, Stroke, StrokeKind};
use egui::{Color32, Painter, Pos2, Rect, Vec2, pos2, vec2};

use crate::style::colour;
use crate::tokens::{Layer, Rgba, Tokens};

/// CSS blurs with a Gaussian of σ = blur / 2; egui ramps linearly. A ramp
/// as wide as the Gaussian's 10–90 % span, 2.56 σ over 0.8, matches it.
const BLUR: f32 = 1.6;

/// How an inset layer is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inset {
    /// A band at the top or bottom edge, sharp or soft.
    Band,
    /// A stroke inside the edge.
    Ring,
}

impl Inset {
    /// How `layer` is drawn, or `None` if it is not one of the kinds.
    pub fn of(layer: &Layer) -> Option<Self> {
        let [x, y] = layer.offset;
        if !layer.inset || x != 0.0 {
            return None;
        }
        match (y == 0.0, layer.blur == 0.0, layer.spread) {
            (false, _, s) if s <= 0.0 => Some(Self::Band),
            (true, true, s) if s > 0.0 => Some(Self::Ring),
            _ => None,
        }
    }
}

/// A box the sheets draw: `fill` with `shadow`'s layers, outermost first.
pub fn rounded_box(
    painter: &Painter,
    rect: Rect,
    radius: CornerRadius,
    fill: Rgba,
    shadow: &[Layer],
) {
    // CSS paints the first layer on top.
    for layer in shadow.iter().rev().filter(|l| !l.inset) {
        let (r, corners) = grow(rect.translate(offset(layer)), radius, layer.spread);
        painter.add(
            RectShape::filled(r, corners, colour(layer.colour)).with_blur_width(layer.blur * BLUR),
        );
    }
    painter.rect_filled(rect, radius, colour(fill));
    for layer in shadow.iter().rev().filter(|l| l.inset) {
        match Inset::of(layer) {
            Some(Inset::Band) => band(painter, rect, radius, fill, layer),
            Some(Inset::Ring) => {
                let stroke = Stroke::new(layer.spread, colour(layer.colour));
                painter.rect_stroke(rect, radius, stroke, StrokeKind::Inside);
            }
            None => {}
        }
    }
}

/// An inset band: the layer's colour at the edge the offset comes from,
/// the fill over the box moved by it.
fn band(painter: &Painter, rect: Rect, radius: CornerRadius, fill: Rgba, layer: &Layer) {
    let dy = layer.offset[1];
    let reach = dy.abs() - layer.spread + layer.blur * BLUR + f32::from(radius_max(radius));
    let clip = if dy > 0.0 {
        Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + reach))
    } else {
        Rect::from_min_max(pos2(rect.min.x, rect.max.y - reach), rect.max)
    };
    let painter = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
    painter.rect_filled(rect, radius, colour(layer.colour));
    let (moved, corners) = grow(rect.translate(vec2(0.0, dy)), radius, layer.spread);
    painter.add(RectShape::filled(moved, corners, colour(fill)).with_blur_width(layer.blur * BLUR));
}

fn offset(layer: &Layer) -> Vec2 {
    vec2(layer.offset[0], layer.offset[1])
}

fn radius_max(r: CornerRadius) -> u8 {
    r.nw.max(r.ne).max(r.sw).max(r.se)
}

/// `rect` and its corners grown by `spread`, as CSS grows a shadow: a
/// corner keeps its curve, never below square.
fn grow(rect: Rect, radius: CornerRadius, spread: f32) -> (Rect, CornerRadius) {
    // A square corner stays square.
    let corner = |r: u8| {
        if r == 0 {
            0
        } else {
            crate::style::round(f32::from(r) + spread)
        }
    };
    let corners = CornerRadius {
        nw: corner(radius.nw),
        ne: corner(radius.ne),
        sw: corner(radius.sw),
        se: corner(radius.se),
    };
    (rect.expand(spread), corners)
}

/// The screw's size and its slot's, in points.
const SCREW: f32 = 12.0;
const SLOT: Vec2 = vec2(7.0, 2.0);

/// A screw at `centre`, its slot cross turned `angle` degrees: the body
/// colour lit by the sheen from the upper left, set into the body.
pub fn screw(painter: &Painter, centre: Pos2, angle: f32, tokens: &Tokens) {
    let c = &tokens.colours;
    let rect = Rect::from_center_size(centre, Vec2::splat(SCREW));
    let round = CornerRadius::same(crate::style::round(SCREW / 2.0));
    rounded_box(painter, rect, round, c.body, &tokens.shadows.screw);
    let sheen = c.sheen;
    // radial-gradient(circle at 38% 32%, sheen, transparent 55%): its
    // farthest corner sets the size.
    let from = rect.min + vec2(0.38, 0.32) * SCREW;
    let reach = 0.55 * (rect.max - from).length();
    painter.add(Shape::mesh(glow(
        from,
        reach,
        centre,
        SCREW / 2.0,
        colour(sheen),
    )));
    let slot = colour(Rgba::hex(0x00_00_00_73));
    for turn in [angle, angle + 90.0] {
        painter.add(Shape::Rect(
            RectShape::filled(
                Rect::from_center_size(centre, SLOT),
                CornerRadius::same(1),
                slot,
            )
            .with_angle(turn.to_radians()),
        ));
    }
}

/// A fan from `from` fading out at `reach`, cut at the circle at `centre`.
fn glow(from: Pos2, reach: f32, centre: Pos2, radius: f32, colour: Color32) -> Mesh {
    const SIDES: u32 = 24;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(from, colour);
    for i in 0..SIDES {
        let a = i as f32 / SIDES as f32 * std::f32::consts::TAU;
        let d = vec2(a.cos(), a.sin());
        // Where the ray leaves the circle: |from + t·d − centre| = radius.
        let f = from - centre;
        let b = f.dot(d);
        let t = -b + (b * b - f.length_sq() + radius * radius).max(0.0).sqrt();
        let t = t.min(reach);
        mesh.colored_vertex(from + t * d, colour.gamma_multiply(1.0 - t / reach));
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % SIDES);
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::{STAGE, STUDIO, Shadows};

    #[test]
    fn every_inset_the_sheets_use_is_one_drawn() {
        for theme in [STUDIO, STAGE] {
            let tokens = Tokens::built_in(theme).expect("the built-in tokens read");
            // Naming every field fails to build when one is added.
            let Shadows {
                raise,
                press,
                well,
                device,
                screen,
                screw,
            } = &tokens.shadows;
            for (name, shadow) in [
                ("raise", raise),
                ("press", press),
                ("well", well),
                ("device", device),
                ("screen", screen),
                ("screw", screw),
            ] {
                let inset: Vec<_> = shadow.iter().filter(|l| l.inset).collect();
                for layer in &inset {
                    assert!(
                        Inset::of(layer).is_some(),
                        "{theme} {name}: {layer:?} is not drawn"
                    );
                }
                for down in [true, false] {
                    let bands = inset
                        .iter()
                        .filter(|l| {
                            Inset::of(l) == Some(Inset::Band) && (l.offset[1] > 0.0) == down
                        })
                        .count();
                    assert!(bands <= 1, "{theme} {name}: {bands} bands share an edge");
                }
            }
        }
    }

    #[test]
    fn a_grown_box_keeps_square_corners_square() {
        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(20.0, 10.0));
        let radius = CornerRadius {
            nw: 4,
            ne: 0,
            sw: 0,
            se: 48,
        };
        let (grown, corners) = grow(rect, radius, 3.0);
        assert_eq!(grown, Rect::from_min_size(pos2(7.0, 7.0), vec2(26.0, 16.0)));
        assert_eq!(
            corners,
            CornerRadius {
                nw: 7,
                ne: 0,
                sw: 0,
                se: 51
            }
        );
        let (_, corners) = grow(rect, radius, -8.0);
        assert_eq!(
            corners,
            CornerRadius {
                nw: 0,
                ne: 0,
                sw: 0,
                se: 40
            }
        );
        let ring = Layer {
            inset: true,
            offset: [0.0, 0.0],
            blur: 0.0,
            spread: 3.0,
            colour: Rgba::hex(0x00_00_00_ff),
        };
        assert_eq!(Inset::of(&ring), Some(Inset::Ring));
        let side = Layer {
            offset: [2.0, 0.0],
            ..ring
        };
        assert_eq!(
            Inset::of(&side),
            None,
            "a side band is not one of the kinds"
        );
        let outer = Layer {
            inset: false,
            ..ring
        };
        assert_eq!(Inset::of(&outer), None);
    }
}
