//! v24 keeps a pattern's curves by block and param, in the control's own
//! unit. Until then each track had lanes on its instrument's params, over
//! its own loop and in shares of a param's range, and so had the mixes.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_sdk::curve::{Point, held_at};
use confu_sdk::{Curve, ParamDescriptor};
use confu_song::automation::{
    Breakpoint, CURVE_POINTS, Curves, Drawing, Knot, Then, curves_value, kept,
};
use confu_song::{BlockId, Command, PatternId, Project, ProjectError, Reader, descriptor};

use crate::migrate;

/// Steps of a sequence a pattern left out.
const LENGTH: f64 = 16.0;

/// One old lane: its param and its points.
type Lane = (String, Vec<Breakpoint>);

fn lanes(r: Option<Reader<'_>>) -> Result<Vec<Lane>, ProjectError> {
    let point = |p: &Reader<'_>| match p.items()?.as_slice() {
        [at, value, tension] => Ok(Breakpoint {
            at: at.number_in(0.0, 64.0)?,
            value: value.number_in(0.0, 1.0)?,
            tension: tension.number_in(-1.0, 1.0)?,
        }),
        _ => Err(p.error("expected [at, value, tension]")),
    };
    let lane = |r: &Reader<'_>| {
        let points = r.field("points")?.items()?;
        let points = points.iter().map(point).collect::<Result<_, _>>()?;
        Ok((r.field("param")?.string()?.to_owned(), points))
    };
    let all = r.map(|r| r.items()).transpose()?.unwrap_or_default();
    all.iter().map(lane).collect()
}

/// A line of what moves in steps, as the jumps it was heard as.
fn jumps(p: &ParamDescriptor, points: &[Breakpoint]) -> Vec<Knot> {
    let point = |b: &Breakpoint| Point {
        at: b.at,
        value: b.value as f32,
        tension: b.tension as f32,
    };
    let line: Vec<Point> = points.iter().map(point).collect();
    let heard = |x: f64| p.from_normalized(held_at(&line, x).unwrap_or_default());
    let mut out: Vec<Knot> = Vec::new();
    let mut jump = |at: f64| {
        let then = Then::Hold(heard(at).into());
        if out.last().is_none_or(|k| k.then != then) {
            out.push(Knot { at, then });
        }
    };
    for (i, b) in points.iter().enumerate() {
        jump(b.at);
        let Some(next) = points.get(i + 1) else { break };
        let (mut from, last) = (b.at, next.at.next_down());
        while heard(from) != heard(last) {
            // The last place that still plays `from`'s value, and the next.
            let (mut on, mut off) = (from, last);
            loop {
                let middle = on + (off - on) / 2.0;
                if middle <= on || middle >= off {
                    break;
                }
                if heard(middle) == heard(from) {
                    on = middle;
                } else {
                    off = middle;
                }
            }
            jump(off);
            from = off;
        }
    }
    out.truncate(CURVE_POINTS);
    out
}

/// A lane of `p` as its curve. A mix's switches and choices held already.
fn curve(p: &ParamDescriptor, points: &[Breakpoint], mix: bool) -> Vec<Knot> {
    match p.curve {
        Curve::Stepped(_) if mix => (points.iter())
            .map(|b| Knot {
                at: b.at,
                then: Then::Hold(p.from_normalized(b.value as f32).into()),
            })
            .collect(),
        Curve::Stepped(_) => jumps(p, points),
        _ => kept(p, points),
    }
}

/// A curve over a loop of `own` steps, as it goes round in one of `whole`.
fn repeated(mut knots: Vec<Knot>, own: f64, whole: f64) -> Vec<Knot> {
    if own >= whole {
        return knots;
    }
    knots.retain(|k| k.at < own);
    let hold = |k: &Knot| match k.then {
        Then::Line { value, .. } => Then::Hold(value),
        then => then,
    };
    // Before its first point it was there already, and after its last still.
    if let Some(first) = knots.first().filter(|k| k.at > 0.0) {
        let then = hold(first);
        knots.insert(0, Knot { at: 0.0, then });
    }
    if let Some(last) = knots.last_mut() {
        last.then = hold(last);
    }
    let fits = CURVE_POINTS / knots.len().max(1);
    let rounds = (0..fits).map(|n| n as f64 * own);
    (rounds.take_while(|&from| from < whole))
        .flat_map(|from| {
            knots.iter().map(move |k| Knot {
                at: from + k.at,
                then: k.then,
            })
        })
        .filter(|k| k.at < whole)
        .collect()
}

