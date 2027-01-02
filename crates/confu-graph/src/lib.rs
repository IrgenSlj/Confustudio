//! The patch a song compiles to: modules in numbered slots, the cables
//! between their ports, and the output pair (C1). Plain data with no
//! engine in it; [`Patch::to_json`] writes the text the engine's patch
//! reader takes, and a running engine moves between two patches by
//! [`Patch::carry`].
//!
//! `no_std` with `alloc`.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_json::few::sort_few_by;
use confu_sdk::{Meter, Over};

/// One end of a cable: slot and port name.
pub type Endpoint = (u32, &'static str);

/// A stereo output slot and its left and right ports.
pub type StereoOutput = (u32, &'static str, &'static str);

/// A compiled patch.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    /// Referenced canonical PCM assets by digest and file size.
    pub assets: BTreeMap<String, usize>,
    /// Beats per minute.
    pub tempo: f64,
    /// The signatures it plays through.
    pub meter: Meter,
    /// Stable document identities mapped to slots.
    pub slots: BTreeMap<u32, u32>,
    /// Sequencers followed by audio blocks.
    pub modules: Vec<Module>,
    /// `(from slot, port) → (to slot, port)`.
    pub cables: Vec<(Endpoint, Endpoint)>,
    /// Output slot and its left and right ports.
    pub output: StereoOutput,
    /// Optional pre-fader headphones source.
    pub cue: Option<StereoOutput>,
    /// Optional capture source. The program output is the default.
    pub record: Option<StereoOutput>,
    /// The slot and its left and right ports that hear the host's input.
    pub input: Option<StereoOutput>,
    /// The tracks MIDI input plays, in track order.
    pub midi: Vec<Route>,
}

/// A track MIDI input can play: its notes reach the track's instrument.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Route {
    /// The track's identity, its sequencer's document id: what a host
    /// selects.
    pub track: u32,
    /// The instrument's slot.
    pub slot: u32,
    /// The channel, 1–16, the track claims; `None` follows the selection.
    pub channel: Option<u8>,
    /// A fixed pitch in octaves from C4, a drum voice: every key plays it.
    pub pitch: Option<f64>,
    /// How far above its own pitch a key plays, in octaves: a kit's first
    /// pad lies on a low key.
    pub up: f64,
    /// The instrument's param a keyboard's modulation wheel moves, and how
    /// much of its range all the way up.
    pub wheel: Option<(&'static str, f64)>,
}

/// One module of a [`Patch`].
#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    /// Slot number.
    pub slot: u32,
    /// Module type id.
    pub kind: &'static str,
    /// Param overrides by id; the rest take descriptor defaults.
    pub params: BTreeMap<String, f64>,
    /// Data writes, each `(offset, values)`.
    pub data: Vec<(u32, Vec<f64>)>,
    /// What modulates this module's params, one entry per param.
    pub modulation: Vec<Modulation>,
    /// The footswitch, as the engine codes it: 0 on, 1 bypassed (cut),
    /// 2 bypassed with trails, 3 [`HELD`]. A bypassed insert stays wired;
    /// the engine crossfades it.
    pub bypass: u16,
    /// Cents an instrument's notes are tuned by, up to [`confu_sdk::FINE`]
    /// either way: its track's.
    pub fine: f64,
}

/// The bypass code of a pedal held back while playing live: its input passes
/// straight through, without the pedal's latency. A change to or from it is a
/// new graph with a fresh module.
pub const HELD: u16 = 3;

/// Effects whose output trails their input: a look-ahead or an oversampler.
const LATENT: [&str; 5] = [
    "confu.distortion",
    "confu.fuzz",
    "confu.limiter",
    "confu.overdrive",
    "confu.saturator",
];

/// Whether the effect `module` adds latency.
pub fn adds_latency(module: &str) -> bool {
    LATENT.contains(&module)
}

/// Time-based effects whose tails ring on when bypassed.
const TRAILS: [&str; 3] = ["confu.delay", "confu.reverb", "confu.echo"];

/// Whether bypassing `module` can let its tail ring out (time effects).
pub fn has_trails(module: &str) -> bool {
    TRAILS.contains(&module)
}

/// The bypass code for a block (see [`Module::bypass`]): 0 on, 1 cut,
/// 2 trails (only where the effect has a tail to keep).
pub fn bypass_code(module: &str, bypass: bool, trails: bool) -> u16 {
    match (bypass, trails && has_trails(module)) {
        (false, _) => 0,
        (true, false) => 1,
        (true, true) => 2,
    }
}

/// A pattern's lane.
#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    /// The pattern, or the section's row.
    pub pattern: u8,
    /// What it is drawn over.
    pub over: Over,
    /// Slot of the sequencer that places it, if not the modulation's.
    pub seq: Option<u32>,
    /// The steps it goes round in, if not its whole loop.
    pub every: Option<u8>,
    /// `at` in steps from the pattern's loop start.
    pub points: Vec<[f64; 3]>,
}

