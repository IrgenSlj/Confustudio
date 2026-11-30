//! Song → `EnginePatch` (the format `confu_engine::Patch::from_json` reads).

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_modules::seq;

use crate::layout::Slot;
use crate::song::{MAX_LOCKS, SONG_ROWS, Song, Step, Track};

/// One end of a cable: slot and port name.
pub type Endpoint = (u32, &'static str);

/// A compiled patch, typed. [`Compiled::to_json`] gives the patch text.
#[derive(Clone, Debug, PartialEq)]
pub struct Compiled {
    /// Beats per minute.
    pub tempo: f64,
    /// Modules in patch order: the tracks' sequencers, then the fixed ones.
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
}

/// The engine's step record for `step` on `track` ([`seq::FIELDS`] values;
/// see `confu_modules::seq`). Locks address the track's instrument by param
/// index.
pub fn encode_step(track: &Track, step: &Step) -> Vec<f64> {
    let d = track.target_descriptor();
    let mut out = vec![
        track.pitch(step),
        step.velocity,
        step.chance,
        step.micro,
        track.gate(),
        f64::from(step.condition),
        f64::from(step.ratchet),
    ];
    let mut locks = step
        .locks
        .iter()
        .filter_map(|(id, v)| Some((d.param_index(id)? as f64, *v)));
    for _ in 0..MAX_LOCKS {
        let (index, value) = locks.next().unwrap_or((-1.0, 0.0));
        out.extend([index, value]);
    }
    debug_assert_eq!(out.len(), seq::FIELDS);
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
                    let values = vec![f64::from(row.pattern), f64::from(row.bars)];
                    (row_offset(r), values)
                });
            CompiledModule {
                slot: t.seq_slot,
                kind: "confu.seq",
                params: BTreeMap::from([("swing".to_owned(), song.swing)]),
                data: steps.chain(rows).collect(),
            }
        })
        .collect();
    modules.extend(Slot::FIXED.iter().map(|&(slot, kind)| CompiledModule {
        slot,
        kind,
        params: song.params.get(&slot).cloned().unwrap_or_default(),
        data: Vec::new(),
    }));

    let mut cables: Vec<_> = song
        .tracks
        .iter()
        .map(|t| ((t.seq_slot, "events"), (t.target, "events")))
        .collect();
    cables.extend([
        ((Slot::DRUMS, "out"), (Slot::MIXER, "ch1")),
        ((Slot::BASS, "out"), (Slot::MIXER, "ch2")),
        ((Slot::LEAD, "out"), (Slot::MIXER, "ch3")),
        ((Slot::MIXER, "l"), (Slot::MASTER, "l")),
        ((Slot::MIXER, "r"), (Slot::MASTER, "r")),
        ((Slot::MIXER, "send_a"), (Slot::DELAY, "in")),
        ((Slot::MIXER, "send_b"), (Slot::REVERB, "in")),
        ((Slot::DELAY, "l"), (Slot::MASTER, "return_a_l")),
        ((Slot::DELAY, "r"), (Slot::MASTER, "return_a_r")),
        ((Slot::REVERB, "l"), (Slot::MASTER, "return_b_l")),
        ((Slot::REVERB, "r"), (Slot::MASTER, "return_b_r")),
        ((Slot::MASTER, "l"), (Slot::PUNCH, "l")),
        ((Slot::MASTER, "r"), (Slot::PUNCH, "r")),
    ]);

    Compiled {
        tempo: song.tempo,
        modules,
        cables,
        output: (Slot::PUNCH, "l", "r"),
    }
}

impl Compiled {
    /// The patch as a JSON value.
    pub fn to_value(&self) -> Value {
        let n = |x: u32| Value::Number(f64::from(x));
        let obj = |fields: Vec<(&str, Value)>| {
            Value::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
        };
        let endpoint = |(slot, port): (u32, &str)| Value::Array(vec![n(slot), Value::from(port)]);
        let modules = self
            .modules
            .iter()
            .map(|m| {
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
                obj(fields)
            })
            .collect();
        let cables = self
            .cables
            .iter()
            .map(|&(from, to)| obj(vec![("from", endpoint(from)), ("to", endpoint(to))]))
            .collect();
        let (slot, l, r) = self.output;
        obj(vec![
            ("tempo", Value::Number(self.tempo)),
            ("modules", Value::Array(modules)),
            ("cables", Value::Array(cables)),
            (
                "output",
                Value::Array(vec![n(slot), Value::from(l), Value::from(r)]),
            ),
        ])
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
            encode_step(bass, &Step::on_row(1.0, 7))[0],
            -2.25 + 12.0 / 12.0
        );
        assert_eq!(step_offset(2, 5), 133);
    }

    #[test]
    fn only_steps_that_exist_are_written() {
        let patch = compile(&Song::factory());
        let kick = patch.modules.iter().find(|m| m.slot == 0).unwrap();
        let offsets: Vec<u32> = kick.data.iter().map(|(o, _)| *o).collect();
        assert_eq!(offsets, [0, 4, 8, 12, 15]);
        assert_eq!(kick.data[0].1.len(), seq::FIELDS);
    }
}
