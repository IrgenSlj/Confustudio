//! Automation on a track instrument's params, in musical units: drawn
//! breakpoint lanes, which belong to a pattern's sequence. [`crate::compile`]
//! turns them into the engine's modulation (`confu_engine::modulation`).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_sdk::ModuleDescriptor;
use confu_sdk::curve::{self, Point};

use crate::error::ProjectError;
use crate::project::{Reader, STEPS};
use crate::write;

/// Most lanes in a sequence.
pub const LANES: usize = 4;
/// How far a recorded path may be off once it is a lane: a hundredth of the
/// param's range.
const TOLERANCE: f64 = 0.01;
/// Steps a recorded jump takes: under 4 ms at 120 BPM.
const STEEP: f64 = 1.0 / 32.0;
/// Most breakpoints in a lane or a modulator's shape.
pub const MAX_POINTS: usize = 32;

/// A breakpoint: where, what, and how the segment that starts here bends
/// (`-1..1`, 0 straight).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Breakpoint {
    /// Lane: steps from the loop start, `0..STEPS`. Shape: phase, `0..1`.
    pub at: f64,
    /// Lane: normalized param value, `0..1`. Shape: `-1..1`.
    pub value: f64,
    /// Segment bend, `-1..1`.
    pub tension: f64,
}

/// A drawn curve that sets one param over the sequence's loop.
#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    /// Param id on the track's instrument.
    pub param: String,
    /// Sorted by `at`; at least one.
    pub points: Vec<Breakpoint>,
}

fn param(instrument: &ModuleDescriptor, id: &str) -> Result<(), String> {
    instrument
        .param_index(id)
        .map(|_| ())
        .ok_or_else(|| format!("{} has no param `{id}`", instrument.id))
}

/// 1 to [`MAX_POINTS`] points, strictly ascending in `0..end`, values in
/// `lo..=1`, tensions in `-1..=1`.
pub(crate) fn sorted(points: &[Breakpoint], end: f64, lo: f64) -> bool {
    !points.is_empty()
        && points.len() <= MAX_POINTS
        && points.iter().all(|p| {
            (0.0..end).contains(&p.at)
                && (lo..=1.0).contains(&p.value)
                && (-1.0..=1.0).contains(&p.tension)
        })
        && points.windows(2).all(|w| w[0].at < w[1].at)
}

/// Checks a sequence's lanes: at most [`LANES`], one per param, points in
/// range and order, every param on `instrument`.
pub fn check_lanes(lanes: &[Lane], instrument: &ModuleDescriptor) -> Result<(), String> {
    if lanes.len() > LANES {
        return Err(format!("a sequence has at most {LANES} automation lanes"));
    }
    check(lanes, |id| param(instrument, id))
}

/// Checks lanes on what has the params `param` lets pass.
pub(crate) fn check(
    lanes: &[Lane],
    param: impl Fn(&str) -> Result<(), String>,
) -> Result<(), String> {
    for (i, lane) in lanes.iter().enumerate() {
        param(&lane.param)?;
        if lanes[..i].iter().any(|other| other.param == lane.param) {
            return Err(format!("`{}` has two lanes", lane.param));
        }
        if !sorted(&lane.points, STEPS as f64, 0.0) {
            return Err(format!(
                "the `{}` lane needs 1 to {MAX_POINTS} sorted points in range",
                lane.param
            ));
        }
    }
    Ok(())
}

/// A knob's recorded moves as a lane: a few straight lines through `path`,
/// within `tolerance` of it, in at most [`MAX_POINTS`] points. `path` is
/// sorted by `at`.
///
/// It starts from the two ends and adds the point furthest from its line
/// until none is off by more than `tolerance`. A path that needs more points
/// than a lane has keeps the ones that matter most.
pub fn simplify(path: &[Breakpoint], tolerance: f64) -> Vec<Breakpoint> {
    let Some(last) = path.len().checked_sub(1) else {
        return Vec::new();
    };
    let mut kept = vec![0];
    if last > 0 {
        kept.push(last);
    }
    while kept.len() < MAX_POINTS {
        let furthest = kept
            .windows(2)
            .filter_map(|ends| furthest(path, ends[0], ends[1]))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match furthest {
            Some((i, off)) if off > tolerance => {
                let at = kept.partition_point(|&k| k < i);
                kept.insert(at, i);
            }
            _ => break,
        }
    }
    kept.into_iter().map(|i| path[i]).collect()
}

