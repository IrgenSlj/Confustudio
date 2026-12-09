//! Song → `EnginePatch` (the format `confu_engine::Patch::from_json` reads).

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_modules::{mixer, seq};

use crate::song::{MAX_LOCKS, SONG_ROWS, Song, Step, Track, descriptor};
use crate::topology::{Block, BlockId, audio_outputs, stereo_input};

/// One end of a cable: slot and port name.
pub type Endpoint = (u32, &'static str);

/// A compiled patch, typed. [`Compiled::to_json`] gives the patch text.
#[derive(Clone, Debug, PartialEq)]
pub struct Compiled {
    /// Referenced canonical PCM assets by digest and file size.
    pub assets: BTreeMap<String, usize>,
    /// Beats per minute.
    pub tempo: f64,
    /// Stable document identities mapped to engine slots.
    pub slots: BTreeMap<BlockId, u32>,
    /// Sequencers followed by audio blocks.
    pub modules: Vec<CompiledModule>,
    /// `(from slot, port) → (to slot, port)`.
    pub cables: Vec<(Endpoint, Endpoint)>,
    /// Output slot and its left and right ports.
    pub output: (u32, &'static str, &'static str),
}

/// One module of a [`Compiled`] patch.
#[derive(Clone, Debug, PartialEq)]
pub struct CompiledModule {
    /// Slot number.
    pub slot: u32,
    /// Module type id.
    pub kind: &'static str,
    /// Param overrides by id; the rest take descriptor defaults.
    pub params: BTreeMap<String, f64>,
    /// Data writes, each `(offset, values)`.
    pub data: Vec<(u32, Vec<f64>)>,
    /// Lanes and LFOs on this module's params, one entry per param.
    pub modulation: Vec<CompiledModulation>,
    /// The footswitch, as the engine protocol codes it: 0 on, 1 bypassed
    /// (cut), 2 bypassed with trails. A bypassed insert stays wired; the
    /// engine crossfades it (`confu_engine::bypass`).
    pub bypass: u16,
}

/// Time-based effects whose tails ring on when bypassed.
const TRAILS: [&str; 3] = ["confu.delay", "confu.reverb", "confu.echo"];

/// Whether bypassing `module` can let its tail ring out (time effects).
pub fn has_trails(module: &str) -> bool {
    TRAILS.contains(&module)
}

/// The engine bypass code for a block (see [`CompiledModule::bypass`]):
/// 0 on, 1 cut, 2 trails (only where the effect has a tail to keep).
pub fn bypass_code(module: &str, bypass: bool, trails: bool) -> u16 {
    match (bypass, trails && has_trails(module)) {
        (false, _) => 0,
        (true, false) => 1,
        (true, true) => 2,
    }
}

/// The engine's modulation of one param (`confu_engine::modulation`), in
/// ticks: points are `[at, value, tension]`.
#[derive(Clone, Debug, PartialEq)]
pub struct CompiledModulation {
    /// Param id.
    pub param: String,
    /// `(span in ticks, points)`.
    pub lane: Option<(f64, Vec<[f64; 3]>)>,
    /// LFOs added to the value.
    pub lfos: Vec<CompiledLfo>,
}

/// An LFO in ticks.
#[derive(Clone, Debug, PartialEq)]
pub struct CompiledLfo {
    /// One cycle, in ticks.
    pub period: f64,
    /// Normalized amount.
    pub depth: f64,
    /// Start phase.
    pub phase: f64,
    /// `free`, `bar` or `note`.
    pub retrigger: &'static str,
    /// `[phase, value, tension]` points.
    pub shape: Vec<[f64; 3]>,
}

/// Ticks per sequencer step at the default rate (sixteenths).
const STEP_TICKS: f64 = confu_sdk::PPQ / 4.0;

/// Each track's automation as modulation of its instrument, by slot. A
/// param automated by two tracks of a shared kit keeps the first track's.
fn modulation(
    song: &Song,
    slots: &BTreeMap<BlockId, u32>,
) -> BTreeMap<u32, Vec<CompiledModulation>> {
    let mut out: BTreeMap<u32, Vec<CompiledModulation>> = BTreeMap::new();
    let point = |p: &crate::automation::Breakpoint, scale: f64| [p.at * scale, p.value, p.tension];
    for t in &song.tracks {
        let entries = out.entry(slots[&t.target]).or_default();
        let mut mine: Vec<CompiledModulation> = Vec::new();
        /// This track's entry for `param`, unless another track owns it.
        fn entry(
            taken: &[CompiledModulation],
            mine: &mut Vec<CompiledModulation>,
            param: &str,
        ) -> Option<usize> {
            if taken.iter().any(|m| m.param == param) {
                return None;
            }
            Some(match mine.iter().position(|m| m.param == param) {
                Some(i) => i,
                None => {
                    mine.push(CompiledModulation {
                        param: param.to_owned(),
                        lane: None,
                        lfos: Vec::new(),
                    });
                    mine.len() - 1
                }
            })
        }
        let span = f64::from(t.length) * STEP_TICKS;
        for lane in &t.automation.lanes {
            // Points past the track's length never play.
            let points: Vec<_> = lane
                .points
                .iter()
                .filter(|p| p.at < f64::from(t.length))
                .map(|p| point(p, STEP_TICKS))
                .collect();
            if let (false, Some(i)) = (points.is_empty(), entry(entries, &mut mine, &lane.param)) {
                mine[i].lane = Some((span, points));
            }
        }
        for lfo in &t.automation.lfos {
            if let Some(i) = entry(entries, &mut mine, &lfo.param) {
                let shape = lfo.shape.iter().map(|p| point(p, 1.0)).collect();
                mine[i].lfos.push(CompiledLfo {
                    period: lfo.rate * STEP_TICKS,
                    depth: lfo.depth,
                    phase: lfo.phase,
                    retrigger: lfo.retrigger.name(),
                    shape,
                });
            }
        }
        entries.extend(mine);
    }
    out.retain(|_, entries| !entries.is_empty());
    out
}

impl CompiledModule {
    /// Registry descriptor used to compile this module.
    pub fn descriptor(&self) -> &'static confu_sdk::ModuleDescriptor {
        descriptor(self.kind).expect("compiled patches only use registered modules")
    }
}

