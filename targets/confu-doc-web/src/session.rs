use std::collections::{BTreeMap, BTreeSet};

use confu_doc::{
    Command, Compiled, EngineOp, EngineState, History, SCENES, Scene, Song, compile, diff, morph,
};
use confu_engine::protocol::Encoder;
use confu_json::Value;

pub(crate) struct Session {
    song: Song,
    history: History,
    patch: Compiled,
    engine: EngineState,
    revision: u32,
    morph: Option<(usize, usize, f64)>,
    morph_targets: BTreeMap<(u32, u32), f64>,
}

pub(crate) struct Response {
    pub(crate) body: Value,
    pub(crate) records: Vec<u8>,
}

impl Session {
    pub(crate) fn new() -> Self {
        let song = Song::factory();
        let patch = compile(&song);
        let engine = EngineState::of(&patch);
        Self {
            song,
            history: History::new(),
            patch,
            engine,
            revision: 0,
            morph: None,
            morph_targets: BTreeMap::new(),
        }
    }

    pub(crate) fn request(&mut self, input: &str) -> Result<Response, String> {
        let value = confu_json::parse(input)?;
        let r = Request(&value);
        match r.string("type")? {
            "open" => {
                let next = confu_doc::migrate(r.field("song")?).map_err(|e| e.to_string())?;
                self.open(next)
            }
            "factory" => self.open(Song::factory()),
            "snapshot" => Ok(Response::json(object([
                ("song", self.song.to_value()),
                ("revision", number(self.revision)),
            ]))),
            "engine" => Ok(self.full_patch(false)),
            "parameters" => self.parameters(r.block_id("block")?),
            "preview" => {
                let command = read_command(&r)?;
                command
                    .apply(&mut self.song.clone())
                    .map_err(|e| e.to_string())?;
                Ok(Response::json(object([("valid", Value::Bool(true))])))
            }
            "apply" => self.apply(read_command(&r)?, r.number("time")?, r.boolean("coalesce")?),
            "undo" => {
                let changed = self
                    .history
                    .undo(&mut self.song)
                    .map_err(|e| e.to_string())?;
                Ok(self.update_document(changed))
            }
            "redo" => {
                let changed = self
                    .history
                    .redo(&mut self.song)
                    .map_err(|e| e.to_string())?;
                Ok(self.update_document(changed))
            }
            "morph" => {
                self.morph = match r.field("position")? {
                    Value::Null => None,
                    _ => Some((
                        r.scene("a")?,
                        r.scene("b")?,
                        r.number("position")?.clamp(0.0, 1.0),
                    )),
                };
                Ok(self.update_live_params(false, None))
            }
            "captureScene" => {
                let index = r.scene("index")?;
                let scene = self.capture_scene();
                self.apply(
                    Command::SetScene {
                        index,
                        scene: Box::new(scene),
                    },
                    0.0,
                    false,
                )
            }
            "stepLights" => {
                let id = r.block_id("track")?;
                let track = self
                    .song
                    .tracks()
                    .iter()
                    .find(|t| t.seq == id)
                    .ok_or_else(|| format!("no track {id}"))?;
                let pattern = r.number("pattern")? as usize;
                let lap = r.number("lap")?.max(0.0) as u64;
                let lights = confu_doc::step_lights(track, pattern, lap, r.boolean("fill")?);
                Ok(Response::json(Value::Array(
                    lights
                        .iter()
                        .map(|l| {
                            Value::Array(vec![Value::from(l.kind.as_str()), Value::Bool(l.plays)])
                        })
                        .collect(),
                )))
            }
            "trackInfo" => {
                let id = r.block_id("track")?;
                let track = self
                    .song
                    .tracks()
                    .iter()
                    .find(|t| t.seq == id)
                    .ok_or_else(|| format!("no track {id}"))?;
                let step = track.default_step();
                Ok(Response::json(object([
                    (
                        "pitchParam",
                        track.pitch_param().map_or(Value::Null, Value::from),
                    ),
                    ("defaultVelocity", Value::Number(step.velocity)),
                    (
                        "defaultNote",
                        step.note
                            .map_or(Value::Null, |n| Value::Number(f64::from(n))),
                    ),
                ])))
            }
            "eqCurve" => {
                let points = (r.number("points")? as usize).clamp(2, 512);
                let value = |key| r.number(key).map(|v| v as f32);
                // Frequencies and width are optional; older callers send gains only.
                let or = |key, default: f32| value(key).unwrap_or(default);
                let flat = confu_modules::mixer::EqSettings::FLAT;
                let settings = confu_modules::mixer::EqSettings {
                    low: value("low")?,
                    mid: value("mid")?,
                    mid_freq: value("freq")?,
                    high: value("high")?,
                    low_freq: or("lowFreq", flat.low_freq),
                    mid_q: or("q", flat.mid_q),
                    high_freq: or("highFreq", flat.high_freq),
                    filter: or("filter", flat.filter),
                };
                const RATE: f32 = 48_000.0;
                let frequencies = (0..points).map(|i| {
                    // 20 Hz to 20 kHz, evenly in octaves.
                    20.0 * 1_000f32.powf(i as f32 / (points - 1) as f32)
                });
                let curve = settings
                    .response_curve(frequencies, RATE)
                    .map(|db| Value::Number(f64::from((db * 100.0).round() / 100.0)));
                Ok(Response::json(Value::Array(curve.collect())))
            }
            "blockCurve" => {
                // A block's frequency response from its current params
                // (Fabulous EQ), 20 Hz to 20 kHz evenly in octaves.
                let points = (r.number("points")? as usize).clamp(2, 512);
                let (module, values) = self.block_values(r.block_id("block")?)?;
                if module != confu_modules::eq::DESCRIPTOR.id {
                    return Err(format!("{module} has no curve"));
                }
                let params: Vec<f32> = values.iter().map(|&v| v as f32).collect();
                const RATE: f32 = 48_000.0;
                let curve = (0..points).map(|i| {
                    let f = 20.0 * 1_000f32.powf(i as f32 / (points - 1) as f32);
                    let db = confu_modules::eq::response_db(&params, f, RATE);
                    Value::Number(f64::from((db * 100.0).round() / 100.0))
                });
                Ok(Response::json(Value::Array(curve.collect())))
            }
            "soundPreview" => self.sound_preview(&r),
            other => Err(format!("unknown document request {other}")),
        }
    }