fn param(module: &str, id: &str) -> Option<&'static ParamDescriptor> {
    descriptor(module)?.params.iter().find(|p| p.id == id)
}

/// The module of block `id`, wherever it is in the routing.
fn module(routing: &Value, id: f64) -> Option<&str> {
    match routing {
        Value::Object(fields) => {
            let own = routing.get("id").and_then(Value::as_f64) == Some(id);
            let own = own.then(|| routing.get("module")?.as_str()).flatten();
            own.or_else(|| fields.iter().find_map(|(_, v)| module(v, id)))
        }
        Value::Array(items) => items.iter().find_map(|v| module(v, id)),
        _ => None,
    }
}

/// A track's part of a pattern.
struct Part {
    track: f64,
    length: f64,
    lanes: Vec<Lane>,
}

fn parts(pattern: &Reader<'_>) -> Result<Vec<Part>, ProjectError> {
    let part = |r: &Reader<'_>| {
        Ok(Part {
            track: r.field("track")?.number()?,
            length: r.field("length")?.number()?,
            lanes: lanes(r.optional("lanes"))?,
        })
    };
    pattern.field("tracks")?.items()?.iter().map(part).collect()
}

/// A param two tracks of a shared kit automated was the first track's
/// alone, so the second's lanes on it, which never sounded, go. The kit's
/// curves now go round with its longest track.
pub(crate) fn v23_to_v24(value: &Value) -> Result<Value, ProjectError> {
    let Value::Object(fields) = value else {
        return Ok(value.clone());
    };
    let root = Reader::root(value);
    let routing = root.field("routing")?;
    let mixer = routing.field("mixer")?.number()?;
    let tracks = root.field("tracks")?.items()?;
    let tracks = tracks
        .iter()
        .map(|t| Ok((t.field("id")?.number()?, t.field("instrument")?.number()?)))
        .collect::<Result<Vec<_>, ProjectError>>()?;
    let patterns = root.field("patterns")?.items()?;
    let bank = patterns.iter().map(parts).collect::<Result<Vec<_>, _>>()?;

    // Which track has each param of each instrument.
    let mut owners: Vec<(f64, &str, f64)> = Vec::new();
    for &(track, instrument) in &tracks {
        for part in bank.iter().flatten().filter(|p| p.track == track) {
            for (id, points) in &part.lanes {
                let plays = points.first().is_some_and(|b| b.at < part.length);
                let taken = (owners.iter()).any(|o| (o.0, o.1) == (instrument, id.as_str()));
                if plays && !taken {
                    owners.push((instrument, id, track));
                }
            }
        }
    }

    let mut migrated = Vec::with_capacity(patterns.len());
    for (r, parts) in patterns.iter().zip(&bank) {
        let length = |track: f64| {
            let own = parts.iter().find(|p| p.track == track);
            own.map_or(LENGTH, |p| p.length)
        };
        let mut curves = Curves::new();
        let mut put = |block: f64, id: &str, p: Option<_>, knots: &dyn Fn(_) -> Vec<Knot>| {
            let p = p.ok_or_else(|| r.error("a lane on an unknown param"))?;
            let knots = knots(p);
            if !knots.is_empty() {
                let of = curves.entry(block as BlockId).or_default();
                of.insert(id.to_owned(), knots.into());
            }
            Ok::<_, ProjectError>(())
        };
        for &(instrument, id, track) in &owners {
            let part = parts.iter().find(|p| p.track == track);
            let lane = part.and_then(|p| p.lanes.iter().find(|lane| lane.0 == id));
            let Some((_, points)) = lane else { continue };
            let sharing = tracks.iter().filter(|t| t.1 == instrument);
            let whole = sharing.map(|t| length(t.0)).fold(0.0, f64::max);
            let p = module(routing.value, instrument).and_then(|m| param(m, id));
            put(instrument, id, p, &|p| {
                repeated(curve(p, points, false), length(track), whole)
            })?;
        }
        let mixes = r.optional("mixes").map(|m| m.items());
        for mix in mixes.transpose()?.unwrap_or_default() {
            let block = mix.field("block")?.number()?;
            let of = match block == mixer {
                true => Some("confu.seq"),
                false => module(routing.value, block),
            };
            for (id, points) in lanes(Some(mix.field("lanes")?))? {
                let p = of.and_then(|m| param(m, &id));
                put(block, &id, p, &|p| curve(p, &points, true))?;
            }
        }
        migrated.push(pattern(r.value, &curves));
    }

    let fields = fields.iter().map(|(name, field)| {
        let field = match name.as_str() {
            "version" => Value::Number(24.0),
            "patterns" => Value::Array(core::mem::take(&mut migrated)),
            _ => field.clone(),
        };
        (name.clone(), field)
    });
    Ok(Value::Object(fields.collect()))
}

