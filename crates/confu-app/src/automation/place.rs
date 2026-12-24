//! Where the curve on show lies on the glass, and what a finger there means.

use confu_song::automation::Breakpoint;
use egui::{Pos2, Rect, pos2};

use super::line::{Kind, Line, point};
use super::page::Tab;

/// What the smallest move of a finger or an arrow key changes a value.
pub(super) const FINE: f64 = 0.01;
/// A line shorter than this has no bend to drag, nor one this level.
const LONG: f32 = 44.0;
const STEEP: f64 = 0.04;
/// A line drawn to this near an end of the glass goes on to it.
const EDGE: f32 = 8.0;

/// Where the curve on show lies and what it spans.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place {
    pub(super) tab: Tab,
    /// The glass from the curve's highest value to its lowest.
    pub(super) glass: Rect,
    pub(super) kind: Kind,
    /// What a point's place falls on.
    pub(super) snap: f64,
}

impl Place {
    pub(super) fn at(&self, p: Breakpoint) -> Pos2 {
        self.spot(p.at, p.value)
    }

    pub(super) fn spot(&self, at: f64, value: f64) -> Pos2 {
        let across = (at / self.kind.end) as f32;
        let up = ((value - self.kind.low) / (1.0 - self.kind.low)) as f32;
        pos2(
            self.glass.left() + across * self.glass.width(),
            self.glass.bottom() - up * self.glass.height(),
        )
    }

    /// The point a finger at `p` writes, on the grid.
    pub(super) fn under(&self, p: Pos2) -> Breakpoint {
        let at = (self.across(p) / self.snap).round() * self.snap;
        let last = ((self.kind.end / self.snap).ceil() - 1.0) * self.snap;
        point(at.clamp(0.0, last), self.value(p.y))
    }

    /// The point of a line a finger draws through `p`, off the grid.
    pub(super) fn through(&self, p: Pos2) -> Breakpoint {
        let end = self.kind.end;
        let at = match p.x {
            x if x <= self.glass.left() + EDGE => 0.0,
            x if x >= self.glass.right() - EDGE => 0.999 * end,
            _ => self.across(p).clamp(0.0, 0.999 * end),
        };
        point(at, self.value(p.y))
    }

    fn across(&self, p: Pos2) -> f64 {
        f64::from((p.x - self.glass.left()) / self.glass.width()) * self.kind.end
    }

    pub(super) fn value(&self, y: f32) -> f64 {
        let low = self.kind.low;
        let up = f64::from((self.glass.bottom() - y) / self.glass.height());
        let value = low + up * (1.0 - low);
        ((value / FINE).round() * FINE).clamp(low, 1.0)
    }

    /// The dot that bends the line from the point `i`: none on the last,
    /// a short or a level one, or where none is drawn.
    pub(super) fn bender(&self, points: &[Breakpoint], i: usize) -> Option<Pos2> {
        let (from, to) = (points[i], *points.get(i + 1)?);
        let wide = self.at(to).x - self.at(from).x;
        let bends = (-1.0..=1.0).contains(&from.tension) && !super::line::rests(&to);
        let steep = (to.value - from.value).abs() >= STEEP;
        let seen = bends && to.at < self.kind.end && wide >= LONG && steep;
        let half = (from.at + to.at) / 2.0;
        let value = seen.then(|| Line::of(points, self.kind).read(half))??;
        Some(self.spot(half, value))
    }
}

/// Moves the point `i` to where `to` stands, no nearer its neighbours than
/// they are apart on the grid. Its bend stays.
pub(super) fn moved(points: &mut [Breakpoint], i: usize, to: Breakpoint, place: &Place) {
    let gap = place.snap.min(super::STEP);
    let least = (i.checked_sub(1)).map_or(0.0, |before| points[before].at + gap);
    let most = (points.get(i + 1)).map_or(place.kind.end, |after| after.at) - gap;
    let p = &mut points[i];
    if least <= most {
        p.at = to.at.clamp(least, most);
    }
    p.value = to.value;
}
