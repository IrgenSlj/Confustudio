//! Each saved version migrates to the next on the JSON value, ending at the
//! current format, which only [`Project::from_value`] reads: there is exactly
//! one validating reader.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_song::{
    MAX_PATTERNS, Project, ProjectError, Reader, SONG_ROWS, STEPS, Slot, Step, TEMPO_RANGE,
    Topology, TrackKind, VERSION, check_param_value, descriptor, topology_value,
};

/// The patterns a v17 track held.
const V17_PATTERNS: usize = 16;

// A v17 song's own patterns fit the bank; its rows' combinations are
// counted as they come.
const _: () = assert!(V17_PATTERNS <= MAX_PATTERNS);

/// The legacy factory song as v17 saved it: v1 files fill it in.
const FACTORY_V17: &str = include_str!("legacy-factory-v17.json");

/// Brings a value of any known version to the current format. A newer
/// value passes unchanged: [`Project::from_value`] reads it when its
/// `minReader` allows, and checks every result.
pub fn migrate(value: &Value) -> Result<Value, ProjectError> {
    let version = Reader::root(value).field("version")?.number()?;
    if version >= f64::from(VERSION) {
        return Ok(value.clone());
    }
    let v18 = if version == f64::from(V18) {
        value.clone()
    } else {
        v17_to_v18(&to_v17(value, version)?)?
    };
    Ok(v18_to_v19(&v18))
}

/// The first project format.
const V18: u32 = 18;

/// v19 gave tracks a claimed MIDI channel and an audio input (absent:
/// follow the selection, none) and saved `minReader`, which v18 readers
/// did not know.
fn v18_to_v19(value: &Value) -> Value {
    let Value::Object(fields) = value else {
        return value.clone();
    };
    let mut out = Vec::with_capacity(fields.len() + 1);
    for (key, field) in fields {
        if key == "version" {
            out.push((key.clone(), Value::Number(19.0)));
            out.push(("minReader".to_owned(), Value::Number(19.0)));
        } else {
            out.push((key.clone(), field.clone()));
        }
    }
    Value::Object(out)
}

/// Brings a single-song value of version 1 to 17 to version 17.
fn to_v17(value: &Value, version: f64) -> Result<Value, ProjectError> {
    match version {
        17.0 => Ok(value.clone()),
        16.0 => Ok(return_channels(value)),
        // v13 added step chords (absent: none); v15 sampler sources; v16
        // turns the EQ's inner bands off.
        15.0 | 13.0 | 12.0 => Ok(return_channels(&eq_inner_bands_off(value))),
        // v9 added track automation (absent: none); v10 insert bypass
        // (absent: on); v11 groups (absent: none); v12 stores a melodic
        // step's note in semitones instead of a row of the track's scale.
        11.0 | 10.0 | 9.0 | 8.0 => Ok(return_channels(&eq_inner_bands_off(&rows_to_notes(value)))),
        // v6 added track lengths (absent reads as 16) and longer patterns;
        // v7 per-track patterns in arrangement sections (absent: none).
        7.0 | 6.0 | 5.0 => Ok(return_channels(&eq_inner_bands_off(&rows_to_notes(
            &v7_to_v8(value),
        )))),
        4.0 => v4(value),
        3.0 => v4(&v3_to_v4(value)),
        2.0 => v4(&v3_to_v4(&v2_to_v3(value))),
        1.0 => v1(value),
        // v14 was never written.
        other => Err(ProjectError::UnknownVersion(other.to_string())),
    }
}

/// The last single-song format, which every older one migrates to first.
const V17: u32 = 17;