/// Param an instrument exposes to receive step accents as a lock.
pub const ACCENT_PARAM: &str = "accented";

pub(crate) fn accent_lock_index(track: &Track, step: &Step) -> Option<usize> {
    step.accent
        .then(|| track.target_descriptor().param_index(ACCENT_PARAM))
        .flatten()
}

/// The engine's step record for `step` on `track` (see `confu_modules::seq`).
/// Locks address the track's instrument by param index. A step without a
/// chord stops after the locks (the sequencer reads the missing chord as
/// none), so patches without chords keep their pre-chord bytes; a chord
/// fills all [`seq::FIELDS`] values.
pub fn encode_step(track: &Track, step: &Step) -> Vec<f64> {
    let d = track.target_descriptor();
    let mut out = vec![
        track.pitch(step),
        if step.accent {
            (step.velocity * 1.25).min(1.0)
        } else {
            step.velocity
        },
        step.chance,
        step.micro,
        step.length.unwrap_or_else(|| track.gate()),
        f64::from(step.condition),
        f64::from(step.ratchet),
    ];
    // An instrument with its own accent circuit (an `accented` param) gets
    // the step's accent as a lock, first so it always fits.
    let accent_lock = accent_lock_index(track, step).map(|i| (i as f64, 1.0));
    let mut locks = accent_lock.into_iter().chain(
        step.locks
            .iter()
            .filter(|(id, _)| id != ACCENT_PARAM)
            .filter_map(|(id, v)| Some((d.param_index(id)? as f64, *v))),
    );
    for _ in 0..MAX_LOCKS {
        let (index, value) = locks.next().unwrap_or((-1.0, 0.0));
        out.extend([index, value]);
    }
    if !step.chord.is_empty() {
        let mut chord = step.chord.iter().map(|&c| f64::from(c));
        for _ in 0..seq::CHORD {
            out.push(chord.next().unwrap_or(0.0));
        }
        debug_assert_eq!(out.len(), seq::FIELDS);
    }
    out
}

/// Sequencer data offset of step `i` of `pattern`.
pub fn step_offset(pattern: usize, i: usize) -> u32 {
    (pattern * seq::STEPS + i) as u32
}

/// Sequencer data offset of arrangement row `r`.
pub fn row_offset(r: usize) -> u32 {
    (seq::SONG_BASE + r) as u32
}

