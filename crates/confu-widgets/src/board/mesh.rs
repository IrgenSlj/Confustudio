//! Boxes as meshes. A box is rings of points round its rounded outline,
//! grown or shrunk, every ring the same number of points so that one ring
//! stitches to the next; the innermost fans to a centre. A fill colours
//! each point: solid, from the board's ramp texture for linear and radial
//! gradients, by angle for conic ones. Edges fade over a ring pair one
//! pixel apart, a shadow's over its blur.

use egui::epaint::{Mesh, Vertex};
use egui::{Color32, Pos2, Rect, TextureId, Vec2, pos2, vec2};

use super::{Fill, Ramp, Ring};
use crate::paint::deep;
use crate::tokens::{Layer, Rgba};

pub(crate) use crate::paint::BLUR;

/// The ramp texture's width, in texels: a ramp's resolution.
pub(crate) const WIDTH: usize = 1024;

/// The board's ramp texture: a white row, then one row a ramp.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Atlas {
    pub id: TextureId,
    pub rows: usize,
}

impl Atlas {
    /// Where `t` along ramp `row` lies on the texture.
    fn uv(self, row: usize, t: f32) -> Pos2 {
        let w = WIDTH as f32;
        pos2(
            (0.5 + t * (w - 1.0)) / w,
            (row as f32 + 0.5) / self.rows as f32,
        )
    }

    fn white(self) -> Pos2 {
        self.uv(0, 0.0)
    }
}

/// What every look's mesh needs: the edge fade, the zoom, the texture.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pen {
    pub feather: f32,
    pub ppp: f32,
    pub atlas: Atlas,
}

/// `c` premultiplied, its opacity times `alpha`.
pub(crate) fn premul(c: Rgba, alpha: f32) -> Color32 {
    let a = (f32::from(c.a) * alpha.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, a)
}

/// A rounded box, its radii fitted as CSS fits them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Round {
    pub rect: Rect,
    /// Top left, top right, bottom right, bottom left.
    pub radii: [f32; 4],
}

impl Round {
    pub(crate) fn new(rect: Rect, radii: [f32; 4]) -> Self {
        let rect = Rect::from_center_size(rect.center(), rect.size().max(Vec2::ZERO));
        let [tl, tr, br, bl] = radii.map(|r| r.max(0.0));
        let (w, h) = (rect.width(), rect.height());
        let fit = [w / (tl + tr), w / (bl + br), h / (tl + bl), h / (tr + br)]
            .into_iter()
            .filter(|f| f.is_finite())
            .fold(1.0f32, f32::min);
        Self {
            rect,
            radii: [tl, tr, br, bl].map(|r| r * fit),
        }
    }

    /// Grown by `d` all round; a corner keeps a zero radius.
    fn grow(self, d: f32) -> Self {
        let radii = self
            .radii
            .map(|r| if r > 0.0 { (r + d).max(0.0) } else { 0.0 });
        Self::new(self.rect.expand(d), radii)
    }

    /// How far `p` lies inside the box: negative outside.
    fn depth(self, p: Pos2) -> f32 {
        deep(self.rect, self.radii, p)
    }

    /// `p`, moved inside the box if it is out.
    fn inside(self, p: Pos2) -> Pos2 {
        let r = self.rect;
        let p = p.clamp(r.min, r.max);
        let [tl, tr, br, bl] = self.radii;
        let corners = [
            (pos2(r.left() + tl, r.top() + tl), tl, vec2(-1.0, -1.0)),
            (pos2(r.right() - tr, r.top() + tr), tr, vec2(1.0, -1.0)),
            (pos2(r.right() - br, r.bottom() - br), br, vec2(1.0, 1.0)),
            (pos2(r.left() + bl, r.bottom() - bl), bl, vec2(-1.0, 1.0)),
        ];
        for (c, radius, side) in corners {
            let d = p - c;
            if d.x * side.x > 0.0 && d.y * side.y > 0.0 && d.length() > radius {
                return c + d.normalized() * radius;
            }
        }
        p
    }

