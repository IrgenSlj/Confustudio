//! v22 made a track's LFOs modulators: a block each, with a route to the
//! param it moves.

use alloc::borrow::ToOwned;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_song::{ProjectError, Reader};

fn object(fields: Vec<(&str, Value)>) -> Value {
    Value::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

/// One LFO as the formats before v22 saved it.
struct Lfo {
    param: String,
    /// Steps a cycle.
    rate: f64,
    depth: f64,
    phase: f64,
    /// 0 free, 1 on a bar, 2 on a note.
    restart: f64,
    shape: Value,
}

fn read(r: &Reader<'_>) -> Result<Lfo, ProjectError> {
    let phase = r.optional("phase");
    let restart = match r.optional("retrigger") {
        None => 0.0,
        Some(name) => match name.string()? {
            "free" => 0.0,
            "bar" => 1.0,
            "note" => 2.0,
            _ => return Err(name.error("unknown retrigger")),
        },
    };
    Ok(Lfo {
        param: r.field("param")?.string()?.to_owned(),
        rate: r.field("rate")?.number_in(0.25, 256.0)?,
        depth: r.field("depth")?.number_in(-1.0, 1.0)?,
        phase: phase.map_or(Ok(0.0), |p| p.number_in(0.0, 1.0))?,
        restart,
        shape: r.field("shape")?.keep(),
    })
}

/// The largest block ID in use.
fn last_id(routing: &Value, tracks: &Value) -> f64 {
    fn walk(value: &Value, last: &mut f64) {
        match value {
            Value::Object(fields) => {
                for (key, field) in fields {
                    let is_id = matches!(key.as_str(), "id" | "mixer" | "bus" | "limiter");
                    match field {
                        Value::Number(id) if is_id => *last = last.max(*id),
                        _ => walk(field, last),
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|item| walk(item, last)),
            _ => {}
        }
    }
    let mut last = 0.0;
    walk(routing, &mut last);
    walk(tracks, &mut last);
    last
}

/// The params the lanes of `track` set, in any pattern.
fn lanes_of(patterns: &Reader<'_>, track: f64) -> Result<Vec<String>, ProjectError> {
    let mut out = Vec::new();
    for pattern in patterns.items()? {
        for sequence in pattern.field("tracks")?.items()? {
            if sequence.field("track")?.number()? != track {
                continue;
            }
            let lanes = sequence.optional("lanes").map(|l| l.items());
            for lane in lanes.transpose()?.unwrap_or_default() {
                out.push(lane.field("param")?.string()?.to_owned());
            }
        }
    }
    Ok(out)
}

/// Each LFO becomes a `confu.lfo` with a fresh ID and one route. A param two
/// tracks of a shared kit automated was the first track's alone, so the
/// second's LFO, which never sounded, goes.
pub(crate) fn v21_to_v22(value: &Value) -> Result<Value, ProjectError> {
    let Value::Object(fields) = value else {
        return Ok(value.clone());
    };
    let root = Reader::root(value);
    let tracks = root.field("tracks")?;
    let mut modulators = Vec::new();
    let mut routes = Vec::new();
    let mut params = Vec::new();
    if tracks.items()?.iter().any(|t| t.optional("lfos").is_some()) {
        let mut id = last_id(root.field("routing")?.value, tracks.value);
        // Which track has each param of each instrument.
        let mut taken: Vec<(f64, String, f64)> = Vec::new();
        for r in tracks.items()? {
            let track = r.field("id")?.number()?;
            let instrument = r.field("instrument")?.number()?;
            let mut own = |param: String| {
                let mut had = taken.iter().filter(|t| (t.0, &t.1) == (instrument, &param));
                let owner = had.next().map(|t| t.2);
                if owner.is_none() {
                    taken.push((instrument, param, track));
                }
                owner.is_none_or(|owner| owner == track)
            };
            for param in lanes_of(&root.field("patterns")?, track)? {
                own(param);
            }
            let lfos = r.optional("lfos").map(|l| l.items());
            for lfo in lfos.transpose()?.unwrap_or_default() {
                let old = read(&lfo)?;
                Reader::strict(lfo.value, read)?;
                if !own(old.param.clone()) {
                    continue;
                }
                id += 1.0;
                modulators.push(object(vec![
                    ("id", Value::Number(id)),
                    ("module", Value::from("confu.lfo")),
                    ("track", Value::Number(track)),
                    ("shape", old.shape),
                ]));
                params.push((
                    id.to_string(),
                    object(vec![
                        ("phase", Value::Number(old.phase)),
                        ("rate", Value::Number(old.rate)),
                        ("restart", Value::Number(old.restart)),
                    ]),
                ));
                let route = object(vec![
                    ("from", Value::Number(id)),
                    ("output", Value::from("out")),
                    ("to", Value::Number(instrument)),
                    ("param", Value::from(old.param.as_str())),
                    ("amount", Value::Number(old.depth)),
                ]);
                routes.push(((instrument, old.param, id), route));
            }
        }
    }
    // Saved in the order of what they move.
    routes.sort_by(|((a, b, c), _), ((x, y, z), _)| {
        (a.total_cmp(x))
            .then_with(|| b.cmp(y))
            .then_with(|| c.total_cmp(z))
    });
    let routes: Vec<Value> = routes.into_iter().map(|(_, route)| route).collect();

    let mut out = Vec::with_capacity(fields.len());
    for (key, field) in fields {
        let field = match (key.as_str(), field) {
            ("version", _) => Value::Number(22.0),
            ("tracks", Value::Array(tracks)) => {
                Value::Array(tracks.iter().map(without_lfos).collect())
            }
            ("routing", Value::Object(routing)) if !modulators.is_empty() => {
                let mut routing = routing.clone();
                let modulators = core::mem::take(&mut modulators);
                routing.push(("modulators".to_owned(), Value::Array(modulators)));
                routing.push(("routes".to_owned(), Value::Array(routes.clone())));
                Value::Object(routing)
            }
            ("params", Value::Object(blocks)) => {
                Value::Object(blocks.iter().cloned().chain(params.clone()).collect())
            }
            _ => field.clone(),
        };
        out.push((key.clone(), field));
    }
    Ok(Value::Object(out))
}

fn without_lfos(track: &Value) -> Value {
    let Value::Object(fields) = track else {
        return track.clone();
    };
    let kept = fields.iter().filter(|(key, _)| key != "lfos");
    Value::Object(kept.cloned().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tracks 1 and 2 share kit 9; both have an LFO on its level, and track
    /// 2 has one of its own on the tone, which track 1 only draws a lane on
    /// in `lane`.
    fn moved(lane: &str) -> Vec<(f64, String)> {
        let lfo = |param: &str| {
            alloc::format!(r#"{{"param":"{param}","rate":4,"depth":0.5,"shape":[[0,1,0]]}}"#)
        };
        let (level, tone) = (lfo("level"), lfo("tone"));
        let text = alloc::format!(
            r#"{{"version":21,"routing":{{"mixer":30}},"params":{{}},
            "tracks":[{{"id":1,"instrument":9,"lfos":[{level}]}},
                {{"id":2,"instrument":9,"lfos":[{tone},{level}]}}],
            "patterns":[{{"tracks":[{{"track":1,"lanes":[{lane}]}}]}}]}}"#
        );
        let new = v21_to_v22(&confu_json::parse(&text).unwrap()).unwrap();
        let root = Reader::root(&new);
        let routing = root.field("routing").unwrap();
        let waves = routing.field("modulators").unwrap().items().unwrap();
        let routes = routing.field("routes").unwrap().items().unwrap();
        assert_eq!(waves.len(), routes.len(), "a route each");
        let number = |r: &Reader<'_>, key| r.field(key).unwrap().number().unwrap();
        let ids: Vec<f64> = waves.iter().map(|w| number(w, "id")).collect();
        assert!(ids.iter().all(|&id| id > 30.0), "fresh IDs");
        let track = |from| {
            let at = ids.iter().position(|&id| id == from).unwrap();
            number(&waves[at], "track")
        };
        let param = |r: &Reader<'_>| r.field("param").unwrap().string().unwrap().to_owned();
        let ends = |r| (track(number(r, "from")), param(r));
        routes.iter().map(ends).collect()
    }

    #[test]
    fn a_shared_kits_param_keeps_the_first_tracks_lfo_alone() {
        let expected = [(1.0, "level".to_owned()), (2.0, "tone".to_owned())];
        assert_eq!(moved(""), expected);
        let lane = r#"{"param":"tone","points":[[0,0,0]]}"#;
        assert_eq!(moved(lane), expected[..1]);
    }
}
