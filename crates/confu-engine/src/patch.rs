//! `EnginePatch`: the complete description of what the engine runs.
//!
//! The document core (M4) compiles a document into this; `confu render`
//! reads it from JSON. Format:
//!
//! ```json
//! {
//!   "tempo": 120,
//!   "modules": [
//!     { "slot": 0, "type": "confu.seq", "params": { "length": 16 },
//!       "data": [[0, 0.0, 1.0, 1.0, 0.0, 0.5]] },
//!     { "slot": 1, "type": "confu.drums" }
//!   ],
//!   "cables": [
//!     { "from": [0, "events"], "to": [1, "events"] },
//!     { "from": [1, "out"], "to": [2, "ch1"] }
//!   ],
//!   "output": [3, "l", "r"]
//! }
//! ```
//!
//! - Missing params take their descriptor defaults; values are clamped.
//! - `data` is a list of writes, each `[offset, values...]`, passed to the
//!   module's `write_data` (for `confu.seq`, offset is a step index).
//! - The port name `events` connects event streams (sequencer → instrument);
//!   `notes`, at both ends, has the second slot hear the notes the host plays
//!   into the first; every other port name must exist on the module's
//!   descriptor.
//! - Optional `modulation` on a module: `[{ "param": "cutoff", "seq": slot,
//!   "lanes": [{ "pattern": 0..255, "points": [[step, normalized, tension],
//!   ...] }, ...], "sources": [{ "from": [slot, port], "amount": -1..1 }] }]`
//!   (see [`crate::modulation`]; a lane's tension may also be 2, hold, or 3,
//!   let go). A lane with `"shared": true` follows the pattern a section gives
//!   every track, and one with `"section": row` in place of `pattern` that
//!   row, in sixteenths. Lanes need `seq`, a slot that sends this
//!   one events, or a `seq` each, any sequencer. It always comes from the new
//!   patch, carried or not.
//! - `output` names a slot and one or two output ports (one is copied to both
//!   channels). Optional `cue` and `record` use the same syntax. A missing
//!   cue is silent and a missing record route follows program.
//! - Optional `input` names, in the same way, the slot and one or two input
//!   ports that hear what the host's own input brings, beside their cables;
//!   one port hears its left side.
//! - Optional `carry`, `[[old slot, new slot], ...]`, makes loading a live
//!   edit of the running graph: those modules keep their state and the
//!   transport keeps playing (`Engine::replace`). Carried modules keep their
//!   own params and data, so their entries may be just `{slot, type}`.
//!   Without `carry`, loading starts fresh and stops the transport.
//! - Optional `bypass` on an effect: `"cut"`, `"trails"` or `"held"` (see
//!   [`crate::bypass`]). The slot stays wired; the engine crossfades.
//! - Optional `fine` on an instrument: cents its notes are tuned by (see
//!   [`crate::fine`]).
//! - Optional `midi`, `[{ "track": id, "slot": n, "channel": 1..16, "pitch":
//!   octaves, "up": octaves }, ...]`: the tracks MIDI in plays, in track order (see
//!   [`crate::receive`]). `track` is the host's name for the track, unique;
//!   `channel`, `pitch` (every key plays it) and `up` (how far above its
//!   own pitch a key plays) are optional.

use confu_sdk::{
    FINE, MAX_RUNS, Meter, ModuleDescriptor, ModuleFactory, ModuleKind, Over, PortKind, Signature,
};

use crate::BypassMode;
use crate::bypass::Bypass;
use crate::json::{self, Value};
use crate::modulation::{Lane, MAX_LANES, MAX_POINTS, MAX_SOURCES, Modulation, Point, Source};
use crate::receive::Route;

mod prepared;

/// Highest slot count a patch may use.
pub const MAX_SLOTS: usize = 256;

/// Port name that carries events instead of audio.
pub const EVENTS_PORT: &str = "events";
/// The port name, at both ends, of a cable for the notes the host plays.
pub const NOTES_PORT: &str = "notes";

/// One module instance.
#[derive(Clone, Debug)]
pub struct PatchModule {
    /// Slot index; cables refer to it.
    pub slot: usize,
    /// Module type.
    pub descriptor: &'static ModuleDescriptor,
    /// Every param value, in descriptor order.
    pub params: Vec<f32>,
    /// Data writes: `(offset, values)`.
    pub data: Vec<(usize, Vec<f32>)>,
    /// What modulates this module's params, at most one entry per param.
    pub modulation: Vec<Modulation>,
    /// Footswitch of an insert (`"bypass": "cut" | "trails" | "held"`; absent: on).
    /// It always comes from the new patch, carried or not.
    pub bypass: BypassMode,
    /// Fine tuning of an instrument in cents (`"fine": -12`; absent: 0),
    /// from the new patch too.
    pub fine: f32,
}