    /// The outline's points, clockwise from the top left corner's start:
    /// `arc` steps round each corner and `split` points inside the top and
    /// bottom, then the sides.
    fn ring(self, (arc, split): (usize, [usize; 2]), out: &mut Vec<Pos2>) {
        use std::f32::consts::{FRAC_PI_2, PI};
        let r = self.rect;
        let [tl, tr, br, bl] = self.radii;
        let corners = [
            (pos2(r.left() + tl, r.top() + tl), tl, PI),
            (pos2(r.right() - tr, r.top() + tr), tr, PI + FRAC_PI_2),
            (pos2(r.right() - br, r.bottom() - br), br, 0.0),
            (pos2(r.left() + bl, r.bottom() - bl), bl, FRAC_PI_2),
        ];
        for (k, (c, radius, from)) in corners.into_iter().enumerate() {
            for i in 0..=arc {
                let a = from + FRAC_PI_2 * i as f32 / arc as f32;
                out.push(c + vec2(a.cos(), a.sin()) * radius);
            }
            let end = *out.last().unwrap_or(&c);
            let (next, nr, nfrom) = corners[(k + 1) % 4];
            let start = next + vec2(nfrom.cos(), nfrom.sin()) * nr;
            let n = split[k % 2];
            for i in 1..=n {
                out.push(end.lerp(start, i as f32 / (n + 1) as f32));
            }
        }
    }
}

/// Steps round a corner for the box's largest radius at `ppp`, at least
/// `least`.
fn arcs(round: Round, ppp: f32, least: usize) -> usize {
    let r = round.radii.into_iter().fold(0.0, f32::max) * ppp;
    ((r.sqrt() * 1.2).ceil() as usize).clamp(least.max(1), 48)
}

/// Points inside each edge, one about every `step` points.
fn splits(round: Round, step: f32) -> [usize; 2] {
    let along = |len: f32| (len / step).floor().max(0.0) as usize;
    [along(round.rect.width()), along(round.rect.height())]
}

/// Rings stitched in order: each ring's points and how each is coloured.
struct Rings<'a> {
    mesh: &'a mut Mesh,
    shape: (usize, [usize; 2]),
    points: Vec<Pos2>,
    /// The first vertex of the ring before.
    last: Option<u32>,
}

impl<'a> Rings<'a> {
    fn new(mesh: &'a mut Mesh, shape: (usize, [usize; 2])) -> Self {
        Self {
            mesh,
            shape,
            points: Vec::new(),
            last: None,
        }
    }

    /// Adds `round`'s outline as the next ring, each point moved by
    /// `place` and then coloured by `paint`.
    fn ring(
        &mut self,
        round: Round,
        place: impl Fn(usize, Pos2) -> Pos2,
        paint: impl Fn(Pos2) -> (Color32, Pos2),
    ) {
        self.points.clear();
        round.ring(self.shape, &mut self.points);
        let first = self.mesh.vertices.len() as u32;
        for (i, &p) in self.points.iter().enumerate() {
            let pos = place(i, p);
            let (color, uv) = paint(pos);
            self.mesh.vertices.push(Vertex { pos, uv, color });
        }
        let n = self.points.len() as u32;
        if let Some(last) = self.last {
            for i in 0..n {
                let j = (i + 1) % n;
                let (a, b, c, d) = (last + i, last + j, first + i, first + j);
                self.mesh.indices.extend_from_slice(&[a, b, c, b, d, c]);
            }
        }
        self.last = Some(first);
    }

    /// Closes the last ring with a fan to `centre`.
    fn fan(&mut self, centre: Pos2, paint: impl Fn(Pos2) -> (Color32, Pos2)) {
        let Some(last) = self.last else { return };
        let n = self.mesh.vertices.len() as u32 - last;
        let (color, uv) = paint(centre);
        let c = self.mesh.vertices.len() as u32;
        self.mesh.vertices.push(Vertex {
            pos: centre,
            uv,
            color,
        });
        for i in 0..n {
            self.mesh
                .indices
                .extend_from_slice(&[last + i, last + (i + 1) % n, c]);
        }
    }

    /// Closes the last ring with a fan to `centre`, the centre coloured
    /// for each triangle as its two outer points are on average.
    fn fan_each(&mut self, centre: Pos2) {
        let Some(last) = self.last else { return };
        let n = self.mesh.vertices.len() as u32 - last;
        for i in 0..n {
            let (a, b) = (last + i, last + (i + 1) % n);
            let (va, vb) = (
                self.mesh.vertices[a as usize],
                self.mesh.vertices[b as usize],
            );
            let c = self.mesh.vertices.len() as u32;
            let color = va.color.lerp_to_gamma(vb.color, 0.5);
            self.mesh.vertices.push(Vertex {
                pos: centre,
                uv: va.uv,
                color,
            });
            self.mesh.indices.extend_from_slice(&[a, b, c]);
        }
    }
}

