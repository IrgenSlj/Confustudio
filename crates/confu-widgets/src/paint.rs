//! Paint for the device's own parts, as the sheets draw them: a box with
//! its shadows, a screw, and the settings gear; and a way to move what
//! is painted once it is.
//!
//! A sheet's shadow is a CSS box shadow. Its outer layers are blurred
//! rounded boxes under the box. egui has no inner shadow, so the inset
//! layers the sheets use are drawn in three kinds:
//! - a line, an offset with no blur or spread: the layer's colour over a
//!   band at the edge it comes from, then the box's own fill over the box
//!   moved by the offset, inside that band; it keeps the box's corners;
//! - a soft shadow, any layer with a blur: drawn as CSS draws it, all the
//!   way round the box, from a small texture of its corners and edges;
//! - a ring, a spread with no offset or blur: a stroke inside the edge.
//!
//! The band trick wants an opaque fill and bands that do not overlap: at
//! most one band layer from each edge, which the sheets keep (tested).

use std::sync::Arc;

use egui::emath::TSTransform;
use egui::epaint::tessellator::path::rounded_rectangle;
use egui::epaint::{CornerRadius, Mesh, RectShape, RoundedRect, Shape, Stroke, StrokeKind, Vertex};
use egui::layers::ShapeIdx;
use egui::{
    Color32, ColorImage, FontId, Galley, Id, Painter, Pos2, Rect, TextureHandle, TextureId,
    TextureOptions, Ui, Vec2, pos2, vec2,
};

use crate::style::colour;
use crate::tokens::{Layer, Rgba, Tokens};

/// `words` whole on one line, in smaller type where they are longer than
/// `wide`: a name is read, never cut.
pub fn fitted(
    painter: &Painter,
    words: String,
    (font, ink): (FontId, Color32),
    wide: f32,
) -> Arc<Galley> {
    let whole = painter.layout_no_wrap(words.clone(), font.clone(), ink);
    if whole.size().x <= wide {
        return whole;
    }
    // Glyphs land on whole pixels, so a line a little under the width.
    let size = font.size * wide / whole.size().x * 0.97;
    painter.layout_no_wrap(words, FontId::new(size, font.family), ink)
}

/// Paints what `draw` paints on `ui`'s layer, then moves and scales it
/// all by `by`: shapes built once in a place of their own stand anywhere,
/// at any swell, never built again nor laid out. Only the shapes move:
/// not what clips them, nor what fingers land on.
pub fn moved<R>(ui: &Ui, by: TSTransform, draw: impl FnOnce(&Ui) -> R) -> R {
    let layer = ui.layer_id();
    let first = ui
        .ctx()
        .graphics(|g| g.get(layer).map_or(0, |l| l.next_idx().0));
    let drawn = draw(ui);
    if by != TSTransform::IDENTITY {
        ui.ctx().graphics_mut(|g| {
            let list = g.entry(layer);
            for i in first..list.next_idx().0 {
                list.mutate_shape(ShapeIdx(i), |c| c.shape.transform(by));
            }
        });
    }
    drawn
}

/// CSS blurs with a Gaussian of σ = blur / 2; egui ramps linearly. A ramp
/// as wide as the Gaussian's 10–90 % span, 2.56 σ over 0.8, matches it.
pub(crate) const BLUR: f32 = 1.6;

/// How an inset layer is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inset {
    /// A sharp band at the top or bottom edge.
    Band,
    /// A blurred shadow all round.
    Soft,
    /// A stroke inside the edge.
    Ring,
}

impl Inset {
    /// How `layer` is drawn, or `None` if it is not one of the kinds.
    pub fn of(layer: &Layer) -> Option<Self> {
        if !layer.inset {
            return None;
        }
        if layer.blur > 0.0 {
            return Some(Self::Soft);
        }
        match (layer.offset, layer.spread) {
            ([x, y], s) if x == 0.0 && y != 0.0 && s <= 0.0 => Some(Self::Band),
            ([x, y], s) if x == 0.0 && y == 0.0 && s > 0.0 => Some(Self::Ring),
            _ => None,
        }
    }
}