/// A connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cable {
    /// Output port `from.1` of slot `from.0` feeds input port `to.1` of slot
    /// `to.0`. Several cables into one input are summed.
    Audio {
        /// `(slot, output port)`.
        from: (usize, usize),
        /// `(slot, input port)`.
        to: (usize, usize),
    },
    /// Events emitted by `from` are delivered to `to`.
    Events {
        /// Emitting slot.
        from: usize,
        /// Receiving slot.
        to: usize,
    },
    /// Notes the host plays into `of` (pads, MIDI in, note repeat) are heard
    /// by `to` as well, in the same block: a modulator that restarts on an
    /// instrument's notes, beside its sequencer's events.
    Notes {
        /// The slot played.
        of: usize,
        /// The slot that listens.
        to: usize,
    },
    /// A param of `to` takes `from` as a source of its modulation, or as the
    /// sequencer that places a lane. Drawn from the modules' modulation, so
    /// each runs before what it moves.
    Control {
        /// The modulator or sequencer.
        from: usize,
        /// What it moves.
        to: usize,
    },
}

impl Cable {
    /// The slot that has to run first, then the one that needs it.
    pub(crate) fn order(self) -> (usize, usize) {
        match self {
            Self::Audio { from, to } => (from.0, to.0),
            Self::Events { from, to } | Self::Control { from, to } => (from, to),
            // The notes wait in `of` until it runs.
            Self::Notes { of, to } => (to, of),
        }
    }
}

/// Which outputs become the engine's stereo output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PatchOutput {
    /// Slot.
    pub slot: usize,
    /// Output port for the left channel.
    pub left: usize,
    /// Output port for the right channel.
    pub right: usize,
}

/// Which inputs hear the host's stereo input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PatchInput {
    /// Slot.
    pub slot: usize,
    /// Input port for the left channel.
    pub left: usize,
    /// Input port for the right channel.
    pub right: usize,
}

/// A complete patch.
#[derive(Clone, Debug)]
pub struct Patch {
    /// Beats per minute.
    pub tempo: f64,
    /// The signatures it plays through.
    pub meter: Meter,
    /// Modules, in any order.
    pub modules: Vec<PatchModule>,
    /// Connections.
    pub cables: Vec<Cable>,
    /// Program output, or silence if absent.
    pub output: Option<PatchOutput>,
    /// Independent headphones source, or silence if absent.
    pub cue: Option<PatchOutput>,
    /// Capture source. If absent, capture follows stereo program.
    pub record: Option<PatchOutput>,
    /// Who hears the host's input, if anyone.
    pub input: Option<PatchInput>,
    /// Live edit: `(old slot, new slot)` of modules that keep running.
    /// `None` loads fresh and stops the transport.
    pub carry: Option<Vec<(usize, usize)>>,
    /// The tracks MIDI in plays, in track order.
    pub midi: Vec<Route>,
}

/// The param of `module` a route's `wheel` moves, and by how much.
fn wheel(wheel: &Value, module: &PatchModule) -> Result<(usize, f32), String> {
    let id = (wheel.get("param").and_then(Value::as_str)).ok_or("`wheel` must name a param")?;
    let param = (module.descriptor.param_index(id))
        .ok_or_else(|| format!("{} has no param `{id}`", module.descriptor.id))?;
    let amount = (wheel.get("amount").and_then(Value::as_f64))
        .filter(|a| (-1.0..=1.0).contains(a))
        .ok_or("`wheel` amount must be in -1..=1")?;
    Ok((param, amount as f32))
}

/// A validated runtime graph with routing order computed by its producer.
pub struct PreparedPatch {
    pub(crate) patch: Patch,
    pub(crate) order: Vec<usize>,
}

/// Tempo range the transport accepts.
pub const TEMPO_RANGE: (f64, f64) = (20.0, 400.0);