/// v17 saved one song: each track held 16 patterns, its length and its
/// automation, and an arrangement row could send single tracks to other
/// patterns. v18 saves a project: a bank of patterns, each holding every
/// track's sequence, and songs whose rows each play one pattern.
///
/// - Patterns P1 up to the last one a step or a row uses stay, numbered as
///   before; each takes every track's length and lanes, which v17 shared
///   across patterns. LFOs stay on the track.
/// - A row that sent tracks to other patterns plays a new pattern holding
///   that combination, named after the row; equal combinations share one.
///   A song of more than [`SONG_ROWS`] rows, or whose combinations
///   overflow the bank of [`MAX_PATTERNS`], is refused.
/// - Tempo, swing and the rows become the project's one song.
fn v17_to_v18(value: &Value) -> Result<Value, ProjectError> {
    struct Lane<'a> {
        id: u32,
        length: Value,
        patterns: Vec<&'a Value>,
        lanes: Option<Value>,
    }
    let root = Reader::root(value);
    let tracks = root.field("tracks")?.items()?;
    let mut lanes = Vec::with_capacity(tracks.len());
    for t in &tracks {
        let automation = t.optional("automation").and_then(|a| a.non_null());
        let drawn = automation
            .as_ref()
            .and_then(|a| a.optional("lanes"))
            .and_then(|l| l.non_null())
            .filter(|l| l.value.as_array().is_some_and(|a| !a.is_empty()));
        let patterns = match t.optional("patterns") {
            Some(p) => p.items()?.into_iter().map(|p| p.value).collect(),
            None => Vec::new(),
        };
        lanes.push(Lane {
            id: t.field("id")?.block_id()?,
            length: t
                .optional("length")
                .map_or(Value::Number(16.0), |l| l.value.clone()),
            patterns,
            lanes: drawn.map(|l| l.value.clone()),
        });
    }
    lanes.sort_by_key(|l| l.id);

    let arrangement = root.field("arrangement")?.items()?;
    if arrangement.len() > SONG_ROWS {
        return Err(root
            .field("arrangement")?
            .error(&format!("more than {SONG_ROWS} rows")));
    }
    let bank = |r: &Reader<'_>| r.index(V17_PATTERNS).map(|p| p as usize);
    let mut used = 0;
    let mut rows = Vec::with_capacity(arrangement.len());
    for row in &arrangement {
        let pattern = bank(&row.field("pattern")?)?;
        // Each track's pattern in this row, in ascending track ID.
        let mut combination = vec![pattern; lanes.len()];
        if let Some(sent) = row.optional("lanes").and_then(|l| l.non_null()) {
            let Value::Object(entries) = sent.value else {
                return Err(sent.error("expected an object"));
            };
            for (key, _) in entries {
                let p = bank(&sent.field(key)?)?;
                let i = lanes
                    .iter()
                    .position(|l| key.parse() == Ok(l.id))
                    .ok_or_else(|| sent.error("unknown track"))?;
                combination[i] = p;
            }
        }
        used = combination.iter().fold(used, |m, &p| m.max(p));
        rows.push((combination, row.field("bars")?.value.clone()));
    }
    for lane in &lanes {
        for (p, steps) in lane.patterns.iter().enumerate().take(V17_PATTERNS) {
            if steps
                .as_array()
                .is_some_and(|s| s.iter().any(|s| *s != Value::Null))
            {
                used = used.max(p);
            }
        }
    }

    let sequence = |lane: &Lane<'_>, p: usize| {
        let steps = lane
            .patterns
            .get(p)
            .filter(|s| s.as_array().is_some_and(|s| !s.is_empty()))
            .map_or_else(|| Value::Array(vec![Value::Null]), |s| (*s).clone());
        let mut fields = vec![
            ("track".to_owned(), Value::Number(f64::from(lane.id))),
            ("length".to_owned(), lane.length.clone()),
            ("steps".to_owned(), steps),
        ];
        if let Some(drawn) = &lane.lanes {
            fields.push(("lanes".to_owned(), drawn.clone()));
        }
        Value::Object(fields)
    };
    let pattern = |id: usize, name: String, of: &dyn Fn(usize) -> usize| {
        let tracks = lanes.iter().enumerate().map(|(i, l)| sequence(l, of(i)));
        Value::Object(vec![
            ("id".to_owned(), Value::Number(id as f64)),
            ("name".to_owned(), Value::String(name)),
            ("tracks".to_owned(), Value::Array(tracks.collect())),
        ])
    };
    let mut bank: Vec<Value> = (0..=used)
        .map(|p| pattern(p, format!("P{}", p + 1), &|_| p))
        .collect();
    let mut combinations: Vec<(Vec<usize>, usize)> = Vec::new();
    let mut song_rows = Vec::with_capacity(rows.len());
    for (r, (combination, bars)) in rows.into_iter().enumerate() {
        let id = if combination.iter().all(|&p| p == combination[0]) {
            combination.first().copied().unwrap_or(0)
        } else if let Some((_, id)) = combinations.iter().find(|(c, _)| *c == combination) {
            *id
        } else {
            let id = bank.len();
            if id >= MAX_PATTERNS {
                return Err(root.error(&format!(
                    "row {} needs a pattern beyond the bank of {MAX_PATTERNS}",
                    r + 1
                )));
            }
            bank.push(pattern(id, format!("Row {}", r + 1), &|i| combination[i]));
            combinations.push((combination, id));
            id
        };
        song_rows.push(Value::Object(vec![
            ("pattern".to_owned(), Value::Number(id as f64)),
            ("bars".to_owned(), bars),
        ]));
    }
    let song = Value::Object(vec![
        ("id".to_owned(), Value::Number(0.0)),
        ("name".to_owned(), Value::String("Song 1".to_owned())),
        ("tempo".to_owned(), root.field("tempo")?.value.clone()),
        ("swing".to_owned(), root.field("swing")?.value.clone()),
        ("rows".to_owned(), Value::Array(song_rows)),
    ]);

    let Value::Object(fields) = value else {
        return Err(root.error("expected an object"));
    };
    let mut out = vec![
        ("version".to_owned(), Value::Number(f64::from(V18))),
        ("songs".to_owned(), Value::Array(vec![song])),
        ("patterns".to_owned(), Value::Array(bank)),
    ];
    for (key, field) in fields {
        match key.as_str() {
            "version" | "tempo" | "swing" | "arrangement" => {}
            "tracks" => {
                let heads = tracks.iter().map(|t| track_head(t.value)).collect();
                out.push((key.clone(), Value::Array(heads)));
            }
            _ => out.push((key.clone(), field.clone())),
        }
    }
    Ok(Value::Object(out))
}

