//! A board grown taller by its product's [zones](crate::stretch): a box
//! that spans a zone stretches with it, what stands in a round zone
//! grows with it, and every other look moves down as its centre does.
//! The live controls read their places from the grown board, so their
//! travel, dials and hit areas follow.

use egui::{Pos2, Rect, Vec2, vec2};

use super::{Board, Fill, Look, Placed};
use crate::stretch::{Map, Stretch};
use crate::tokens::Layer;

impl Board {
    /// The board as `stretch` grows it.
    pub fn grown(&self, stretch: &Stretch) -> Self {
        let mut board = self.clone();
        board.size.y += stretch.grown();
        for p in &mut board.looks {
            if let Some(map) = stretch.round(p.bounds) {
                p.map(map);
                continue;
            }
            match &mut p.look {
                Look::Box(b) if b.turn == 0.0 && stretch.spans(b.rect) => {
                    let to = stretch.stretched(b.rect);
                    let k = to.height() / b.rect.height().max(f32::EPSILON);
                    b.fills.iter_mut().for_each(|f| taller(f, k));
                    b.rect = to;
                    p.bounds = stretch.stretched(p.bounds);
                }
                Look::Art(_) if stretch.spans(p.bounds) => {
                    let down = |at: Pos2| at + vec2(0.0, stretch.down(at));
                    points(p, down, 1.0);
                    p.bounds = stretch.stretched(p.bounds);
                }
                _ => p.map(Map::by(vec2(0.0, stretch.down(p.bounds.center())))),
            }
        }
        board
    }
}

impl Placed {
    /// The look moved and scaled by `map`.
    pub(super) fn map(&mut self, map: Map) {
        points(self, |p| map.point(p), map.scale);
        self.bounds = map.rect(self.bounds);
    }
}

/// Moves each of the look's points by `to` and scales its lengths by `s`.
fn points(p: &mut Placed, to: impl Fn(Pos2) -> Pos2, s: f32) {
    let rect = |r: &mut Rect| *r = Rect::from_min_max(to(r.min), to(r.max));
    match &mut p.look {
        Look::Box(b) => {
            rect(&mut b.rect);
            b.radii = b.radii.map(|r| r * s);
            b.blur *= s;
            b.fills.iter_mut().for_each(|f| scaled(f, s));
            layers(&mut b.shadows, s);
        }
        Look::Text(t) => {
            rect(&mut t.rect);
            (t.size, t.spacing, t.room) = (t.size * s, t.spacing * s, t.room * s);
            layers(&mut t.glow, s);
        }
        Look::Art(a) => {
            rect(&mut a.icon.view);
            let outlines = a.icon.outlines.iter_mut().flatten();
            let lines = a.icon.lines.iter_mut().flat_map(|l| &mut l.points);
            outlines.chain(lines).for_each(|p| *p = to(*p));
            a.icon.lines.iter_mut().for_each(|l| l.width *= s);
            layers(&mut a.glow, s);
        }
        Look::Ring(r) => {
            r.centre = to(r.centre);
            (r.radius, r.width) = (r.radius * s, r.width * s);
            layers(&mut r.glow, s);
        }
        Look::Curved(c) => {
            c.centre = to(c.centre);
            (c.radius, c.size, c.spacing) = (c.radius * s, c.size * s, c.spacing * s);
        }
    }
}

/// Layers of shadow or glow, scaled by `s`.
fn layers(layers: &mut [Layer], s: f32) {
    for l in layers {
        l.offset = l.offset.map(|o| o * s);
        (l.blur, l.spread) = (l.blur * s, l.spread * s);
    }
}

/// A fill scaled by `s` with its box.
fn scaled(fill: &mut Fill, s: f32) {
    match fill {
        Fill::Solid(_) => {}
        Fill::Linear { from, along, .. } => (*from, *along) = (*from * s, *along / s),
        Fill::Radial { at, radii, .. } => (*at, *radii) = (*at * s, *radii * s),
        Fill::Conic { at, .. } => *at *= s,
        Fill::Hatch(h) => (h.period, h.line) = (h.period * s, h.line * s),
        Fill::Dots {
            at, pitch, radius, ..
        } => (*at, *pitch, *radius) = (*at * s, *pitch * s, *radius * s),
    }
}

/// A fill stretched `k` times taller with its box; patterns keep their
/// pitch.
fn taller(fill: &mut Fill, k: f32) {
    let down = |v: Vec2| vec2(v.x, v.y * k);
    match fill {
        Fill::Linear { from, along, .. } => {
            (*from, *along) = (down(*from), vec2(along.x, along.y / k));
        }
        Fill::Radial { at, radii, .. } => (*at, *radii) = (down(*at), down(*radii)),
        Fill::Conic { at, .. } => *at = down(*at),
        Fill::Solid(_) | Fill::Hatch(_) | Fill::Dots { .. } => {}
    }
}

#[cfg(test)]
mod tests {
    use egui::pos2;

    use super::*;
    use crate::stretch::Zone;

    #[test]
    fn a_grown_board_stretches_spanning_boxes_and_moves_the_rest() {
        let tokens = crate::tokens::Tokens::built_in(crate::tokens::STUDIO).unwrap();
        let json = include_str!("../../../../assets/boards/mx1-2ch.json");
        let sheet = include_str!("../../../../assets/boards/mx1-controls.json");
        let board = Board::parse_with(json, sheet, &tokens).unwrap();
        let zones = [Zone::gap(597.0, 40.0)];
        let grown = board.grown(&Stretch::new(&zones, 40.0));
        assert_eq!(grown.size.y, board.size.y + 40.0);
        for (was, now) in board.looks.iter().zip(&grown.looks) {
            let (a, b) = (was.bounds, now.bounds);
            if a.y_range().contains(597.0) && matches!(was.look, Look::Box(_)) {
                assert_eq!((b.top(), b.height()), (a.top(), a.height() + 40.0));
            } else if a.center().y > 597.0 {
                assert_eq!(b, a.translate(vec2(0.0, 40.0)));
            } else {
                assert_eq!(b, a);
            }
        }
        let wheel = [Zone::round(pos2(300.0, 300.0), 300.0, 60.0)];
        let mut ring = board.looks[0].clone();
        ring.bounds = Rect::from_center_size(pos2(300.0, 300.0), vec2(100.0, 100.0));
        ring.map(Stretch::new(&wheel, 60.0).round(ring.bounds).unwrap());
        assert_eq!(ring.bounds.size(), vec2(110.0, 110.0));
    }
}