/// Compiles a song into the patch the engine runs.
pub fn compile(song: &Song) -> Compiled {
    let slots = slots(song);
    let mut modules: Vec<CompiledModule> = song
        .tracks
        .iter()
        .map(|t| {
            let steps = t.patterns.iter().enumerate().flat_map(|(p, steps)| {
                steps.iter().enumerate().filter_map(move |(i, s)| {
                    s.as_ref().map(|s| (step_offset(p, i), encode_step(t, s)))
                })
            });
            let rows = song
                .arrangement
                .iter()
                .take(SONG_ROWS)
                .enumerate()
                .map(|(r, row)| {
                    let values = vec![f64::from(row.pattern_for(t.seq)), f64::from(row.bars)];
                    (row_offset(r), values)
                });
            CompiledModule {
                slot: slots[&t.seq],
                kind: "confu.seq",
                params: BTreeMap::from([
                    ("swing".to_owned(), song.swing),
                    ("length".to_owned(), f64::from(t.length)),
                ]),
                data: steps.chain(rows).collect(),
                modulation: Vec::new(),
                bypass: 0,
            }
        })
        .collect();
    let routing = song.topology();
    let mut modulated = modulation(song, &slots);
    // A missing pedal is a hole in its chain: no slot, no module.
    modules.extend(routing.blocks().filter(|b| !b.is_missing()).map(|block| {
        let mut params = song.params.get(&block.id).cloned().unwrap_or_default();
        if block.id == routing.mixer {
            // Each channel's output switch follows its voice's group.
            for voice in &routing.voices {
                if let Some(bus) = voice.group.and_then(|g| routing.bus_of(g)) {
                    params.insert(format!("ch{}_bus", voice.channel + 1), (bus + 1) as f64);
                }
            }
        }
        let d = descriptor(block.module).expect("validated module");
        for p in d.params {
            let default = song.parameter_default(block.id, p);
            if default != f64::from(p.default) {
                params.entry(p.id.to_owned()).or_insert(default);
            }
        }
        CompiledModule {
            slot: slots[&block.id],
            kind: block.module,
            params,
            data: song.samples.get(&block.id).map_or_else(Vec::new, |sample| {
                let key = confu_assets::parse_key(&sample.hash).expect("validated sample hash");
                vec![(
                    0,
                    key.chunks_exact(2)
                        .map(|p| f64::from(u16::from_le_bytes([p[0], p[1]])))
                        .collect(),
                )]
            }),
            modulation: modulated.remove(&slots[&block.id]).unwrap_or_default(),
            // A return's pedal is bypassed in its wiring (see below): its
            // send is the input, so passing it through would add it dry.
            bypass: if routing.is_return(block.id) {
                0
            } else {
                bypass_code(block.module, block.bypass, block.trails)
            },
        }
    }));
    modules[song.tracks.len()..].sort_by_key(|module| module.slot);

    let mut cables: Vec<_> = song
        .tracks
        .iter()
        .map(|t| ((slots[&t.seq], "events"), (slots[&t.target], "events")))
        .collect();
    // A keyed ducker hears its key track's notes.
    for effect in routing.inserts() {
        if let Some(key) = effect.key.filter(|_| !effect.is_missing()) {
            cables.push(((slots[&key], "events"), (slots[&effect.id], "events")));
        }
    }
    let mix = slots[&routing.mixer];
    let bus = slots[&routing.bus];
    // Each live return: the ports its send feeds (none while bypassed) and
    // its stereo output. A bypassed return with trails keeps its output, so
    // its tail rings out with no new input; one without falls silent.
    let returns: Vec<_> = routing
        .returns
        .iter()
        .filter_map(|r| {
            let pedal = r.effects.first().filter(|p| !p.is_missing())?;
            let slot = slots[&pedal.id];
            let d = descriptor(pedal.module).expect("validated module");
            let has = |id| d.inputs.iter().any(|p| p.id == id);
            let inputs: Vec<Endpoint> = if pedal.bypass {
                Vec::new()
            } else if has("in") {
                vec![(slot, "in")]
            } else {
                let (l, r) = stereo_input(d).expect("validated return pedal");
                vec![(slot, l), (slot, r)]
            };
            let (left, right) = outputs(*pedal, &slots);
            let output = (!pedal.bypass || has_trails(pedal.module) && pedal.trails)
                .then(|| (left, right.unwrap_or(left)));
            Some((r.send, inputs, output))
        })
        .collect();
    let mut voices: Vec<_> = routing.voices.iter().collect();
    voices.sort_by_key(|voice| voice.channel);
    // Mono voices that their inserts made stereo keep the mono pan law.
    let mut origin = [0.0; mixer::CHANNELS];
    for voice in voices {
        let mut outputs = outputs(voice.instrument, &slots);
        let mono = outputs.1.is_none();
        wire_chain(&mut cables, &mut outputs, &voice.effects, &slots);
        if mono && outputs.1.is_some() {
            origin[voice.channel] = 1.0;
        }
        let (mono, left, right) = mixer::channel_ports(voice.channel).expect("channel validated");
        if let Some(r) = outputs.1 {
            cables.extend([(outputs.0, (mix, left)), (r, (mix, right))]);
        } else {
            cables.push((outputs.0, (mix, mono)));
        }
    }
    for (index, group) in routing.groups.iter().enumerate() {
        let [left, right, sends @ ..] = mixer::bus_ports(index).expect("groups validated");
        let mut source = ((mix, left), Some((mix, right)));
        wire_chain(&mut cables, &mut source, &group.effects, &slots);
        let strip = slots[&group.strip.id];
        cables.extend([
            (source.0, (strip, "l")),
            (source.1.expect("bus chains are stereo"), (strip, "r")),
            ((strip, "l"), (bus, "l")),
            ((strip, "r"), (bus, "r")),
        ]);
        for (send, inputs, _) in &returns {
            let port = mixer::send_port(*send).expect("validated send");
            cables.push(((mix, sends[*send]), (strip, port)));
            cables.extend(inputs.iter().map(|&input| ((strip, port), input)));
        }
    }
    cables.extend([((mix, "l"), (bus, "l")), ((mix, "r"), (bus, "r"))]);
    for (send, inputs, output) in &returns {
        let port = mixer::send_port(*send).expect("validated send");
        cables.extend(inputs.iter().map(|&input| ((mix, port), input)));
        if let Some((l, r)) = *output {
            let master = &confu_modules::master::DESCRIPTOR;
            let (ml, mr) = (
                master.inputs[2 + 2 * send].id,
                master.inputs[3 + 2 * send].id,
            );
            cables.extend([(l, (bus, ml)), (r, (bus, mr))]);
        }
    }

    let mut output = ((bus, "l"), Some((bus, "r")));
    wire_chain(&mut cables, &mut output, &routing.master, &slots);
    let limiter = Block::new(routing.limiter, "confu.limiter");
    wire_chain(&mut cables, &mut output, &[limiter], &slots);
    if let Some(last) = origin.iter().rposition(|&o| o != 0.0) {
        let mixer = modules
            .iter_mut()
            .find(|m| m.slot == mix)
            .expect("the mixer");
        mixer.data.push((0, origin[..=last].to_vec()));
    }
    let right = output.1.expect("master chain is always stereo");
    Compiled {
        assets: song
            .samples
            .values()
            .map(|sample| (sample.hash.clone(), sample.bytes))
            .collect(),
        tempo: song.tempo,
        slots,
        modules,
        cables,
        output: (output.0.0, output.0.1, right.1),
    }
}

