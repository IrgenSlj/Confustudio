//! The first three versions: a song without scenes, one without an
//! arrangement, and one with a single pattern a track.

use super::*;

/// v3 had no scenes.
pub(super) fn v3_to_v4(value: &Value) -> Value {
    let Value::Object(fields) = value else {
        return value.clone();
    };
    let empty = Value::Object(vec![("params".to_owned(), Value::Object(Vec::new()))]);
    let mut out: Vec<(String, Value)> = fields
        .iter()
        .filter(|(k, _)| k != "scenes")
        .map(|(k, v)| {
            let v = if k == "version" {
                Value::Number(4.0)
            } else {
                v.clone()
            };
            (k.clone(), v)
        })
        .collect();
    out.push((
        "scenes".to_owned(),
        Value::Array(vec![empty; confu_song::SCENES]),
    ));
    Value::Object(out)
}

/// v2 had no arrangement.
pub(super) fn v2_to_v3(value: &Value) -> Value {
    let Value::Object(fields) = value else {
        return value.clone();
    };
    let mut out: Vec<(String, Value)> = fields
        .iter()
        .filter(|(k, _)| k != "arrangement")
        .map(|(k, v)| {
            let v = if k == "version" {
                Value::Number(3.0)
            } else {
                v.clone()
            };
            (k.clone(), v)
        })
        .collect();
    out.push(("arrangement".to_owned(), Value::Array(Vec::new())));
    Value::Object(out)
}

/// v1 had one pattern per track, as bare numbers: it becomes pattern 1 of
/// the factory song's tracks, with the saved tempo, swing and params.
pub(super) fn v1(value: &Value) -> Result<Value, ProjectError> {
    let r = Reader::root(value);
    let tempo = r.field("tempo")?.number_in(TEMPO_RANGE.0, TEMPO_RANGE.1)?;
    let swing = r.field("swing")?.number_in(0.0, 1.0)?;
    let mut params = r.field("params")?.params(|slot, id, value| {
        if slot == Slot::MASTER && id == "ceiling" {
            return check_param_value(&confu_modules::limiter::DESCRIPTOR, id, value);
        }
        let kind = Slot::FIXED
            .iter()
            .find(|(s, _)| *s == slot)
            .map(|(_, kind)| *kind);
        let d = kind
            .and_then(descriptor)
            .ok_or_else(|| alloc::format!("unknown legacy slot {slot}"))?;
        check_param_value(d, id, value)
    })?;
    if let Some(ceiling) = params
        .get_mut(&Slot::MASTER)
        .and_then(|master| master.remove("ceiling"))
    {
        params.retain(|_, values| !values.is_empty());
        params
            .entry(Slot::LIMITER)
            .or_default()
            .insert("ceiling".to_owned(), ceiling);
    }

    let drums = r.field("drums")?.items()?;
    let mut drum_rows = Vec::new();
    for d in &drums {
        drum_rows.push((d.field("note")?.number()?, d.field("steps")?.items()?));
    }
    let bass = r.field("bass")?.field("steps")?.items()?;
    let lead = r.field("lead")?.field("steps")?.items()?;

    let factory = Project::legacy_factory();
    let mut first = Vec::new();
    for track in factory.tracks() {
        let mut steps = [const { None }; STEPS];
        match track.kind {
            TrackKind::Drum { note } => {
                let row = drum_rows
                    .iter()
                    .find(|(n, _)| *n == f64::from(note))
                    .map(|(_, s)| s);
                for (i, slot) in steps.iter_mut().enumerate() {
                    let v = match row.and_then(|s| s.get(i)) {
                        Some(s) => s.number_in(0.0, 1.0)?,
                        None => 0.0,
                    };
                    *slot = (v > 0.0).then(|| Step::new(v));
                }
            }
            // The first version had none.
            TrackKind::Kit => {}
            TrackKind::Melodic { ref rows, .. } => {
                let saved = if track.name == "Bass" { &bass } else { &lead };
                let max = rows.len().saturating_sub(1) as u32;
                for (i, slot) in steps.iter_mut().enumerate() {
                    *slot = match saved.get(i).and_then(|s| s.non_null()) {
                        Some(s) => {
                            let row = s.integer_in(0, max)? as usize;
                            Some(Step::on_note(0.85, libm::round(rows[row]) as i32))
                        }
                        None => None,
                    };
                }
            }
        }
        first.push(Value::Array(
            steps
                .iter()
                .map(|s| s.as_ref().map_or(Value::Null, Step::to_value))
                .collect(),
        ));
    }

    let mut project = confu_json::parse(FACTORY_V17).expect("the frozen factory parses");
    let Value::Object(fields) = &mut project else {
        unreachable!("a song is written as an object")
    };
    for (key, value) in fields.iter_mut() {
        match key.as_str() {
            "tempo" => *value = Value::Number(tempo),
            "swing" => *value = Value::Number(swing),
            "params" => *value = params_value(&params),
            "tracks" => {
                let Value::Array(tracks) = value else {
                    unreachable!("tracks are written as an array")
                };
                for (track, steps) in tracks.iter_mut().zip(first.drain(..)) {
                    set_first_pattern(track, steps);
                }
            }
            _ => {}
        }
    }
    Ok(project)
}

fn params_value(params: &BTreeMap<u32, BTreeMap<String, f64>>) -> Value {
    Value::Object(
        params
            .iter()
            .map(|(block, values)| {
                let values = values
                    .iter()
                    .map(|(id, &v)| (id.clone(), Value::Number(v)))
                    .collect();
                (block.to_string(), Value::Object(values))
            })
            .collect(),
    )
}

fn set_first_pattern(track: &mut Value, steps: Value) {
    let Value::Object(fields) = track else {
        return;
    };
    for (key, value) in fields.iter_mut() {
        if let ("patterns", Value::Array(patterns)) = (key.as_str(), value) {
            match patterns.first_mut() {
                Some(first) => *first = steps.clone(),
                None => patterns.push(steps.clone()),
            }
        }
    }
}