/// A lane's value at `at` as the engine plays it, none for no points.
#[must_use]
pub fn lane_at(points: &[Breakpoint], at: f64) -> Option<f64> {
    if points.is_empty() {
        return None;
    }
    let points: Vec<Point> = (points.iter())
        .map(|p| Point {
            at: p.at,
            value: p.value as f32,
            tension: p.tension as f32,
        })
        .collect();
    Some(f64::from(curve::held_at(&points, at)))
}

/// A knob's `path`, recorded over a loop of `length` steps, written into
/// the lane `old`: the steps the hand was on give up what they had and the
/// others keep it. `path` is sorted by `at`, straight between its points
/// and runs on past the loop's end; of more than a loop the newest counts.
///
/// With no lane before, the param plays `rest` until the hand came, and
/// what it left until the loop ends, as was heard.
#[must_use]
pub fn overdub(old: &[Breakpoint], path: &[Breakpoint], length: f64, rest: f64) -> Vec<Breakpoint> {
    let flat = |at, value| Breakpoint {
        at,
        value,
        tension: 0.0,
    };
    let Some(&last) = path.last() else {
        return old.to_vec();
    };
    let start = path[0].at.max(last.at - length + STEEP);
    let first = path.partition_point(|p| p.at < start);
    let lap = libm::floor(start / length) * length;
    let mut path: Vec<_> = (path.iter()).map(|p| flat(p.at - lap, p.value)).collect();
    if first > 0 {
        // The loop came round between two points: it is cut there.
        path.drain(..first - 1);
        path[0].value = between(path[0], path[1], start - lap);
        path[0].at = start - lap;
    }
    let (from, to) = (path[0].at, path[path.len() - 1].at);

    // The loop's end cuts the path in two.
    let split = path.partition_point(|p| p.at < length);
    let (mut head, mut tail) = (path[..split].to_vec(), path[split..].to_vec());
    if let Some(next) = tail.first() {
        let end = head[split - 1];
        let value = between(end, *next, length);
        if length - STEEP > end.at {
            head.push(flat(length - STEEP, value));
        }
        if next.at > length {
            tail.insert(0, flat(length, value));
        }
        for p in &mut tail {
            p.at -= length;
        }
    }
    // The steps the hand was not on: before it came and after it left, or
    // between the two when the loop turned under it.
    let stretches = if to >= length {
        [(to - length + STEEP, from - STEEP), (0.0, 0.0)]
    } else {
        [(0.0, from - STEEP), (to + STEEP, f64::INFINITY)]
    };
    let mut kept: Vec<Breakpoint> = Vec::new();
    for (lo, hi) in stretches.into_iter().filter(|(lo, hi)| lo < hi) {
        if old.is_empty() {
            let value = if to < length { rest } else { last.value };
            if hi < length {
                kept.extend([flat(lo, value), flat(hi, value)]);
            }
            continue;
        }
        let edge = |at: f64| {
            let inside = at > 0.0 && at < length;
            Some(flat(at, lane_at(old, at).filter(|_| inside)?))
        };
        kept.extend(edge(lo));
        for (i, p) in old.iter().enumerate() {
            let next = old.get(i + 1).map_or(p.at, |n| n.at);
            if lo <= p.at && next <= hi {
                kept.push(*p);
                continue;
            }
            // A bend cut short is another curve: a few lines follow it.
            let (a, b) = (lo.max(p.at), hi.min(next));
            if a < b {
                let count = libm::ceil((b - a) * 8.0);
                let part: Vec<_> = (0..count as u32)
                    .map(|n| a + (b - a) * f64::from(n) / count)
                    .filter_map(|at| Some(flat(at, lane_at(old, at)?)))
                    .collect();
                kept.extend(simplify(&part, TOLERANCE));
            }
        }
        kept.extend(edge(hi));
    }
    let (before, after) = kept.split_at(kept.partition_point(|p| p.at < from));
    let join = |head: &[Breakpoint], tail: &[Breakpoint]| {
        let mut all = [tail, before, head, after].concat();
        all.dedup_by(|b, a| b.at <= a.at);
        all
    };
    let room = MAX_POINTS.saturating_sub(kept.len());
    if room < 4 {
        return simplify(&join(&head, &tail), TOLERANCE);
    }
    // As close as the points left allow.
    let mut tolerance = TOLERANCE;
    let (head, tail) = loop {
        let [head, tail] = [&head, &tail].map(|part| simplify(part, tolerance));
        if head.len() + tail.len() <= room {
            break (head, tail);
        }
        tolerance *= 1.25;
    };
    join(&head, &tail)
}

