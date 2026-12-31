//! Curves: a control's value drawn over time, in its own unit. A curve
//! belongs to a pattern and loops with it, or to a section of the song and
//! plays over the pattern's there; where nothing is drawn the control's own
//! value rules. [`crate::compile`] turns them into the
//! engine's modulation (`confu_engine::modulation`).
//!
//! What draws and records them works on the control's travel, `0..=1`:
//! [`traced`] and [`kept`] go there and back.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_modules::seq;
use confu_sdk::curve::{self, HOLD, Point, REST};
use confu_sdk::{Curve, ParamDescriptor, Signature};

use crate::error::ProjectError;
use crate::project::{PatternId, Reader, STEPS, Song, drawable, no_curve};
use crate::topology::{Block, BlockId, Topology};
use crate::travel::{plain, travel};

/// Most points in a control's curve.
pub const CURVE_POINTS: usize = 256;
/// How far a recorded path may be off once it is a lane: a hundredth of the
/// param's range.
const TOLERANCE: f64 = 0.01;
/// Steps a recorded jump takes: under 4 ms at 120 BPM.
const STEEP: f64 = 1.0 / 32.0;
/// Most breakpoints in a recorded switch or a modulator's shape.
pub const MAX_POINTS: usize = 32;

/// A breakpoint on the glass: where, what, and how the segment that starts
/// here bends (`-1..1`, 0 straight). In a curve also [`HOLD`] and [`REST`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Breakpoint {
    /// Lane: steps from the loop start, `0..STEPS`. Shape: phase, `0..1`.
    pub at: f64,
    /// Lane: normalized param value, `0..1`. Shape: `-1..1`.
    pub value: f64,
    /// Segment bend, `-1..1`.
    pub tension: f64,
}

/// A point of a control's curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knot {
    /// Steps from the loop's start, `0..STEPS`, or sixteenths from the
    /// section's, `0..SECTION_STEPS`.
    pub at: f64,
    /// What the control does from here to the next point.
    pub then: Then,
}

/// What a control does from a point on. Values are in its own unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Then {
    /// A line to the next point's value, evenly over the control's travel.
    Line {
        /// Where it starts.
        value: f64,
        /// How it bends: `-1..=1`, 0 straight, above 0 rising late.
        bend: f64,
    },
    /// Stays at this value.
    Hold(f64),
    /// Lets go: the control's own value rules.
    Rest,
}

/// How often a pattern's curve goes round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Every {
    /// Once in the pattern, or the section.
    #[default]
    Loop,
    /// Each bar from the pattern's start.
    Bar,
    /// Each beat.
    Beat,
}