/// How far `shadow`'s sharp outer layers hang under its box: a raised
/// key's side.
pub fn hang(shadow: &[Layer]) -> f32 {
    (shadow.iter())
        .filter(|l| !l.inset && l.blur == 0.0)
        .map(|l| l.offset[1] + l.spread)
        .fold(0.0, f32::max)
}

/// A key's face in its `slot`: the slot holds the face and the side its
/// `shadow` hangs under it, so the floor shows as much under a key as
/// round it. A key that stands with a side as `raised`'s and has lost
/// some, pressed in, sinks by as much.
pub fn face_in(slot: Rect, shadow: &[Layer], raised: &[Layer]) -> Rect {
    let side = hang(shadow);
    let sunk = (hang(raised) - side).max(0.0);
    Rect::from_min_max(slot.min + vec2(0.0, sunk), slot.max - vec2(0.0, side))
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
    background(painter, rect, radius, (fill, face), rect);
    // A band repaints the background inside it, so the bands go first;
    // the rest lie over them in the sheet's order, the first on top.
    let inset = || shadow.iter().rev().filter(|l| l.inset);
    for layer in inset().filter(|l| Inset::of(l) == Some(Inset::Band)) {
        band(painter, rect, radius, (fill, face), layer);
    }
    for layer in inset() {
        match Inset::of(layer) {
            Some(Inset::Soft) => soft(painter, rect, radius, layer),
            Some(Inset::Ring) => {
                let stroke = Stroke::new(layer.spread, colour(layer.colour));
                painter.rect_stroke(rect, radius, stroke, StrokeKind::Inside);
            }
            Some(Inset::Band) | None => {}
        }
    }
}

/// `tint` over a rounded box, read at its middle and round its edge and
/// even between them: a light that falls from one side, or out from the
/// middle. The box under it keeps its smooth edge.
pub fn shaded(painter: &Painter, rect: Rect, radius: CornerRadius, tint: impl Fn(Pos2) -> Color32) {
    let mut edge = Vec::new();
    rounded_rectangle(&mut edge, RoundedRect::new(rect.shrink(0.5), radius));
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.center(), tint(rect.center()));
    let n = edge.len() as u32;
    for (i, &at) in (0_u32..).zip(&edge) {
        mesh.colored_vertex(at, tint(at));
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(mesh);
}

/// `fill` and `face` over `at`, the face laid as it lies over the box `of`.
fn background(
    painter: &Painter,
    at: Rect,
    radius: CornerRadius,
    (fill, face): (Rgba, Option<TextureId>),
    of: Rect,
) {
    painter.rect_filled(at, radius, colour(fill));
    if let Some(face) = face {
        let place = |p: Pos2| ((p - of.min) / of.size()).to_pos2();
        let uv = Rect::from_min_max(place(at.min), place(at.max));
        painter.add(RectShape::filled(at, radius, Color32::WHITE).with_texture(face, uv));
    }
}

/// An inset band: the layer's colour at the edge the offset comes from,
/// the background over the box moved by it. A see-through box shows what
/// is laid twice, so there the band is painted alone.
fn band(
    painter: &Painter,
    rect: Rect,
    radius: CornerRadius,
    fill: (Rgba, Option<TextureId>),
    layer: &Layer,
) {
    let dy = layer.offset[1];
    if painter.opacity() < 1.0 || fill.0.a < u8::MAX {
        painter.add(crescent(rect, radius, layer));
        return;
    }
    let reach = dy.abs() - layer.spread + f32::from(radius_max(radius));
    let clip = if dy > 0.0 {
        Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + reach))
    } else {
        Rect::from_min_max(pos2(rect.min.x, rect.max.y - reach), rect.max)
    };
    let painter = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
    painter.rect_filled(rect, radius, colour(layer.colour));
    let (moved, corners) = grow(rect.translate(vec2(0.0, dy)), radius, layer.spread);
    background(&painter, moved, corners, fill, rect);
}