impl Patch {
    /// Parses and validates a patch against the modules `factory` makes.
    pub fn from_json(text: &str, factory: &dyn ModuleFactory) -> Result<Self, String> {
        let root = json::parse(text)?;
        let tempo = match root.get("tempo") {
            None => 120.0,
            Some(v) => v.as_f64().ok_or("tempo must be a number")?,
        };
        if !(TEMPO_RANGE.0..=TEMPO_RANGE.1).contains(&tempo) {
            return Err(format!("tempo {tempo} outside {TEMPO_RANGE:?}"));
        }
        let meter = root
            .get("meter")
            .map_or(Ok(Meter::default()), parse_meter)?;

        let module_values = root
            .get("modules")
            .and_then(Value::as_array)
            .ok_or("`modules` must be an array")?;
        // A source names a port of a module that may come later.
        let output = |slot: usize, port: &str| {
            let at = |m: &&Value| slot_number(m.get("slot")) == Ok(slot);
            let module = module_values.iter().find(at).and_then(|m| m.get("type"));
            let descriptor = module
                .and_then(Value::as_str)
                .and_then(|kind| factory.descriptor(kind))
                .ok_or_else(|| format!("no module in slot {slot}"))?;
            output_port(descriptor, port)
        };
        let mut modules = Vec::with_capacity(module_values.len().min(MAX_SLOTS));
        let mut indices = [None; MAX_SLOTS];
        for m in module_values {
            let slot = slot_number(m.get("slot"))?;
            if indices[slot].is_some() {
                return Err(format!("slot {slot} used twice"));
            }
            indices[slot] = Some(modules.len());
            modules.push(parse_module(m, slot, factory, &output)?);
        }
        let find = |slot: usize| {
            indices[slot]
                .map(|index| &modules[index])
                .ok_or_else(|| format!("no module in slot {slot}"))
        };

        let mut cables = Vec::new();
        for c in root
            .get("cables")
            .map(|v| v.as_array().ok_or("`cables` must be an array"))
            .transpose()?
            .unwrap_or(&[])
        {
            let (from_slot, from_port) = endpoint(c.get("from"))?;
            let (to_slot, to_port) = endpoint(c.get("to"))?;
            let (src, dst) = (find(from_slot)?, find(to_slot)?);
            let cable = if from_port == EVENTS_PORT || to_port == EVENTS_PORT {
                if from_port != to_port {
                    return Err(format!(
                        "cable {from_slot}.{from_port} → {to_slot}.{to_port} mixes events and audio"
                    ));
                }
                Cable::Events {
                    from: from_slot,
                    to: to_slot,
                }
            } else if from_port == NOTES_PORT && to_port == NOTES_PORT {
                Cable::Notes {
                    of: from_slot,
                    to: to_slot,
                }
            } else {
                Cable::Audio {
                    from: (from_slot, output_port(src.descriptor, from_port)?),
                    to: (to_slot, input_port(dst.descriptor, to_port)?),
                }
            };
            cables.push(cable);
        }

        let stereo = |bus: &str, of: Port| -> Result<Option<[usize; 3]>, String> {
            let Some(v) = root.get(bus).filter(|v| !matches!(v, Value::Null)) else {
                return Ok(None);
            };
            let parts = v
                .as_array()
                .filter(|parts| (2..=3).contains(&parts.len()))
                .ok_or_else(|| format!("`{bus}` must be [slot, port, port?]"))?;
            let slot = slot_number(parts.first())?;
            let module = find(slot)?;
            let port = |i: usize| {
                let name = parts[i]
                    .as_str()
                    .ok_or_else(|| format!("`{bus}` ports must be strings"))?;
                of(module.descriptor, name)
            };
            let left = port(1)?;
            let right = if parts.len() == 3 { port(2)? } else { left };
            Ok(Some([slot, left, right]))
        };
        let out = |bus| {
            let ports = stereo(bus, output_port)?;
            Ok::<_, String>(ports.map(|[slot, left, right]| PatchOutput { slot, left, right }))
        };
        let (output, cue, record) = (out("output")?, out("cue")?, out("record")?);
        let input = stereo("input", input_port)?;
        let input = input.map(|[slot, left, right]| PatchInput { slot, left, right });

        let carry = match root.get("carry") {
            None | Some(Value::Null) => None,
            Some(v) => {
                let pairs = v.as_array().ok_or("`carry` must be an array")?;
                let mut carry = Vec::with_capacity(pairs.len().min(MAX_SLOTS));
                let mut old_slots = [false; MAX_SLOTS];
                let mut new_slots = [false; MAX_SLOTS];
                for pair in pairs {
                    let parts = pair
                        .as_array()
                        .filter(|p| p.len() == 2)
                        .ok_or("`carry` entries must be [old slot, new slot]")?;
                    let (old, new) = (slot_number(parts.first())?, slot_number(parts.get(1))?);
                    find(new)?;
                    if old_slots[old] || new_slots[new] {
                        return Err(format!("`carry` repeats slot {old} or {new}"));
                    }
                    old_slots[old] = true;
                    new_slots[new] = true;
                    carry.push((old, new));
                }
                Some(carry)
            }
        };

        let mut midi = Vec::new();
        for r in root
            .get("midi")
            .map(|v| v.as_array().ok_or("`midi` must be an array"))
            .transpose()?
            .unwrap_or(&[])
        {
            if midi.len() == MAX_SLOTS {
                return Err(format!("`midi` has more than {MAX_SLOTS} routes"));
            }
            let track =
                r.get("track")
                    .and_then(Value::as_f64)
                    .filter(|n| n.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(n))
                    .ok_or("`midi` track must be an integer in 0..2^32")? as u32;
            if midi.iter().any(|m: &Route| m.track == track) {
                return Err(format!("`midi` repeats track {track}"));
            }
            let slot = slot_number(r.get("slot"))?;
            let module = find(slot)?;
            let channel = match r.get("channel") {
                None | Some(Value::Null) => None,
                Some(v) => Some(
                    v.as_f64()
                        .filter(|n| n.fract() == 0.0 && (1.0..=16.0).contains(n))
                        .ok_or("`midi` channel must be an integer in 1..=16")?
                        as u8
                        - 1,
                ),
            };
            let octaves = |key: &str| match r.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(v) => (v.as_f64().filter(|n| n.is_finite()))
                    .map(|n| Some(n as f32))
                    .ok_or_else(|| format!("`midi` {key} must be a number")),
            };
            let (pitch, up) = (octaves("pitch")?, octaves("up")?.unwrap_or(0.0));
            let wheel = match r.get("wheel") {
                None | Some(Value::Null) => None,
                Some(w) => Some(wheel(w, module)?),
            };
            midi.push(Route {
                track,
                slot,
                channel,
                pitch,
                up,
                wheel,
            });
        }
        check_sequencers(&modules, &cables)?;
        cables.extend(control_cables(&modules));
        check_control(&modules, &cables)?;

