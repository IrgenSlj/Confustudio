//! A drawing in triangles that stays inside a pedal's printed face, round
//! corners and all: the canvas neither smooths edges nor clips to a curve.
//! Every edge fades over one of the screen's pixels.

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, Pos2, Rect, Vec2, pos2, vec2};

use super::super::{INNER, RIM, WIDTH};

/// Points along a small corner of the face, and along its large one.
const SMALL: usize = 4;
const LARGE: usize = 12;

/// The sheet, in the pedal's units from its top left.
pub struct Sheet {
    mesh: Mesh,
    /// The face, clockwise, and the box round it.
    edge: Vec<Pos2>,
    face: Rect,
    /// Half a pixel.
    pub fade: f32,
}

impl Sheet {
    /// An empty one for a pedal `height` tall, a pixel `pixel` units wide.
    pub fn new(height: f32, pixel: f32) -> Self {
        let face = Rect::from_min_size(Pos2::ZERO, vec2(WIDTH, height)).shrink(RIM);
        let [small, large] = INNER;
        let mut edge = Vec::with_capacity(3 * SMALL + LARGE);
        for (corner, out, radius, count) in [
            (face.left_top(), vec2(1.0, 1.0), small, SMALL),
            (face.right_top(), vec2(-1.0, 1.0), small, SMALL),
            (face.right_bottom(), vec2(-1.0, -1.0), large, LARGE),
            (face.left_bottom(), vec2(1.0, -1.0), small, SMALL),
        ] {
            let middle = corner + out * radius;
            // Clockwise from where the corner begins.
            let from = (-out.x).atan2(-out.y) + core::f32::consts::FRAC_PI_4;
            edge.extend((0..count).map(|n| {
                let turned = n as f32 / (count - 1) as f32 * core::f32::consts::FRAC_PI_2;
                let (sin, cos) = (from - turned).sin_cos();
                middle + vec2(sin, cos) * radius
            }));
        }
        Self {
            mesh: Mesh::default(),
            edge,
            face,
            fade: pixel / 2.0,
        }
    }

    /// Whether `at` is on the face.
    pub fn holds(&self, at: Pos2) -> bool {
        let far = INNER[1];
        let sure = self.face.shrink2(vec2(INNER[0], 0.0));
        let low = at.y > self.face.bottom() - far;
        let middle = Rect::from_min_max(
            pos2(sure.left(), self.face.top()),
            pos2(self.face.right() - far, self.face.bottom()),
        );
        (sure.contains(at) && !low && at.y > self.face.top() + INNER[0])
            || middle.contains(at)
            || (self.face.contains(at) && self.sides().all(|side| depth(side, at) >= 0.0))
    }

    fn sides(&self) -> impl Iterator<Item = [Pos2; 2]> + '_ {
        let next = self.edge.iter().cycle().skip(1);
        self.edge.iter().zip(next).map(|(a, b)| [*a, *b])
    }

    /// A cloth of `rows`, each of one colour, `count` points across, and
    /// `closed` to a ring or not; `at` says where a row's point is.
    pub fn cloth(
        &mut self,
        rows: &[Color32],
        (count, closed): (usize, bool),
        at: impl Fn(usize, usize) -> Pos2,
    ) {
        let first = self.mesh.vertices.len() as u32;
        let mut held = Vec::with_capacity(rows.len() * count);
        for (row, colour) in rows.iter().enumerate() {
            for n in 0..count {
                let vertex = vertex(at(row, n), *colour);
                held.push(self.holds(vertex.pos));
                self.mesh.vertices.push(vertex);
            }
        }
        let across = if closed { count } else { count - 1 };
        for row in 1..rows.len() {
            for n in 0..across {
                let next = (n + 1) % count;
                let (over, under) = ((row - 1) * count, row * count);
                let four = [over + n, over + next, under + next, under + n];
                let ids = four.map(|n| first + n as u32);
                if four.iter().all(|&n| held[n]) {
                    self.mesh.add_triangle(ids[0], ids[1], ids[2]);
                    self.mesh.add_triangle(ids[0], ids[2], ids[3]);
                } else {
                    let four = ids.map(|id| self.mesh.vertices[id as usize]);
                    self.cut(&four);
                }
            }
        }
    }

    /// What of a shape without dents lies on the face.
    fn cut(&mut self, shape: &[Vertex]) {
        let beyond = |out: &dyn Fn(Pos2) -> bool| shape.iter().all(|v| out(v.pos));
        let face = self.face;
        if beyond(&|p| p.x <= face.left())
            || beyond(&|p| p.x >= face.right())
            || beyond(&|p| p.y <= face.top())
            || beyond(&|p| p.y >= face.bottom())
        {
            return;
        }
        let mut left = shape.to_vec();
        for side in self.sides() {
            let whole = core::mem::take(&mut left);
            let next = whole.iter().cycle().skip(1);
            for (a, b) in whole.iter().zip(next) {
                let (from, to) = (depth(side, a.pos), depth(side, b.pos));
                if from >= 0.0 {
                    left.push(*a);
                }
                if (from < 0.0) != (to < 0.0) {
                    left.push(between(a, b, from / (from - to)));
                }
            }
        }
        let first = self.mesh.vertices.len() as u32;
        let count = left.len() as u32;
        self.mesh.vertices.extend(left);
        for n in 2..count {
            self.mesh.add_triangle(first, first + n - 1, first + n);
        }
    }

    /// `edge` filled: a shape every point of which `middle` sees.
    pub fn fill(&mut self, middle: Pos2, edge: &[Pos2], colour: Color32) {
        let fade = self.fade;
        let rows = [colour, colour, Color32::TRANSPARENT];
        self.cloth(&rows, (edge.len(), true), |row, n| {
            let away = edge[n] - middle;
            match row {
                0 => middle,
                1 => edge[n] - away.normalized() * fade.min(away.length()),
                _ => edge[n] + away.normalized() * fade,
            }
        });
    }

    /// The closed line through `points`, `wide`.
    pub fn line(&mut self, points: &[Pos2], wide: f32, colour: Color32) {
        let count = points.len();
        let outs: Vec<Vec2> = (0..count)
            .map(|n| {
                let (before, after) = (points[(n + count - 1) % count], points[(n + 1) % count]);
                let [a, b] =
                    [points[n] - before, after - points[n]].map(|v| v.normalized().rot90());
                let out = (a + b).normalized();
                // A corner's point is further out than its sides.
                out / out.dot(a).max(0.5)
            })
            .collect();
        // Thinner than a pixel, it is fainter instead.
        let (full, fade) = (wide.max(2.0 * self.fade), self.fade);
        let colour = colour.gamma_multiply(wide / full);
        let rows = [Color32::TRANSPARENT, colour, colour, Color32::TRANSPARENT];
        let half = full / 2.0;
        let aside = [half + fade, half - fade, fade - half, -half - fade];
        self.cloth(&rows, (count, true), |row, n| {
            points[n] + outs[n] * aside[row]
        });
    }

    /// A picture's mesh, cut to the face.
    pub fn picture(&mut self, picture: &Mesh) {
        self.mesh.texture_id = picture.texture_id;
        for three in picture.indices.as_chunks::<3>().0 {
            self.cut(&three.map(|n| picture.vertices[n as usize]));
        }
    }

    /// It with its top left at `at`, `u` points a unit, without the points
    /// nothing uses.
    pub fn finish(self, at: Pos2, u: f32) -> Mesh {
        let mut mesh = self.mesh;
        let mut places = vec![u32::MAX; mesh.vertices.len()];
        let mut used = Vec::with_capacity(places.len());
        for index in &mut mesh.indices {
            let place = &mut places[*index as usize];
            if *place == u32::MAX {
                *place = used.len() as u32;
                let vertex = mesh.vertices[*index as usize];
                used.push(Vertex {
                    pos: at + vertex.pos.to_vec2() * u,
                    ..vertex
                });
            }
            *index = *place;
        }
        mesh.vertices = used;
        mesh
    }
}

