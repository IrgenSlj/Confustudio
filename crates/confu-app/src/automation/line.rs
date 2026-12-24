//! Lines: the waves a curve can start from, and what the page's keys and a
//! finger that draws make of a line.

use confu_sdk::curve::{self, HOLD, Point, REST};
use confu_song::automation::{
    Breakpoint, CURVE_POINTS, MAX_POINTS, overdub, overdub_held, simplify,
};

/// How far a tidied line may be off, as a share of its height.
const NEAR: f64 = 0.015;
/// The end of a line that runs on to its start stands this far before it.
const LAST: f64 = 0.999;

pub(super) fn point(at: f64, value: f64) -> Breakpoint {
    Breakpoint {
        at,
        value,
        tension: 0.0,
    }
}

fn holds(at: f64, value: f64) -> Breakpoint {
    Breakpoint {
        at,
        value,
        tension: HOLD.into(),
    }
}

pub(super) fn rests(p: &Breakpoint) -> bool {
    p.tension as f32 == REST
}

/// The waves a curve can start from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Wave {
    Sine,
    Triangle,
    Saw,
    Square,
    Steps,
}

impl Wave {
    pub(super) const ALL: [Self; 5] = [
        Self::Sine,
        Self::Triangle,
        Self::Saw,
        Self::Square,
        Self::Steps,
    ];

    /// One cycle: phase, value and bend.
    fn points(self) -> Vec<[f64; 3]> {
        match self {
            Self::Sine => vec![
                [0.0, 0.0, -0.6],
                [0.25, 1.0, 0.6],
                [0.5, 0.0, -0.6],
                [0.75, -1.0, 0.6],
            ],
            Self::Triangle => vec![[0.0, -1.0, 0.0], [0.5, 1.0, 0.0]],
            Self::Saw => vec![[0.0, 1.0, 0.0], [0.999, -1.0, 0.0]],
            Self::Square => vec![
                [0.0, 1.0, 0.0],
                [0.499, 1.0, 0.0],
                [0.5, -1.0, 0.0],
                [0.999, -1.0, 0.0],
            ],
            Self::Steps => [0.6, -0.2, 1.0, -0.8, 0.2, -1.0, 0.8, -0.4]
                .into_iter()
                .enumerate()
                .flat_map(|(i, v)| {
                    let from = i as f64 / 8.0;
                    [[from, v, 0.0], [from + 0.124, v, 0.0]]
                })
                .collect(),
        }
    }

    /// The wave as an LFO's shape.
    pub(super) fn shape(self) -> Vec<Breakpoint> {
        let points = self.points().into_iter();
        let shape = points.map(|[at, value, tension]| Breakpoint { at, value, tension });
        shape.collect()
    }

    /// The wave once over a lane `length` steps long. A lane holds its last
    /// value where a wave runs on to its first, so those that would show it
    /// come back at the end.
    pub(super) fn lane(self, length: f64) -> Vec<Breakpoint> {
        let mut points = self.shape();
        if matches!(self, Self::Sine | Self::Triangle) {
            points.push(point(LAST, points[0].value));
        }
        for p in &mut points {
            p.at *= length;
            p.value = (p.value + 1.0) / 2.0;
        }
        points
    }
}

/// How the points of a line are played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Kind {
    /// Round and round, as an LFO's; else the ends hold.
    pub(super) cycle: bool,
    /// In steps, as a switch: every point holds.
    pub(super) stepped: bool,
    /// Where it ends, and its lowest value.
    pub(super) end: f64,
    pub(super) low: f64,
}

/// A line as the engine plays it.
pub(super) struct Line(Vec<Point>, bool);

impl Line {
    pub(super) fn of(points: &[Breakpoint], kind: Kind) -> Self {
        let point = |p: &Breakpoint| Point {
            at: p.at,
            value: p.value as f32,
            tension: p.tension as f32,
        };
        Self(points.iter().map(point).collect(), kind.cycle)
    }

    /// Its value at `at`; none where nothing is drawn.
    pub(super) fn read(&self, at: f64) -> Option<f64> {
        let Self(points, cycle) = self;
        match points.is_empty() {
            true => None,
            false if *cycle => Some(curve::cycle_at(points, at).into()),
            false => curve::held_at(points, at).map(f64::from),
        }
    }
}