    fn open(&mut self, song: Song) -> Result<Response, String> {
        self.song = song;
        self.history = History::new();
        self.morph = None;
        self.morph_targets.clear();
        self.revision = self.revision.wrapping_add(1);
        self.patch = compile(&self.song);
        self.engine = EngineState::of(&self.patch);
        Ok(self.full_patch(true))
    }

    fn apply(&mut self, command: Command, time: f64, coalesce: bool) -> Result<Response, String> {
        // These edits never change topology or sequencer data.
        let param = match &command {
            Command::SetParam { block, id, .. } => Some((*block, id.clone())),
            _ => None,
        };
        let scene = matches!(command, Command::SetScene { .. });
        let tempo = matches!(command, Command::SetTempo(_));
        let changed = self
            .history
            .apply(&mut self.song, command, time, coalesce)
            .map_err(|e| e.to_string())?;
        if changed && tempo {
            self.revision = self.revision.wrapping_add(1);
            self.patch.tempo = self.song.tempo();
            let ops = [EngineOp::Tempo(self.patch.tempo)];
            self.engine.apply(&ops);
            let mut response = self.records(true, &ops);
            if let Value::Object(fields) = &mut response.body {
                fields.push(("songTempo".to_owned(), Value::Number(self.patch.tempo)));
            }
            Ok(response)
        } else if changed && (param.is_some() || scene) {
            self.revision = self.revision.wrapping_add(1);
            let address = param.map(|(block, id)| self.refresh_parameter(block, &id));
            Ok(self.update_live_params(true, address))
        } else {
            Ok(self.update_document(changed))
        }
    }

    fn refresh_parameter(&mut self, block: u32, id: &str) -> (u32, u32) {
        let d = self
            .song
            .block_descriptor(block)
            .expect("validated parameter block");
        let index = d.param_index(id).expect("validated parameter");
        let parameter = &d.params[index];
        let value = self.song.param(block, id).or_else(|| {
            let default = self.song.parameter_default(block, parameter);
            (default != f64::from(parameter.default)).then_some(default)
        });
        let slot = self.patch.slots[&block];
        let module = self
            .patch
            .modules
            .iter_mut()
            .find(|module| module.slot == slot)
            .expect("compiled block");
        if let Some(value) = value {
            module.params.insert(id.to_owned(), value);
        } else {
            module.params.remove(id);
        }
        (slot, index as u32)
    }