/// As [`overdub`], for a switch or a choice, which holds each value until
/// the next: `path` says when it took which, and its last point when the
/// hand let go. A lane that changes too often for its points loses what it
/// held for the shortest time.
#[must_use]
pub fn overdub_held(
    old: &[Breakpoint],
    path: &[Breakpoint],
    length: f64,
    rest: f64,
) -> Vec<Breakpoint> {
    let (Some(first), Some(last)) = (path.first(), path.last()) else {
        return old.to_vec();
    };
    let held = |points: &[Breakpoint], at: f64| {
        let before = points.iter().rev().find(|p| p.at <= at);
        before.or(points.first()).map(|p| p.value)
    };
    let (from, to) = (first.at.max(last.at - length), last.at);
    // When the hand was at `at`, if it was: once at most in a loop.
    let hand = |at: f64| {
        let at = from + (at - from).rem_euclid(length);
        (at < to).then_some(at)
    };
    let value = |at: f64| match hand(at) {
        Some(at) => held(path, at),
        None => held(old, at),
    };
    let path_at = path
        .iter()
        .map(|p| p.at.max(from).min(to).rem_euclid(length));
    let old_at = old.iter().map(|p| p.at).filter(|&at| at < length);
    let mut at: Vec<f64> = core::iter::once(0.0).chain(path_at).chain(old_at).collect();
    at.sort_by(f64::total_cmp);
    let mut points: Vec<Breakpoint> = Vec::new();
    for at in at {
        let value = value(at).unwrap_or(rest);
        if points.last().is_none_or(|p| p.value != value) {
            points.push(Breakpoint {
                at,
                value,
                tension: 0.0,
            });
        }
    }
    while points.len() > MAX_POINTS {
        let lasts = |i: usize| points.get(i + 1).map_or(length, |p| p.at) - points[i].at;
        let shortest = (1..points.len()).min_by(|&a, &b| lasts(a).total_cmp(&lasts(b)));
        points.remove(shortest.unwrap_or(1));
        points.dedup_by(|b, a| b.value == a.value);
    }
    points
}

/// The value at `at` on the straight line from `a` to `b`.
fn between(a: Breakpoint, b: Breakpoint, at: f64) -> f64 {
    a.value + (b.value - a.value) * (at - a.at) / (b.at - a.at)
}

/// The point between `from` and `to` furthest from the line that joins them,
/// and how far off it is in value.
fn furthest(path: &[Breakpoint], from: usize, to: usize) -> Option<(usize, f64)> {
    let (a, b) = (path[from], path[to]);
    let slope = (b.value - a.value) / (b.at - a.at);
    (from + 1..to)
        .map(|i| {
            let line = a.value + slope * (path[i].at - a.at);
            (i, (path[i].value - line).abs())
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

pub(crate) fn points_value(points: &[Breakpoint]) -> Value {
    Value::Array(
        points
            .iter()
            .map(|p| {
                Value::Array(vec![
                    Value::Number(p.at),
                    Value::Number(p.value),
                    Value::Number(p.tension),
                ])
            })
            .collect(),
    )
}

/// Lanes as saved.
pub fn lanes_value(lanes: &[Lane]) -> Value {
    Value::Array(
        lanes
            .iter()
            .map(|lane| {
                write::object(vec![
                    ("param", Value::from(lane.param.as_str())),
                    ("points", points_value(&lane.points)),
                ])
            })
            .collect(),
    )
}

pub(crate) fn read_points(r: Reader<'_>) -> Result<Vec<Breakpoint>, ProjectError> {
    r.items()?
        .iter()
        .map(|p| match p.items()?.as_slice() {
            [at, value, tension] => Ok(Breakpoint {
                at: at.number()?,
                value: value.number()?,
                tension: tension.number()?,
            }),
            _ => Err(p.error("expected [at, value, tension]")),
        })
        .collect()
}

/// Reads an array of lanes (shape only; [`check_lanes`] validates).
pub fn read_lanes(r: &Reader<'_>) -> Result<Vec<Lane>, ProjectError> {
    r.items()?
        .iter()
        .map(|lane| {
            Ok(Lane {
                param: lane.field("param")?.string()?.into(),
                points: read_points(lane.field("points")?)?,
            })
        })
        .collect()
}
