//! Reading any saved version. Each version migrates to the next on the JSON
//! value, and only the current version is parsed into a [`Song`], so there is
//! exactly one validating reader.

use alloc::borrow::ToOwned;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;

use crate::error::DocError;
use crate::layout::Slot;
use crate::song::{
    Reader, STEPS, Song, Step, TEMPO_RANGE, TrackKind, check_param_value, descriptor,
    topology_value,
};
use crate::topology::Topology;

/// Reads a song value of any known version into the current one.
pub fn migrate(value: &Value) -> Result<Song, DocError> {
    let version = Reader::root(value).field("version")?.number()?;
    match version {
        // v6 added track lengths (absent reads as 16) and longer patterns;
        // v7 per-track patterns in arrangement sections (absent: none).
        7.0 | 6.0 | 5.0 => Song::from_value_current(value),
        4.0 => v4(value),
        3.0 => v4(&v3_to_v4(value)),
        2.0 => v4(&v3_to_v4(&v2_to_v3(value))),
        1.0 => v1(value),
        other => Err(DocError::UnknownVersion(other.to_string())),
    }
}

/// v4 stored engine slots. The migrated document keeps those numbers as
/// stable block identities; compilation is free to remap them to slots.
fn v4(value: &Value) -> Result<Song, DocError> {
    let root = Reader::root(value);
    let convert = |track: &Value| {
        let r = Reader::root(track);
        let seq = r.field("seqSlot")?;
        let seq_id = seq.block_id()?;
        if Slot::module_type(seq_id) != Some("confu.seq") {
            return Err(seq.error("expected a legacy sequencer slot"));
        }
        let target = r.field("target")?;
        let target_id = target.block_id()?;
        if Slot::module_type(target_id) != Some(r.field("targetType")?.string()?) {
            return Err(target.error("legacy target type does not match its slot"));
        }
        let fields = track.as_object().expect("verified by field access");
        Ok(Value::Object(
            fields
                .iter()
                .filter_map(|(key, value)| {
                    let name = match key.as_str() {
                        "seqSlot" => "id",
                        "target" => "instrument",
                        "targetType" => return None,
                        other => other,
                    };
                    Some((name.to_owned(), value.clone()))
                })
                .collect(),
        ))
    };
    let tracks = value
        .get("tracks")
        .and_then(Value::as_array)
        .ok_or_else(|| root.error("expected legacy tracks"))?;
    let tracks = Value::Array(
        tracks
            .iter()
            .map(convert)
            .collect::<Result<_, DocError>>()?,
    );
    let mut fields = value
        .as_object()
        .expect("verified by version access")
        .iter()
        .filter_map(|(key, value)| {
            let value = match key.as_str() {
                "version" => Value::Number(5.0),
                "tracks" => tracks.clone(),
                "routing" => return None,
                _ => value.clone(),
            };
            Some((key.clone(), value))
        })
        .collect::<Vec<_>>();
    fields.push(("routing".to_owned(), topology_value(&Topology::legacy())));
    Song::from_value_current(&Value::Object(fields))
}

/// v3 had no scenes.
fn v3_to_v4(value: &Value) -> Value {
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
        Value::Array(vec![empty; crate::SCENES]),
    ));
    Value::Object(out)
}

/// v2 had no arrangement.
fn v2_to_v3(value: &Value) -> Value {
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
fn v1(value: &Value) -> Result<Song, DocError> {
    let r = Reader::root(value);
    let mut song = Song::legacy_factory();
    song.tempo = r.field("tempo")?.number_in(TEMPO_RANGE.0, TEMPO_RANGE.1)?;
    song.swing = r.field("swing")?.number_in(0.0, 1.0)?;
    song.params = r.field("params")?.params(|slot, id, value| {
        let kind = Slot::FIXED
            .iter()
            .find(|(s, _)| *s == slot)
            .map(|(_, kind)| *kind);
        let d = kind
            .and_then(descriptor)
            .ok_or_else(|| alloc::format!("unknown legacy slot {slot}"))?;
        check_param_value(d, id, value)
    })?;

    let drums = r.field("drums")?.items()?;
    let mut drum_rows = Vec::new();
    for d in &drums {
        drum_rows.push((d.field("note")?.number()?, d.field("steps")?.items()?));
    }
    let bass = r.field("bass")?.field("steps")?.items()?;
    let lead = r.field("lead")?.field("steps")?.items()?;

    for track in &mut song.tracks {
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
            TrackKind::Melodic { ref rows, .. } => {
                let saved = if track.name == "Bass" { &bass } else { &lead };
                let max = rows.len().saturating_sub(1) as u32;
                for (i, slot) in steps.iter_mut().enumerate() {
                    *slot = match saved.get(i).and_then(|s| s.non_null()) {
                        Some(s) => Some(Step::on_row(0.85, s.integer_in(0, max)?)),
                        None => None,
                    };
                }
            }
        }
        track.patterns[0] = crate::song::Pattern(steps);
    }
    Ok(song)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_v1_song_becomes_pattern_1() {
        let text = r#"{"version":1,"tempo":99,"swing":0.1,
            "drums":[{"name":"Kick","note":0,"steps":[1,0,0.4,0,0,0,0,0,0,0,0,0,0,0,0,0]}],
            "bass":{"steps":[3,null,null,null,null,null,null,null,null,null,null,null,null,null,null,null]},
            "lead":{"steps":[null,null,null,null,null,null,null,null,null,null,null,null,null,null,null,null]},
            "params":{}}"#;
        let song = Song::from_json(text).unwrap();
        assert_eq!(song.tempo(), 99.0);
        let kick = &song.tracks()[0].patterns;
        assert_eq!(kick[0][0].as_ref().map(|s| s.velocity), Some(1.0));
        assert_eq!(kick[0][1], None);
        assert_eq!(kick[0][2].as_ref().map(|s| s.velocity), Some(0.4));
        assert!(kick[1].iter().all(Option::is_none));
        let bass = song.tracks().iter().find(|t| t.name == "Bass").unwrap();
        assert_eq!(bass.patterns[0][0].as_ref().and_then(|s| s.row), Some(3));
        // A voice v1 did not save is cleared, not left with the factory groove.
        let snare = song.tracks().iter().find(|t| t.name == "Snare").unwrap();
        assert!(snare.patterns[0].iter().all(Option::is_none));
        assert!(song.params().is_empty());
    }

    #[test]
    fn a_v2_song_gains_an_empty_arrangement() {
        let mut v =
            confu_json::parse(include_str!("../../../tests/doc/factory-song.json")).unwrap();
        let Value::Object(fields) = &mut v else {
            unreachable!()
        };
        fields.retain(|(k, _)| k != "arrangement");
        fields.retain(|(k, _)| k != "scenes");
        fields[0].1 = Value::Number(2.0);
        assert_eq!(migrate(&v), Ok(Song::legacy_factory()));
    }

    #[test]
    fn unknown_versions_are_refused() {
        assert_eq!(
            Song::from_json(r#"{"version":9}"#),
            Err(DocError::UnknownVersion("9".to_owned()))
        );
        assert!(Song::from_json(r#"{"tempo":120}"#).is_err());
    }
}
