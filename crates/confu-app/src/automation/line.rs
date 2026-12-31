//! Lines: the shapes a curve can start from, and what the pads and a finger
//! that draws make of a line.

use confu_sdk::curve::{self, HOLD, Point, REST};
use confu_song::automation::{Breakpoint, CURVE_POINTS, MAX_POINTS, overdub, simplify};

/// How far a tidied line may be off, as a share of its height.
const NEAR: f64 = 0.015;
/// The end of a line that runs on to its start stands this far before it.
const LAST: f64 = 0.999;
/// What follows a point that holds.
const HOLDS: f64 = HOLD as f64;
/// The bend that has a line start softly; the other way it ends softly.
const SOFT: f64 = 0.6;
/// The parts a line is read in, four times over, where its mean is taken.
const PARTS: u32 = 16;
/// How far a bend of 1 moves the middle of a line.
pub(super) const BENT: f64 = 0.48;
/// The steps of a shape that is random, and of one for a switch.
const STEPS: usize = 8;

/// An LFO's wave.
pub(super) const WAVE: Kind = Kind {
    cycle: true,
    stepped: false,
    end: 1.0,
    low: -1.0,
};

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

/// From here on the control goes its own way.
pub(super) const LETS_GO: Breakpoint = Breakpoint {
    at: 0.0,
    value: 0.5,
    tension: REST as f64,
};

/// The bend of the piece of a line bent by `tension` between the shares
/// `ends` of its way: a piece of such a line is one again.
fn cut(tension: f64, [from, to]: [f64; 2]) -> f64 {
    if tension == 0.0 {
        return 0.0;
    }
    // As `confu_sdk::curve` bends: u / (k (1 - u) + 1).
    let k = 1.0 / (0.5 - BENT * tension).clamp(0.02, 0.98) - 2.0;
    let k = k * (to - from) / (k * (1.0 - to) + 1.0);
    ((0.5 - 1.0 / (k + 2.0)) / BENT).clamp(-1.0, 1.0)
}

/// A place later on.
pub(super) trait Later {
    fn later(&self, by: f64) -> Self;
}

impl Later for Breakpoint {
    fn later(&self, by: f64) -> Self {
        Self {
            at: self.at + by,
            ..*self
        }
    }
}

/// The shapes a curve can start from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shape {
    Rise,
    Fall,
    Hill,
    Dip,
    Wave,
    Pulse,
    Steps,
    Random,
}

impl Shape {
    #[cfg(test)]
    const ALL: [Self; 8] = [
        Self::Rise,
        Self::Fall,
        Self::Hill,
        Self::Dip,
        Self::Wave,
        Self::Pulse,
        Self::Steps,
        Self::Random,
    ];