impl Kind {
    /// Most points such a line has.
    pub(super) fn most(self) -> usize {
        if self.cycle { MAX_POINTS } else { CURVE_POINTS }
    }

    /// The same line with a point where it starts, and one that says how it
    /// ends: what is left of it when it is cut or turned round.
    fn whole(self, points: &[Breakpoint]) -> Vec<Breakpoint> {
        let mut all: Vec<_> = (points.iter().copied())
            .filter(|p| p.at < self.end)
            .collect();
        let (Some(&first), Some(&last)) = (all.first(), all.last()) else {
            return all;
        };
        if self.cycle {
            let turn = Line::of(points, self).read(0.0).unwrap_or_default();
            if first.at > 0.0 {
                all.insert(0, point(0.0, turn));
            }
            if last.at < LAST * self.end {
                all.push(point(LAST * self.end, turn));
            }
            return all;
        }
        let end = all.len() - 1;
        if !rests(&last) {
            all[end].tension = HOLD.into();
        }
        if first.at > 0.0 {
            let start = holds(0.0, first.value);
            let tension = if rests(&first) {
                first.tension
            } else {
                start.tension
            };
            all.insert(0, Breakpoint { tension, ..start });
        }
        all
    }

    /// Upside down.
    pub(super) fn flipped(self, points: &[Breakpoint]) -> Vec<Breakpoint> {
        let turn = |p: &Breakpoint| Breakpoint {
            value: self.low + 1.0 - p.value,
            ..*p
        };
        points.iter().map(turn).collect()
    }

    /// From its end to its start.
    pub(super) fn reversed(self, points: &[Breakpoint]) -> Vec<Breakpoint> {
        let whole = self.whole(points);
        let hair = (1.0 - LAST) * self.end;
        let mut all: Vec<Breakpoint> = Vec::new();
        for (i, p) in whole.iter().enumerate().rev() {
            let next = whole.get(i + 1);
            let from = self.end - next.map_or(self.end, |n| n.at);
            let line = next.filter(|n| p.tension.abs() <= 1.0 && !rests(n));
            let Some(next) = line else {
                let flat = if p.tension.abs() <= 1.0 {
                    holds(from, p.value)
                } else {
                    Breakpoint { at: from, ..*p }
                };
                all.push(flat);
                continue;
            };
            all.push(Breakpoint {
                at: from,
                value: next.value,
                tension: -p.tension,
            });
            // It arrives before what follows begins.
            all.push(point(self.end - p.at - hair, p.value));
        }
        all.retain(|p| p.at < self.end);
        // Where a line goes on from the last, one point does for both.
        let mut kept: Vec<Breakpoint> = Vec::new();
        for (i, p) in all.iter().enumerate() {
            let next = all.get(i + 1);
            let joint = next.is_some_and(|n| n.at - p.at <= 1.5 * hair && n.value == p.value);
            if !(joint && p.tension == 0.0 && i > 0) && kept.last().is_none_or(|k| k.at < p.at) {
                kept.push(*p);
            }
        }
        self.fitted(kept)
    }

    /// As often as it goes into `rounds` times its length, one after
    /// another.
    fn rounds(self, points: &[Breakpoint], rounds: usize) -> Vec<Breakpoint> {
        let whole = self.whole(points);
        let round = |n| {
            let on = n as f64 * self.end;
            let shifted = move |p: &Breakpoint| Breakpoint {
                at: p.at + on,
                ..*p
            };
            whole.iter().map(shifted).collect::<Vec<_>>()
        };
        (0..rounds).flat_map(round).collect()
    }

    /// Twice in the time of one, unless that takes too many points.
    pub(super) fn twice(self, points: &[Breakpoint]) -> Option<Vec<Breakpoint>> {
        let mut all = self.rounds(points, 2);
        for p in &mut all {
            p.at /= 2.0;
        }
        (all.len() <= self.most()).then_some(all)
    }

    /// Without the points that a straight line does without.
    pub(super) fn tidied(self, points: &[Breakpoint]) -> Vec<Breakpoint> {
        let height = 1.0 - self.low;
        let mut all: Vec<Breakpoint> = Vec::new();
        // Straight lines run up to and with the first point that bends,
        // holds or lets go.
        for run in points.split_inclusive(|p| p.tension != 0.0) {
            all.extend(simplify(run, 2.0 * NEAR * height, self.most()));
        }
        all
    }

