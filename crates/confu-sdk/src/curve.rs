//! The one breakpoint curve (A5): automation lanes, LFO shapes and recorded
//! paths are all points with a position, a value and a bend.
//!
//! Only arithmetic, no transcendental math, so native and WASM agree bit
//! for bit.

/// A breakpoint. `tension` bends the segment that starts here: 0 is a
/// straight line, toward 1 it rises late, toward -1 it rises early.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// Lane: steps from the loop's start. Shape: phase, `0..1`.
    pub at: f64,
    /// Lane: normalized value, `0..1`. Shape: `-1..1`.
    pub value: f32,
    /// `-1..1`; in a lane also [`HOLD`] or [`REST`].
    pub tension: f32,
}

/// The tension of a lane's point that holds its value until the next one.
pub const HOLD: f32 = 2.0;
/// The tension of a lane's point that lets go: until the next one the lane
/// sets nothing, and the point's value means nothing.
pub const REST: f32 = 3.0;

/// `x` modulo `m`, in `0..m`.
pub fn wrap(x: f64, m: f64) -> f64 {
    let r = x - libm::floor(x / m) * m;
    if r >= m || r < 0.0 { 0.0 } else { r }
}

/// Schlick's bias: a tension curve from multiplies and one divide, so it is
/// exact everywhere. `u` in `0..1`; tension 0 returns `u`.
fn bend(u: f32, tension: f32) -> f32 {
    if tension == 0.0 {
        return u;
    }
    let b = (0.5 - 0.48 * tension).clamp(0.02, 0.98);
    u / ((1.0 / b - 2.0) * (1.0 - u) + 1.0)
}

/// Whether a lane's point lets go.
fn rests(point: &Point) -> bool {
    point.tension == REST
}

fn segment(from: Point, to_value: f32, u: f64) -> f32 {
    let t = bend(u as f32, from.tension);
    from.value + (to_value - from.value) * t
}

/// Whether `points` are strictly sorted within `0..end`, with values in
/// `lo..=1` and bends in `-1..=1`, as the readers below need them.
pub fn sorted(points: &[Point], end: f64, lo: f32) -> bool {
    ordered(points, end, lo, |_| false)
}

/// Whether `points` make a lane: as [`sorted`], in `0..` and `0..=1`, where a
/// point may also hold or let go.
pub fn drawn(points: &[Point]) -> bool {
    ordered(points, f64::INFINITY, 0.0, |t| t == HOLD || t == REST)
}

fn ordered(points: &[Point], end: f64, lo: f32, also: fn(f32) -> bool) -> bool {
    points.iter().all(|p| {
        p.at.is_finite()
            && (0.0..end).contains(&p.at)
            && (lo..=1.0).contains(&p.value)
            && ((-1.0..=1.0).contains(&p.tension) || also(p.tension))
    }) && points.windows(2).all(|w| w[0].at < w[1].at)
}

/// The value at `x` of at least one [`drawn`] point: the first value before
/// the first point, the last value after the last one, and none where a point
/// has let go. A line toward such a point holds: it has nowhere to go.
pub fn held_at(points: &[Point], x: f64) -> Option<f32> {
    let next = points.partition_point(|p| p.at <= x);
    let from = points[next.max(1) - 1];
    if rests(&from) {
        return None;
    }
    match points.get(next) {
        Some(to) if next > 0 && from.tension != HOLD && !rests(to) => {
            let u = (x - from.at) / (to.at - from.at);
            Some(segment(from, to.value, u))
        }
        _ => Some(from.value),
    }
}

