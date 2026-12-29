//! Keeping a running engine in step with the song.
//!
//! The engine state a song implies is derived from its compiled patch;
//! moving from one song to another sends only the records that differ. Undo,
//! redo and song switches use this, so they work while playing.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use confu_graph::Modulation;
use confu_json::Value;
use confu_json::few::sort_few;
use confu_sdk::{Meter, ModuleKind};

use crate::compile::{Module, Patch, module_descriptor};

/// One change to a running engine (a control record of the engine
/// protocol: `SetParam`, `Tempo` or `WriteData`).
#[derive(Clone, Debug, PartialEq)]
pub enum EngineOp {
    /// Set the transport tempo.
    Tempo(f64),
    /// The signatures the song plays through.
    Meter(Box<Meter>),
    /// Set a module param by index.
    Param {
        /// Slot.
        slot: u32,
        /// Param index in the module's descriptor.
        index: u32,
        /// New value.
        value: f64,
    },
    /// Step on an insert's footswitch (0 on, 1 cut, 2 trails).
    Bypass {
        /// Slot.
        slot: u32,
        /// Protocol mode code.
        mode: u16,
    },
    /// Tune an instrument's notes.
    Fine {
        /// Slot.
        slot: u32,
        /// Cents.
        cents: f64,
    },
    /// Write module data at an offset.
    Data {
        /// Slot.
        slot: u32,
        /// Data offset.
        offset: u32,
        /// Values written there.
        values: Vec<f64>,
    },
}

/// A record written over a removed one: an off step, or an arrangement row
/// of 0 bars (the end marker). Never a real record (steps have
/// `seq::FIELDS` values; rows have at least one bar).
const EMPTY: [f64; 2] = [0.0, 0.0];

/// Everything the engine holds for a patch, keyed for comparison.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EngineState {
    tempo: f64,
    meter: Meter,
    params: BTreeMap<(u32, u32), f64>,
    data: BTreeMap<(u32, u32), Vec<f64>>,
    /// Footswitch codes of the effect slots that have one (non-zero).
    bypass: BTreeMap<u32, u16>,
    /// The instrument slots that are tuned, and by how many cents.
    fine: Vec<(u32, f64)>,
}

impl EngineState {
    /// The state the engine is in after loading `patch`.
    pub fn of(patch: &Patch) -> Self {
        Self::with(patch, patch.modules.iter())
    }