        Ok(Self {
            tempo,
            meter,
            modules,
            cables,
            output,
            cue,
            record,
            input,
            carry,
            midi,
        })
    }
}

/// The meter of `[bars, beats, unit]` runs.
fn parse_meter(v: &Value) -> Result<Meter, String> {
    const WHAT: &str = "`meter` must be [bars, beats, unit] runs";
    let runs = v.as_array().ok_or(WHAT)?;
    if runs.len() > MAX_RUNS {
        return Err(format!("more than {MAX_RUNS} meter runs"));
    }
    let run = |run: &Value| {
        let n: Vec<f64> = run.as_array()?.iter().map_while(Value::as_f64).collect();
        let [bars, beats, unit] = n[..] else {
            return None;
        };
        meter_run(whole(bars)?, whole(beats)?, whole(unit)?)
    };
    let runs: Option<Vec<_>> = runs.iter().map(run).collect();
    Ok(Meter::new(runs.ok_or(WHAT)?))
}

fn whole(n: f64) -> Option<usize> {
    (n.fract() == 0.0 && (0.0..=f64::from(u16::MAX)).contains(&n)).then_some(n as usize)
}

/// A run of `bars` in `beats`/`unit`, when it is one.
fn meter_run(bars: usize, beats: usize, unit: usize) -> Option<(u32, Signature)> {
    let bars = u16::try_from(bars).ok().filter(|&n| n > 0)?;
    let signature = Signature::new(beats.try_into().ok()?, unit.try_into().ok()?)?;
    Some((bars.into(), signature))
}

pub(crate) fn slot_number(v: Option<&Value>) -> Result<usize, String> {
    let n = v.and_then(Value::as_f64).ok_or("slot must be a number")?;
    if n.fract() != 0.0 || n < 0.0 || n >= MAX_SLOTS as f64 {
        return Err(format!("slot {n} must be an integer in 0..{MAX_SLOTS}"));
    }
    Ok(n as usize)
}