impl Every {
    /// How a song spells it; nothing for the loop.
    const NAMES: [(Self, &'static str); 2] = [(Self::Bar, "bar"), (Self::Beat, "beat")];

    /// The steps it takes in `signature`, if not the whole loop.
    fn steps(self, signature: Signature) -> Option<u8> {
        let ticks = match self {
            Self::Loop => return None,
            Self::Bar => signature.bar_ticks(),
            Self::Beat => signature.beat_ticks(),
        };
        Some((ticks / seq::step_ticks(1.0)) as u8)
    }
}

/// A control's curve in a pattern or a section.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    /// Its points, 1 to [`CURVE_POINTS`]; those past where it goes round
    /// never play.
    pub points: Vec<Knot>,
    /// How often it goes round.
    pub every: Every,
    /// Kept, but not played: the control's own value rules.
    pub off: bool,
}

impl From<Vec<Knot>> for Drawing {
    fn from(points: Vec<Knot>) -> Self {
        Self {
            points,
            every: Every::Loop,
            off: false,
        }
    }
}

impl Song {
    /// The steps after which a curve in `pattern` that goes round `every` so
    /// often starts over in this song; none for the pattern's loop.
    pub fn round(&self, pattern: PatternId, every: Every) -> Option<u8> {
        every.steps(self.signature_of(pattern))
    }
}

/// Curves by block and param, as a song keeps its settings.
pub type Curves = BTreeMap<BlockId, BTreeMap<String, Drawing>>;

/// `drawing` as `p` can play it: what moves in steps, a switch or a choice,
/// holds each value.
pub(crate) fn fitted(p: &ParamDescriptor, mut drawing: Drawing) -> Drawing {
    if matches!(p.curve, Curve::Stepped(_)) {
        for knot in &mut drawing.points {
            if let Then::Line { value, .. } = knot.then {
                knot.then = Then::Hold(value);
            }
        }
    }
    drawing
}

/// Checks the places of a curve of `id`: 1 to [`CURVE_POINTS`] in order,
/// within `steps`; and that only a pattern's goes round by itself.
fn check_places(id: &str, drawing: &Drawing, steps: usize) -> Result<(), String> {
    let knots = &drawing.points;
    if drawing.every != Every::Loop && steps != STEPS {
        return Err(format!("a section's curve of `{id}` runs over all of it"));
    }
    if knots.is_empty() || knots.len() > CURVE_POINTS {
        return Err(format!("a curve of `{id}` has 1 to {CURVE_POINTS} points"));
    }
    let placed = |k: &Knot| (0.0..steps as f64).contains(&k.at);
    if !knots.iter().all(placed) || !knots.windows(2).all(|w| w[0].at < w[1].at) {
        return Err(format!(
            "the points of `{id}` need ascending places from 0 to below {steps} steps"
        ));
    }
    Ok(())
}

/// Fits a curve of `block`'s `id` within `steps` to its control and checks it.
pub(crate) fn admit(
    topology: &Topology,
    block: BlockId,
    id: &str,
    drawing: &mut Drawing,
    steps: usize,
) -> Result<(), String> {
    let missing = |b: Block| b.id == block && b.is_missing();
    match drawable(topology, block, id) {
        Some(p) => {
            let taken = core::mem::replace(drawing, Vec::new().into());
            *drawing = fitted(p, taken);
            check_curve(p, drawing, steps)
        }
        // A pedal this build doesn't know keeps what it came with.
        None if topology.blocks().any(missing) => check_places(id, drawing, steps),
        None => Err(no_curve(block, id)),
    }
}

/// Checks a curve of `p`: its places, and its values in range.
pub(crate) fn check_curve(
    p: &ParamDescriptor,
    drawing: &Drawing,
    steps: usize,
) -> Result<(), String> {
    let id = p.id;
    check_places(id, drawing, steps)?;
    let within = |k: &Knot| match k.then {
        Then::Line { value, bend } => fits(p, value) && (-1.0..=1.0).contains(&bend),
        Then::Hold(value) => fits(p, value),
        Then::Rest => true,
    };
    match drawing.points.iter().find(|k| !within(k)) {
        Some(k) => Err(format!(
            "the point of `{id}` at {} is outside {}..={} or its bend outside -1..=1",
            k.at, p.min, p.max
        )),
        None => Ok(()),
    }
}

fn fits(p: &ParamDescriptor, value: f64) -> bool {
    (p.min..=p.max).contains(&(value as f32))
}

/// A curve of `p` over the control's travel, as it is drawn and played.
#[must_use]
pub fn traced(p: &ParamDescriptor, knots: &[Knot]) -> Vec<Breakpoint> {
    let point = |k: &Knot| {
        let (value, tension) = match k.then {
            Then::Line { value, bend } => (travel(p, value), bend),
            Then::Hold(value) => (travel(p, value), HOLD.into()),
            Then::Rest => (0.0, REST.into()),
        };
        Breakpoint {
            at: k.at,
            value,
            tension,
        }
    };
    knots.iter().map(point).collect()
}

/// What was drawn over the travel of `p` as its curve, in its unit: played,
/// it is `points` to the bit.
#[must_use]
pub fn kept(p: &ParamDescriptor, points: &[Breakpoint]) -> Vec<Knot> {
    let knot = |b: &Breakpoint| {
        let then = match b.tension as f32 {
            REST => Then::Rest,
            HOLD => Then::Hold(plain(p, b.value)),
            _ => Then::Line {
                value: plain(p, b.value),
                bend: b.tension,
            },
        };
        Knot { at: b.at, then }
    };
    fitted(p, points.iter().map(knot).collect::<Vec<_>>().into()).points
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

/// A knob's recorded moves as a lane: a few straight lines through `path`,
/// within `tolerance` of it, in at most `most` points. `path` is sorted by
/// `at`.
///
/// It starts from the two ends and adds the point furthest from its line
/// until none is off by more than `tolerance`. A path that needs more points
/// than a lane has keeps the ones that matter most.
pub fn simplify(path: &[Breakpoint], tolerance: f64, most: usize) -> Vec<Breakpoint> {
    let Some(last) = path.len().checked_sub(1) else {
        return Vec::new();
    };
    let mut kept = vec![0];
    if last > 0 {
        kept.push(last);
    }
    while kept.len() < most {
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
    curve::held_at(&points, at).map(f64::from)
}

/// A knob's `path`, recorded over a loop of `length` steps, written into
/// the lane `old`: the steps the hand was on give up what they had and the
/// others keep it. `path` is sorted by `at`, straight between its points
/// and runs on past the loop's end; of more than a loop the newest counts.
///
/// With no lane before, the param plays `rest` until the hand came, and
/// what it left until the loop ends, as was heard. Where `old` rests, it goes
/// on resting.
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
            // At the edge of a gap the control goes on resting.
            let value = lane_at(old, at);
            let tension = value.map_or(REST.into(), |_| 0.0);
            inside.then(|| Breakpoint {
                at,
                value: value.unwrap_or_default(),
                tension,
            })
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
                kept.extend(simplify(&part, TOLERANCE, CURVE_POINTS));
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
    let room = CURVE_POINTS.saturating_sub(kept.len());
    if room < 4 {
        return simplify(&join(&head, &tail), TOLERANCE, CURVE_POINTS);
    }
    // As close as the points left allow.
    let mut tolerance = TOLERANCE;
    let (head, tail) = loop {
        let [head, tail] = [&head, &tail].map(|part| simplify(part, tolerance, CURVE_POINTS));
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
        // What rests goes on resting.
        let tension = |p: &Breakpoint| {
            if p.tension as f32 == REST {
                p.tension
            } else {
                0.0
            }
        };
        before.or(points.first()).map(|p| (p.value, tension(p)))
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
    confu_json::few::sort_by(&mut at, f64::total_cmp);
    let mut points: Vec<Breakpoint> = Vec::new();
    for at in at {
        let (value, tension) = value(at).unwrap_or((rest, 0.0));
        if points
            .last()
            .is_none_or(|p| (p.value, p.tension) != (value, tension))
        {
            points.push(Breakpoint { at, value, tension });
        }
    }
    while points.len() > MAX_POINTS {
        let lasts = |i: usize| points.get(i + 1).map_or(length, |p| p.at) - points[i].at;
        let shortest = (1..points.len()).min_by(|&a, &b| lasts(a).total_cmp(&lasts(b)));
        points.remove(shortest.unwrap_or(1));
        points.dedup_by(|b, a| (b.value, b.tension) == (a.value, a.tension));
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

/// A curve as saved: `[at, value]` for a straight line to the next point,
/// `[at, value, bend]`, `[at, value, "hold"]`, and `[at, null]` to let go;
/// one that goes round by itself or is off holds them as its `points`.
pub(crate) fn curve_value(drawing: &Drawing) -> Value {
    let knot = |k: &Knot| {
        let mut all = vec![Value::Number(k.at)];
        match k.then {
            Then::Line { value, bend } => {
                all.push(Value::Number(value));
                all.extend((bend != 0.0).then_some(Value::Number(bend)));
            }
            Then::Hold(value) => all.extend([Value::Number(value), Value::from("hold")]),
            Then::Rest => all.push(Value::Null),
        }
        Value::Array(all)
    };
    let points = Value::Array(drawing.points.iter().map(knot).collect());
    let mut fields = vec![("points".to_owned(), points)];
    let every = Every::NAMES.iter().find(|(e, _)| *e == drawing.every);
    fields.extend(every.map(|&(_, name)| ("every".to_owned(), Value::from(name))));
    fields.extend((drawing.off).then(|| ("off".to_owned(), Value::Bool(true))));
    match fields.len() {
        1 => fields.remove(0).1,
        _ => Value::Object(fields),
    }
}

/// A pattern's curves as saved, block → param → curve.
#[must_use]
pub fn curves_value(curves: &Curves) -> Value {
    let of = curves.iter().map(|(block, params)| {
        let params = params.iter().map(|(id, c)| (id.clone(), curve_value(c)));
        (block.to_string(), Value::Object(params.collect()))
    });
    Value::Object(of.collect())
}

/// Reads a curve (its shape only; [`check_curve`] checks it).
pub(crate) fn read_curve(r: &Reader<'_>) -> Result<Drawing, ProjectError> {
    if r.value.as_array().is_some() {
        return Ok(read_knots(r)?.into());
    }
    let every = r.optional("every").map(|every| {
        let name = every.string()?;
        let named = Every::NAMES.iter().find(|(_, n)| *n == name);
        named.map_or_else(|| Err(every.error("expected bar or beat")), |e| Ok(e.0))
    });
    Ok(Drawing {
        points: read_knots(&r.field("points")?)?,
        every: every.transpose()?.unwrap_or_default(),
        off: r.optional("off").map_or(Ok(false), |off| off.boolean())?,
    })
}

fn read_knots(r: &Reader<'_>) -> Result<Vec<Knot>, ProjectError> {
    let knot = |p: &Reader<'_>| {
        let items = p.items()?;
        let (at, value, next) = match items.as_slice() {
            [at, value] => (at, value, None),
            [at, value, next] => (at, value, Some(next)),
            _ => return Err(p.error("expected [at, value], [at, value, bend or \"hold\"]")),
        };
        let then = match (value.value, next) {
            (Value::Null, None) => Then::Rest,
            (_, None) => Then::Line {
                value: value.number()?,
                bend: 0.0,
            },
            (_, Some(next)) => match next.value.as_str() {
                Some("hold") => Then::Hold(value.number()?),
                Some(_) => return Err(next.error("expected a bend or \"hold\"")),
                None => Then::Line {
                    value: value.number()?,
                    bend: next.number()?,
                },
            },
        };
        Ok(Knot {
            at: at.number()?,
            then,
        })
    };
    r.items()?.iter().map(knot).collect()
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