    /// The state of `patch`'s tempo and meter and of `modules` alone.
    fn with<'a>(patch: &Patch, modules: impl Iterator<Item = &'a Module>) -> Self {
        let mut state = Self {
            tempo: patch.tempo,
            meter: patch.meter,
            ..Self::default()
        };
        for m in modules {
            let d = module_descriptor(m);
            for (i, p) in d.params.iter().enumerate() {
                let value = m.params.get(p.id).copied().unwrap_or(f64::from(p.default));
                state.params.insert((m.slot, i as u32), value);
            }
            for (offset, values) in &m.data {
                state.data.insert((m.slot, *offset), values.clone());
            }
            if m.bypass != 0 {
                state.bypass.insert(m.slot, m.bypass);
            }
            if m.fine != 0.0 {
                state.fine.push((m.slot, m.fine));
            }
        }
        state
    }

    /// What an engine holding `self` holds right after it swaps in `next`
    /// live, keeping the `carry` modules (`(old slot, new slot)`, from
    /// [`Patch::carry`]): carried modules keep their values at their new
    /// slots, the others start from `next`, and so do the tempo and the meter.
    /// [`diff`] it against the target state for the records to send.
    pub fn carried(&self, next: &Patch, carry: &[(u32, u32)]) -> Self {
        self.keep(Self::of(next), carry)
    }

    /// `state` with the `carry` modules' values taken from `self`.
    fn keep(&self, mut state: Self, carry: &[(u32, u32)]) -> Self {
        for &(old, new) in carry {
            state.params.retain(|&(slot, _), _| slot != new);
            state.data.retain(|&(slot, _), _| slot != new);
            state.params.extend(
                self.params
                    .range((old, 0)..=(old, u32::MAX))
                    .map(|(&(_, index), &value)| ((new, index), value)),
            );
            state.data.extend(
                self.data
                    .range((old, 0)..=(old, u32::MAX))
                    .map(|(&(_, offset), values)| ((new, offset), values.clone())),
            );
        }
        state
    }

    /// Last effective value at an engine address.
    pub fn parameter(&self, slot: u32, index: u32) -> Option<f64> {
        self.params.get(&(slot, index)).copied()
    }

    /// The cents the instrument at `slot` is tuned by.
    fn tuning(&self, slot: u32) -> f64 {
        let found = self.fine.iter().find(|&&(at, _)| at == slot);
        found.map_or(0.0, |&(_, cents)| cents)
    }

    /// Applies `ops` as the engine would.
    pub fn apply(&mut self, ops: &[EngineOp]) {
        for op in ops {
            match op {
                EngineOp::Tempo(bpm) => self.tempo = *bpm,
                EngineOp::Meter(meter) => self.meter = **meter,
                EngineOp::Bypass { slot, mode: 0 } => {
                    self.bypass.remove(slot);
                }
                EngineOp::Bypass { slot, mode } => {
                    self.bypass.insert(*slot, *mode);
                }
                EngineOp::Fine { slot, cents } => {
                    self.fine.retain(|(at, _)| at != slot);
                    if *cents != 0.0 {
                        self.fine.push((*slot, *cents));
                    }
                }
                EngineOp::Param { slot, index, value } => {
                    self.params.insert((*slot, *index), *value);
                }
                EngineOp::Data {
                    slot,
                    offset,
                    values,
                } if values[..] == EMPTY => {
                    self.data.remove(&(*slot, *offset));
                }
                EngineOp::Data {
                    slot,
                    offset,
                    values,
                } => {
                    self.data.insert((*slot, *offset), values.clone());
                }
            }
        }
    }
}

/// The records that move an engine holding `prev` to `next`, two patches
/// of the same graph ([`Patch::same_graph`]): the [`diff`] of their states,
/// built from the modules that differ alone, so an edit costs what it
/// touched rather than the whole song. A module equal in both adds the
/// same entries to either side, which `diff` would pass over.
pub fn changes(prev: &Patch, next: &Patch) -> Vec<EngineOp> {
    let differ = || {
        prev.modules
            .iter()
            .zip(&next.modules)
            .filter(|(a, b)| a != b)
    };
    diff(
        &EngineState::with(prev, differ().map(|(a, _)| a)),
        &EngineState::with(next, differ().map(|(_, b)| b)),
    )
}

/// The curves that move an engine holding `prev` to `next`'s, as the text of
/// the engine's `Redraw`: [`changes`] has the rest. `None` when the graph
/// itself differs, or a curve would follow a sequencer that something runs
/// before: that takes a load.
pub fn redrawn(prev: &Patch, next: &Patch) -> Option<String> {
    if !prev.same_wiring(next) {
        return None;
    }
    let sequencer = |m: &Module| module_descriptor(m).kind == ModuleKind::Sequencer;
    // A sequencer nothing feeds runs before every other module.
    let first = |slot: u32| {
        let m = next.modules.iter().find(|m| m.slot == slot);
        m.is_some_and(|m| sequencer(m) && m.modulation.is_empty())
            && next.cables.iter().all(|(_, to)| to.0 != slot)
    };
    let mut curves = Vec::new();
    let pairs = prev.modules.iter().zip(&next.modules);
    for (was, now) in pairs.filter(|(a, b)| a.modulation != b.modulation) {
        if sequencer(now) {
            return None;
        }
        let of = |m: &Module, param: &str| {
            let found = m.modulation.iter().find(|spec| spec.param == param);
            found.cloned().unwrap_or_else(|| Modulation {
                param: param.to_owned(),
                seq: None,
                lanes: Vec::new(),
                sources: Vec::new(),
            })
        };
        let gone = (was.modulation.iter())
            .filter(|spec| now.modulation.iter().all(|other| other.param != spec.param));
        for spec in now.modulation.iter().chain(gone) {
            let (old, mut new) = (of(was, &spec.param), of(now, &spec.param));
            if old == new {
                continue;
            }
            let mut follows = new.lanes.iter().filter_map(|lane| lane.seq.or(new.seq));
            if old.sources != new.sources || !follows.all(first) {
                return None;
            }
            new.sources.clear();
            curves.push(Value::Object(vec![
                ("slot".to_owned(), Value::from(f64::from(now.slot))),
                ("type".to_owned(), Value::from(now.kind)),
                ("modulation".to_owned(), new.to_value()),
            ]));
        }
    }
    let empty = curves.is_empty();
    let text = || Value::Object(vec![("curves".to_owned(), Value::Array(curves))]).to_string();
    (!empty).then(text)
}