fn vertex(pos: Pos2, color: Color32) -> Vertex {
    Vertex {
        pos,
        uv: WHITE_UV,
        color,
    }
}

/// How far `at` lies inside a side of a clockwise shape, times its length.
fn depth([a, b]: [Pos2; 2], at: Pos2) -> f32 {
    let (side, to) = (b - a, at - a);
    side.x * to.y - side.y * to.x
}

fn between(a: &Vertex, b: &Vertex, t: f32) -> Vertex {
    Vertex {
        pos: a.pos.lerp(b.pos, t),
        uv: a.uv.lerp(b.uv, t),
        color: a.color.lerp_to_gamma(b.color, t),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How much of the face `mesh` covers, in square units.
    fn area(mesh: &Mesh) -> f32 {
        let at = |n: u32| mesh.vertices[n as usize].pos;
        (mesh.indices.as_chunks::<3>().0.iter())
            .map(|&[a, b, c]| depth([at(a), at(b)], at(c)).abs() / 2.0)
            .sum()
    }

    #[test]
    fn a_cloth_over_everything_is_the_face_with_its_round_corners() {
        let mut sheet = Sheet::new(253.0, 0.5);
        let inside = sheet.face.expand(1e-3);
        sheet.cloth(&[Color32::RED; 2], (2, false), |row, n| {
            pos2(n as f32 * 900.0 - 300.0, row as f32 * 900.0 - 300.0)
        });
        let mesh = sheet.finish(Pos2::ZERO, 1.0);
        assert!(mesh.vertices.iter().all(|v| inside.contains(v.pos)));
        let corner = |radius: f32| radius * radius * (1.0 - core::f32::consts::FRAC_PI_4);
        let [small, large] = INNER.map(corner);
        let want = 272.0 * 242.0 - 3.0 * small - large;
        assert!((area(&mesh) - want).abs() < 6.0, "{} {want}", area(&mesh));
    }

    #[test]
    fn what_lies_outside_leaves_nothing() {
        let mut sheet = Sheet::new(253.0, 0.5);
        let off = [pos2(300.0, 10.0), pos2(320.0, 10.0), pos2(310.0, 30.0)];
        sheet.fill(pos2(310.0, 16.0), &off, Color32::RED);
        assert!(sheet.finish(Pos2::ZERO, 1.0).vertices.is_empty());
    }

    #[test]
    fn a_line_is_as_wide_as_asked_and_a_hair_line_is_faint() {
        let square = [(50.0, 50.0), (150.0, 50.0), (150.0, 150.0), (50.0, 150.0)];
        let square = square.map(|(x, y)| pos2(x, y));
        let drawn = |wide| {
            let mut sheet = Sheet::new(253.0, 0.5);
            sheet.line(&square, wide, Color32::WHITE);
            sheet.finish(Pos2::ZERO, 1.0)
        };
        // Its faded edges stand half a pixel out on both sides.
        assert!((area(&drawn(4.0)) - 400.0 * 4.5).abs() < 1.0);
        let most = |mesh: Mesh| mesh.vertices.iter().map(|v| v.color.a()).max();
        assert_eq!(most(drawn(4.0)), Some(255));
        assert!(most(drawn(0.1)) < Some(60));
    }
}