/// `value` without `key`.
fn without(value: &Value, key: &str) -> Value {
    let Value::Object(fields) = value else {
        return value.clone();
    };
    let kept = fields.iter().filter(|(name, _)| name != key);
    Value::Object(kept.cloned().collect())
}

/// An old pattern with its lanes as `curves`.
fn pattern(value: &Value, curves: &Curves) -> Value {
    let Value::Object(mut fields) = without(value, "mixes") else {
        return value.clone();
    };
    for (name, field) in &mut fields {
        if let ("tracks", Value::Array(tracks)) = (name.as_str(), field) {
            tracks.iter_mut().for_each(|t| *t = without(t, "lanes"));
        }
    }
    if !curves.is_empty() {
        fields.push(("curves".to_owned(), curves_value(curves)));
    }
    Value::Object(fields)
}

/// A command an older build wrote in a journal, as today's, for `project` as
/// it stood when it was applied. What it does not know it leaves as it is.
pub fn command(value: &Value, project: &Project) -> Value {
    let kind = value.get("type").and_then(Value::as_str);
    let new = match kind {
        Some("setLanes") => set_lanes(&Reader::root(value), project).ok(),
        // v24 drew only in patterns.
        Some("setCurve") => value.get("pattern").map(|pattern| {
            let over = Value::Object(vec![("pattern".to_owned(), pattern.clone())]);
            with(&without(value, "pattern"), "over", over)
        }),
        Some("batch") => value.get("commands").and_then(Value::as_array).map(|all| {
            let all = all.iter().map(|each| command(each, project)).collect();
            with(value, "commands", Value::Array(all))
        }),
        Some("restoreProject") => (value.get("project"))
            .and_then(|song| migrate(song).ok())
            .map(|song| with(value, "project", song)),
        _ => None,
    };
    new.unwrap_or_else(|| value.clone())
}

fn with(value: &Value, key: &str, field: Value) -> Value {
    let Value::Object(mut fields) = without(value, key) else {
        return value.clone();
    };
    fields.push((key.to_owned(), field));
    Value::Object(fields)
}

/// Every curve that `setLanes` changed.
fn set_lanes(r: &Reader<'_>, project: &Project) -> Result<Value, ProjectError> {
    let owner = r.field("track")?.number()? as BlockId;
    let pattern = PatternId(r.field("pattern")?.number()? as u32);
    let track = project.tracks().iter().find(|t| t.seq == owner);
    let block = track.map_or(owner, |t| t.target);
    let length = |id| {
        let sequence = project.sequence(id, pattern);
        sequence.map_or(LENGTH, |s| f64::from(s.length))
    };
    let mut curves: Vec<(String, Option<Drawing>)> = Vec::new();
    for (id, points) in lanes(Some(r.field("lanes")?))? {
        let p = (project.drawable(block, &id)).ok_or_else(|| r.error("an unknown param"))?;
        let knots = curve(p, &points, track.is_none());
        let whole = || project.clock(block, &id, pattern).map_or(LENGTH, length);
        let knots = track.map_or(knots.clone(), |t| repeated(knots, length(t.seq), whole()));
        curves.push((id, Some(knots).filter(|k| !k.is_empty()).map(Drawing::from)));
    }
    let drawn = project.pattern(pattern).and_then(|p| p.curves.get(&block));
    // Another track of a shared kit may have drawn those it does not name.
    let alone = (project.tracks().iter())
        .filter(|t| t.target == block)
        .count()
        < 2;
    for id in drawn.into_iter().flat_map(|of| of.keys()).filter(|_| alone) {
        if curves.iter().all(|c| c.0 != *id) {
            curves.push((id.clone(), None));
        }
    }
    let is = |id: &str| drawn.and_then(|of| of.get(id));
    let mut commands: Vec<Command> = curves
        .into_iter()
        .filter(|(id, points)| is(id) != points.as_ref())
        .map(|(param, points)| Command::SetCurve {
            block,
            param,
            over: pattern.into(),
            points,
        })
        .collect();
    // One alone goes on being what a take writes.
    let one = (commands.len() == 1).then(|| commands.pop()).flatten();
    Ok(one.unwrap_or(Command::Batch(commands)).to_value())
}
