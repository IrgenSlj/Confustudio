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
use egui::{Color32, Painter, Pos2, Rect, TextureId, Vec2, pos2, vec2};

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
    faced_box(painter, rect, radius, (fill, None), shadow);
}

/// A box the sheets draw with a background image: `fill` and the texture
/// `face` stretched over the box, under the inset layers as a
/// background lies under its shadows.
pub fn faced_box(
    painter: &Painter,
    rect: Rect,
    radius: CornerRadius,
    (fill, face): (Rgba, Option<TextureId>),
    shadow: &[Layer],
) {
    // CSS paints the first layer on top.
    for layer in shadow.iter().rev().filter(|l| !l.inset) {
        let (r, corners) = grow(rect.translate(offset(layer)), radius, layer.spread);
        painter.add(
            RectShape::filled(r, corners, colour(layer.colour)).with_blur_width(layer.blur * BLUR),
        );
    }
    background(painter, rect, radius, (fill, face), rect, 0.0);
    for layer in shadow.iter().rev().filter(|l| l.inset) {
        match Inset::of(layer) {
            Some(Inset::Band) => band(painter, rect, radius, (fill, face), layer),
            Some(Inset::Ring) => {
                let stroke = Stroke::new(layer.spread, colour(layer.colour));
                painter.rect_stroke(rect, radius, stroke, StrokeKind::Inside);
            }
            None => {}
        }
    }
}

/// `fill` and `face` over `at`, softened by `blur`, the face laid as it
/// lies over the box `of`.
fn background(
    painter: &Painter,
    at: Rect,
    radius: CornerRadius,
    (fill, face): (Rgba, Option<TextureId>),
    of: Rect,
    blur: f32,
) {
    painter.add(RectShape::filled(at, radius, colour(fill)).with_blur_width(blur));
    if let Some(face) = face {
        let place = |p: Pos2| ((p - of.min) / of.size()).to_pos2();
        let uv = Rect::from_min_max(place(at.min), place(at.max));
        painter.add(
            RectShape::filled(at, radius, Color32::WHITE)
                .with_blur_width(blur)
                .with_texture(face, uv),
        );
    }
}

/// An inset band: the layer's colour at the edge the offset comes from,
/// the background over the box moved by it.
fn band(
    painter: &Painter,
    rect: Rect,
    radius: CornerRadius,
    fill: (Rgba, Option<TextureId>),
    layer: &Layer,
) {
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
    background(&painter, moved, corners, fill, rect, layer.blur * BLUR);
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

/// How far `at` lies inside `rect` rounded by `corners`: its distance to
/// the nearest edge, negative outside.
pub fn depth(rect: Rect, corners: CornerRadius, at: Pos2) -> f32 {
    let p = at - rect.center();
    let corner = match (p.x > 0.0, p.y > 0.0) {
        (false, false) => corners.nw,
        (true, false) => corners.ne,
        (false, true) => corners.sw,
        (true, true) => corners.se,
    };
    let r = f32::from(corner).min(rect.width().min(rect.height()) / 2.0);
    let q = p.abs() - rect.size() / 2.0 + Vec2::splat(r);
    r - q.x.max(q.y).min(0.0) - q.max(Vec2::ZERO).length()
}

/// How much of an inset shadow blurred `blur` covers a point `depth`
/// inside the edge, as CSS blurs it: the outside of a straight edge
/// through a Gaussian of σ = blur / 2.
pub fn inset_cover(depth: f32, blur: f32) -> f32 {
    if blur <= 0.0 {
        return if depth < 0.0 { 1.0 } else { 0.0 };
    }
    let sigma = f64::from(blur) / 2.0;
    (0.5 * erfc(f64::from(depth) / (sigma * core::f64::consts::SQRT_2))) as f32
}

/// The complementary error function, to 1.5e-7 (Abramowitz and Stegun,
/// 7.1.26).
fn erfc(x: f64) -> f64 {
    let z = x.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * z);
    let poly = t
        * (0.254_829_592
            + t * (-0.284_496_736
                + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
    let tail = poly * (-z * z).exp();
    if x >= 0.0 { tail } else { 2.0 - tail }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::{STAGE, STUDIO, Shadows};

    #[test]
    fn depth_measures_to_the_nearest_edge_round_the_corners() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 50.0));
        let corners = CornerRadius {
            nw: 10,
            ne: 0,
            sw: 0,
            se: 40,
        };
        assert_eq!(depth(rect, corners, pos2(50.0, 25.0)), 25.0);
        assert_eq!(depth(rect, corners, pos2(50.0, 0.0)), 0.0);
        assert_eq!(depth(rect, corners, pos2(50.0, -3.0)), -3.0);
        assert_eq!(
            depth(rect, corners, pos2(100.0, 0.0)),
            0.0,
            "a square corner"
        );
        let round = depth(rect, corners, pos2(0.0, 0.0));
        assert!((round + 10.0 * (2f32.sqrt() - 1.0)).abs() < 1e-4, "{round}");
        // A radius past half the box is held to it.
        let far = depth(rect, corners, pos2(100.0, 50.0));
        assert!((far + 25.0 * (2f32.sqrt() - 1.0)).abs() < 1e-4, "{far}");
    }

    #[test]
    fn an_inset_shadow_covers_half_at_the_edge_and_fades_inside() {
        assert!((inset_cover(0.0, 18.0) - 0.5).abs() < 1e-6);
        for d in [1.0, 4.0, 9.0, 20.0] {
            let sum = inset_cover(d, 18.0) + inset_cover(-d, 18.0);
            assert!((sum - 1.0).abs() < 1e-6, "{d}: {sum}");
        }
        // One σ in: the Gaussian's tail past one σ.
        assert!((inset_cover(9.0, 18.0) - 0.158_655).abs() < 1e-5);
        assert!(inset_cover(27.0, 18.0) < 0.002);
        assert_eq!(inset_cover(1.0, 0.0), 0.0);
        assert_eq!(inset_cover(-1.0, 0.0), 1.0);
    }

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