/// A v17 track without what moved to the patterns; its LFOs stay.
fn track_head(track: &Value) -> Value {
    let Value::Object(fields) = track else {
        return track.clone();
    };
    let mut out = Vec::with_capacity(fields.len());
    for (key, value) in fields {
        match key.as_str() {
            "length" | "patterns" => {}
            "automation" => {
                if let Some(lfos) = value
                    .get("lfos")
                    .filter(|l| l.as_array().is_some_and(|a| !a.is_empty()))
                {
                    out.push(("lfos".to_owned(), lfos.clone()));
                }
            }
            _ => out.push((key.clone(), value.clone())),
        }
    }
    Value::Object(out)
}

/// v11 and older: a melodic step's `row` (an index into the track's
/// `rows`) becomes its `note` in semitones. A row outside the scale reads
/// as row 0, as those versions played it.
fn rows_to_notes(value: &Value) -> Value {
    fn field<'a>(fields: &'a [(String, Value)], key: &str) -> Option<&'a Value> {
        fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    let Value::Object(project) = value else {
        return value.clone();
    };
    let track = |track: &Value| -> Value {
        let Value::Object(t) = track else {
            return track.clone();
        };
        let rows: Vec<f64> = match field(t, "rows") {
            Some(Value::Array(rows)) => rows
                .iter()
                .map(|r| if let Value::Number(n) = r { *n } else { 0.0 })
                .collect(),
            _ => return track.clone(),
        };
        let step = |step: &Value| -> Value {
            let Value::Object(s) = step else {
                return step.clone();
            };
            Value::Object(
                s.iter()
                    .map(|(k, v)| match (k.as_str(), v) {
                        ("row", Value::Number(r)) => {
                            let semis = rows.get(*r as usize).or(rows.first()).copied();
                            (
                                "note".to_owned(),
                                Value::Number(libm::round(semis.unwrap_or(0.0))),
                            )
                        }
                        _ => (k.clone(), v.clone()),
                    })
                    .collect(),
            )
        };
        Value::Object(
            t.iter()
                .map(|(k, v)| match (k.as_str(), v) {
                    ("patterns", Value::Array(patterns)) => (
                        k.clone(),
                        Value::Array(
                            patterns
                                .iter()
                                .map(|p| match p {
                                    Value::Array(steps) => {
                                        Value::Array(steps.iter().map(step).collect())
                                    }
                                    other => other.clone(),
                                })
                                .collect(),
                        ),
                    ),
                    _ => (k.clone(), v.clone()),
                })
                .collect(),
        )
    };
    Value::Object(
        project
            .iter()
            .map(|(k, v)| match (k.as_str(), v) {
                ("tracks", Value::Array(tracks)) => {
                    (k.clone(), Value::Array(tracks.iter().map(track).collect()))
                }
                _ => (k.clone(), v.clone()),
            })
            .collect(),
    )
}