/// The steps a band's outline takes round a corner.
const ROUND: u8 = 8;

/// What an inset band shows of its layer: the part of the box outside the
/// box moved by its offset, along the bottom edge or the top.
fn crescent(rect: Rect, radius: CornerRadius, layer: &Layer) -> Mesh {
    let dy = layer.offset[1];
    let (moved, corners) = grow(rect.translate(vec2(0.0, dy)), radius, layer.spread);
    let low = dy < 0.0;
    // How far the outline of `r` lies in from its low or high edge at `x`.
    let edge = |r: Rect, c: CornerRadius, x: f32| {
        let (left, right) = if low { (c.sw, c.se) } else { (c.nw, c.ne) };
        let inset = |radius: u8, from: f32| {
            let radius = f32::from(radius);
            let d = (radius - from).clamp(0.0, radius);
            radius - (radius * radius - d * d).sqrt()
        };
        let inset = inset(left, x - r.left()).max(inset(right, r.right() - x));
        if low {
            r.bottom() - inset
        } else {
            r.top() + inset
        }
    };
    let (left, right) = if low {
        (radius.sw, radius.se)
    } else {
        (radius.nw, radius.ne)
    };
    let step = |i: u8| f32::from(i) / f32::from(ROUND);
    let xs = (0..=ROUND)
        .map(|i| rect.left() + f32::from(left) * step(i))
        .chain((0..=ROUND).map(|i| rect.right() - f32::from(right) * (1.0 - step(i))));
    let mut mesh = Mesh::default();
    for (i, x) in (0_u32..).zip(xs) {
        let outer = edge(rect, radius, x);
        let inner = edge(moved, corners, x);
        let inner = if low {
            inner.min(outer)
        } else {
            inner.max(outer)
        };
        mesh.colored_vertex(pos2(x, outer), colour(layer.colour));
        mesh.colored_vertex(pos2(x, inner), colour(layer.colour));
        if i > 0 {
            let at = 2 * i;
            mesh.add_triangle(at - 2, at - 1, at);
            mesh.add_triangle(at - 1, at + 1, at);
        }
    }
    mesh
}

/// A soft inset layer's texture at one density: its corners and edges,
/// with one row and one column through the middle that stretch over the
/// rest of the box. Kept from frame to frame in the context's memory.
#[derive(Clone)]
struct Soft {
    /// The density it was drawn at, and the last other one asked for and
    /// in which frame: one asked for again in a later frame has settled,
    /// so a pinch does not redraw it every frame.
    scale: f32,
    wanted: (f32, u64),
    /// The pixels from its edge to the middle row and column, across and
    /// down.
    corner: [usize; 2],
    texture: TextureHandle,
}