pub(crate) fn slots(song: &Song) -> BTreeMap<BlockId, u32> {
    let mut ids: Vec<_> = song
        .topology()
        .blocks()
        .filter(|block| !block.is_missing())
        .map(|block| block.id)
        .chain(song.tracks().iter().map(|track| track.seq))
        .collect();
    ids.sort_unstable();
    ids.into_iter()
        .enumerate()
        .map(|(slot, id)| (id, slot as u32))
        .collect()
}

fn outputs(block: Block, slots: &BTreeMap<BlockId, u32>) -> (Endpoint, Option<Endpoint>) {
    let mut ports = audio_outputs(descriptor(block.module).expect("validated module"));
    let slot = slots[&block.id];
    (
        (slot, ports.next().expect("block has an audio output")),
        ports.next().map(|r| (slot, r)),
    )
}

fn wire_chain(
    cables: &mut Vec<(Endpoint, Endpoint)>,
    source: &mut (Endpoint, Option<Endpoint>),
    chain: &[Block],
    slots: &BTreeMap<BlockId, u32>,
) {
    for &effect in chain.iter().filter(|effect| !effect.is_missing()) {
        let d = descriptor(effect.module).expect("validated module");
        let (left, right) = stereo_input(d).expect("validated stereo insert");
        let slot = slots[&effect.id];
        cables.extend([
            (source.0, (slot, left)),
            (source.1.unwrap_or(source.0), (slot, right)),
        ]);
        *source = outputs(effect, slots);
    }
}