/// The modulation of one param: points are `[at, value, tension]`.
#[derive(Clone, Debug, PartialEq)]
pub struct Modulation {
    /// Param id.
    pub param: String,
    /// Slot of the sequencer whose pattern picks and places the lanes.
    pub seq: Option<u32>,
    /// In pattern order.
    pub lanes: Vec<Lane>,
    /// Control outputs added to the value, each by an amount, `-1..=1`.
    pub sources: Vec<(Endpoint, f64)>,
}

impl Patch {
    /// The modules a running engine can keep when it moves from this patch
    /// to `next`: `(old slot, new slot)` for every block present in both
    /// with the same module type (and, for a sampler, the same sample), held
    /// back in both or neither, in new-slot order.
    pub fn carry(&self, next: &Self) -> Vec<(u32, u32)> {
        let mut carry: Vec<_> = next
            .slots
            .iter()
            .filter_map(|(id, &new)| {
                let old = *self.slots.get(id)?;
                let a = self.modules.iter().find(|m| m.slot == old)?;
                let b = next.modules.iter().find(|m| m.slot == new)?;
                (a.kind == b.kind
                    && (a.bypass == HELD) == (b.bypass == HELD)
                    && resident_asset(a) == resident_asset(b))
                .then_some((old, new))
            })
            .collect();
        sort_few_by(&mut carry, |a, b| a.1 > b.1);
        carry
    }

    /// Whether a running engine can take this patch as param and data
    /// changes alone, without installing a new graph. MIDI routes travel
    /// with the graph.
    pub fn same_graph(&self, other: &Self) -> bool {
        let mut pairs = self.modules.iter().zip(&other.modules);
        self.same_wiring(other) && pairs.all(|(a, b)| a.modulation == b.modulation)
    }

    /// Whether the two differ in params, data and modulation alone.
    pub fn same_wiring(&self, other: &Self) -> bool {
        self.slots == other.slots
            && self.cables == other.cables
            && self.output == other.output
            && self.cue == other.cue
            && self.record == other.record
            && self.input == other.input
            && self.midi == other.midi
            && self
                .modules
                .iter()
                .map(shape)
                .eq(other.modules.iter().map(shape))
    }

    /// The patch as a JSON value.
    pub fn to_value(&self) -> Value {
        self.value(None)
    }

    /// The patch as a live edit of a running engine that holds the modules
    /// in `carry` (`(old slot, new slot)`, from [`Patch::carry`]). Carried
    /// modules keep their own params and data, so they are sent as bare
    /// `{slot, type}` entries: the audio thread parses only the cables and
    /// the new modules, not every sequencer step of the song. It always
    /// names `carry`, even empty: a live edit keeps the transport playing
    /// when it keeps no module.
    pub fn to_live_value(&self, carry: &[(u32, u32)]) -> Value {
        self.value(Some(carry))
    }

    /// The patch as JSON text.
    pub fn to_json(&self) -> String {
        self.to_value().to_string()
    }