fn endpoint(v: Option<&Value>) -> Result<(usize, &str), String> {
    let parts = v
        .and_then(Value::as_array)
        .filter(|p| p.len() == 2)
        .ok_or("cable ends must be [slot, port]")?;
    let port = parts[1].as_str().ok_or("cable port must be a string")?;
    Ok((slot_number(parts.first())?, port))
}

/// Finds a port of a module by its name.
type Port = fn(&ModuleDescriptor, &str) -> Result<usize, String>;

fn output_port(d: &ModuleDescriptor, name: &str) -> Result<usize, String> {
    d.outputs
        .iter()
        .position(|p| p.id == name)
        .ok_or_else(|| format!("{} has no output `{name}`", d.id))
}

fn input_port(d: &ModuleDescriptor, name: &str) -> Result<usize, String> {
    d.inputs
        .iter()
        .position(|p| p.id == name)
        .ok_or_else(|| format!("{} has no input `{name}`", d.id))
}

fn parse_module(
    m: &Value,
    slot: usize,
    factory: &dyn ModuleFactory,
    output: &dyn Fn(usize, &str) -> Result<usize, String>,
) -> Result<PatchModule, String> {
    let kind = m
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("slot {slot}: `type` must be a string"))?;
    let descriptor = factory
        .descriptor(kind)
        .ok_or_else(|| format!("slot {slot}: unknown module type `{kind}`"))?;

    let mut params: Vec<f32> = descriptor.params.iter().map(|p| p.default).collect();
    if let Some(given) = m.get("params") {
        for (id, value) in given
            .as_object()
            .ok_or_else(|| format!("slot {slot}: `params` must be an object"))?
        {
            let index = descriptor
                .param_index(id)
                .ok_or_else(|| format!("slot {slot}: {kind} has no param `{id}`"))?;
            let value = value
                .as_f64()
                .ok_or_else(|| format!("slot {slot}: param `{id}` must be a number"))?;
            params[index] = descriptor.params[index].clamp(value as f32);
        }
    }

    let mut data = Vec::new();
    if let Some(writes) = m.get("data") {
        for w in writes
            .as_array()
            .ok_or_else(|| format!("slot {slot}: `data` must be an array of writes"))?
        {
            let numbers: Option<Vec<f64>> = w
                .as_array()
                .map(|a| a.iter().map(Value::as_f64).collect())
                .and_then(|v: Option<Vec<f64>>| v);
            match numbers.as_deref() {
                Some([offset, values @ ..]) if *offset >= 0.0 && offset.fract() == 0.0 => {
                    data.push((*offset as usize, values.iter().map(|&v| v as f32).collect()));
                }
                _ => {
                    return Err(format!(
                        "slot {slot}: each data write must be [offset, values...]"
                    ));
                }
            }
        }
    }

    let mut modulation: Vec<Modulation> = Vec::new();
    if let Some(entries) = m.get("modulation") {
        let entries = entries
            .as_array()
            .ok_or_else(|| format!("slot {slot}: `modulation` must be an array"))?;
        for entry in entries {
            let spec = parse_modulation(entry, descriptor, output)
                .map_err(|e| format!("slot {slot}: modulation: {e}"))?;
            if modulation.iter().any(|other| other.param == spec.param) {
                return Err(format!("slot {slot}: a param is modulated twice"));
            }
            spec.check(descriptor)
                .map_err(|e| format!("slot {slot}: {e}"))?;
            modulation.push(spec);
        }
    }

    let bypass = match m.get("bypass") {
        None | Some(Value::Null) => BypassMode::Active,
        Some(v) => {
            let held = v.as_str() == Some("held");
            // The final limiter has no footswitch, but it can be held back.
            if descriptor.kind != confu_sdk::ModuleKind::Effect && !held {
                return Err(format!("slot {slot}: only effects can be bypassed"));
            }
            if held && !Bypass::fits(descriptor) {
                return Err(format!(
                    "slot {slot}: nothing passes through it to hold back"
                ));
            }
            match v.as_str() {
                Some("cut") => BypassMode::Cut,
                Some("trails") => BypassMode::Trails,
                Some("held") => BypassMode::Held,
                _ => {
                    return Err(format!(
                        "slot {slot}: `bypass` must be \"cut\", \"trails\" or \"held\""
                    ));
                }
            }
        }
    };

    let fine = match m.get("fine") {
        None | Some(Value::Null) => 0.0,
        Some(v) => (v.as_f64())
            .map(|cents| cents as f32)
            .filter(|&cents| tunes(descriptor, cents))
            .ok_or_else(|| {
                format!("slot {slot}: `fine` tunes an instrument up to {FINE} cents either way")
            })?,
    };

    Ok(PatchModule {
        slot,
        descriptor,
        params,
        data,
        modulation,
        bypass,
        fine,
    })
}

