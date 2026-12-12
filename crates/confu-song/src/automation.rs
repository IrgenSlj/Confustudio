//! Automation on a track instrument's params, in musical units: drawn
//! breakpoint lanes, which belong to a pattern's sequence, and LFOs, which
//! belong to the track. [`crate::compile`] turns them into the engine's
//! tick-based modulation (`confu_engine::modulation`).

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
/// Most LFOs on a track.
pub const LFOS: usize = 2;
/// Most breakpoints in a lane or an LFO shape.
pub const MAX_POINTS: usize = 32;
/// LFO cycle lengths, in steps, from a quarter step to sixteen bars.
pub const RATE_RANGE: (f64, f64) = (0.25, 256.0);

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

/// What restarts an LFO.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retrigger {
    /// Runs from the song's start.
    Free,
    /// Every bar line.
    Bar,
    /// Every note the track plays.
    Note,
}

impl Retrigger {
    /// The JSON name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Bar => "bar",
            Self::Note => "note",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "free" => Self::Free,
            "bar" => Self::Bar,
            "note" => Self::Note,
            _ => return None,
        })
    }
}

/// An LFO that adds a drawn cyclic shape to one param.
#[derive(Clone, Debug, PartialEq)]
pub struct Lfo {
    /// Param id on the track's instrument.
    pub param: String,
    /// One cycle, in steps (16 = a bar), within [`RATE_RANGE`].
    pub rate: f64,
    /// Normalized amount, `-1..1`.
    pub depth: f64,
    /// Start phase, `0..1`.
    pub phase: f64,
    /// What restarts it.
    pub retrigger: Retrigger,
    /// One cycle, sorted by `at` within `0..1`; at least one point.
    pub shape: Vec<Breakpoint>,
}

fn param(instrument: &ModuleDescriptor, id: &str) -> Result<(), String> {
    instrument
        .param_index(id)
        .map(|_| ())
        .ok_or_else(|| format!("{} has no param `{id}`", instrument.id))
}

/// 1 to [`MAX_POINTS`] points, strictly ascending in `0..end`, values in
/// `lo..=1`, tensions in `-1..=1`.
fn sorted(points: &[Breakpoint], end: f64, lo: f64) -> bool {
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

/// Checks a track's LFOs: at most [`LFOS`], each in range, every param on
/// `instrument`.
pub fn check_lfos(lfos: &[Lfo], instrument: &ModuleDescriptor) -> Result<(), String> {
    if lfos.len() > LFOS {
        return Err(format!("a track has at most {LFOS} LFOs"));
    }
    for lfo in lfos {
        param(instrument, &lfo.param)?;
        if !(RATE_RANGE.0..=RATE_RANGE.1).contains(&lfo.rate)
            || !(-1.0..=1.0).contains(&lfo.depth)
            || !(0.0..1.0).contains(&lfo.phase)
            || !sorted(&lfo.shape, 1.0, -1.0)
        {
            return Err(format!("the LFO on `{}` is out of range", lfo.param));
        }
    }
    Ok(())
}

fn points_value(points: &[Breakpoint]) -> Value {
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

/// LFOs as saved.
pub fn lfos_value(lfos: &[Lfo]) -> Value {
    Value::Array(
        lfos.iter()
            .map(|lfo| {
                write::object(vec![
                    ("param", Value::from(lfo.param.as_str())),
                    ("rate", Value::Number(lfo.rate)),
                    ("depth", Value::Number(lfo.depth)),
                    ("phase", Value::Number(lfo.phase)),
                    ("retrigger", Value::from(lfo.retrigger.name())),
                    ("shape", points_value(&lfo.shape)),
                ])
            })
            .collect(),
    )
}

fn read_points(r: Reader<'_>) -> Result<Vec<Breakpoint>, ProjectError> {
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

/// Reads an array of LFOs (shape only; [`check_lfos`] validates).
pub fn read_lfos(r: &Reader<'_>) -> Result<Vec<Lfo>, ProjectError> {
    r.items()?
        .iter()
        .map(|lfo| {
            Ok(Lfo {
                param: lfo.field("param")?.string()?.into(),
                rate: lfo.field("rate")?.number()?,
                depth: lfo.field("depth")?.number()?,
                phase: lfo
                    .optional("phase")
                    .map(|phase| phase.number())
                    .transpose()?
                    .unwrap_or(0.0),
                retrigger: match lfo.optional("retrigger") {
                    None => Retrigger::Free,
                    Some(name) => Retrigger::parse(name.string()?)
                        .ok_or_else(|| name.error("unknown retrigger"))?,
                },
                shape: read_points(lfo.field("shape")?)?,
            })
        })
        .collect()
}