/// A soft inset `layer` over `rect` rounded by `radius`.
fn soft(painter: &Painter, rect: Rect, radius: CornerRadius, layer: &Layer) {
    let ctx = painter.ctx();
    let ppp = ctx.pixels_per_point();
    let zone = soft_zone(layer, radius).min(rect.size() / 2.0);
    let c = layer.colour;
    let look = [
        layer.offset[0],
        layer.offset[1],
        layer.blur,
        layer.spread,
        zone.x,
        zone.y,
    ];
    let id = Id::unique((
        "soft-inset",
        [c.r, c.g, c.b, c.a],
        radius,
        look.map(f32::to_bits),
    ));
    let frame = ctx.cumulative_frame_nr();
    let mut kept = ctx.data(|d| d.get_temp::<Soft>(id));
    let redraw = match &mut kept {
        None => true,
        Some(kept) if kept.scale == ppp => false,
        Some(kept) if kept.wanted.0 == ppp => kept.wanted.1 != frame,
        Some(kept) => {
            // Its next frame tells whether the density has settled.
            kept.wanted = (ppp, frame);
            ctx.request_repaint();
            false
        }
    };
    let kept = match kept {
        Some(kept) if !redraw => kept,
        _ => {
            let (image, corner) = soft_image(layer, radius, zone, ppp);
            let texture = ctx.load_texture("soft-inset", image, TextureOptions::LINEAR);
            Soft {
                scale: ppp,
                wanted: (ppp, frame),
                corner,
                texture,
            }
        }
    };
    let [cx, cy] = kept.corner.map(|c| c as f32);
    let (inx, iny) = (cx / kept.scale, cy / kept.scale);
    let xs = [
        rect.left(),
        rect.left() + inx,
        rect.right() - inx,
        rect.right(),
    ];
    let ys = [
        rect.top(),
        rect.top() + iny,
        rect.bottom() - iny,
        rect.bottom(),
    ];
    let us = [0.0, cx, cx + 1.0, 2.0 * cx + 1.0].map(|u| u / (2.0 * cx + 1.0));
    let vs = [0.0, cy, cy + 1.0, 2.0 * cy + 1.0].map(|v| v / (2.0 * cy + 1.0));
    let mut mesh = Mesh::with_texture(kept.texture.id());
    for (y, v) in ys.into_iter().zip(vs) {
        for (x, u) in xs.into_iter().zip(us) {
            mesh.vertices.push(Vertex {
                pos: pos2(x, y),
                uv: pos2(u, v),
                color: Color32::WHITE,
            });
        }
    }
    for j in 0..3 {
        for i in 0..3 {
            let a = j * 4 + i;
            mesh.add_triangle(a, a + 1, a + 5);
            mesh.add_triangle(a, a + 5, a + 4);
        }
    }
    painter.add(mesh);
    ctx.data_mut(|d| d.insert_temp(id, kept));
}

/// How far in from a box's edge a soft inset `layer` changes: past its
/// corners, its offset and spread, and three of its blur's spreads.
fn soft_zone(layer: &Layer, radius: CornerRadius) -> Vec2 {
    let [x, y] = layer.offset.map(f32::abs);
    let reach = f32::from(radius_max(radius)) + x.max(y) + layer.spread.max(0.0);
    Vec2::splat(reach + 1.5 * layer.blur + 1.0)
}

/// A soft inset `layer` at `scale` pixels a point: a box `zone` from each
/// edge to its middle, as CSS draws it, the layer's colour outside the
/// box moved by its offset and shrunk by its spread, blurred, inside the
/// box. And the pixels from its edge to the middle row and column.
fn soft_image(
    layer: &Layer,
    radius: CornerRadius,
    zone: Vec2,
    scale: f32,
) -> (ColorImage, [usize; 2]) {
    let corner = [zone.x, zone.y].map(|z| (z * scale - 0.5).floor().max(0.0) as usize);
    let [w, h] = corner.map(|c| 2 * c + 1);
    let edge = Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32) / scale);
    let (hole, holes) = grow(edge.translate(offset(layer)), radius, -layer.spread);
    let ink = colour(layer.colour);
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let p = pos2(x as f32 + 0.5, y as f32 + 0.5) / scale;
            let inside = (depth(edge, radius, p) * scale + 0.5).clamp(0.0, 1.0);
            let shade = inset_cover(depth(hole, holes, p), layer.blur);
            pixels.push(ink.gamma_multiply(inside * shade));
        }
    }
    (ColorImage::new([w, h], pixels), corner)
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

/// A screw at `centre`, its slot cross turned `angle` degrees: `body`'s
/// colour lit by the sheen from the upper left, set into the body.
pub fn screw(painter: &Painter, centre: Pos2, angle: f32, body: Rgba, tokens: &Tokens) {
    let c = &tokens.colours;
    let rect = Rect::from_center_size(centre, Vec2::splat(SCREW));
    let round = CornerRadius::same(crate::style::round(SCREW / 2.0));
    rounded_box(painter, rect, round, body, &tokens.shadows.screw);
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

/// A gear: teeth round a rim and a hole through the middle, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gear {
    /// How many teeth.
    pub teeth: u16,
    /// From the centre to the teeth's flat tops.
    pub tip: f32,
    /// From the centre to the floor between them.
    pub root: f32,
    /// The hole's radius.
    pub hole: f32,
}