/// The value at phase `p` (`0..1`) of a cycle of at least one [`sorted`]
/// point, which runs on from the last point to the first.
pub fn cycle_at(shape: &[Point], p: f64) -> f32 {
    let next = shape.partition_point(|q| q.at <= p);
    let (from, to, span_end) = if next == 0 {
        // Before the first point: the segment from the last point.
        let last = shape[shape.len() - 1];
        let from = Point {
            at: last.at - 1.0,
            ..last
        };
        (from, shape[0], shape[0].at)
    } else if next == shape.len() {
        (shape[next - 1], shape[0], shape[0].at + 1.0)
    } else {
        (shape[next - 1], shape[next], shape[next].at)
    };
    // Sorted points in `0..1` are apart, so even the segments over the
    // cycle's end are wider than zero.
    segment(from, to.value, (p - from.at) / (span_end - from.at))
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn point(at: f64, value: f32, tension: f32) -> Point {
        Point { at, value, tension }
    }

    #[test]
    fn wrap_stays_below_its_modulus() {
        // A tiny negative tick rounds up to the modulus itself.
        for (x, m) in [
            (-1e-300, 3840.0),
            (-1e-17, 1.0),
            (7680.0, 3840.0),
            (-0.25, 1.0),
        ] {
            let r = wrap(x, m);
            assert!((0.0..m).contains(&r), "{x} mod {m} = {r}");
        }
        assert_eq!(wrap(-0.25, 1.0), 0.75);
        assert_eq!(wrap(5000.0, 3840.0), 1160.0);
        assert_eq!(wrap(-100.0, 3840.0), 3740.0);
    }

    #[test]
    fn tension_bends_without_moving_the_ends() {
        for t in [-1.0, -0.5, 0.5, 1.0] {
            assert_eq!(bend(0.0, t), 0.0);
            assert!((bend(1.0, t) - 1.0).abs() < 1e-6);
        }
        assert!(bend(0.5, 0.8) < 0.5, "positive tension rises late");
        assert!(bend(0.5, -0.8) > 0.5, "negative tension rises early");
        // The bias curve passes through its bias at the midpoint.
        for t in [-1.0, -0.25, 0.25, 1.0] {
            assert!((bend(0.5, t) - (0.5 - 0.48 * t)).abs() < 1e-6, "{t}");
        }
    }

    #[test]
    fn a_curve_interpolates_and_holds() {
        let points = [point(4.0, 0.2, 0.0), point(8.0, 0.8, 0.0)];
        assert_eq!(held_at(&points, 0.0), Some(0.2), "holds the first value");
        assert_eq!(held_at(&points, 6.0), Some(0.5));
        assert_eq!(held_at(&points, 12.5), Some(0.8), "holds the last value");
        // On a point the curve reads the point itself, not the end of the
        // segment before it, which can round a step away.
        let points = [
            point(0.0, 0.15, 0.0),
            point(4.0, 0.7, 0.0),
            point(8.0, 0.15, 0.0),
        ];
        assert_eq!(held_at(&points, 4.0), Some(0.7));
    }

    #[test]
    fn a_lane_holds_and_lets_go_where_a_shape_may_not() {
        let points = [
            point(1.0, 0.25, HOLD),
            point(2.0, 0.75, 0.5),
            point(3.0, 0.0, REST),
            point(4.0, 1.0, 0.0),
        ];
        assert!(drawn(&points));
        assert!(!sorted(&points, 5.0, 0.0), "a shape has no gaps");
        assert!(!drawn(&[point(0.0, 0.5, 2.5)]), "no other code");
        for (x, value) in [
            (0.0, Some(0.25)),
            (1.9, Some(0.25)),
            (2.0, Some(0.75)),
            (2.9, Some(0.75)),
            (3.0, None),
            (3.9, None),
            (4.0, Some(1.0)),
            (9.0, Some(1.0)),
        ] {
            assert_eq!(held_at(&points, x), value, "at {x}");
        }
        // Nothing comes before a first point that lets go.
        assert_eq!(held_at(&points[2..], 0.0), None);
    }

    #[test]
    fn a_cycle_runs_on_from_its_last_point_to_its_first() {
        let triangle = [
            point(0.0, 0.0, 0.0),
            point(0.25, 1.0, 0.0),
            point(0.75, -1.0, 0.0),
        ];
        assert_eq!(cycle_at(&triangle, 0.25), 1.0);
        assert_eq!(cycle_at(&triangle, 0.5), 0.0);
        assert_eq!(cycle_at(&triangle, 0.875), -0.5);
        // Before a first point past phase 0 too.
        let late = [point(0.25, 1.0, 0.0), point(0.75, -1.0, 0.0)];
        assert_eq!(cycle_at(&late, 0.0), 0.0);
        assert_eq!(cycle_at(&late, 0.125), 0.5);
        // On a point it reads the point, not a rounded segment end.
        let step = [point(0.0, 0.15, 0.0), point(0.5, 0.7, 0.0)];
        assert_eq!(cycle_at(&step, 0.5), 0.7);
        // One point is a flat line.
        assert_eq!(cycle_at(&[point(0.3, 0.5, 0.0)], 0.1), 0.5);
    }
}
