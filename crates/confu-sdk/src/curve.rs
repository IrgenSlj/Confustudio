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
    /// `-1..1`.
    pub tension: f32,
}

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

fn segment(from: Point, to_value: f32, u: f64) -> f32 {
    let t = bend(u as f32, from.tension);
    from.value + (to_value - from.value) * t
}

/// Whether `points` are strictly sorted within `0..end`, with values in
/// `lo..=1` and bends in `-1..=1`, as the readers below need them.
pub fn sorted(points: &[Point], end: f64, lo: f32) -> bool {
    points.iter().all(|p| {
        p.at.is_finite()
            && (0.0..end).contains(&p.at)
            && (lo..=1.0).contains(&p.value)
            && (-1.0..=1.0).contains(&p.tension)
    }) && points.windows(2).all(|w| w[0].at < w[1].at)
}

/// The value at `x` of at least one [`sorted`] point: the first value before
/// the first point, the last value after the last one.
pub fn held_at(points: &[Point], x: f64) -> f32 {
    let next = points.partition_point(|p| p.at <= x);
    if next == 0 {
        return points[0].value;
    }
    let from = points[next - 1];
    match points.get(next) {
        None => from.value,
        Some(to) => segment(from, to.value, (x - from.at) / (to.at - from.at)),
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
        assert_eq!(held_at(&points, 0.0), 0.2, "holds the first value");
        assert_eq!(held_at(&points, 6.0), 0.5);
        assert_eq!(held_at(&points, 12.5), 0.8, "holds the last value");
        // On a point the curve reads the point itself, not the end of the
        // segment before it, which can round a step away.
        let points = [
            point(0.0, 0.15, 0.0),
            point(4.0, 0.7, 0.0),
            point(8.0, 0.15, 0.0),
        ];
        assert_eq!(held_at(&points, 4.0), 0.7);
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