/// A tooth's flat top, as a share of the pitch from one tooth to the next.
const TOOTH_TOP: f32 = 0.36;
/// Each of its sloped sides, the same way; the floor takes the rest.
const TOOTH_FLANK: f32 = 0.14;
/// The bevel ring, inside the floor between the teeth.
const BEVEL_IN: f32 = 4.0;
const BEVEL_WIDTH: f32 = 1.5;
/// Its drop shadow, as `drop-shadow(1px 3px 2px #00000040)`.
const CAST: Vec2 = vec2(1.0, 3.0);
const CAST_BLUR: f32 = 2.0;
const CAST_COLOUR: Rgba = Rgba::hex(0x00_00_00_40);

impl Gear {
    /// Its outline round `centre`, a floor to the right: each tooth a
    /// flat-topped trapezoid, every point at a larger angle than the last,
    /// so a ray from the centre crosses it once.
    pub fn outline(&self, centre: Pos2) -> Vec<Pos2> {
        let pitch = core::f32::consts::TAU / f32::from(self.teeth);
        let (top, foot) = (TOOTH_TOP / 2.0, TOOTH_TOP / 2.0 + TOOTH_FLANK);
        let corners = [
            (-foot, self.root),
            (-top, self.tip),
            (top, self.tip),
            (foot, self.root),
        ];
        let tooth = |k: u16| {
            corners.map(|(along, radius)| {
                let angle = (f32::from(k) + 0.5 + along) * pitch;
                centre + radius * vec2(angle.cos(), angle.sin())
            })
        };
        (0..self.teeth).flat_map(tooth).collect()
    }
}

/// The ring from the circle `hole` round `centre` out to `outline`, which
/// a ray from the centre crosses once, in `fill`.
fn ring(centre: Pos2, hole: f32, outline: &[Pos2], fill: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    for &p in outline {
        mesh.colored_vertex(centre + (p - centre).normalized() * hole, fill);
        mesh.colored_vertex(p, fill);
    }
    let n = outline.len() as u32;
    for i in 0..n {
        let j = (i + 1) % n;
        mesh.add_triangle(2 * i, 2 * i + 1, 2 * j + 1);
        mesh.add_triangle(2 * i, 2 * j + 1, 2 * j);
    }
    mesh
}

/// The settings gear at `centre` in the theme's gear colour, a bevel ring
/// inside its teeth, and its shadow on what lies under it.
pub fn gear(painter: &Painter, gear: &Gear, centre: Pos2, tokens: &Tokens) {
    let c = &tokens.colours;
    let cast = colour(CAST_COLOUR);
    let shade = gear.outline(centre + CAST);
    painter.add(ring(centre + CAST, gear.hole, &shade, cast));
    // egui blurs no shapes: a soft line along the shadow's edge stands in.
    painter.add(Shape::closed_line(
        shade,
        Stroke::new(CAST_BLUR, cast.gamma_multiply(0.5)),
    ));
    let body = colour(c.settings);
    let outline = gear.outline(centre);
    painter.add(ring(centre, gear.hole, &outline, body));
    // A line along each edge smooths it; the mesh alone is jagged.
    let edge = Stroke::new(0.5, body);
    painter.add(Shape::closed_line(outline, edge));
    painter.circle_stroke(centre, gear.hole, edge);
    let bevel = Stroke::new(BEVEL_WIDTH, colour(c.settings_bevel));
    painter.circle_stroke(centre, gear.root - BEVEL_IN, bevel);
}

/// How far `at` lies inside `rect` rounded by `corners`: its distance to
/// the nearest edge, negative outside.
pub fn depth(rect: Rect, corners: CornerRadius, at: Pos2) -> f32 {
    let radii = [corners.nw, corners.ne, corners.se, corners.sw].map(f32::from);
    deep(rect, radii, at)
}