    fn update_document(&mut self, changed: bool) -> Response {
        if !changed {
            return self.update(false, "none", Vec::new());
        }
        self.revision = self.revision.wrapping_add(1);
        let patch = compile(&self.song);
        let previous = core::mem::replace(&mut self.patch, patch);
        let mut engine = EngineState::of(&self.patch);
        let morph = self.morph_ops();
        engine.apply(&morph);
        self.morph_targets = param_map(&morph);
        if !previous.same_graph(&self.patch) {
            // A live edit: blocks that survive keep running, with their
            // sound, and the transport keeps playing.
            let carry = previous.carry(&self.patch);
            let delta = diff(&self.engine.carried(&self.patch, &carry), &engine);
            self.engine = engine;
            return self.live_patch(&carry, &delta);
        }
        let delta = diff(&self.engine, &engine);
        self.engine = engine;
        self.records(true, &delta)
    }

    fn update_live_params(&mut self, changed: bool, address: Option<(u32, u32)>) -> Response {
        let next = param_map(&self.morph_ops());
        let targets: BTreeSet<_> = self
            .morph_targets
            .keys()
            .chain(next.keys())
            .copied()
            .chain(address)
            .collect();
        let delta: Vec<_> = targets
            .into_iter()
            .filter_map(|(slot, index)| {
                let value = next
                    .get(&(slot, index))
                    .copied()
                    .unwrap_or_else(|| self.patch_parameter(slot, index));
                (self.engine.parameter(slot, index) != Some(value)).then_some(EngineOp::Param {
                    slot,
                    index,
                    value,
                })
            })
            .collect();
        self.morph_targets = next;
        self.engine.apply(&delta);
        self.records(changed, &delta)
    }

    fn patch_parameter(&self, slot: u32, index: u32) -> f64 {
        let module = self
            .patch
            .modules
            .iter()
            .find(|module| module.slot == slot)
            .expect("compiled slot");
        let descriptor = module.descriptor();
        let param = &descriptor.params[index as usize];
        module
            .params
            .get(param.id)
            .copied()
            .unwrap_or(f64::from(param.default))
    }

    fn records(&self, changed: bool, ops: &[EngineOp]) -> Response {
        if ops.is_empty() {
            self.update(changed, "none", Vec::new())
        } else {
            self.update(changed, "records", encode(ops))
        }
    }

    fn morph_ops(&self) -> Vec<EngineOp> {
        self.morph
            .map_or_else(Vec::new, |(a, b, x)| morph(&self.song, a, b, x))
    }

    fn parameters(&self, block: u32) -> Result<Response, String> {
        let (_, values) = self.block_values(block)?;
        let d = self
            .song
            .block_descriptor(block)
            .expect("checked by block_values");
        let params = d
            .params
            .iter()
            .zip(values)
            .map(|(p, value)| {
                object([
                    ("id", Value::from(p.id)),
                    (
                        "default",
                        Value::Number(self.song.parameter_default(block, p)),
                    ),
                    ("value", Value::Number(value)),
                ])
            })
            .collect();
        Ok(Response::json(Value::Array(params)))
    }

    /// A block's module id and compiled param values in descriptor order.
    fn block_values(&self, block: u32) -> Result<(&'static str, Vec<f64>), String> {
        let d = self
            .song
            .block_descriptor(block)
            .ok_or_else(|| format!("no block {block}"))?;
        let slot = *self
            .patch
            .slots
            .get(&block)
            .ok_or_else(|| format!("block {block} is not compiled"))?;
        let compiled = self
            .patch
            .modules
            .iter()
            .find(|module| module.slot == slot)
            .expect("compiled block");
        let values = d
            .params
            .iter()
            .map(|p| {
                let value = compiled.params.get(p.id).copied();
                value.unwrap_or_else(|| self.song.parameter_default(block, p))
            })
            .collect();
        Ok((d.id, values))
    }

