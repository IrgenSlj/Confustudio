//! How a face grows taller than its design.
//!
//! A tall window gives a device more height than its design. Each product
//! names where it takes it, as zones of its design: a gap opens at a
//! line; a band spreads apart what stands in it and stretches what spans
//! it; a round part, a wheel, grows both ways with all it holds. Every
//! zone grows by the same part of its reach, so all reach theirs
//! together; and down every column of a face the zones reach the same
//! total, so what stands below them all stays level across the face.

use egui::{Pos2, Rangef, Rect, Vec2, pos2, vec2};

/// One place a face grows, in its design's points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    /// The column it grows in, its right edge outside it.
    pub across: Rangef,
    /// What grows: a line, where a gap opens, or a band.
    pub down: Rangef,
    /// How far it grows at the face's full reach.
    pub reach: f32,
    /// Whether it is round, growing whole about its centre with what
    /// stands in its circle.
    pub round: bool,
}

impl Zone {
    /// A gap opening at `y`, across the face.
    pub const fn gap(y: f32, reach: f32) -> Self {
        Self::band(y, y, reach)
    }

    /// A band from `top` to `bottom`, across the face.
    pub const fn band(top: f32, bottom: f32, reach: f32) -> Self {
        Self {
            across: Rangef::EVERYTHING,
            down: Rangef {
                min: top,
                max: bottom,
            },
            reach,
            round: false,
        }
    }

    /// A round part of `radius` round `centre`, growing `reach` across
    /// and down.
    pub const fn round(centre: Pos2, radius: f32, reach: f32) -> Self {
        Self {
            across: Rangef {
                min: centre.x - radius,
                max: centre.x + radius,
            },
            down: Rangef {
                min: centre.y - radius,
                max: centre.y + radius,
            },
            reach,
            round: true,
        }
    }

    /// The zone in the column from `left` to `right` only.
    pub const fn within(self, left: f32, right: f32) -> Self {
        Self {
            across: Rangef {
                min: left,
                max: right,
            },
            ..self
        }
    }

    /// Whether its column holds `x`.
    fn holds(&self, x: f32) -> bool {
        self.across.min <= x && x < self.across.max
    }

    /// How much of it lies above `y`, from 0 to 1.
    fn above(&self, y: f32) -> f32 {
        let Rangef { min, max } = self.down;
        if max > min {
            ((y - min) / (max - min)).clamp(0.0, 1.0)
        } else {
            f32::from(u8::from(y > min))
        }
    }

    /// Whether `rect` stands in its circle: its centre inside, and all of
    /// it inside the square round the circle.
    fn rounds(&self, rect: Rect) -> bool {
        let square = Rect::from_x_y_ranges(self.across, self.down).expand(1.0);
        let centre = pos2(self.across.center(), self.down.center());
        self.round
            && square.contains_rect(rect)
            && rect.center().distance(centre) <= self.down.span() / 2.0
    }
}

/// Moves and scales design points: a point `p` goes to
/// `to + (p - from) * scale`, a length to `length * scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Map {
    /// The point it scales about.
    pub from: Pos2,
    /// Where that point goes.
    pub to: Pos2,
    /// How many times larger.
    pub scale: f32,
}

impl Map {
    /// Moved by `by`, kept the same size.
    pub fn by(by: Vec2) -> Self {
        Self {
            from: Pos2::ZERO,
            to: by.to_pos2(),
            scale: 1.0,
        }
    }

    /// Where `p` goes.
    pub fn point(self, p: Pos2) -> Pos2 {
        self.to + (p - self.from) * self.scale
    }

    /// Where `r` goes.
    pub fn rect(self, r: Rect) -> Rect {
        Rect::from_min_max(self.point(r.min), self.point(r.max))
    }
}

/// A face's zones, grown by a part of their reach.
#[derive(Clone, Copy, Debug)]
pub struct Stretch<'a> {
    zones: &'a [Zone],
    /// From 0, as designed, to 1, at full reach.
    part: f32,
}

impl<'a> Stretch<'a> {
    /// `zones` grown `grown` points down in all, at most their reach.
    pub fn new(zones: &'a [Zone], grown: f32) -> Self {
        let reach = reach(zones);
        let part = if reach > 0.0 { grown / reach } else { 0.0 };
        Self {
            zones,
            part: part.clamp(0.0, 1.0),
        }
    }

    /// How far the face has grown.
    pub fn grown(&self) -> f32 {
        self.part * reach(self.zones)
    }

    /// How far the design point `at` moves down.
    pub fn down(&self, at: Pos2) -> f32 {
        (self.zones.iter().filter(|z| z.holds(at.x)))
            .map(|z| self.part * z.reach * z.above(at.y))
            .sum()
    }