    /// Once over a length of 1: place, height and what follows. `seed`
    /// gives a random one its heights.
    fn points(self, seed: u64) -> Vec<[f64; 3]> {
        let held = |heights: &[f64]| {
            let wide = 1.0 / heights.len() as f64;
            let place = |(i, h): (usize, &f64)| [i as f64 * wide, *h, HOLDS];
            heights.iter().enumerate().map(place).collect()
        };
        match self {
            Self::Rise => vec![[0.0, 0.0, 0.0], [LAST, 1.0, 0.0]],
            Self::Fall => vec![[0.0, 1.0, 0.0], [LAST, 0.0, 0.0]],
            Self::Hill => vec![[0.0, 0.0, -SOFT], [0.5, 1.0, SOFT], [LAST, 0.0, 0.0]],
            Self::Dip => vec![[0.0, 1.0, -SOFT], [0.5, 0.0, SOFT], [LAST, 1.0, 0.0]],
            Self::Wave => vec![
                [0.0, 0.5, -SOFT],
                [0.25, 1.0, SOFT],
                [0.5, 0.5, -SOFT],
                [0.75, 0.0, SOFT],
                [LAST, 0.5, 0.0],
            ],
            Self::Pulse => held(&[1.0, 0.0]),
            Self::Steps => held(&[0.1, 0.65, 0.35, 0.95]),
            Self::Random => {
                let mut dice = seed | 1;
                let heights: [f64; STEPS] = std::array::from_fn(|_| {
                    // Marsaglia's xorshift.
                    dice ^= dice << 13;
                    dice ^= dice >> 7;
                    dice ^= dice << 17;
                    (dice % 101) as f64 / 100.0
                });
                held(&heights)
            }
        }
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

    /// `shape` once over the length.
    pub(super) fn shape(self, shape: Shape, seed: u64) -> Vec<Breakpoint> {
        let point = |[at, height, tension]: [f64; 3]| Breakpoint {
            at: at * self.end,
            value: self.low + height * (1.0 - self.low),
            tension,
        };
        let mut points: Vec<_> = shape.points(seed).into_iter().map(point).collect();
        if self.stepped {
            return self.steps(&points, self.end / STEPS as f64);
        }
        // What goes round runs on to its start by itself.
        let same = points.last().is_some_and(|p| p.value == points[0].value);
        if self.cycle && same && !rests(&points[0]) && points[0].tension != HOLDS {
            points.pop();
        }
        self.fitted(points)
    }

    /// The line `points` in steps `wide`, each as high as it is there.
    fn steps(self, points: &[Breakpoint], wide: f64) -> Vec<Breakpoint> {
        let line = Line::of(points, self);
        let count = (self.end / wide).ceil() as u32;
        let step = |i| {
            let at = f64::from(i) * wide;
            Some(holds(at, line.read(at + wide / 2.0)?))
        };
        (0..count).filter_map(step).collect()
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
            let by = n as f64 * self.end;
            whole.iter().map(|p| p.later(by)).collect::<Vec<_>>()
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

    /// Its first half over the whole length.
    pub(super) fn half(self, points: &[Breakpoint]) -> Vec<Breakpoint> {
        let mut all = self.part(points, 0.0, self.end / 2.0);
        for p in &mut all {
            p.at *= 2.0;
        }
        self.fitted(all)
    }

    /// The points that read from 0 as the line does from `a` to `b`.
    pub(super) fn part(self, points: &[Breakpoint], a: f64, b: f64) -> Vec<Breakpoint> {
        let points = if self.cycle {
            &self.whole(points)
        } else {
            points
        };
        let line = Line::of(points, self);
        let last = b - (1.0 - LAST) * (b - a);
        let mut all: Vec<Breakpoint> = Vec::new();
        let mut put = |at: f64, value: f64, tension: f64| {
            let at = at - a;
            if all.last().is_none_or(|p| p.at < at) {
                all.push(Breakpoint { at, value, tension });
            }
        };
        if let Some(first) = points.first().filter(|p| p.at > a) {
            let tension = if rests(first) { first.tension } else { HOLDS };
            // A line that comes from nowhere is level up to its start.
            put(a, first.value, tension);
        }
        for (i, p) in points.iter().enumerate().filter(|(_, p)| p.at < b) {
            let next = points.get(i + 1);
            if next.is_some_and(|n| n.at <= a) {
                continue;
            }
            let from = p.at.max(a);
            if next.is_none() && b >= self.end {
                // The line's own last point: nothing comes after it.
                put(from, p.value, p.tension);
                continue;
            }
            let bends = p.tension.abs() <= 1.0;
            let Some(next) = next.filter(|n| bends && !rests(n)) else {
                // Level, or let go, up to what comes.
                put(from, p.value, if bends { HOLDS } else { p.tension });
                continue;
            };
            let read = |at| line.read(at).unwrap_or(p.value);
            let to = last.min(next.at);
            let ends = [from, to].map(|at| (at - p.at) / (next.at - p.at));
            put(from, read(from), cut(p.tension, ends));
            if next.at >= b {
                put(to, read(to), 0.0);
            }
        }
        all
    }

    /// The line with a point at each end where it is level there, so that
    /// it can be tilted.
    pub(super) fn level(self, points: &[Breakpoint]) -> Vec<Breakpoint> {
        let on = points.iter().filter(|p| p.at < self.end);
        let mut all: Vec<_> = on.copied().collect();
        if self.stepped {
            return all;
        }
        if let Some(&first) = all.first().filter(|p| p.at > 0.0 && !rests(p)) {
            all.insert(0, point(0.0, first.value));
        }
        let last = all.last().filter(|p| p.tension.abs() <= 1.0);
        if let Some(&last) = last.filter(|p| p.at < LAST * self.end) {
            all.push(point(LAST * self.end, last.value));
        }
        all
    }

    /// `points` with `inside` from `a` to `b`, whose first place is 0. What
    /// lies outside sounds as it did: the line has a point at an edge if it
    /// needs one there.
    pub(super) fn with(
        self,
        points: &[Breakpoint],
        (a, b): (f64, f64),
        inside: &[Breakpoint],
    ) -> Vec<Breakpoint> {
        let points = if points.is_empty() {
            &[LETS_GO]
        } else {
            points
        };
        let mut all = Vec::new();
        if a > 0.0 {
            all = self.part(points, 0.0, a);
        }
        let mut join = |next: &[Breakpoint], from: f64, before: f64| {
            let near = 1.5 * (1.0 - LAST) * before;
            if let (Some(p), Some(n)) = (all.last(), next.first())
                && from + n.at - p.at <= near
                && (n.value - p.value).abs() <= NEAR / 8.0
                && !(rests(p) || rests(n))
            {
                all.pop();
            }
            all.extend(next.iter().map(|p| p.later(from)));
        };
        join(inside, a, a);
        if b < self.end {
            join(&self.part(points, b, self.end), b, b - a);
        }
        self.fitted(all)
    }

    /// `by` times as far from its mean as it was.
    pub(super) fn spread(self, points: &[Breakpoint], by: f64) -> Vec<Breakpoint> {
        let line = Line::of(points, self);
        let spots = 4 * PARTS;
        let at = |i| (f64::from(i) + 0.5) / f64::from(spots) * self.end;
        let read: Vec<f64> = (0..spots).filter_map(|i| line.read(at(i))).collect();
        let mean = read.iter().sum::<f64>() / read.len().max(1) as f64;
        let far = |p: &Breakpoint| Breakpoint {
            value: (mean + (p.value - mean) * by).clamp(self.low, 1.0),
            ..*p
        };
        points.iter().map(far).collect()
    }

    /// Its lines start and end softly where it turns, and run through where
    /// it goes on.
    pub(super) fn smoothed(self, points: &[Breakpoint]) -> Vec<Breakpoint> {
        let turns = |i: usize| {
            let (Some(before), Some(after)) = (
                i.checked_sub(1).map(|i| points[i].value),
                points.get(i + 1).map(|p| p.value),
            ) else {
                return true;
            };
            (points[i].value - before) * (after - points[i].value) <= 0.0
        };
        let mut all = Vec::new();
        for (i, p) in points.iter().enumerate() {
            let next = points.get(i + 1).filter(|n| n.value != p.value);
            let Some(next) = next.filter(|n| p.tension.abs() <= 1.0 && !rests(n)) else {
                all.push(*p);
                continue;
            };
            let bend = |tension| Breakpoint { tension, ..*p };
            match (turns(i), turns(i + 1)) {
                (true, true) => {
                    all.push(bend(SOFT));
                    let half = point((p.at + next.at) / 2.0, (p.value + next.value) / 2.0);
                    all.push(Breakpoint {
                        tension: -SOFT,
                        ..half
                    });
                }
                (true, false) => all.push(bend(SOFT)),
                (false, true) => all.push(bend(-SOFT)),
                (false, false) => all.push(bend(0.0)),
            }
        }
        if all.len() > self.most() {
            return points.to_vec();
        }
        all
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
            all = self.part(&all, 0.0, self.end);
        }
        for p in &mut all {
            let share = (p.value - from.low) / (1.0 - from.low);
            p.value = self.low + share * (1.0 - self.low);
        }
        self.fitted(all)
    }

    /// The line `points` of the lane `from`, as long as this one.
    pub(super) fn stretching(self, points: &[Breakpoint], from: Kind) -> Vec<Breakpoint> {
        let mut all = points.to_vec();
        all.retain(|p| p.at < from.end);
        for p in &mut all {
            p.at *= self.end / from.end;
        }
        self.fitted(all)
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
    /// was, it alone; the rest as it was. In steps `wide` if it has them.
    pub(super) fn laid(
        self,
        points: &[Breakpoint],
        path: &[Breakpoint],
        steps: Option<f64>,
    ) -> Vec<Breakpoint> {
        let (Some(first), Some(last)) = (path.first(), path.last()) else {
            return points.to_vec();
        };
        if let Some(wide) = steps {
            let from = (first.at / wide).floor() * wide;
            let to = (((last.at / wide).floor() + 1.0) * wide).min(self.end);
            let line = Line::of(
                path,
                Self {
                    cycle: false,
                    ..self
                },
            );
            let count = ((to - from) / wide).ceil() as u32;
            let step = |i| {
                let at = from + f64::from(i) * wide;
                // Where the finger was within it, at its middle if it was.
                let was = (at + wide / 2.0).clamp(first.at, last.at);
                Some(holds(at, line.read(was)?))
            };
            let mut all = Vec::new();
            if from > 0.0 && !points.is_empty() {
                all = self.part(points, 0.0, from);
            }
            all.extend((0..count).filter_map(step));
            if to < self.end {
                let after = self.part(points, to, self.end);
                all.extend(after.iter().map(|p| p.later(to)));
            }
            return self.fitted(all);
        }
        let height = 1.0 - self.low;
        let path = simplify(path, NEAR * height, self.most() / 2);
        let old = if self.cycle {
            self.whole(points)
        } else {
            points.to_vec()
        };
        self.fitted(overdub(&old, &path, self.end, first.value))
    }
}

/// The part of the line `path` over `from` and `end` steps on, from 0: with
/// points where it crosses their edges.
pub(super) fn within(path: &[Breakpoint], from: f64, end: f64) -> Vec<Breakpoint> {
    let to = from + LAST * end;
    let mut part = Vec::new();
    for (i, p) in path.iter().enumerate() {
        if let Some(q) = i.checked_sub(1).map(|i| path[i]) {
            for edge in [from, to] {
                if q.at < edge && edge < p.at {
                    let share = (edge - q.at) / (p.at - q.at);
                    part.push(point(edge - from, q.value + share * (p.value - q.value)));
                }
            }
        }
        if (from..=to).contains(&p.at) {
            part.push(point(p.at - from, p.value));
        }
    }
    part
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
        for shape in Shape::ALL {
            let points = WAVE.shape(shape, 7);
            let line = Line::of(&points, WAVE);
            let back = Line::of(&WAVE.reversed(&points), WAVE);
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
        let wave = WAVE.taking(&LANE.shape(Shape::Wave, 0), LANE);
        let own = WAVE.shape(Shape::Wave, 0);
        same(&Line::of(&wave, WAVE), &Line::of(&own, WAVE), 1.0, |at| at);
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
        let new = Line::of(&LANE.laid(&old, &path, None), LANE);
        let was = Line::of(&old, LANE);
        for at in [1.0, 3.5, 9.0, 14.0] {
            let (new, was) = (new.read(at).expect("a line"), was.read(at).expect("one"));
            assert!((new - was).abs() < 1e-3, "at {at}");
        }
        assert!((new.read(5.0).expect("a line") - 0.9).abs() < 0.02);
        assert!((new.read(7.0).expect("a line") - 0.1).abs() < 0.02);
    }

    #[test]
    fn a_part_of_a_line_reads_as_the_line_does_there() {
        for points in lines() {
            let line = Line::of(&points, LANE);
            for (a, b) in [
                (0.0, 16.0),
                (0.0, 5.0),
                (3.5, 10.0),
                (8.0, 9.0),
                (13.0, 16.0),
            ] {
                let part = Line::of(&LANE.part(&points, a, b), LANE);
                same(&part, &line, b - a, |at| at + a);
            }
            let half = Line::of(&LANE.half(&points), LANE);
            same(&half, &line, 16.0, |at| at / 2.0);
        }
    }

    #[test]
    fn a_bent_line_cut_anywhere_stays_the_same_line() {
        for tension in [-1.0, -0.6, 0.3, 1.0] {
            let points = [bent(0.0, 0.1, tension), bent(15.0, 0.9, 0.0)];
            let line = Line::of(&points, LANE);
            for (a, b) in [(0.0, 7.0), (3.0, 8.0), (12.0, 16.0)] {
                let part = LANE.part(&points, a, b);
                assert!(part.len() <= 3, "{part:?}");
                let part = Line::of(&part, LANE);
                for i in 0..90 {
                    let at = f64::from(i) / 100.0 * (b - a);
                    let (p, l) = (part.read(at), line.read(a + at));
                    let far = p.expect("a line") - l.expect("one");
                    assert!(far.abs() < 1e-4, "{tension} from {a} at {at}: {far}");
                }
            }
        }
    }

    #[test]
    fn a_line_with_a_new_middle_is_the_old_one_round_it() {
        let new = [point(0.0, 0.5), point(1.0, 1.0), bent(2.0, 0.0, HOLDS)];
        for points in lines() {
            let line = Line::of(&points, LANE);
            for (a, b) in [(0.0, 3.0), (5.0, 8.0), (10.5, 16.0)] {
                let with = LANE.with(&points, (a, b), &new);
                assert!(with.windows(2).all(|w| w[0].at < w[1].at), "{with:?}");
                let read = Line::of(&with, LANE);
                assert!((read.read(a + 0.5).expect("new") - 0.75).abs() < 1e-3);
                // But for the hair before an edge.
                let near = |at: f64| (at > a - 0.02 && at < b) || at > 15.98;
                for at in (0..320)
                    .map(|i| f64::from(i) / 20.0)
                    .filter(|at| !near(*at))
                {
                    let same = match (read.read(at), line.read(at)) {
                        (Some(a), Some(b)) => (a - b).abs() < 2e-3,
                        (a, b) => a == b,
                    };
                    assert!(same, "at {at} round {a} to {b}: {with:?}");
                }
            }
        }
        let alone = LANE.with(&[], (4.0, 8.0), &new);
        let read = Line::of(&alone, LANE);
        assert_eq!([1.0, 9.0].map(|at| read.read(at)), [None, None]);
    }

    #[test]
    fn a_line_drawn_in_steps_holds_one_value_a_place() {
        let old = vec![point(0.0, 0.0), point(15.0, 1.0)];
        let path = [point(4.2, 0.8), point(5.5, 0.8), point(6.9, 0.2)];
        let points = LANE.laid(&old, &path, Some(1.0));
        let (new, was) = (Line::of(&points, LANE), Line::of(&old, LANE));
        let held = points.iter().filter(|p| p.tension == HOLDS);
        let at: Vec<f64> = held.map(|p| p.at).collect();
        assert_eq!(at, [4.0, 5.0, 6.0], "{points:?}");
        assert_eq!(new.read(4.1), new.read(4.9));
        for at in [1.0, 3.9, 7.1, 12.0] {
            let (new, was) = (new.read(at).expect("a line"), was.read(at).expect("one"));
            assert!((new - was).abs() < 0.01, "at {at}: {new}, not {was}");
        }
        let switch = Kind {
            stepped: true,
            ..LANE
        };
        for shape in Shape::ALL {
            let held = |p: &Breakpoint| p.tension == HOLDS;
            assert!(switch.shape(shape, 3).iter().all(held), "{shape:?}");
        }
    }

    #[test]
    fn a_line_spreads_round_its_mean_and_smooths_once() {
        let points = vec![point(0.0, 0.4), point(8.0, 0.6), point(15.9, 0.4)];
        let more = LANE.spread(&points, 1.25);
        assert!((more[1].value - 0.625).abs() < 0.005, "{more:?}");
        assert!((more[0].value - 0.375).abs() < 0.005, "{more:?}");
        let soft = LANE.smoothed(&points);
        assert_eq!(soft.len(), 5);
        assert_eq!(LANE.smoothed(&soft), soft, "once is enough");
    }

    #[test]
    fn a_path_over_a_border_is_cut_there() {
        let path = [point(14.0, 0.2), point(18.0, 0.6)];
        let (left, right) = (within(&path, 0.0, 16.0), within(&path, 16.0, 16.0));
        assert!((left[1].value - 0.4).abs() < 0.01 && left.len() == 2);
        assert_eq!(right[0], point(0.0, 0.4));
        assert_eq!(right[1], point(2.0, 0.6));
        assert_eq!(within(&path, 32.0, 16.0), []);
    }
}