    /// Curves for the screen's sound graphics, computed by the modules'
    /// own DSP from the block's current params. `filter` (synth, acid, mono, poly): dB from
    /// 20 Hz to 20 kHz at rest and at the filter envelope's peak. `amp`
    /// (synth, acid, mono, poly): the envelope of a note held for half a second. `voice`
    /// (drums): the peak level of the `voice` note over time.
    fn sound_preview(&self, r: &Request) -> Result<Response, String> {
        const RATE: f32 = 48_000.0;
        let (module, values) = self.block_values(r.block_id("block")?)?;
        let params: Vec<f32> = values.iter().map(|v| *v as f32).collect();
        let points = (r.number("points")? as usize).clamp(2, 512);
        let round = |v: f32| Value::Number(f64::from((v * 1_000.0).round() / 1_000.0));
        let array = |values: &[f32]| Value::Array(values.iter().map(|v| round(*v)).collect());
        let frequency = |i| 20.0 * 1_000f32.powf(i as f32 / (points - 1) as f32);
        let curve = |env: f32| -> Vec<f32> {
            let response = match module {
                "confu.acid" => confu_modules::acid::filter_response_db,
                "confu.mono" => confu_modules::mono::filter_response_db,
                "confu.poly" => confu_modules::poly::filter_response_db,
                _ => confu_modules::synth::filter_response_db,
            };
            (0..points)
                .map(|i| response(&params, env, frequency(i), RATE))
                .collect()
        };
        let mut levels = vec![0.0; points];
        let body = match (r.string("kind")?, module) {
            ("filter", "confu.acid") => {
                let cutoff = confu_modules::acid::accent_peak_cutoff(&params, RATE);
                let accent: Vec<_> = (0..points)
                    .map(|i| {
                        confu_modules::acid::response_at_cutoff(&params, cutoff, frequency(i), RATE)
                    })
                    .collect();
                object([
                    ("rest", array(&curve(0.0))),
                    ("peak", array(&curve(1.0))),
                    ("accent", array(&accent)),
                ])
            }
            ("filter", "confu.synth" | "confu.mono" | "confu.poly") => {
                object([("rest", array(&curve(0.0))), ("peak", array(&curve(1.0)))])
            }
            ("amp", "confu.synth" | "confu.acid" | "confu.mono" | "confu.poly") => {
                let seconds = 1.5;
                let curve = match module {
                    "confu.acid" => confu_modules::acid::amp_curve,
                    "confu.mono" => confu_modules::mono::amp_curve,
                    "confu.poly" => confu_modules::poly::amp_curve,
                    _ => confu_modules::synth::amp_curve,
                };
                curve(&params, 500.0, seconds, &mut levels);
                object([("seconds", round(seconds)), ("levels", array(&levels))])
            }
            ("chorus", "confu.poly") => {
                let mut right = vec![0.0; points];
                let hz = confu_modules::poly::chorus_delays(&params, &mut levels, &mut right);
                object([
                    ("hz", Value::Number(hz)),
                    ("left", array(&levels)),
                    ("right", array(&right)),
                ])
            }
            ("voice", "confu.drums") => {
                let voice = r.number("voice")? as i32;
                let seconds = confu_modules::drums::voice_seconds(&params, voice);
                confu_modules::drums::voice_curve(&params, voice, seconds, &mut levels);
                object([("seconds", round(seconds)), ("levels", array(&levels))])
            }
            (kind, module) => return Err(format!("no {kind} preview for {module}")),
        };
        Ok(Response::json(body))
    }

    fn capture_scene(&self) -> Scene {
        let mut scene = Scene::default();
        for block in self.song.topology().blocks() {
            let descriptor = self
                .song
                .block_descriptor(block.id)
                .expect("registered block");
            for (index, param) in descriptor.params.iter().enumerate() {
                // Mutes and solos are performance state; a channel's output
                // follows its group, never a scene.
                if param.id.ends_with("_mute")
                    || param.id.ends_with("_solo")
                    || param.id.ends_with("_bus")
                    || (block.module == "confu.group" && param.id == "mute")
                    || (block.module == "confu.punch" && matches!(param.id, "repeat" | "tape"))
                {
                    continue;
                }
                let slot = self.patch.slots[&block.id];
                let value = self
                    .engine
                    .parameter(slot, index as u32)
                    .expect("compiled parameter");
                scene
                    .params
                    .entry(block.id)
                    .or_default()
                    .insert(param.id.to_owned(), value);
            }
        }
        scene
    }