fn modulation_value(list: &[CompiledModulation]) -> Value {
    let points = |points: &[[f64; 3]]| {
        Value::Array(
            points
                .iter()
                .map(|p| Value::Array(p.iter().map(|&x| Value::Number(x)).collect()))
                .collect(),
        )
    };
    let object = |fields: Vec<(&str, Value)>| {
        Value::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    };
    Value::Array(
        list.iter()
            .map(|m| {
                let mut fields = vec![("param", Value::from(m.param.as_str()))];
                if let Some((span, lane)) = &m.lane {
                    fields.push((
                        "lane",
                        object(vec![
                            ("span", Value::Number(*span)),
                            ("points", points(lane)),
                        ]),
                    ));
                }
                if !m.lfos.is_empty() {
                    let lfos = m.lfos.iter().map(|lfo| {
                        object(vec![
                            ("period", Value::Number(lfo.period)),
                            ("depth", Value::Number(lfo.depth)),
                            ("phase", Value::Number(lfo.phase)),
                            ("retrigger", Value::from(lfo.retrigger)),
                            ("shape", points(&lfo.shape)),
                        ])
                    });
                    fields.push(("lfos", Value::Array(lfos.collect())));
                }
                object(fields)
            })
            .collect(),
    )
}

impl Compiled {
    /// The modules a running engine can keep when it moves from this patch
    /// to `next`: `(old slot, new slot)` for every block present in both
    /// with the same module type, in new-slot order.
    pub fn carry(&self, next: &Self) -> Vec<(u32, u32)> {
        let mut carry: Vec<_> = next
            .slots
            .iter()
            .filter_map(|(id, &new)| {
                let old = *self.slots.get(id)?;
                let a = self.modules.iter().find(|m| m.slot == old)?;
                let b = next.modules.iter().find(|m| m.slot == new)?;
                (a.kind == b.kind && (a.kind != "confu.sampler" || a.data == b.data))
                    .then_some((old, new))
            })
            .collect();
        carry.sort_unstable_by_key(|&(_, new)| new);
        carry
    }

    /// Whether a running engine can accept a differential update from this patch.
    pub fn same_graph(&self, other: &Self) -> bool {
        self.slots == other.slots
            && self.cables == other.cables
            && self.output == other.output
            && self
                .modules
                .iter()
                .map(|m| {
                    (
                        m.slot,
                        m.kind,
                        &m.modulation,
                        (m.kind == "confu.sampler").then_some(&m.data),
                    )
                })
                .eq(other.modules.iter().map(|m| {
                    (
                        m.slot,
                        m.kind,
                        &m.modulation,
                        (m.kind == "confu.sampler").then_some(&m.data),
                    )
                }))
    }

    /// The patch as a JSON value.
    pub fn to_value(&self) -> Value {
        self.value(&[])
    }

    /// The patch as a live edit of a running engine that holds the modules
    /// in `carry` (`(old slot, new slot)`, from [`Compiled::carry`]). Carried
    /// modules keep their own params and data, so they are sent as bare
    /// `{slot, type}` entries: the audio thread parses only the cables and
    /// the new modules, not every sequencer step of the song.
    pub fn to_live_value(&self, carry: &[(u32, u32)]) -> Value {
        self.value(carry)
    }