    /// Whether `rect` spans a zone in its centre's column: holds its
    /// line, or the whole of its band.
    pub fn spans(&self, rect: Rect) -> bool {
        let x = rect.center().x;
        (self.zones.iter()).any(|z| {
            z.reach > 0.0
                && z.holds(x)
                && rect.y_range().contains(z.down.min)
                && rect.y_range().contains(z.down.max)
        })
    }

    /// `rect` stretched: each edge moved as its centre's column moves there.
    pub fn stretched(&self, rect: Rect) -> Rect {
        let x = rect.center().x;
        let top = rect.top() + self.down(pos2(x, rect.top()));
        let bottom = rect.bottom() + self.down(pos2(x, rect.bottom()));
        Rect::from_x_y_ranges(rect.x_range(), top..=bottom)
    }

    /// How a look at `rect` grows with the round zone it stands in, if it
    /// stands in one: about the circle's centre, which moves as its column
    /// does there.
    pub fn round(&self, rect: Rect) -> Option<Map> {
        let z = self.zones.iter().find(|z| z.rounds(rect))?;
        let from = pos2(z.across.center(), z.down.center());
        Some(Map {
            from,
            to: from + vec2(0.0, self.down(from)),
            scale: 1.0 + self.part * z.reach / z.down.span(),
        })
    }
}

/// How far `zones` grow at full reach: the most any column grows. Each
/// column changes only at a zone's edge, so the edges are enough to try.
pub fn reach(zones: &[Zone]) -> f32 {
    let edges = zones.iter().flat_map(|z| [z.across.min, z.across.max]);
    (edges.filter(|x| x.is_finite()).chain([0.0]))
        .map(|x| column(zones, x))
        .fold(0.0, f32::max)
}

/// How far the column holding `x` grows at full reach.
pub fn column(zones: &[Zone], x: f32) -> f32 {
    (zones.iter().filter(|z| z.holds(x))).map(|z| z.reach).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZONES: [Zone; 4] = [
        Zone::gap(100.0, 10.0),
        Zone::band(200.0, 300.0, 30.0).within(0.0, 50.0),
        Zone::round(pos2(100.0, 250.0), 50.0, 30.0),
        Zone::gap(220.0, 30.0).within(150.0, f32::INFINITY),
    ];

    #[test]
    fn every_zone_grows_by_the_same_part_of_its_reach() {
        assert_eq!(reach(&ZONES), 40.0);
        let half = Stretch::new(&ZONES, 20.0);
        assert_eq!(half.grown(), 20.0);
        assert_eq!(half.down(pos2(10.0, 99.0)), 0.0);
        assert_eq!(half.down(pos2(10.0, 101.0)), 5.0);
        assert_eq!(half.down(pos2(10.0, 250.0)), 5.0 + 7.5);
        // Below every zone, each column has moved alike.
        for x in [10.0, 100.0, 200.0] {
            assert_eq!(half.down(pos2(x, 400.0)), 20.0);
        }
        assert_eq!(Stretch::new(&ZONES, 99.0).grown(), 40.0);
    }

    #[test]
    fn a_box_spanning_a_zone_stretches_and_a_round_one_keeps_its_shapes() {
        let full = Stretch::new(&ZONES, 40.0);
        let panel = Rect::from_min_max(pos2(0.0, 50.0), pos2(40.0, 350.0));
        assert!(full.spans(panel));
        assert_eq!(full.stretched(panel).height(), 300.0 + 40.0);
        let knob = Rect::from_min_max(pos2(0.0, 210.0), pos2(40.0, 260.0));
        assert!(!full.spans(knob));
        assert_eq!(full.round(knob), None);
        assert_eq!(full.down(knob.center()), 10.0 + 30.0 * 0.35);
        let wheel = Rect::from_center_size(pos2(100.0, 250.0), vec2(80.0, 80.0));
        let map = full.round(wheel).unwrap();
        assert_eq!(map.scale, 1.3);
        let grown = map.rect(wheel);
        assert_eq!(grown.center(), pos2(100.0, 250.0 + 10.0 + 15.0));
        assert!((grown.width() - 80.0 * 1.3).abs() < 1e-4);
        // The circle's edge meets the column's spread below and above it.
        let bottom = map.point(pos2(100.0, 300.0)).y - 300.0;
        assert!((bottom - full.down(pos2(10.0, 300.0))).abs() < 1e-4);
        // A corner outside the circle only moves down.
        let corner = Rect::from_center_size(pos2(60.0, 210.0), vec2(4.0, 4.0));
        assert_eq!(full.round(corner), None);
    }
}