    fn value(&self, live: Option<&[(u32, u32)]>) -> Value {
        let carry = live.unwrap_or_default();
        let carried = |slot: u32| carry.iter().any(|&(_, new)| new == slot);
        let endpoint = |(slot, port): (u32, &str)| Value::Array(vec![n(slot), Value::from(port)]);
        let modules = self
            .modules
            .iter()
            .map(|m| {
                // Modulation always travels: carried modules take it from
                // the new patch.
                let modulation = (!m.modulation.is_empty())
                    .then(|| ("modulation", modulation_value(&m.modulation)));
                // So does the footswitch.
                let bypass = match m.bypass {
                    1 => Some(("bypass", Value::from("cut"))),
                    2 => Some(("bypass", Value::from("trails"))),
                    HELD => Some(("bypass", Value::from("held"))),
                    _ => None,
                };
                // And the track's tuning.
                let fine = (m.fine != 0.0).then_some(("fine", Value::Number(m.fine)));
                if carried(m.slot) {
                    let mut fields = vec![("slot", n(m.slot)), ("type", Value::from(m.kind))];
                    fields.extend(modulation);
                    fields.extend(bypass);
                    fields.extend(fine);
                    return object(fields);
                }
                let params = m
                    .params
                    .iter()
                    .map(|(k, v)| (k.clone(), Value::Number(*v)))
                    .collect();
                let mut fields = vec![
                    ("slot", n(m.slot)),
                    ("type", Value::from(m.kind)),
                    ("params", Value::Object(params)),
                ];
                // Sequencers always carry `data`.
                if !m.data.is_empty() || m.kind == "confu.seq" {
                    let writes = m.data.iter().map(|(offset, values)| {
                        let mut w = vec![n(*offset)];
                        w.extend(values.iter().map(|&v| Value::Number(v)));
                        Value::Array(w)
                    });
                    fields.push(("data", Value::Array(writes.collect())));
                }
                fields.extend(modulation);
                fields.extend(bypass);
                fields.extend(fine);
                object(fields)
            })
            .collect();
        let cables = self
            .cables
            .iter()
            .map(|&(from, to)| object(vec![("from", endpoint(from)), ("to", endpoint(to))]))
            .collect();
        let mut fields = vec![
            ("tempo", Value::Number(self.tempo)),
            ("modules", Value::Array(modules)),
            ("cables", Value::Array(cables)),
            ("output", stereo(self.output)),
        ];
        if self.meter != Meter::default() {
            let runs = self.meter.runs().iter().map(|&(bars, signature)| {
                let run = [bars, signature.beats().into(), signature.unit().into()];
                Value::Array(run.map(n).to_vec())
            });
            fields.push(("meter", Value::Array(runs.collect())));
        }
        fields.extend(self.cue.map(|out| ("cue", stereo(out))));
        fields.extend(self.record.map(|out| ("record", stereo(out))));
        fields.extend(self.input.map(|to| ("input", stereo(to))));
        if !self.assets.is_empty() {
            fields.push((
                "assets",
                Value::Object(
                    self.assets
                        .iter()
                        .map(|(hash, &bytes)| (hash.clone(), Value::Number(bytes as f64)))
                        .collect(),
                ),
            ));
        }
        if !self.midi.is_empty() {
            let routes = self.midi.iter().map(|route| {
                let mut fields = vec![("track", n(route.track)), ("slot", n(route.slot))];
                if let Some(channel) = route.channel {
                    fields.push(("channel", Value::Number(f64::from(channel))));
                }
                if let Some(pitch) = route.pitch {
                    fields.push(("pitch", Value::Number(pitch)));
                }
                if route.up != 0.0 {
                    fields.push(("up", Value::Number(route.up)));
                }
                if let Some((param, amount)) = route.wheel {
                    let wheel = vec![
                        ("param", Value::String(param.to_owned())),
                        ("amount", Value::Number(amount)),
                    ];
                    fields.push(("wheel", object(wheel)));
                }
                object(fields)
            });
            fields.push(("midi", Value::Array(routes.collect())));
        }
        if live.is_some() {
            let pairs = carry
                .iter()
                .map(|&(old, new)| Value::Array(vec![n(old), n(new)]))
                .collect();
            fields.push(("carry", Value::Array(pairs)));
        }
        object(fields)
    }
}

/// What a module must keep for a patch to keep its wiring.
type Shape<'a> = (u32, &'static str, Option<&'a [(u32, Vec<f64>)]>, bool);

fn shape(m: &Module) -> Shape<'_> {
    let held = m.bypass == HELD;
    (m.slot, m.kind, resident_asset(m), held)
}

fn resident_asset(m: &Module) -> Option<&[(u32, Vec<f64>)]> {
    matches!(m.kind, "confu.sampler" | "confu.deck").then_some(m.data.as_slice())
}

fn stereo((slot, left, right): StereoOutput) -> Value {
    Value::Array(vec![n(slot), Value::from(left), Value::from(right)])
}

fn n(x: u32) -> Value {
    Value::Number(f64::from(x))
}

fn object(fields: Vec<(&str, Value)>) -> Value {
    Value::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

fn modulation_value(list: &[Modulation]) -> Value {
    Value::Array(list.iter().map(Modulation::to_value).collect())
}

impl Modulation {
    /// The modulation as a patch writes it.
    pub fn to_value(&self) -> Value {
        let points = |points: &[[f64; 3]]| {
            let point = |p: &[f64; 3]| Value::Array(p.iter().map(|&x| Value::Number(x)).collect());
            Value::Array(points.iter().map(point).collect())
        };
        let mut fields = vec![("param", Value::from(self.param.as_str()))];
        fields.extend(self.seq.map(|seq| ("seq", n(seq))));
        if !self.lanes.is_empty() {
            let lanes = self.lanes.iter().map(|lane| {
                let of = if lane.over == Over::Section {
                    "section"
                } else {
                    "pattern"
                };
                let mut fields = vec![(of, n(lane.pattern.into()))];
                if lane.over == Over::Shared {
                    fields.push(("shared", Value::Bool(true)));
                }
                fields.extend(lane.seq.map(|seq| ("seq", n(seq))));
                fields.extend(lane.every.map(|steps| ("every", n(steps.into()))));
                fields.push(("points", points(&lane.points)));
                object(fields)
            });
            fields.push(("lanes", Value::Array(lanes.collect())));
        }
        if !self.sources.is_empty() {
            let sources = self.sources.iter().map(|&((slot, port), amount)| {
                object(vec![
                    ("from", Value::Array(vec![n(slot), Value::from(port)])),
                    ("amount", Value::Number(amount)),
                ])
            });
            fields.push(("sources", Value::Array(sources.collect())));
        }
        object(fields)
    }
}