    /// The line `points` of the kind `from` on this one: a lane goes round
    /// as often as there is room for, and an LFO's wave fills the length.
    pub(super) fn taking(self, points: &[Breakpoint], from: Kind) -> Vec<Breakpoint> {
        if from == self {
            return points.to_vec();
        }
        let whole = from.whole(points);
        let mut all = whole.clone();
        if from.cycle || self.cycle {
            for p in &mut all {
                p.at *= self.end / from.end;
            }
        } else {
            let rounds = (self.end / from.end).ceil().max(1.0) as usize;
            if whole.len() * rounds <= self.most() {
                all = from.rounds(points, rounds);
            }
            self.cut(&mut all);
        }
        for p in &mut all {
            let share = (p.value - from.low) / (1.0 - from.low);
            p.value = self.low + share * (1.0 - self.low);
        }
        self.fitted(all)
    }

    /// Ends a line that runs on past the end where it crosses it: a bent one
    /// as a few straight ones.
    fn cut(self, points: &mut Vec<Breakpoint>) {
        let next = points.partition_point(|p| p.at < self.end);
        if next == 0 || next == points.len() || points[next - 1].tension.abs() > 1.0 {
            return;
        }
        let from = points[next - 1].at;
        let line = Line::of(points, self);
        let part = (0..=16).filter_map(|i| {
            let at = from + (LAST * self.end - from) * f64::from(i) / 16.0;
            Some(point(at, line.read(at)?))
        });
        let part = simplify(&part.collect::<Vec<_>>(), NEAR / 2.0, 8);
        points.truncate(next - 1);
        points.extend(part.into_iter().filter(|p| p.at >= from));
    }

    /// `points` as this kind may have them: inside its length, and an LFO's
    /// all joined by lines.
    fn fitted(self, mut points: Vec<Breakpoint>) -> Vec<Breakpoint> {
        points.retain(|p| p.at < self.end);
        if self.cycle {
            let mut lines: Vec<Breakpoint> = Vec::new();
            for (i, p) in points.iter().enumerate() {
                if p.tension.abs() <= 1.0 {
                    lines.push(*p);
                    continue;
                }
                // A held stretch is a level line up to the next point.
                let until = points.get(i + 1).map_or(self.end, |n| n.at);
                let last = until - (1.0 - LAST) * self.end;
                lines.push(point(p.at, p.value));
                if last > p.at {
                    lines.push(point(last, p.value));
                }
            }
            points = lines;
        }
        if points.len() > self.most() {
            points = simplify(&points, NEAR, self.most());
        }
        points
    }

    /// `points` with the line a finger drew along `path` over them: where it
    /// was, it alone; the rest as it was.
    pub(super) fn laid(self, points: &[Breakpoint], path: &[Breakpoint]) -> Vec<Breakpoint> {
        let level = path.first().map_or(self.low, |p| p.value);
        if self.stepped {
            return overdub_held(points, path, self.end, level);
        }
        let height = 1.0 - self.low;
        let path = simplify(path, NEAR * height, self.most() / 2);
        let old = if self.cycle {
            self.whole(points)
        } else {
            points.to_vec()
        };
        self.fitted(overdub(&old, &path, self.end, level))
    }
}

/// Has the line `path` go on to `to`: over what it drew before, where the
/// finger comes back.
pub(super) fn drawn_on(path: &mut Vec<Breakpoint>, last: Breakpoint, to: Breakpoint) {
    let (lo, hi) = (last.at.min(to.at), last.at.max(to.at));
    path.retain(|p| (p.at < lo || p.at > hi) || (p.at == last.at && to.at != last.at));
    let i = path.partition_point(|p| p.at < to.at);
    path.insert(i, to);
}

#[cfg(test)]
mod tests {
    use super::*;

    const LANE: Kind = Kind {
        cycle: false,
        stepped: false,
        end: 16.0,
        low: 0.0,
    };
    const WAVE: Kind = Kind {
        cycle: true,
        stepped: false,
        end: 1.0,
        low: -1.0,
    };