/// Whether a module like `descriptor` can be tuned by `cents`.
fn tunes(descriptor: &ModuleDescriptor, cents: f32) -> bool {
    (-FINE..=FINE).contains(&cents)
        && (cents == 0.0 || descriptor.kind == confu_sdk::ModuleKind::Instrument)
}

/// Each modulation names as its sequencer a slot that sends it events, so
/// the sequencer renders first and knows the block's steps; a lane's own is
/// any sequencer, and [`control_cables`] has it render first.
fn check_sequencers(modules: &[PatchModule], cables: &[Cable]) -> Result<(), String> {
    let sequencer = |slot: usize| {
        let m = modules.iter().find(|m| m.slot == slot);
        m.is_some_and(|m| m.descriptor.kind == ModuleKind::Sequencer)
    };
    for m in modules {
        for spec in &m.modulation {
            let mut named = spec.lanes.iter().filter_map(|lane| lane.seq);
            if let Some(seq) = named.find(|&seq| seq == m.slot || !sequencer(seq)) {
                return Err(format!(
                    "slot {}: a lane follows slot {seq}, which is no other sequencer",
                    m.slot
                ));
            }
            let Some(seq) = spec.seq else { continue };
            let events = Cable::Events {
                from: seq,
                to: m.slot,
            };
            if seq == m.slot || !cables.contains(&events) {
                return Err(format!(
                    "slot {}: modulation's sequencer {seq} sends it no events",
                    m.slot
                ));
            }
        }
    }
    Ok(())
}

/// One cable for each pair of slots a source or a lane's sequencer joins.
pub(super) fn control_cables(modules: &[PatchModule]) -> Vec<Cable> {
    let mut cables = Vec::new();
    for m in modules {
        let sources = m.modulation.iter().flat_map(|spec| &spec.sources);
        let lanes = m.modulation.iter().flat_map(|spec| &spec.lanes);
        let sources = sources.map(|source| source.slot);
        for from in sources.chain(lanes.filter_map(|lane| lane.seq)) {
            let cable = Cable::Control { from, to: m.slot };
            if !cables.contains(&cable) {
                cables.push(cable);
            }
        }
    }
    cables
}