    fn value(&self, carry: &[(u32, u32)]) -> Value {
        let carried = |slot: u32| carry.iter().any(|&(_, new)| new == slot);
        let n = |x: u32| Value::Number(f64::from(x));
        let obj = |fields: Vec<(&str, Value)>| {
            Value::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
        };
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
                    _ => None,
                };
                if carried(m.slot) {
                    let mut fields = vec![("slot", n(m.slot)), ("type", Value::from(m.kind))];
                    fields.extend(modulation);
                    fields.extend(bypass);
                    return obj(fields);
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
                // Sequencers always carry `data` (the web app's format).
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
                obj(fields)
            })
            .collect();
        let cables = self
            .cables
            .iter()
            .map(|&(from, to)| obj(vec![("from", endpoint(from)), ("to", endpoint(to))]))
            .collect();
        let (slot, l, r) = self.output;
        let mut fields = vec![
            ("tempo", Value::Number(self.tempo)),
            ("modules", Value::Array(modules)),
            ("cables", Value::Array(cables)),
            (
                "output",
                Value::Array(vec![n(slot), Value::from(l), Value::from(r)]),
            ),
        ];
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
        if !carry.is_empty() {
            let pairs = carry
                .iter()
                .map(|&(old, new)| Value::Array(vec![n(old), n(new)]))
                .collect();
            fields.push(("carry", Value::Array(pairs)));
        }
        obj(fields)
    }

    /// The patch as JSON text.
    pub fn to_json(&self) -> String {
        use alloc::string::ToString;
        self.to_value().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Song;

    #[test]
    fn steps_encode_to_the_engine_record_layout() {
        let song = Song::factory();
        let kick = &song.tracks()[0];
        let tune = kick.target_descriptor().param_index("kick_tune").unwrap() as f64;
        let step = Step {
            chance: 0.25,
            condition: 22,
            ratchet: 3,
            micro: 0.1,
            locks: vec![("kick_tune".to_owned(), 60.0)],
            ..Step::new(0.5)
        };
        assert_eq!(
            encode_step(kick, &step),
            [
                0.0, 0.5, 0.25, 0.1, 0.5, 22.0, 3.0, tune, 60.0, -1.0, 0.0, -1.0, 0.0, -1.0, 0.0
            ]
        );
        let bass = song.tracks().iter().find(|t| t.name == "Bass").unwrap();
        assert_eq!(
            encode_step(bass, &Step::on_note(1.0, 12))[0],
            -2.25 + 12.0 / 12.0
        );
        // A chord's notes follow the locks, padded with unused zeros.
        let minor = Step {
            chord: vec![3, 7],
            ..Step::on_note(1.0, 12)
        };
        assert_eq!(encode_step(bass, &minor)[15..], [3.0, 7.0, 0.0, 0.0, 0.0]);
        assert_eq!(step_offset(2, 5), 133);
    }

    #[test]
    fn accent_round_trips_and_boosts_only_the_compiled_trigger() {
        let mut song = Song::factory();
        let step = Step {
            accent: true,
            ..Step::new(0.6)
        };
        crate::Command::SetStep {
            track: 0,
            pattern: 0,
            step: 0,
            value: Some(step),
        }
        .apply(&mut song)
        .unwrap();
        let reloaded = Song::from_json(&song.to_json()).unwrap();
        let track = &reloaded.tracks()[0];
        let step = track.patterns[0][0].as_ref().unwrap();
        assert_eq!(step.velocity, 0.6);
        assert!(step.accent);
        assert_eq!(encode_step(track, step)[1], 0.75);
    }

    #[test]
    fn an_accent_circuit_receives_the_step_accent_as_its_first_lock() {
        let mut song = Song::factory();
        let bass = song.tracks().iter().position(|t| t.name == "Bass").unwrap();
        crate::Command::Topology(crate::TopologyEdit::ReplaceInstrument {
            block: song.tracks()[bass].target,
            module: "confu.acid",
        })
        .apply(&mut song)
        .unwrap();
        let track = &song.tracks()[bass];
        let d = track.target_descriptor();
        let accented = d.param_index(ACCENT_PARAM).unwrap() as f64;
        let cutoff = d.param_index("cutoff").unwrap() as f64;
        let step = Step {
            accent: true,
            locks: vec![("cutoff".to_owned(), 900.0)],
            ..Step::on_note(0.8, 3)
        };
        let record = encode_step(track, &step);
        assert_eq!(record[7..11], [accented, 1.0, cutoff, 900.0]);
        // Unaccented: no accent lock, the user's lock comes first.
        let plain = Step {
            accent: false,
            ..step
        };
        assert_eq!(encode_step(track, &plain)[7..9], [cutoff, 900.0]);
    }

    #[test]
    fn only_steps_that_exist_are_written() {
        let patch = compile(&Song::factory());
        let kick = patch.modules.iter().find(|m| m.slot == 0).unwrap();
        let offsets: Vec<u32> = kick.data.iter().map(|(o, _)| *o).collect();
        assert_eq!(offsets, [0, 4, 8, 12, 15]);
        assert_eq!(kick.data[0].1.len(), seq::FIELDS - seq::CHORD);
    }
}