/// v4 stored engine slots. The migrated document keeps those numbers as
/// stable block identities; compilation is free to remap them to slots.
/// Its routing is the fixed one, which has no sampler, so it cannot have
/// sampler sources either.
fn v4(value: &Value) -> Result<Value, ProjectError> {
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
            .collect::<Result<_, ProjectError>>()?,
    );
    let mut fields = value
        .as_object()
        .expect("verified by version access")
        .iter()
        .filter_map(|(key, value)| {
            let value = match key.as_str() {
                "version" => Value::Number(f64::from(V17)),
                "tracks" => tracks.clone(),
                "routing" => return None,
                _ => value.clone(),
            };
            Some((key.clone(), value))
        })
        .collect::<Vec<_>>();
    if fields.iter().any(|(key, _)| key == "samples") {
        return Err(root.error("sampler sources require song version 15 or later"));
    }
    fields.push(("routing".to_owned(), topology_value(&Topology::legacy())));
    move_ceiling(&mut fields, Slot::MASTER, Slot::LIMITER);
    Ok(rows_to_notes(&Value::Object(fields)))
}

/// v8 split the limiter out of the master bus so master inserts run before
/// it: the old `limiter` ID (a `confu.master`) becomes the `bus`, a new
/// `confu.limiter` block takes the next free ID, and the master's `ceiling`
/// moves to it in the song and in every scene.
fn v7_to_v8(value: &Value) -> Value {
    let Some(fields) = value.as_object() else {
        return value.clone();
    };
    let Some(routing) = value.get("routing").and_then(Value::as_object) else {
        return value.clone();
    };
    let bus = value
        .get("routing")
        .and_then(|r| r.get("limiter"))
        .and_then(Value::as_f64);
    let Some(bus) = bus else {
        return value.clone();
    };
    let limiter = max_id(value) + 1;
    let routing = Value::Object(
        routing
            .iter()
            .flat_map(|(key, v)| {
                if key == "limiter" {
                    vec![
                        ("bus".to_owned(), v.clone()),
                        ("limiter".to_owned(), Value::Number(f64::from(limiter))),
                    ]
                } else {
                    vec![(key.clone(), v.clone())]
                }
            })
            .collect(),
    );
    let mut out: Vec<(String, Value)> = fields
        .iter()
        .map(|(key, v)| match key.as_str() {
            "version" => (key.clone(), Value::Number(8.0)),
            "routing" => (key.clone(), routing.clone()),
            _ => (key.clone(), v.clone()),
        })
        .collect();
    // Out-of-range IDs fail validation later, with a proper error.
    if bus >= 0.0 && bus <= f64::from(u32::MAX) && bus.fract() == 0.0 {
        move_ceiling(&mut out, bus as u32, limiter);
    }
    Value::Object(out)
}

/// v16 and older: the two fixed returns, a delay block and a reverb block
/// by ID, become return channels A and B that hold them as their pedals.
/// The sound is unchanged: the same blocks, params and send levels.
fn return_channels(value: &Value) -> Value {
    let Value::Object(fields) = value else {
        return value.clone();
    };
    let mut out = fields.clone();
    for (key, routing) in out.iter_mut() {
        if key == "version" {
            *routing = Value::Number(f64::from(V17));
        }
        if key != "routing" {
            continue;
        }
        let Value::Object(routing) = routing else {
            continue;
        };
        for (key, returns) in routing.iter_mut() {
            if key != "returns" {
                continue;
            }
            let Value::Array(ids) = returns else {
                continue;
            };
            // Already return channels (a current song saved under an old
            // version number): keep them.
            if ids.iter().any(|id| id.as_f64().is_none()) {
                continue;
            }
            let modules = ["confu.delay", "confu.reverb"];
            *returns = Value::Array(
                ids.iter()
                    .zip(modules)
                    .enumerate()
                    .map(|(send, (id, module))| {
                        let block = Value::Object(vec![
                            ("id".to_owned(), id.clone()),
                            ("module".to_owned(), Value::from(module)),
                        ]);
                        Value::Object(vec![
                            ("send".to_owned(), Value::Number(send as f64)),
                            ("effects".to_owned(), Value::Array(vec![block])),
                        ])
                    })
                    .collect(),
            );
        }
    }
    Value::Object(out)
}

/// The eight-band EQ's inner bands, off from v16 on.
const EQ_INNER_BANDS: [&str; 4] = ["b2_on", "b4_on", "b5_on", "b7_on"];

