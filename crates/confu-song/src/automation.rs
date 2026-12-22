//! Automation on a track instrument's params, in musical units: drawn
//! breakpoint lanes, which belong to a pattern's sequence. [`crate::compile`]
//! turns them into the engine's modulation (`confu_engine::modulation`).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_sdk::ModuleDescriptor;

use crate::error::ProjectError;
use crate::project::{Reader, STEPS};
use crate::write;

/// Most lanes in a sequence.
pub const LANES: usize = 4;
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
    for (i, lane) in lanes.iter().enumerate() {
        param(instrument, &lane.param)?;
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