/// The records that move an engine holding `prev`, once it swapped in
/// `next` live keeping the `carry` modules ([`Patch::carry`]), to `next`:
/// the [`diff`] of [`EngineState::carried`] and `next`'s state, built from
/// the carried modules whose values changed alone. Every other module
/// starts as `next` has it.
pub fn carried_changes(prev: &Patch, next: &Patch, carry: &[(u32, u32)]) -> Vec<EngineOp> {
    fn at(patch: &Patch, slot: u32) -> Option<&Module> {
        patch.modules.iter().find(|m| m.slot == slot)
    }
    let changed: Vec<(u32, u32)> = carry
        .iter()
        .copied()
        .filter(|&(old, new)| match (at(prev, old), at(next, new)) {
            (Some(a), Some(b)) => a.params != b.params || a.data != b.data,
            _ => true,
        })
        .collect();
    let target = EngineState::with(next, changed.iter().filter_map(|&(_, new)| at(next, new)));
    let from = EngineState::with(prev, changed.iter().filter_map(|&(old, _)| at(prev, old)));
    diff(&from.keep(target.clone(), &changed), &target)
}

/// The ops that turn the engine state `prev` into `next`, in a deterministic
/// order (tempo, meter, then params, then data, then footswitches, each by slot,
/// then tunings).
pub fn diff(prev: &EngineState, next: &EngineState) -> Vec<EngineOp> {
    let mut ops = Vec::new();
    if prev.tempo != next.tempo {
        ops.push(EngineOp::Tempo(next.tempo));
    }
    if prev.meter != next.meter {
        ops.push(EngineOp::Meter(Box::new(next.meter)));
    }
    // For the same graph both sides list every param of every module.
    // The host reloads the patch if the graph changes.
    for (&(slot, index), &value) in &next.params {
        if prev.params.get(&(slot, index)) != Some(&value) {
            ops.push(EngineOp::Param { slot, index, value });
        }
    }
    for (key, values) in &next.data {
        if prev.data.get(key) != Some(values) {
            ops.push(EngineOp::Data {
                slot: key.0,
                offset: key.1,
                values: values.clone(),
            });
        }
    }
    for &(slot, offset) in prev.data.keys().filter(|k| !next.data.contains_key(k)) {
        ops.push(EngineOp::Data {
            slot,
            offset,
            values: vec![EMPTY[0], EMPTY[1]],
        });
    }
    let mut slots: Vec<u32> = next
        .bypass
        .keys()
        .chain(prev.bypass.keys())
        .copied()
        .collect();
    sort_few(&mut slots);
    slots.dedup();
    for slot in slots {
        let mode = next.bypass.get(&slot).copied().unwrap_or(0);
        if prev.bypass.get(&slot).copied().unwrap_or(0) != mode {
            ops.push(EngineOp::Bypass { slot, mode });
        }
    }
    let gone = prev
        .fine
        .iter()
        .filter(|(slot, _)| next.tuning(*slot) == 0.0);
    for &(slot, _) in next.fine.iter().chain(gone) {
        let now = next.tuning(slot);
        if prev.tuning(slot) != now {
            ops.push(EngineOp::Fine { slot, cents: now });
        }
    }
    ops
}