/// Sources are control outputs, which feed control inputs besides, and no
/// loop runs through a modulator: it would have to run before itself.
fn check_control(modules: &[PatchModule], cables: &[Cable]) -> Result<(), String> {
    let output = |slot: usize, port: usize| {
        let m = modules.iter().find(|m| m.slot == slot)?;
        m.descriptor.outputs.get(port)
    };
    let control = |slot, port| output(slot, port).is_some_and(|p| p.kind == PortKind::Control);
    let controlled = |slot: usize, port: usize| {
        let to = modules.iter().find(|m| m.slot == slot);
        let port = to.and_then(|m| m.descriptor.inputs.get(port));
        port.is_some_and(|p| p.kind == PortKind::Control)
    };
    for m in modules {
        for s in m.modulation.iter().flat_map(|spec| &spec.sources) {
            if !control(s.slot, s.port) {
                return Err(format!(
                    "slot {}: a source of its modulation is no control output of slot {}",
                    m.slot, s.slot
                ));
            }
        }
    }
    for cable in cables {
        match *cable {
            Cable::Audio { from, to } if control(from.0, from.1) != controlled(to.0, to.1) => {
                return Err(format!("slot {}: control carries no sound", from.0));
            }
            Cable::Notes { .. } | Cable::Control { .. } => {
                let (first, then) = cable.order();
                if reaches(cables, then, first) {
                    return Err(format!("slots {first} and {then} modulate in a loop"));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Whether running `from` has to come before running `to`, however far.
fn reaches(cables: &[Cable], from: usize, to: usize) -> bool {
    let mut seen = [false; MAX_SLOTS];
    let mut next = vec![from];
    while let Some(slot) = next.pop() {
        if slot == to {
            return true;
        }
        if core::mem::replace(&mut seen[slot], true) {
            continue;
        }
        let after = cables.iter().map(|c| c.order());
        next.extend(after.filter(|e| e.0 == slot).map(|e| e.1));
    }
    false
}

fn number(v: &Value, field: &str) -> Result<f64, String> {
    v.get(field)
        .and_then(Value::as_f64)
        .ok_or_else(|| format!("`{field}` must be a number"))
}

fn points(v: Option<&Value>) -> Result<Vec<Point>, String> {
    let items = v
        .and_then(Value::as_array)
        .ok_or("points must be an array of [at, value, tension]")?;
    if items.len() > MAX_POINTS {
        return Err(format!("at most {MAX_POINTS} points"));
    }
    items
        .iter()
        .map(|p| {
            match p
                .as_array()
                .map(|a| a.iter().map(Value::as_f64).collect::<Option<Vec<_>>>())
            {
                Some(Some(n)) if n.len() == 3 => Ok(Point {
                    at: n[0],
                    value: n[1] as f32,
                    tension: n[2] as f32,
                }),
                _ => Err("each point must be [at, value, tension]".to_owned()),
            }
        })
        .collect()
}

/// Refuses a key `v` does not define, so input in an older shape fails
/// instead of losing what it meant.
fn known(v: &Value, what: &str, keys: &[&str]) -> Result<(), String> {
    let fields = v
        .as_object()
        .ok_or_else(|| format!("{what} must be an object"))?;
    match fields.iter().find(|(k, _)| !keys.contains(&k.as_str())) {
        Some((k, _)) => Err(format!("{what} has no `{k}`")),
        None => Ok(()),
    }
}

pub(crate) fn parse_modulation(
    v: &Value,
    descriptor: &ModuleDescriptor,
    output: &dyn Fn(usize, &str) -> Result<usize, String>,
) -> Result<Modulation, String> {
    known(v, "a modulation", &["param", "seq", "lanes", "sources"])?;
    let id = v
        .get("param")
        .and_then(Value::as_str)
        .ok_or("`param` must be a param id")?;
    let param = descriptor
        .param_index(id)
        .ok_or_else(|| format!("{} has no param `{id}`", descriptor.id))?;
    let seq = match v.get("seq") {
        None | Some(Value::Null) => None,
        seq => Some(slot_number(seq)?),
    };
    let mut lanes = Vec::new();
    if let Some(list) = v.get("lanes") {
        let list = list.as_array().ok_or("`lanes` must be an array")?;
        if list.len() > MAX_LANES {
            return Err("at most one lane per section and pattern".to_owned());
        }
        for lane in list {
            known(
                lane,
                "a lane",
                &["pattern", "shared", "section", "seq", "every", "points"],
            )?;
            let over = match (lane.get("section"), lane.get("shared")) {
                (None, None) => Over::Pattern,
                (None, Some(Value::Bool(true))) => Over::Shared,
                (Some(_), None) if lane.get("pattern").is_none() => Over::Section,
                _ => return Err("a lane is a section's, a pattern's or shared".to_owned()),
            };
            let of = if over == Over::Section {
                "section"
            } else {
                "pattern"
            };
            let pattern = lane
                .get(of)
                .and_then(Value::as_f64)
                .filter(|n| n.fract() == 0.0 && (0.0..=f64::from(u8::MAX)).contains(n))
                .ok_or("a lane's `pattern` must be an integer in 0..=255")?;
            lanes.push(Lane {
                pattern: pattern as u8,
                over,
                seq: lane.get("seq").map(|s| slot_number(Some(s))).transpose()?,
                every: (lane.get("every"))
                    .map(|n| {
                        let whole = |n: &f64| (1.0..=255.0).contains(n) && n.fract() == 0.0;
                        n.as_f64().filter(whole).map(|n| n as u8)
                    })
                    .map(|n| n.ok_or("a lane's `every` must be 1..=255 steps"))
                    .transpose()?,
                points: points(lane.get("points"))?,
            });
        }
    }
    let mut sources = Vec::new();
    if let Some(list) = v.get("sources") {
        let list = list.as_array().ok_or("`sources` must be an array")?;
        if list.len() > MAX_SOURCES {
            return Err(format!("at most {MAX_SOURCES} sources"));
        }
        for source in list {
            known(source, "a source", &["from", "amount"])?;
            let (slot, port) = endpoint(source.get("from"))?;
            sources.push(Source {
                slot,
                port: output(slot, port)?,
                amount: number(source, "amount")? as f32,
            });
        }
    }
    Ok(Modulation {
        param,
        seq,
        lanes,
        sources,
    })
}
