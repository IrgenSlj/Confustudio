//! Where a curve lies on the glass, and what a finger there means.

use confu_song::automation::Breakpoint;
use egui::{Pos2, Rect, pos2};

use super::line::{Kind, Line, point, rests};
use super::page::{Points, Stretch, Tab};

/// What the smallest move of a finger or an arrow key changes a value.
pub(super) const FINE: f64 = 0.01;
/// A line shorter than this has no bend to drag, nor one this level.
const LONG: f32 = 59.0;
const STEEP: f64 = 0.04;
/// A line drawn to this near an end of the glass goes on to it.
const EDGE: f32 = 8.0;
/// The least two points are apart, in steps.
const APART: f64 = 0.25;

/// A point of a curve: the stretch it is on, and which one there.
pub(super) type Spot = (usize, usize);

/// Where a curve lies and what it spans.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Place {
    pub(super) tab: Tab,
    /// The glass from the curve's highest value to its lowest.
    pub(super) glass: Rect,
    /// What it goes over, side by side: one at the least.
    pub(super) stretches: Vec<Stretch>,
    /// What a point's place falls on.
    pub(super) snap: f64,
    /// The rows the glass lies on, and the points to one of the design's.
    pub(super) rows: Rect,
    pub(super) u: f32,
}

impl Place {
    /// How all of it is played, as if it were one line.
    pub(super) fn kind(&self) -> Kind {
        let last = &self.stretches[self.stretches.len() - 1];
        Kind {
            end: last.from + last.kind.end,
            ..last.kind
        }
    }

    pub(super) fn spot(&self, at: f64, value: f64) -> Pos2 {
        let kind = self.kind();
        let across = (at / kind.end) as f32;
        let up = ((value - kind.low) / (1.0 - kind.low)) as f32;
        pos2(
            self.glass.left() + across * self.glass.width(),
            self.glass.bottom() - up * self.glass.height(),
        )
    }

    /// Where `p` of the stretch `n` stands.
    pub(super) fn at(&self, n: usize, p: Breakpoint) -> Pos2 {
        self.spot(self.stretches[n].from + p.at, p.value)
    }

    /// The point a finger at `p` writes, on the grid, and its stretch.
    pub(super) fn under(&self, p: Pos2) -> (usize, Breakpoint) {
        let at = self.across(p);
        let n = self.stretches.iter().rposition(|s| s.from <= at);
        let n = n.unwrap_or(0);
        (n, self.on(n, p))
    }

    /// The point a finger at `p` writes on the stretch `n`.
    pub(super) fn on(&self, n: usize, p: Pos2) -> Breakpoint {
        let Stretch { from, kind, .. } = self.stretches[n];
        let at = ((self.across(p) - from) / self.snap).round() * self.snap;
        let last = ((kind.end / self.snap).ceil() - 1.0) * self.snap;
        point(at.clamp(0.0, last), self.value(p.y))
    }

    /// The point of a line a finger draws through `p`, off the grid.
    pub(super) fn through(&self, p: Pos2) -> Breakpoint {
        let last = 0.999 * self.kind().end;
        let at = match p.x {
            x if x <= self.glass.left() + EDGE => 0.0,
            x if x >= self.glass.right() - EDGE => last,
            _ => self.across(p).clamp(0.0, last),
        };
        point(at, self.value(p.y))
    }

    pub(super) fn across(&self, p: Pos2) -> f64 {
        f64::from((p.x - self.glass.left()) / self.glass.width()) * self.kind().end
    }

    pub(super) fn value(&self, y: f32) -> f64 {
        let low = self.kind().low;
        let up = f64::from((self.glass.bottom() - y) / self.glass.height());
        let value = low + up * (1.0 - low);
        ((value / FINE).round() * FINE).clamp(low, 1.0)
    }

    /// The ring that bends the line from the point `i` of the stretch `n`:
    /// none on the last, a short or a level one, or where none is drawn.
    pub(super) fn bender(&self, n: usize, points: &[Breakpoint], i: usize) -> Option<Pos2> {
        let kind = self.stretches[n].kind;
        let (from, to) = (points[i], *points.get(i + 1)?);
        let wide = self.at(n, to).x - self.at(n, from).x;
        let bends = (-1.0..=1.0).contains(&from.tension) && !rests(&to) && !kind.stepped;
        let steep = (to.value - from.value).abs() >= STEEP;
        let seen = bends && to.at < kind.end && wide >= LONG && steep;
        let half = (from.at + to.at) / 2.0;
        let value = seen.then(|| Line::of(points, kind).read(half))??;
        Some(self.at(n, point(half, value)))
    }

    /// Moves the point `i` of the stretch `n` to where `to` stands, no
    /// nearer its neighbours than they may be. Its bend stays.
    pub(super) fn moved(&self, points: &mut Points, (n, i): Spot, to: Breakpoint) {
        let gap = self.snap.min(APART);
        let points = &mut points[n];
        let least = (i.checked_sub(1)).map_or(0.0, |before| points[before].at + gap);
        let end = self.stretches[n].kind.end;
        let most = (points.get(i + 1)).map_or(end, |after| after.at) - gap;
        let p = &mut points[i];
        if least <= most {
            p.at = to.at.clamp(least, most);
        }
        p.value = to.value;
    }
}