    fn update(&self, changed: bool, kind: &str, records: Vec<u8>) -> Response {
        Response {
            body: object([
                ("revision", number(self.revision)),
                ("changed", Value::Bool(changed)),
                ("canUndo", Value::Bool(self.history.can_undo())),
                ("canRedo", Value::Bool(self.history.can_redo())),
                ("kind", Value::from(kind)),
            ]),
            records,
        }
    }

    /// A fresh load: the engine rebuilds every module and stops.
    fn full_patch(&self, changed: bool) -> Response {
        self.patch_response(changed, self.patch.to_value(), encode(&self.morph_ops()))
    }

    /// A live graph edit: `carry` modules keep running, then `delta` brings
    /// them to the new song. The engine keeps playing.
    fn live_patch(&self, carry: &[(u32, u32)], delta: &[EngineOp]) -> Response {
        self.patch_response(true, self.patch.to_live_value(carry), encode(delta))
    }

    fn patch_response(&self, changed: bool, patch: Value, records: Vec<u8>) -> Response {
        let mut response = self.update(changed, "patch", records);
        if let Value::Object(fields) = &mut response.body {
            fields.push(("patch".to_owned(), patch));
            fields.push((
                "slots".to_owned(),
                Value::Object(
                    self.patch
                        .slots
                        .iter()
                        .map(|(id, &slot)| (id.to_string(), number(slot)))
                        .collect(),
                ),
            ));
            fields.push((
                "sequencers".to_owned(),
                Value::Array(
                    self.song
                        .tracks()
                        .iter()
                        .map(|track| number(track.seq))
                        .collect(),
                ),
            ));
        }
        response
    }
}

impl Response {
    fn json(body: Value) -> Self {
        Self {
            body,
            records: Vec::new(),
        }
    }
}

fn object<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

fn number(n: u32) -> Value {
    Value::Number(f64::from(n))
}

fn read_command(r: &Request<'_>) -> Result<Command, String> {
    Command::from_value(r.field("command")?).map_err(|e| e.to_string())
}

fn param_map(ops: &[EngineOp]) -> BTreeMap<(u32, u32), f64> {
    ops.iter()
        .filter_map(|op| match *op {
            EngineOp::Param { slot, index, value } => Some(((slot, index), value)),
            _ => None,
        })
        .collect()
}

fn encode(ops: &[EngineOp]) -> Vec<u8> {
    let mut buffer = Encoder::default();
    for op in ops {
        match op {
            EngineOp::Param { slot, index, value } => {
                buffer.set_param(*slot as u16, *index as u16, *value as f32);
            }
            EngineOp::Tempo(tempo) => {
                buffer.tempo(*tempo);
            }
            EngineOp::Bypass { slot, mode } => {
                buffer.bypass(*slot as u16, *mode);
            }
            EngineOp::Data {
                slot,
                offset,
                values,
            } => {
                let values: Vec<_> = values.iter().map(|&v| v as f32).collect();
                buffer.write_data(*slot as u16, *offset, &values);
            }
        }
    }
    buffer.bytes
}

struct Request<'a>(&'a Value);

impl<'a> Request<'a> {
    fn field(&self, key: &str) -> Result<&'a Value, String> {
        self.0
            .get(key)
            .ok_or_else(|| format!("missing request field {key}"))
    }

    fn string(&self, key: &str) -> Result<&'a str, String> {
        self.field(key)?
            .as_str()
            .ok_or_else(|| format!("{key} must be a string"))
    }

    fn number(&self, key: &str) -> Result<f64, String> {
        self.field(key)?
            .as_f64()
            .filter(|n| n.is_finite())
            .ok_or_else(|| format!("{key} must be a finite number"))
    }

    fn boolean(&self, key: &str) -> Result<bool, String> {
        match self.field(key)? {
            Value::Bool(value) => Ok(*value),
            _ => Err(format!("{key} must be a boolean")),
        }
    }

    fn block_id(&self, key: &str) -> Result<u32, String> {
        let n = self.number(key)?;
        if n.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&n) {
            Ok(n as u32)
        } else {
            Err(format!("{key} must be a block ID"))
        }
    }

    fn scene(&self, key: &str) -> Result<usize, String> {
        let n = self.number(key)?;
        if n.fract() == 0.0 && n >= 0.0 && n < SCENES as f64 {
            Ok(n as usize)
        } else {
            Err(format!("{key} must be a scene index"))
        }
    }
}
