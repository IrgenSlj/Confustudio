//! Per-track automation: drawn breakpoint lanes and LFOs on the track
//! instrument's params, in musical units. [`crate::compile`] turns them
//! into the engine's tick-based modulation (`confu_engine::modulation`).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_sdk::ModuleDescriptor;

use crate::song::STEPS;

/// Most lanes on a track.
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

/// A drawn curve that sets one param over the track's loop.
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

/// A track's automation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Automation {
    /// At most [`LANES`], one per param.
    pub lanes: Vec<Lane>,
    /// At most [`LFOS`].
    pub lfos: Vec<Lfo>,
}

impl Automation {
    /// Nothing automated.
    pub fn is_empty(&self) -> bool {
        self.lanes.is_empty() && self.lfos.is_empty()
    }

    /// Checks counts, ranges, ordering and that every param exists on
    /// `instrument`.
    pub fn check(&self, instrument: &ModuleDescriptor) -> Result<(), String> {
        if self.lanes.len() > LANES {
            return Err(format!("a track has at most {LANES} automation lanes"));
        }
        if self.lfos.len() > LFOS {
            return Err(format!("a track has at most {LFOS} LFOs"));
        }
        let param = |id: &str| {
            instrument
                .param_index(id)
                .map(|_| ())
                .ok_or_else(|| format!("{} has no param `{id}`", instrument.id))
        };
        let sorted = |points: &[Breakpoint], end: f64, lo: f64| {
            !points.is_empty()
                && points.len() <= MAX_POINTS
                && points.iter().all(|p| {
                    (0.0..end).contains(&p.at)
                        && (lo..=1.0).contains(&p.value)
                        && (-1.0..=1.0).contains(&p.tension)
                })
                && points.windows(2).all(|w| w[0].at < w[1].at)
        };
        for (i, lane) in self.lanes.iter().enumerate() {
            param(&lane.param)?;
            if self.lanes[..i]
                .iter()
                .any(|other| other.param == lane.param)
            {
                return Err(format!("`{}` has two lanes", lane.param));
            }
            if !sorted(&lane.points, STEPS as f64, 0.0) {
                return Err(format!(
                    "the `{}` lane needs 1 to {MAX_POINTS} sorted points in range",
                    lane.param
                ));
            }
        }
        for lfo in &self.lfos {
            param(&lfo.param)?;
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

    /// The automation as JSON.
    pub fn to_value(&self) -> Value {
        let object = |fields: Vec<(&str, Value)>| {
            Value::Object(fields.into_iter().map(|(k, v)| (k.into(), v)).collect())
        };
        let points = |points: &[Breakpoint]| {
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
        };
        object(vec![
            (
                "lanes",
                Value::Array(
                    self.lanes
                        .iter()
                        .map(|lane| {
                            object(vec![
                                ("param", Value::from(lane.param.as_str())),
                                ("points", points(&lane.points)),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "lfos",
                Value::Array(
                    self.lfos
                        .iter()
                        .map(|lfo| {
                            object(vec![
                                ("param", Value::from(lfo.param.as_str())),
                                ("rate", Value::Number(lfo.rate)),
                                ("depth", Value::Number(lfo.depth)),
                                ("phase", Value::Number(lfo.phase)),
                                ("retrigger", Value::from(lfo.retrigger.name())),
                                ("shape", points(&lfo.shape)),
                            ])
                        })
                        .collect(),
                ),
            ),
        ])
    }

    /// Reads automation JSON (shape only; [`Automation::check`] validates).
    pub fn from_value(v: &Value) -> Result<Self, String> {
        let items = |v: Option<&Value>, what: &str| {
            v.and_then(Value::as_array)
                .map(<[Value]>::to_vec)
                .ok_or_else(|| format!("`{what}` must be an array"))
        };
        let text = |v: &Value, field: &str| {
            v.get(field)
                .and_then(Value::as_str)
                .map(String::from)
                .ok_or_else(|| format!("`{field}` must be a string"))
        };
        let number = |v: &Value, field: &str| {
            v.get(field)
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("`{field}` must be a number"))
        };
        let points = |v: Option<&Value>| -> Result<Vec<Breakpoint>, String> {
            items(v, "points")?
                .iter()
                .map(|p| {
                    let n: Option<Vec<f64>> = p
                        .as_array()
                        .map(|a| a.iter().map(Value::as_f64).collect())
                        .and_then(|n: Option<Vec<f64>>| n);
                    match n.as_deref() {
                        Some(&[at, value, tension]) => Ok(Breakpoint { at, value, tension }),
                        _ => Err("each point must be [at, value, tension]".into()),
                    }
                })
                .collect()
        };
        let lanes = match v.get("lanes") {
            None => Vec::new(),
            some => items(some, "lanes")?
                .iter()
                .map(|lane| {
                    Ok(Lane {
                        param: text(lane, "param")?,
                        points: points(lane.get("points"))?,
                    })
                })
                .collect::<Result<_, String>>()?,
        };
        let lfos = match v.get("lfos") {
            None => Vec::new(),
            some => items(some, "lfos")?
                .iter()
                .map(|lfo| {
                    let retrigger = lfo
                        .get("retrigger")
                        .and_then(Value::as_str)
                        .unwrap_or("free");
                    Ok(Lfo {
                        param: text(lfo, "param")?,
                        rate: number(lfo, "rate")?,
                        depth: number(lfo, "depth")?,
                        phase: lfo.get("phase").and_then(Value::as_f64).unwrap_or(0.0),
                        retrigger: Retrigger::parse(retrigger)
                            .ok_or_else(|| format!("unknown retrigger `{retrigger}`"))?,
                        shape: points(lfo.get("shape"))?,
                    })
                })
                .collect::<Result<_, String>>()?,
        };
        Ok(Self { lanes, lfos })
    }
}