/// v15 and older: every `confu.eq` block leaves bands 2, 4, 5 and 7 off,
/// in the song params and in every scene, so each EQ starts from the same
/// four bands a new one has (1, 3, 6 and 8). The owner chose this knowing
/// that a song which used an inner band loses that move.
fn eq_inner_bands_off(value: &Value) -> Value {
    fn eq_blocks(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::Object(fields) => {
                let module = fields.iter().find(|(k, _)| k == "module").map(|(_, v)| v);
                let id = fields
                    .iter()
                    .find(|(k, _)| k == "id")
                    .and_then(|(_, v)| v.as_f64());
                if let (Some(Value::String(module)), Some(id)) = (module, id)
                    && module == "confu.eq"
                    && id >= 0.0
                    && id.fract() == 0.0
                {
                    out.push((id as u64).to_string());
                }
                for (_, v) in fields {
                    eq_blocks(v, out);
                }
            }
            Value::Array(items) => items.iter().for_each(|v| eq_blocks(v, out)),
            _ => {}
        }
    }
    fn in_params(params: &mut Value, blocks: &[String]) {
        let Value::Object(entries) = params else {
            return;
        };
        for (id, block) in entries.iter_mut() {
            if blocks.contains(id)
                && let Value::Object(values) = block
            {
                values.retain(|(k, _)| !EQ_INNER_BANDS.contains(&k.as_str()));
            }
        }
        entries.retain(|(id, block)| {
            !blocks.contains(id) || block.as_object().is_none_or(|v| !v.is_empty())
        });
    }
    let mut blocks = Vec::new();
    if let Some(routing) = value.get("routing") {
        eq_blocks(routing, &mut blocks);
    }
    let (Value::Object(fields), false) = (value, blocks.is_empty()) else {
        return value.clone();
    };
    let mut out = fields.clone();
    for (key, v) in out.iter_mut() {
        match key.as_str() {
            "params" => in_params(v, &blocks),
            "scenes" => {
                if let Value::Array(scenes) = v {
                    for scene in scenes {
                        if let Value::Object(scene) = scene {
                            for (k, params) in scene.iter_mut() {
                                if k == "params" {
                                    in_params(params, &blocks);
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Value::Object(out)
}

/// The largest block or sequencer ID a v5–v7 document uses.
fn max_id(value: &Value) -> u32 {
    let mut max = 0.0_f64;
    let mut take = |v: Option<&Value>| {
        if let Some(n) = v.and_then(Value::as_f64) {
            max = max.max(n);
        }
    };
    fn items(v: Option<&Value>) -> &[Value] {
        v.and_then(Value::as_array).unwrap_or(&[])
    }
    for track in items(value.get("tracks")) {
        take(track.get("id"));
    }
    if let Some(routing) = value.get("routing") {
        take(routing.get("mixer"));
        take(routing.get("limiter"));
        for id in items(routing.get("returns")) {
            take(Some(id));
        }
        for voice in items(routing.get("voices")) {
            take(voice.get("instrument").and_then(|i| i.get("id")));
            for effect in items(voice.get("effects")) {
                take(effect.get("id"));
            }
        }
        for effect in items(routing.get("master")) {
            take(effect.get("id"));
        }
    }
    max.clamp(0.0, f64::from(u32::MAX - 1)) as u32
}

/// Moves `ceiling` from block `from`'s params to block `to`'s, in the song
/// params and in every scene. An emptied entry is dropped.
fn move_ceiling(fields: &mut [(String, Value)], from: u32, to: u32) {
    fn in_params(params: &mut Value, from: &str, to: &str) {
        let Value::Object(blocks) = params else {
            return;
        };
        let mut ceiling = None;
        for (id, block) in blocks.iter_mut() {
            if id == from
                && let Value::Object(values) = block
                && let Some(at) = values.iter().position(|(k, _)| k == "ceiling")
            {
                ceiling = Some(values.remove(at).1);
            }
        }
        blocks.retain(|(id, block)| id != from || block.as_object().is_none_or(|v| !v.is_empty()));
        if let Some(ceiling) = ceiling {
            blocks.push((
                to.to_owned(),
                Value::Object(vec![("ceiling".to_owned(), ceiling)]),
            ));
        }
    }
    let (from, to) = (from.to_string(), to.to_string());
    for (key, value) in fields.iter_mut() {
        match key.as_str() {
            "params" => in_params(value, &from, &to),
            "scenes" => {
                if let Value::Array(scenes) = value {
                    for scene in scenes {
                        if let Value::Object(scene) = scene {
                            for (k, params) in scene.iter_mut() {
                                if k == "params" {
                                    in_params(params, &from, &to);
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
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
        Value::Array(vec![empty; confu_song::SCENES]),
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
fn v1(value: &Value) -> Result<Value, ProjectError> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use confu_song::{PatternId, Steps};

    /// Today's factory project as the last single-song format saved it.
    const V17: &str = include_str!("../../../tests/legacy/songs/v17-factory.json");
    const P1: PatternId = PatternId(0);

    fn steps(project: &Project, name: &str) -> Steps {
        let track = project.tracks().iter().find(|t| t.name == name).unwrap();
        project.sequence(track.seq, P1).unwrap().steps.clone()
    }

    #[test]
    fn a_v1_song_becomes_pattern_1() {
        let text = r#"{"version":1,"tempo":99,"swing":0.1,
            "drums":[{"name":"Kick","note":0,"steps":[1,0,0.4,0,0,0,0,0,0,0,0,0,0,0,0,0]}],
            "bass":{"steps":[3,null,null,null,null,null,null,null,null,null,null,null,null,null,null,null]},
            "lead":{"steps":[null,null,null,null,null,null,null,null,null,null,null,null,null,null,null,null]},
            "params":{}}"#;
        let project = crate::open(text).unwrap();
        assert_eq!(project.songs()[0].tempo, 99.0);
        assert_eq!(project.patterns().len(), 1);
        let kick = steps(&project, "Kick");
        assert_eq!(kick[0].as_ref().map(|s| s.velocity), Some(1.0));
        assert_eq!(kick[1], None);
        assert_eq!(kick[2].as_ref().map(|s| s.velocity), Some(0.4));
        // Row 3 of the minor scale: 5 semitones above the root.
        let bass = steps(&project, "Bass");
        assert_eq!(bass[0].as_ref().and_then(|s| s.note), Some(5));
        // A voice v1 did not save is cleared, not left with the factory groove.
        assert!(steps(&project, "Snare").is_empty());
        assert!(project.params().is_empty());
    }

    #[test]
    fn a_v2_song_gains_an_empty_arrangement() {
        let mut v =
            confu_json::parse(include_str!("../../../tests/legacy/doc/factory-song.json")).unwrap();
        let Value::Object(fields) = &mut v else {
            unreachable!()
        };
        fields.retain(|(k, _)| k != "arrangement");
        fields.retain(|(k, _)| k != "scenes");
        fields[0].1 = Value::Number(2.0);
        assert_eq!(
            Project::from_value(&migrate(&v).unwrap()),
            Ok(Project::legacy_factory())
        );
    }

    #[test]
    fn a_v7_master_becomes_the_bus_and_its_ceiling_moves_to_a_new_limiter() {
        // The factory song as v7 wrote it: `limiter` named the confu.master
        // block, which held the ceiling (here also in scene 2).
        let project = crate::open(V17).unwrap();
        let mut v = confu_json::parse(V17).unwrap();
        let Value::Object(fields) = &mut v else {
            unreachable!()
        };
        let mut bus = 0;
        for (key, value) in fields.iter_mut() {
            match key.as_str() {
                "version" => *value = Value::Number(7.0),
                "routing" => {
                    let Value::Object(routing) = value else {
                        unreachable!()
                    };
                    routing.retain(|(k, _)| k != "limiter");
                    for (k, id) in routing.iter_mut() {
                        if k == "bus" {
                            k.clear();
                            k.push_str("limiter");
                            bus = id.as_f64().unwrap() as u32;
                        }
                    }
                }
                _ => {}
            }
        }
        let text = v.to_string().replace(
            &alloc::format!(r#""{bus}":{{"gain":6}}"#),
            &alloc::format!(r#""{bus}":{{"gain":6,"ceiling":-3}}"#),
        );
        let text = text.replacen(
            r#"{"params":{}}"#,
            &alloc::format!(r#"{{"params":{{"{bus}":{{"ceiling":-6}}}}}}"#),
            2,
        );
        assert!(text.contains(r#""ceiling":-3"#) && text.contains(r#""ceiling":-6"#));

        let migrated = crate::open(&text).unwrap();
        let routing = migrated.topology();
        assert_eq!(routing.bus, bus);
        let max = project
            .topology()
            .blocks()
            .filter(|b| b.module != "confu.limiter")
            .map(|b| b.id)
            .chain(project.tracks().iter().map(|t| t.seq))
            .max()
            .unwrap();
        assert_eq!(routing.limiter, max + 1);
        assert_eq!(migrated.param(routing.limiter, "ceiling"), Some(-3.0));
        assert_eq!(migrated.param(bus, "ceiling"), None);
        assert_eq!(migrated.param(bus, "gain"), Some(6.0));
        assert_eq!(
            migrated.scenes()[1]
                .params
                .get(&routing.limiter)
                .and_then(|p| p.get("ceiling")),
            Some(&-6.0)
        );
        assert!(!migrated.scenes()[1].params.contains_key(&bus));
    }

    #[test]
    fn a_melodic_step_holds_any_note_and_v11_rows_become_notes() {
        use confu_song::Command;
        let mut project = Project::factory();
        let bass = project
            .tracks()
            .iter()
            .find(|t| t.name == "Bass")
            .unwrap()
            .seq;
        // C sharp is off the minor scale and two octaves up: both fine now.
        Command::SetStep {
            track: bass,
            pattern: P1,
            step: 3,
            value: Some(Step::on_note(0.9, 25)),
        }
        .apply(&mut project)
        .unwrap();
        let back = crate::open(&project.to_json()).unwrap();
        assert_eq!(back, project);
        let lane = back.tracks().iter().find(|t| t.seq == bass).unwrap();
        let played = steps(&back, "Bass");
        let step = played[3].as_ref().unwrap();
        let TrackKind::Melodic { root, .. } = lane.kind else {
            unreachable!()
        };
        assert_eq!(lane.pitch(step), root + 25.0 / 12.0);
        // Out of the MIDI range is refused.
        assert!(
            Command::SetStep {
                track: bass,
                pattern: P1,
                step: 4,
                value: Some(Step::on_note(0.9, 120))
            }
            .apply(&mut project)
            .is_err()
        );
        // A v11 save: row 3 of the minor scale is 5 semitones up. The first
        // step holding a note is the bass's first.
        let v11 = V17
            .replacen("\"version\":17", "\"version\":11", 1)
            .replacen("\"locks\":{},\"note\":0}", "\"locks\":{},\"row\":3}", 1);
        let old = crate::open(&v11).unwrap();
        assert_eq!(steps(&old, "Bass")[0].as_ref().unwrap().note, Some(5));
    }

    #[test]
    fn a_v15_eq_turns_its_inner_bands_off_in_params_and_scenes() {
        let json = V17;
        assert!(json.contains("\"effects\":[]"));
        let on: String = ["b1_on", "b2_on", "b4_on", "b5_on", "b6_on", "b7_on"]
            .iter()
            .map(|k| format!("\"{k}\":1"))
            .collect::<Vec<_>>()
            .join(",");
        let v15 = json
            .replacen("\"version\":17", "\"version\":15", 1)
            .replacen(
                "\"effects\":[]",
                "\"effects\":[{\"id\":900,\"module\":\"confu.eq\"}]",
                1,
            )
            .replacen(
                "\"params\":{",
                &format!("\"params\":{{\"900\":{{{on}}},"),
                1,
            );
        let saved = crate::open(&v15).unwrap().to_json();
        for (band, kept) in [
            ("b1_on", true),
            ("b2_on", false),
            ("b4_on", false),
            ("b5_on", false),
            ("b6_on", true),
            ("b7_on", false),
        ] {
            assert_eq!(saved.contains(&format!("\"{band}\":1")), kept, "{band}");
        }
        // A current save is read as it is.
        let current = saved.replace("\"b6_on\":1", "\"b6_on\":1,\"b2_on\":1");
        assert!(
            crate::open(&current)
                .unwrap()
                .to_json()
                .contains("\"b2_on\":1")
        );
    }

    /// V17 with `arrangement` as its rows, and the bass given a lane and
    /// an LFO.
    fn v17(arrangement: &str) -> String {
        let mut text = V17.replacen("\"arrangement\":[]", arrangement, 1);
        let bass = text.find("\"name\":\"Bass\"").unwrap();
        let at = bass + text[bass..].find("\"length\":16,").unwrap();
        text.insert_str(
            at,
            r#""automation":{"lanes":[{"param":"cutoff","points":[[0,0.5,0]]}],
                "lfos":[{"param":"cutoff","rate":16,"depth":0.5,"shape":[[0,1,0]]}]},"#,
        );
        text
    }

    /// C11: a v17 song becomes a project of one song. Patterns keep their
    /// numbers, each takes every track's length and lanes, and a row that
    /// sent tracks to other patterns plays a pattern of that combination.
    #[test]
    fn pattern_c11_a_v17_song_becomes_a_project() {
        let text = v17(r#""arrangement":[{"pattern":0,"bars":4},
                {"pattern":1,"bars":2,"lanes":{"5":0}},
                {"pattern":1,"bars":1,"lanes":{"5":0,"6":1}},
                {"pattern":0,"bars":2,"lanes":{"5":0}}]"#);
        let project = crate::open(&text).unwrap();
        let names: Vec<_> = project.patterns().iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["P1", "P2", "Row 2"]);
        let song = &project.songs()[0];
        assert_eq!(
            (song.name.as_str(), song.tempo, song.swing),
            ("Song 1", 122.0, 0.2)
        );
        let rows: Vec<_> = song.rows.iter().map(|r| (r.pattern.0, r.bars)).collect();
        assert_eq!(rows, [(0, 4), (2, 2), (2, 1), (0, 2)]);

        let row = PatternId(2);
        for track in project.tracks() {
            let from = if track.name == "Bass" {
                P1
            } else {
                PatternId(1)
            };
            let played = project.sequence(track.seq, row).unwrap();
            assert_eq!(*played, *project.sequence(track.seq, from).unwrap());
        }
        let bass = project.tracks().iter().find(|t| t.name == "Bass").unwrap();
        for pattern in project.patterns() {
            let sequence = project.sequence(bass.seq, pattern.id).unwrap();
            assert_eq!(sequence.lanes.len(), 1, "{}", pattern.name);
        }
        assert_eq!(bass.lfos.len(), 1);
        assert_eq!(crate::open(&project.to_json()), Ok(project));
    }

    /// C11: a row naming a track or a pattern the song cannot have, a song
    /// of too many rows, or one whose rows overflow the bank, is refused.
    #[test]
    fn pattern_c11_a_v17_song_the_bank_cannot_hold_is_refused() {
        let unknown = v17(r#""arrangement":[{"pattern":1,"bars":2,"lanes":{"9":0}}]"#);
        assert!(crate::open(&unknown).is_err());
        let past = v17(r#""arrangement":[{"pattern":16,"bars":2}]"#);
        assert!(crate::open(&past).is_err());
        let past = v17(r#""arrangement":[{"pattern":1,"bars":2,"lanes":{"5":16}}]"#);
        assert!(crate::open(&past).is_err());
        let fits = v17(r#""arrangement":[{"pattern":15,"bars":2},{"pattern":1,"bars":2}]"#);
        assert_eq!(crate::open(&fits).unwrap().patterns().len(), 16);
        // Every row a new combination: 16 patterns, then one per row.
        let rows = |n: usize| {
            let rows: Vec<_> = (0..n)
                .map(|r| format!(r#"{{"pattern":15,"bars":1,"lanes":{{"5":{}}}}}"#, r % 15))
                .collect();
            v17(&format!(r#""arrangement":[{}]"#, rows.join(",")))
        };
        assert_eq!(crate::open(&rows(15)).unwrap().patterns().len(), 31);
        assert!(crate::open(&rows(SONG_ROWS + 1)).is_err());
        // Two tracks apart in every row: the bank fills at 16 + 48.
        let apart = |n: usize| {
            let rows: Vec<_> = (0..n)
                .map(|r| {
                    let lanes = format!(r#"{{"5":{},"6":{}}}"#, r % 15, r / 15);
                    format!(r#"{{"pattern":15,"bars":1,"lanes":{lanes}}}"#)
                })
                .collect();
            v17(&format!(r#""arrangement":[{}]"#, rows.join(",")))
        };
        let full = MAX_PATTERNS - 16;
        assert_eq!(
            crate::open(&apart(full)).unwrap().patterns().len(),
            MAX_PATTERNS
        );
        assert!(crate::open(&apart(full + 1)).is_err());
    }

    /// The frozen v17 factory that v1 saves fill in is the legacy factory.
    #[test]
    fn the_frozen_factory_is_the_legacy_factory() {
        assert_eq!(crate::open(FACTORY_V17), Ok(Project::legacy_factory()));
    }

    #[test]
    fn unknown_versions_are_refused() {
        assert_eq!(
            crate::open(r#"{"version":14}"#),
            Err(ProjectError::UnknownVersion("14".to_owned()))
        );
        assert!(crate::open(r#"{"tempo":120}"#).is_err());
    }
}