    fn bent(at: f64, value: f64, tension: f64) -> Breakpoint {
        Breakpoint { at, value, tension }
    }

    /// Whether `a` at each place reads as `b` does where `of` has it, but
    /// for the hair of a jump.
    fn same(a: &Line, b: &Line, end: f64, of: impl Fn(f64) -> f64) {
        for i in 0..400 {
            let at = (f64::from(i) + 0.5) / 400.0 * end;
            let (a, b) = (a.read(at), b.read(of(at)));
            let near = match (a, b) {
                (Some(a), Some(b)) => (a - b).abs() < 0.02,
                (a, b) => a == b,
            };
            assert!(near, "at {at}: {a:?}, not {b:?}");
        }
    }

    fn lines() -> Vec<Vec<Breakpoint>> {
        let hold = f64::from(HOLD);
        let rest = f64::from(REST);
        vec![
            vec![
                bent(3.0, 0.2, 0.5),
                bent(9.0, 0.9, 0.0),
                bent(12.0, 0.4, 0.0),
            ],
            vec![
                bent(0.0, 0.2, hold),
                bent(4.0, 0.9, 0.0),
                bent(8.0, 0.1, rest),
            ],
            vec![
                bent(2.0, 0.0, rest),
                bent(4.0, 0.3, -0.7),
                bent(8.0, 0.8, hold),
            ],
        ]
    }

    #[test]
    fn a_line_turned_round_reads_from_its_end() {
        for points in lines() {
            let line = Line::of(&points, LANE);
            let back = Line::of(&LANE.reversed(&points), LANE);
            same(&back, &line, 16.0, |at| 16.0 - at);
        }
        for wave in Wave::ALL {
            let line = Line::of(&wave.shape(), WAVE);
            let back = Line::of(&WAVE.reversed(&wave.shape()), WAVE);
            same(&back, &line, 1.0, |at| 1.0 - at);
        }
    }

    #[test]
    fn a_line_twice_as_fast_plays_twice() {
        for points in lines() {
            let line = Line::of(&points, LANE);
            let twice = LANE.twice(&points).expect("room");
            same(&Line::of(&twice, LANE), &line, 16.0, |at| 2.0 * at % 16.0);
        }
        let many: Vec<_> = (0..200).map(|i| point(f64::from(i) / 16.0, 0.0)).collect();
        assert_eq!(LANE.twice(&many), None);
    }

    #[test]
    fn a_loop_goes_round_in_a_longer_line() {
        let long = Kind { end: 40.0, ..LANE };
        for points in lines() {
            let line = Line::of(&points, LANE);
            let round = long.taking(&points, LANE);
            assert!(round.iter().all(|p| p.at < 40.0));
            same(&Line::of(&round, long), &line, 40.0, |at| at % 16.0);
        }
        let wave = WAVE.taking(&Wave::Sine.lane(16.0), LANE);
        same(
            &Line::of(&wave, WAVE),
            &Line::of(&Wave::Sine.shape(), WAVE),
            1.0,
            |at| at,
        );
    }

    #[test]
    fn a_drawn_line_replaces_only_what_it_crossed() {
        let old = vec![point(0.0, 0.0), point(15.0, 1.0)];
        let mut path = vec![point(4.0, 0.9)];
        for (from, to) in [(4.0, 6.0), (6.0, 8.0), (8.0, 7.0)] {
            let last = *path.iter().find(|p| p.at == from).expect("it");
            let value = if to == 7.0 { 0.1 } else { 0.9 };
            drawn_on(&mut path, last, point(to, value));
        }
        assert_eq!(path.len(), 4, "it came back to 7: {path:?}");
        let new = Line::of(&LANE.laid(&old, &path), LANE);
        let was = Line::of(&old, LANE);
        for at in [1.0, 3.5, 9.0, 14.0] {
            let (new, was) = (new.read(at).expect("a line"), was.read(at).expect("one"));
            assert!((new - was).abs() < 1e-3, "at {at}");
        }
        assert!((new.read(5.0).expect("a line") - 0.9).abs() < 0.02);
        assert!((new.read(7.0).expect("a line") - 0.1).abs() < 0.02);
    }
}
