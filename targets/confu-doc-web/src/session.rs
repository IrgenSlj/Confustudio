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
        // Knob drags and scene edits never change topology or sequencer data.
        let param = match &command {
            Command::SetParam { block, id, .. } => Some((*block, id.clone())),
            _ => None,
        };
        let scene = matches!(command, Command::SetScene { .. });
        let changed = self
            .history
            .apply(&mut self.song, command, time, coalesce)
            .map_err(|e| e.to_string())?;
        if changed && (param.is_some() || scene) {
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
        let d = self
            .song
            .block_descriptor(block)
            .ok_or_else(|| format!("no block {block}"))?;
        let slot = self.patch.slots[&block];
        let compiled = self
            .patch
            .modules
            .iter()
            .find(|module| module.slot == slot)
            .expect("compiled block");
        let params = d
            .params
            .iter()
            .map(|p| {
                let default = self.song.parameter_default(block, p);
                let value = compiled.params.get(p.id).copied().unwrap_or(default);
                object([
                    ("id", Value::from(p.id)),
                    ("default", Value::Number(default)),
                    ("value", Value::Number(value)),
                ])
            })
            .collect();
        Ok(Response::json(Value::Array(params)))
    }

    fn capture_scene(&self) -> Scene {
        let mut scene = Scene::default();
        for block in self.song.topology().blocks() {
            let descriptor = self
                .song
                .block_descriptor(block.id)
                .expect("registered block");
            for (index, param) in descriptor.params.iter().enumerate() {
                if param.id.ends_with("_mute")
                    || param.id.ends_with("_solo")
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
        let mut patch = self.patch.to_value();
        if let Value::Object(fields) = &mut patch {
            let pairs = carry
                .iter()
                .map(|&(old, new)| Value::Array(vec![number(old), number(new)]))
                .collect();
            fields.push(("carry".to_owned(), Value::Array(pairs)));
        }
        self.patch_response(true, patch, encode(delta))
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