/// [`depth`], the radii clockwise from the top left.
pub(crate) fn deep(rect: Rect, [nw, ne, se, sw]: [f32; 4], at: Pos2) -> f32 {
    let p = at - rect.center();
    let corner = match (p.x > 0.0, p.y > 0.0) {
        (false, false) => nw,
        (true, false) => ne,
        (false, true) => sw,
        (true, true) => se,
    };
    let r = corner.min(rect.width().min(rect.height()) / 2.0);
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

    fn well(theme: &str) -> Layer {
        let tokens = Tokens::built_in(theme).expect("the built-in tokens read");
        let soft = tokens
            .shadows
            .well
            .iter()
            .find(|l| Inset::of(l) == Some(Inset::Soft));
        *soft.expect("a well's shadow is soft")
    }

    #[test]
    fn a_soft_inset_shades_every_side_and_most_from_its_offset() {
        let layer = well(STUDIO);
        let radius = CornerRadius::same(6);
        let zone = soft_zone(&layer, radius);
        let (image, [cx, cy]) = soft_image(&layer, radius, zone, 2.0);
        let [w, h] = image.resolution();
        assert_eq!([w, h], [2 * cx + 1, 2 * cy + 1]);
        let alpha = |x: usize, y: usize| image.pixels()[y * w + x].a();
        // The middle row stretches down the whole box: its ends are the
        // sides, shaded alike, as the top and bottom are not.
        let (left, right) = (alpha(1, cy), alpha(w - 2, cy));
        assert!(left > 0 && left == right, "{left} {right}");
        let (top, bottom) = (alpha(cx, 1), alpha(cx, h - 2));
        assert!(top > left && left > bottom, "{top} {left} {bottom}");
        assert_eq!(alpha(cx, cy), 0, "the middle is clear");
        assert_eq!(alpha(0, 0), 0, "outside the rounded corner");
    }

    #[test]
    fn a_soft_inset_is_drawn_once_a_density() {
        let ctx = egui::Context::default();
        let layer = well(STUDIO);
        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(300.0, 60.0));
        let frame = |ppp: f32| {
            let mut input = egui::RawInput::default();
            let root = input.viewports.entry(egui::ViewportId::ROOT).or_default();
            root.native_pixels_per_point = Some(ppp);
            let mut output = ctx.run_ui(input, |ui| {
                // Two boxes alike share one texture.
                for dx in [0.0, 400.0] {
                    let at = rect.translate(vec2(dx, 0.0));
                    rounded_box(
                        ui.painter(),
                        at,
                        CornerRadius::same(6),
                        Rgba::hex(0xbab8b5ff),
                        &[layer],
                    );
                }
            });
            let drawn = (output.textures_delta.set.iter())
                .filter(|entry| *entry.0 != TextureId::default())
                .count();
            output.textures_delta.clear();
            let again = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            (drawn, again.is_zero())
        };
        assert_eq!(frame(2.0).0, 1);
        // egui asks for a second frame of its own as it starts.
        assert_eq!(frame(2.0).0, 0, "kept");
        assert_eq!(frame(2.0), (0, false), "at rest");
        assert_eq!(
            frame(2.5),
            (0, true),
            "the old one stretches, and a frame comes"
        );
        assert_eq!(frame(2.5).0, 1, "settled");
        assert_eq!(frame(2.5), (0, false), "and then it rests");
    }

    #[test]
    fn a_keys_face_leaves_its_side_room_in_its_slot() {
        for theme in [STUDIO, "stage"] {
            let s = Tokens::built_in(theme)
                .expect("the built-in tokens read")
                .shadows;
            let (raise, press) = (hang(&s.raise), hang(&s.press));
            assert!(raise > press && press > 0.0, "{theme}: {raise} {press}");
            let slot = Rect::from_min_size(pos2(0.0, 100.0), vec2(80.0, 77.0));
            let up = face_in(slot, &s.raise, &s.raise);
            assert_eq!([up.top(), up.bottom() + raise], [slot.top(), slot.bottom()]);
            let down = face_in(slot, &s.press, &s.raise);
            assert_eq!(down.height(), up.height(), "pressed, it sinks whole");
            assert_eq!(down.bottom() + press, slot.bottom());
            assert_eq!(face_in(slot, &[], &[]), slot);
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