/// How one fill colours a point.
fn paint(pen: Pen, round: Round, fill: &Fill, alpha: f32) -> impl Fn(Pos2) -> (Color32, Pos2) + '_ {
    let at = round.rect.min;
    let white = Color32::from_white_alpha((alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
    let clear = pen.atlas.white();
    move |p: Pos2| match fill {
        Fill::Solid(c) => (premul(*c, alpha), clear),
        Fill::Linear { from, along, ramp } => {
            let t = (p - (at + *from)).dot(*along);
            (white, pen.atlas.uv(usize::from(*ramp) + 1, t))
        }
        Fill::Radial { at: c, radii, ramp } => {
            let d = (p - (at + *c)) / radii.max(Vec2::splat(1e-3));
            (white, pen.atlas.uv(usize::from(*ramp) + 1, d.length()))
        }
        Fill::Conic { at: c, from, ramp } => {
            let d = p - (at + *c);
            let turn = d.x.atan2(-d.y) - from;
            (
                ramp.at(
                    turn.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU,
                    alpha,
                ),
                clear,
            )
        }
        Fill::Hatch(_) | Fill::Dots { .. } => (Color32::TRANSPARENT, clear),
    }
}

/// Fills `round` with `fill`, its edge fading over `edge` points.
pub(crate) fn fill(mesh: &mut Mesh, pen: Pen, round: Round, fill: &Fill, edge: f32, alpha: f32) {
    if let Fill::Dots {
        at,
        pitch,
        radius,
        ink,
    } = fill
    {
        return dots(
            mesh,
            pen,
            round,
            (*at, *pitch, *radius),
            premul(*ink, alpha),
        );
    }
    let colour = paint(pen, round, fill, alpha);
    let fade = |p: Pos2| (Color32::TRANSPARENT, colour(p).1);
    let (centre, shape) = match fill {
        // A linear ramp is exact over any triangle; a radial one along
        // each ray from its centre, so it fans from there.
        Fill::Radial { at, .. } | Fill::Conic { at, .. } => {
            let least = if matches!(fill, Fill::Conic { .. }) {
                32
            } else {
                6
            };
            let shape = (arcs(round, pen.ppp, least), splits(round, 3.0));
            (round.inside(round.rect.min + *at), shape)
        }
        _ => (round.rect.center(), (arcs(round, pen.ppp, 1), [0, 0])),
    };
    let mut rings = Rings::new(mesh, shape);
    rings.ring(round.grow(edge / 2.0), |_, p| p, fade);
    let inner = round.grow(-edge / 2.0);
    // A centre off the middle stays inside the inner ring.
    let centre = inner.inside(centre);
    rings.ring(inner, |_, p| p, &colour);
    match fill {
        Fill::Conic { .. } => rings.fan_each(centre),
        _ => rings.fan(centre, &colour),
    }
}

/// A shadow under `round`.
pub(crate) fn shadow(mesh: &mut Mesh, pen: Pen, round: Round, layer: &Layer, alpha: f32) {
    let r = Round::new(
        round.rect.translate(vec2(layer.offset[0], layer.offset[1])),
        round.radii,
    );
    let r = r.grow(layer.spread);
    let w = (layer.blur * BLUR).max(pen.feather);
    let peak = peak(r.rect.size(), layer.blur);
    let ink = premul(layer.colour, alpha * peak);
    let white = pen.atlas.white();
    let mut rings = Rings::new(mesh, (arcs(r, pen.ppp, 1), [0, 0]));
    rings.ring(r.grow(w / 2.0), |_, p| p, |_| (Color32::TRANSPARENT, white));
    rings.ring(r.grow(-w / 2.0), |_, p| p, |_| (ink, white));
    rings.fan(r.rect.center(), |_| (ink, white));
}

/// How strong a box's shadow is at its centre. A box small beside its blur
/// never reaches full strength: CSS blurs with a Gaussian of σ = blur / 2,
/// which there covers erf(half / σ√2) of each side.
fn peak(size: Vec2, blur: f32) -> f32 {
    let reach = |side: f32| match blur {
        0.0 => 1.0,
        b => erf(side / 2.0 * std::f32::consts::SQRT_2 / b),
    };
    reach(size.x) * reach(size.y)
}

/// The error function, to within 2e-4 (Winitzki's approximation).
fn erf(x: f32) -> f32 {
    const A: f32 = 0.147;
    let x2 = x * x;
    let e = (-x2 * (4.0 / std::f32::consts::PI + A * x2) / (1.0 + A * x2)).exp();
    (1.0 - e).max(0.0).sqrt().copysign(x)
}

/// A shadow inside `round`: the band between its outline and its outline
/// moved by the offset and shrunk by the spread, half strength on that
/// second line.
pub(crate) fn inset(mesh: &mut Mesh, pen: Pen, round: Round, layer: &Layer, alpha: f32) {
    let hole = Round::new(
        round.rect.translate(vec2(layer.offset[0], layer.offset[1])),
        round.radii,
    );
    let hole = hole.grow(-layer.spread);
    let w = (layer.blur * BLUR).max(pen.feather);
    let white = pen.atlas.white();
    let ink = |p: Pos2| {
        let cover = (0.5 - hole.depth(p) / w).clamp(0.0, 1.0);
        (premul(layer.colour, alpha * cover), white)
    };
    let f = pen.feather / 2.0;
    let within = round.grow(-f);
    let shape = (arcs(round, pen.ppp, 4), [0, 0]);
    // Each point of the edge and the point where its shadow ends, or the
    // edge again where that is outside; the shadow starts between the two.
    let [mut edge, mut end] = [Vec::new(), Vec::new()];
    within.ring(shape, &mut edge);
    hole.grow(-w / 2.0).ring(shape, &mut end);
    for (end, edge) in end.iter_mut().zip(&edge) {
        if within.depth(*end) < f {
            *end = *edge;
        }
    }
    let start = |i: usize, p: Pos2| {
        let way = end[i] - edge[i];
        let t = (p - edge[i]).dot(way) / way.length_sq().max(f32::EPSILON);
        edge[i] + way * t.clamp(0.0, 1.0)
    };
    let mut rings = Rings::new(mesh, shape);
    rings.ring(round.grow(f), |_, p| p, |_| (Color32::TRANSPARENT, white));
    rings.ring(within, |_, p| p, ink);
    rings.ring(hole.grow(w / 2.0), start, ink);
    rings.ring(within, |i, _| end[i], ink);
}

/// Round dots over `round`.
fn dots(
    mesh: &mut Mesh,
    pen: Pen,
    round: Round,
    (at, pitch, radius): (Vec2, Vec2, f32),
    ink: Color32,
) {
    let white = pen.atlas.white();
    let r = round.rect;
    let first = r.min + at;
    let (nx, ny) = (
        ((r.right() - first.x) / pitch.x).floor() as i32,
        ((r.bottom() - first.y) / pitch.y).floor() as i32,
    );
    // Back to the first whole dot left of and above `first`.
    let back = vec2(
        ((first.x - r.left()) / pitch.x).floor(),
        ((first.y - r.top()) / pitch.y).floor(),
    );
    let start = first - back * pitch;
    let (cols, rows) = (nx + back.x as i32, ny + back.y as i32);
    let f = pen.feather / 2.0;
    for j in 0..=rows {
        for i in 0..=cols {
            let c = start + vec2(i as f32, j as f32) * pitch;
            if (round.inside(c) - c).length() > 0.0 {
                continue;
            }
            let dot = Round::new(
                Rect::from_center_size(c, Vec2::splat(radius * 2.0)),
                [radius; 4],
            );
            let mut rings = Rings::new(mesh, (3, [0, 0]));
            rings.ring(dot.grow(f), |_, p| p, |_| (Color32::TRANSPARENT, white));
            rings.ring(dot.grow(-f), |_, p| p, |_| (ink, white));
            rings.fan(c, |_| (ink, white));
        }
    }
}

/// A circle's pen, or an arc of it, and its glow.
pub(crate) fn ring(mesh: &mut Mesh, pen: Pen, ring: &Ring) {
    let (start, sweep) = ring.arc.unwrap_or((0.0, std::f32::consts::TAU));
    let steps = ((ring.radius * pen.ppp).sqrt() * 4.8 * sweep / std::f32::consts::TAU)
        .ceil()
        .max(8.0) as usize;
    let whole = ring.arc.is_none();
    let count = if whole { steps } else { steps + 1 };
    let points: Vec<Pos2> = (0..count)
        .map(|i| {
            let a = start + sweep * i as f32 / steps as f32;
            ring.centre + vec2(a.cos(), a.sin()) * ring.radius
        })
        .collect();
    for layer in ring.glow.iter().rev() {
        glow(mesh, pen, (&points, whole, ring.width), layer);
    }
    stroke(
        mesh,
        pen,
        (&points, whole),
        (ring.width, pen.feather / 2.0),
        premul(ring.ink, 1.0),
    );
}

/// A pen's glow: its colour spread over its blur, as strong as a line
/// that thin blurred that far.
pub(crate) fn glow(
    mesh: &mut Mesh,
    pen: Pen,
    (points, closed, width): (&[Pos2], bool, f32),
    layer: &Layer,
) {
    let soft = (layer.blur * BLUR / 2.0).max(pen.feather / 2.0);
    let peak = (0.8 * width / layer.blur.max(1e-3)).min(1.0);
    let shifted: Vec<Pos2> = points
        .iter()
        .map(|&p| p + vec2(layer.offset[0], layer.offset[1]))
        .collect();
    stroke(
        mesh,
        pen,
        (&shifted, closed),
        (width + 2.0 * layer.spread, soft),
        premul(layer.colour, peak),
    );
}

/// A pen `width` wide along `points`, its sides fading over `soft` either
/// way; a pen thinner than a pixel fades rather than thins.
pub(crate) fn stroke(
    mesh: &mut Mesh,
    pen: Pen,
    (points, closed): (&[Pos2], bool),
    (width, soft): (f32, f32),
    ink: Color32,
) {
    let n = points.len();
    if n < 2 {
        return;
    }
    let (half, ink) = if width < pen.feather {
        (pen.feather / 2.0, ink.gamma_multiply(width / pen.feather))
    } else {
        (width / 2.0, ink)
    };
    let white = pen.atlas.white();
    let across = [-half - soft, -half + soft, half - soft, half + soft];
    let base = mesh.vertices.len() as u32;
    for i in 0..n {
        let (prev, next) = match (closed, i) {
            (false, 0) => (points[0], points[1]),
            (false, i) if i == n - 1 => (points[n - 2], points[n - 1]),
            _ => (points[(i + n - 1) % n], points[(i + 1) % n]),
        };
        let d = (next - prev).normalized();
        let normal = vec2(-d.y, d.x);
        for (k, off) in across.into_iter().enumerate() {
            let color = if k == 0 || k == 3 {
                Color32::TRANSPARENT
            } else {
                ink
            };
            mesh.vertices.push(Vertex {
                pos: points[i] + normal * off,
                uv: white,
                color,
            });
        }
    }
    let segments = if closed { n } else { n - 1 };
    for i in 0..segments as u32 {
        let j = (i + 1) % n as u32;
        for k in 0..3 {
            let (a, b) = (base + i * 4 + k, base + j * 4 + k);
            mesh.indices
                .extend_from_slice(&[a, b, a + 1, b, b + 1, a + 1]);
        }
    }
}

/// The ramp texture: a white row, then each ramp sampled across.
pub(crate) fn atlas(ramps: &[Ramp]) -> egui::ColorImage {
    let rows = ramps.len() + 1;
    let mut image = egui::ColorImage::filled([WIDTH, rows], Color32::WHITE);
    for (row, ramp) in ramps.iter().enumerate() {
        for x in 0..WIDTH {
            image[(x, row + 1)] = ramp.at(x as f32 / (WIDTH - 1) as f32, 1.0);
        }
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radii_too_large_for_the_box_shrink_together() {
        let r = Round::new(Rect::from_min_size(Pos2::ZERO, vec2(10.0, 40.0)), [10.0; 4]);
        assert_eq!(r.radii, [5.0; 4]);
    }

    #[test]
    fn every_ring_has_as_many_points() {
        let r = Round::new(
            Rect::from_min_size(Pos2::ZERO, vec2(30.0, 20.0)),
            [0.0, 4.0, 8.0, 2.0],
        );
        let (mut a, mut b) = (Vec::new(), Vec::new());
        r.ring((5, [3, 2]), &mut a);
        r.grow(-6.0).ring((5, [3, 2]), &mut b);
        assert_eq!(a.len(), 4 * 6 + 2 * 3 + 2 * 2);
        assert_eq!(a.len(), b.len());
    }

    #[test]
    fn a_wide_glow_round_a_small_dot_stays_faint() {
        assert!((erf(1.0) - 0.8427).abs() < 2e-4 && erf(0.0) == 0.0);
        // A 6-point dot under an 18-point blur, as the mixer's knob dots.
        assert!((0.05..0.08).contains(&peak(vec2(6.0, 6.0), 18.0)));
        assert!(peak(vec2(200.0, 60.0), 10.0) > 0.999);
        assert_eq!(peak(vec2(6.0, 6.0), 0.0), 1.0);
    }

    #[test]
    fn a_point_outside_a_round_corner_comes_onto_it() {
        let r = Round::new(Rect::from_min_size(Pos2::ZERO, vec2(20.0, 20.0)), [10.0; 4]);
        let p = r.inside(pos2(20.0, 20.0));
        assert!(
            ((p - pos2(10.0, 10.0)).length() - 10.0).abs() < 1e-4,
            "{p:?}"
        );
        assert_eq!(r.inside(pos2(10.0, 3.0)), pos2(10.0, 3.0));
    }

    /// How strongly a mesh drawn in white covers `at`.
    fn cover(mesh: &Mesh, at: Pos2) -> f32 {
        let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
        let mut sum = 0.0;
        for t in mesh.indices.chunks(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize]);
            let area = cross(b.pos - a.pos, c.pos - a.pos);
            let u = cross(b.pos - at, c.pos - at) / area;
            let v = cross(c.pos - at, a.pos - at) / area;
            let w = 1.0 - u - v;
            if area.abs() > 1e-4 && u >= 0.0 && v > 0.0 && w > 0.0 {
                let alpha = |v: Vertex| f32::from(v.color.a()) / 255.0;
                sum += u * alpha(a) + v * alpha(b) + w * alpha(c);
            }
        }
        sum
    }

    const KEY: [f32; 4] = [8.0, 8.0, 16.0, 8.0];

    fn inside(offset: [f32; 2], blur: f32) -> (Round, Mesh) {
        let key = Rect::from_min_size(pos2(0.0, 0.0), vec2(66.0, 30.0));
        let key = Round::new(key, KEY);
        let layer = Layer {
            inset: true,
            offset,
            blur,
            spread: 0.0,
            colour: Rgba::hex(0xffff_ffff),
        };
        let pen = Pen {
            feather: 0.5,
            ppp: 2.0,
            atlas: Atlas {
                id: TextureId::default(),
                rows: 1,
            },
        };
        let mut mesh = Mesh::default();
        inset(&mut mesh, pen, key, &layer, 1.0);
        (key, mesh)
    }

    /// A glow inside a key is half strength at the edge and fades as CSS
    /// fades it, so a line drawn there still shows through.
    #[test]
    fn a_blurred_inset_is_half_strength_at_the_edge() {
        let (_, mesh) = inside([0.0, 0.0], 12.0);
        for depth in [1.0, 2.0, 4.0, 6.0, 9.0, 12.0] {
            let want = crate::paint::inset_cover(depth, 12.0);
            let got = cover(&mesh, pos2(depth, 14.3));
            assert!((got - want).abs() < 0.04, "{depth} in: {got}, not {want}");
        }
    }

    /// A key's lit top edge stays at the top: no point along its sides,
    /// its foot or its lower corners takes the light.
    #[test]
    fn an_offset_inset_leaves_the_far_edges_alone() {
        let (key, mesh) = inside([0.0, 2.0], 0.0);
        assert!(cover(&mesh, pos2(33.2, 1.0)) > 0.99);
        for v in mesh
            .vertices
            .iter()
            .filter(|v| v.pos.y > key.rect.center().y)
        {
            assert_eq!(v.color.a(), 0, "{:?}", v.pos);
        }
    }

    /// In one coat no spot is stronger than the shadow's strongest point:
    /// slivers painted twice were white specks on a lit key's corners.
    #[test]
    fn no_spot_of_an_inset_is_painted_twice() {
        for (offset, blur) in [([0.0, 0.0], 12.0), ([0.0, 2.0], 0.0), ([0.0, -2.0], 0.0)] {
            let (_, mesh) = inside(offset, blur);
            let inks = mesh.vertices.iter().map(|v| v.color.a());
            let most = f32::from(inks.max().unwrap_or(0)) / 255.0;
            for y in 0..150 {
                for x in 0..330 {
                    let at = pos2(x as f32 * 0.2 + 0.013, y as f32 * 0.2 + 0.017);
                    let got = cover(&mesh, at);
                    assert!(got < most + 1e-3, "{offset:?} {at:?}: {got}, not {most}");
                }
            }
        }
    }
}
