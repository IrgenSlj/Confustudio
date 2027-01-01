//! Project → [`Patch`]: what the engine runs.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::few::{keyed, sort_few, sort_few_by};
use confu_modules::{lfo, mixer, seq};
use confu_sdk::{Meter, ModuleFactory, Over, PPQ, ParamDescriptor, Signature};

pub use confu_graph::{
    Endpoint, HELD, Lane, Modulation, Module, Patch, Route, adds_latency, bypass_code, has_trails,
};

use crate::automation::{Curves, Drawing, Knot, Then, traced};
use crate::key::KeySource;
use crate::project::{
    FILL, MAX_LOCKS, Pattern, PatternId, Project, Region, Row, SONG_ROWS, Song, SongId, Sound,
    Step, SwingGrid, Track, descriptor,
};
use crate::topology::{Block, BlockId, audio_outputs, stereo_input};

/// What the engine plays: a song's tempo, swing and rows, and the pattern
/// it plays outside song mode. Transport state, never saved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cue {
    /// The song.
    pub song: SongId,
    /// The pattern.
    pub pattern: PatternId,
    /// Song mode: the song's rows play in place of the pattern, while it
    /// has any. Joining and leaving wait for the loop end.
    pub song_mode: bool,
}

impl Cue {
    /// The first song and the first pattern, in display order.
    pub fn first(project: &Project) -> Self {
        Self {
            song: project.songs()[0].id,
            pattern: project.patterns()[0].id,
            song_mode: false,
        }
    }

    /// The first song, with its arrangement enabled.
    pub fn arrangement(project: &Project) -> Self {
        Self {
            song_mode: true,
            ..Self::first(project)
        }
    }

    /// The pattern it starts with: the first row's in song mode, else its own.
    pub fn starts(self, project: &Project) -> PatternId {
        let (song, pattern) = self.resolve(project);
        let row = song.rows.first().filter(|_| self.song_mode);
        row.map_or(pattern.id, |row| row.pattern)
    }

    /// The row of its song that plays at `ticks`, and the sixteenths since it
    /// began; none outside song mode.
    pub fn section(self, project: &Project, ticks: f64) -> Option<(usize, f64)> {
        let (song, _) = self.resolve(project);
        if !self.song_mode || song.rows.is_empty() {
            return None;
        }
        let mut since = ticks.max(0.0) % self.ticks(project);
        for (r, row) in song.rows.iter().enumerate() {
            let long = row.ticks(song);
            if since < long {
                return Some((r, since / seq::step_ticks(1.0)));
            }
            since -= long;
        }
        None
    }

    /// The signatures it plays through: the rows' in song mode, else the
    /// pattern's.
    pub fn meter(self, project: &Project) -> Meter {
        let (song, pattern) = self.resolve(project);
        if self.song_mode && !song.rows.is_empty() {
            let of = |row: &Row| (row.bars, row.signature.unwrap_or(song.signature));
            Meter::new(song.rows.iter().map(of))
        } else {
            song.signature_of(pattern.id).into()
        }
    }

    /// How long it plays before it starts over, in ticks: the song's rows in
    /// song mode, else the pattern's longest track.
    pub fn ticks(self, project: &Project) -> f64 {
        let (song, pattern) = self.resolve(project);
        if self.song_mode && !song.rows.is_empty() {
            return song.rows.iter().map(|row| row.ticks(song)).sum();
        }
        let steps = pattern.tracks.values().map(|s| s.length).max();
        f64::from(steps.unwrap_or(1)) * seq::step_ticks(1.0)
    }

    /// [`Self::ticks`] in seconds, at the song's tempo.
    pub fn seconds(self, project: &Project) -> f64 {
        self.ticks(project) * 60.0 / (PPQ * self.resolve(project).0.tempo)
    }

    /// The song and the pattern's sequences; a song or pattern no longer in
    /// the project falls back to the first.
    fn resolve(self, project: &Project) -> (&Song, &Pattern) {
        let song = project.song(self.song).unwrap_or(&project.songs()[0]);
        let pattern = project
            .pattern(self.pattern)
            .unwrap_or(&project.patterns()[0]);
        (song, pattern)
    }
}

/// The points of `p`'s curve as the engine follows them over a loop of
/// `length` steps; the others never play.
fn followed(p: &ParamDescriptor, knots: &[Knot], length: f64) -> Vec<[f64; 3]> {
    let within = knots.partition_point(|k| k.at < length);
    (traced(p, &knots[..within]).iter())
        .map(|b| [b.at, b.value, b.tension])
        .collect()
}

/// The lane, still without points, of a block's param, and how long it plays.
type Placed<'a> = dyn Fn(BlockId, &str) -> Option<(Lane, f64)> + 'a;

/// What modulates each slot's params: the curves of the sections of `song`
/// and of every pattern, which the track of [`Project::clock`] picks and
/// places, and the routes.
fn modulation(
    project: &Project,
    song: &Song,
    bank: &[&Pattern],
    slots: &BTreeMap<BlockId, u32>,
) -> BTreeMap<u32, Vec<Modulation>> {
    let mut out: BTreeMap<u32, Vec<Modulation>> = BTreeMap::new();
    let mut draw = |curves: &Curves, pattern: Option<PatternId>, place: &Placed| {
        for (&block, curves) in curves {
            // A missing pedal has no slot.
            let Some(&slot) = slots.get(&block) else {
                continue;
            };
            let entries = out.entry(slot).or_default();
            // The sequencers play FILL.
            let fill = |param: &str| block == project.topology.mixer && param == FILL;
            let played = |(param, drawing): &(&alloc::string::String, &Drawing)| {
                !drawing.off && !fill(param)
            };
            for (param, drawing) in curves.iter().filter(played) {
                let Some((lane, length)) = place(block, param) else {
                    continue;
                };
                let every = pattern.and_then(|p| song.round(p, drawing.every));
                let length = every.map_or(length, |steps| length.min(steps.into()));
                let points = (project.drawable(block, param))
                    .map_or(Vec::new(), |p| followed(p, &drawing.points, length));
                if points.is_empty() {
                    continue;
                }
                let lane = Lane {
                    every,
                    points,
                    ..lane
                };
                match entries.iter_mut().find(|m| m.param == *param) {
                    Some(entry) => entry.lanes.push(lane),
                    None => entries.push(Modulation {
                        param: param.clone(),
                        seq: None,
                        lanes: vec![lane],
                        sources: Vec::new(),
                    }),
                }
            }
        }
    };
    let lane = |pattern, over, clock: BlockId| Lane {
        pattern,
        over,
        seq: Some(slots[&clock]),
        every: None,
        points: Vec::new(),
    };
    // The sections first, then the patterns, each in order, as the engine
    // wants them.
    for (r, row) in song.rows.iter().take(SONG_ROWS).enumerate() {
        let length = row.ticks(song) / seq::step_ticks(1.0);
        draw(&row.curves, None, &|block, param| {
            let clock = project.clock(block, param, row.pattern)?;
            Some((lane(r as u8, Over::Section, clock), length))
        });
    }
    for pattern in bank {
        draw(&pattern.curves, Some(pattern.id), &|block, param| {
            let clock = project.clock(block, param, pattern.id)?;
            let track = project.tracks.iter().find(|t| t.seq == clock)?;
            // Where a section gives the clock another pattern, a mix's curve
            // still goes by the section's.
            let astray = |row: &Row| row.plays(clock) != row.pattern;
            let shared = !project.owns(track, block, param) && song.rows.iter().any(astray);
            let over = if shared { Over::Shared } else { Over::Pattern };
            let length = f64::from(pattern.tracks[&clock].length);
            Some((lane(pattern_index(pattern), over, clock), length))
        });
    }
    for route in &project.topology.routes {
        // A missing pedal has no slot.
        let Some(&slot) = slots.get(&route.to) else {
            continue;
        };
        let entries = out.entry(slot).or_default();
        let source = ((slots[&route.from], route.output), route.amount);
        match entries.iter_mut().find(|m| m.param == route.param) {
            Some(entry) => entry.sources.push(source),
            None => entries.push(Modulation {
                param: route.param.clone(),
                seq: None,
                lanes: Vec::new(),
                sources: vec![source],
            }),
        }
    }
    out.retain(|_, entries| !entries.is_empty());
    out
}

/// A pattern's number in the sequencers.
fn pattern_index(pattern: &Pattern) -> u8 {
    u8::try_from(pattern.id.0).expect("pattern IDs fit the sequencer")
}

/// The fills `pattern` plays by itself, as every sequencer takes them: the
/// steps of its longest loop on which its curve holds FILL.
fn fills(project: &Project, song: &Song, pattern: &Pattern) -> Option<(u32, Vec<f64>)> {
    let fill = (project.topology.mixer, FILL);
    let drawing = pattern.curve(fill.0, fill.1).filter(|d| !d.off)?;
    let every = song.round(pattern.id, drawing.every);
    let curve = &drawing.points;
    let length = pattern.tracks[&pattern.clock()?].length;
    let held = |step: &u32| {
        // What it is before its first point it is from there on.
        let at = every.map_or(*step, |steps| step % u32::from(steps));
        let next = curve.partition_point(|k| k.at <= f64::from(at));
        matches!(curve[next.max(1) - 1].then, Then::Hold(v) if v >= 0.5)
    };
    let steps: Vec<f64> = (0..length).filter(held).map(f64::from).collect();
    let data = core::iter::once(f64::from(length)).chain(steps.iter().copied());
    let offset = seq::FILL_BASE as u32 + pattern.id.0;
    (!steps.is_empty()).then(|| (offset, data.collect()))
}

/// Where the sections of `song` change FILL, as every sequencer takes it.
fn song_fills(project: &Project, song: &Song) -> Option<(u32, Vec<f64>)> {
    let rows = song.rows.iter().enumerate();
    let data: Vec<f64> = rows
        .filter_map(|(r, row)| Some((r, row.curves.get(&project.topology.mixer)?.get(FILL)?)))
        .filter(|(_, drawing)| !drawing.off)
        .flat_map(|(r, drawing)| drawing.points.iter().map(move |k| (r, k)))
        .flat_map(|(r, k)| {
            let state = match k.then {
                Then::Hold(v) => f64::from(u8::from(v >= 0.5)),
                _ => 2.0,
            };
            [r as f64, k.at, state]
        })
        .collect();
    (!data.is_empty()).then_some((seq::SONG_FILL_BASE as u32, data))
}

/// The registry descriptor a compiled module was made from.
pub fn module_descriptor(module: &Module) -> &'static confu_sdk::ModuleDescriptor {
    confu_modules::MODULES
        .descriptor(module.kind)
        .or_else(|| descriptor(module.kind))
        .expect("compiled patches only use registered modules")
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

/// The engine's record of the hits `step` keeps: each its time, its pitch
/// in octaves from the step's, its velocity and its length.
pub fn encode_hits(step: &Step) -> Vec<f64> {
    (step.hits.iter())
        .flat_map(|h| [h.time, f64::from(h.note) / 12.0, h.velocity, h.length])
        .collect()
}

/// Sequencer data offset of step `i` of `pattern`. A pattern's ID is its
/// sequencer slot.
pub fn step_offset(pattern: PatternId, i: usize) -> u32 {
    (pattern.0 as usize * seq::STEPS + i) as u32
}

/// Sequencer data offset of song row `r`.
pub fn row_offset(r: usize) -> u32 {
    (seq::SONG_BASE + r) as u32
}

/// Compiles a project into the patch the engine runs, playing `cue`.
pub fn compile(project: &Project, cue: Cue) -> Patch {
    compile_as(project, cue, false)
}

/// [`compile`] for playing live: every pedal that adds latency is held back,
/// so a press sounds as soon as its instrument and the device allow. Never
/// for a render or a save.
pub fn compile_live(project: &Project, cue: Cue) -> Patch {
    compile_as(project, cue, true)
}

/// The pedals [`compile_live`] holds back that would sound otherwise, in
/// chain order.
pub fn held_back(project: &Project) -> impl Iterator<Item = Block> {
    (project.topology().blocks()).filter(|block| adds_latency(block.module) && !block.bypass)
}

fn compile_as(project: &Project, cue: Cue, live: bool) -> Patch {
    let held = |block: &Block| live && adds_latency(block.module);
    let (song, cued) = cue.resolve(project);
    let slots = slots(project);
    // Sequencer data in slot order, whatever the bank's display order.
    let mut bank: Vec<_> = project.patterns.iter().collect();
    sort_few_by(&mut bank, |a, b| a.id > b.id);
    let mut modules: Vec<Module> = project
        .tracks
        .iter()
        .map(|t| {
            let mut steps = Vec::new();
            for p in &bank {
                let played = p.tracks[&t.seq].played(t);
                steps.extend(played.map(|(i, s)| (step_offset(p.id, i), s)));
            }
            let hits = (steps.iter())
                .filter(|(_, step)| !step.hits.is_empty())
                .map(|(at, step)| (seq::HITS_BASE as u32 + at, encode_hits(step)));
            let steps = (steps.iter()).map(|(at, step)| (*at, encode_step(t, step)));
            // Every pattern's length, so any of them can play next; an ID
            // the bank skips gets 0 and is never played.
            let mut lengths = vec![0.0; bank.last().map_or(0, |p| p.id.0 as usize + 1)];
            for p in &bank {
                lengths[p.id.0 as usize] = f64::from(p.tracks[&t.seq].length);
            }
            let lengths = (seq::LENGTH_BASE as u32, lengths);
            let rows = song
                .rows
                .iter()
                .take(SONG_ROWS)
                .enumerate()
                .map(|(r, row)| {
                    let own = row.plays(t.seq);
                    let mut values = vec![f64::from(own.0), f64::from(row.bars)];
                    let eighths = row.signature.unwrap_or(song.signature).eighths();
                    if eighths != Signature::COMMON.eighths() || own != row.pattern {
                        values.push(eighths.into());
                    }
                    if own != row.pattern {
                        values.push(f64::from(row.pattern.0));
                    }
                    (row_offset(r), values)
                });
            let swing = project.swing(song, t);
            let mut params = keyed([("swing".to_owned(), swing)].into_iter());
            if song.grid == SwingGrid::Eighth {
                params.insert("grid".to_owned(), 1.0);
            }
            // Pattern 0 is the sequencer's default: leave it unsaid.
            if cued.id.0 != 0 {
                params.insert("pattern".to_owned(), f64::from(cued.id.0));
            }
            if cue.song_mode && !song.rows.is_empty() {
                params.insert("song".to_owned(), 1.0);
            }
            Module {
                slot: slots[&t.seq],
                kind: "confu.seq",
                params,
                data: (steps.chain([lengths]).chain(rows).chain(hits))
                    .chain(bank.iter().filter_map(|p| fills(project, song, p)))
                    .chain(song_fills(project, song))
                    .collect(),
                modulation: Vec::new(),
                bypass: 0,
                fine: 0.0,
            }
        })
        .collect();
    let routing = project.topology();
    let mut modulated = modulation(project, song, &bank, &slots);
    // A missing pedal is a hole in its chain: no slot, no module.
    modules.extend(routing.blocks().filter(|b| !b.is_missing()).map(|block| {
        let mut params = project.params.get(&block.id).cloned().unwrap_or_default();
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
            let default = project.parameter_default(block.id, p);
            if default != f64::from(p.default) {
                params.entry(p.id.to_owned()).or_insert(default);
            }
        }
        Module {
            slot: slots[&block.id],
            kind: block.module,
            params,
            data: {
                let mut data = match project.sound_of(block.id) {
                    Some(sound) => sound_data(project, &project.sounds[&sound]),
                    None => own_data(project, &block),
                };
                let keys = plays(project, &block).and_then(|t| project.tuning(song.id, t));
                data.extend(keys.map(|tuning| (confu_sdk::TUNING, tuning.table())));
                data
            },
            modulation: modulated.remove(&slots[&block.id]).unwrap_or_default(),
            // A return's pedal is bypassed in its wiring (see below): its
            // send is the input, so passing it through would add it dry.
            bypass: if held(&block) {
                HELD
            } else if routing.is_return(block.id) {
                0
            } else {
                bypass_code(block.module, block.bypass, block.trails)
            },
            fine: tuning(project, &block),
        }
    }));
    sort_few_by(&mut modules[project.tracks.len()..], |a, b| a.slot > b.slot);

    let mut cables: Vec<_> = project
        .tracks
        .iter()
        .map(|t| ((slots[&t.seq], "events"), (slots[&t.target], "events")))
        .collect();
    for modulator in &routing.modulators {
        let to = slots[&modulator.block.id];
        let heard = (project.tracks.iter()).find(|t| t.seq == modulator.track);
        let track = heard.expect("validated track");
        cables.push(((slots[&track.seq], "events"), (to, "events")));
        // A kit's lanes share their instrument, and what the pads play into
        // it may be another lane's.
        let lanes = project.tracks.iter().filter(|t| t.target == track.target);
        if lanes.count() == 1 {
            cables.push(((slots[&track.target], "notes"), (to, "notes")));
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
            let inputs: Vec<Endpoint> = if pedal.bypass {
                Vec::new()
            } else {
                let (l, r) = stereo_input(d).expect("validated return pedal");
                vec![(slot, l), (slot, r)]
            };
            let (left, right) = outputs(*pedal, &slots);
            let output = (!held(pedal)
                && (!pedal.bypass || has_trails(pedal.module) && pedal.trails))
                .then(|| (left, right.unwrap_or(left)));
            Some((r.send, inputs, output))
        })
        .collect();
    let mut voices: Vec<_> = routing.voices.iter().collect();
    sort_few_by(&mut voices, |a, b| a.channel > b.channel);
    // The end of each voice's chain, by instrument: a track's sound.
    let mut ends = BTreeMap::new();
    // Mono voices that their inserts made stereo keep the mono pan law.
    let mut origin = [0.0; mixer::CHANNELS];
    for voice in voices {
        let mut outputs = outputs(voice.instrument, &slots);
        let mono = outputs.1.is_none();
        wire_chain(&mut cables, &mut outputs, &voice.effects, &slots);
        if mono && outputs.1.is_some() {
            origin[voice.channel] = 1.0;
        }
        ends.insert(voice.instrument.id, outputs);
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
        let rights = mixer::bus_rights(index).expect("groups validated");
        let strip = slots[&group.strip.id];
        cables.extend([
            (source.0, (strip, "l")),
            (source.1.expect("bus chains are stereo"), (strip, "r")),
            ((strip, "l"), (bus, "l")),
            ((strip, "r"), (bus, "r")),
        ]);
        for (send, inputs, _) in &returns {
            let ports = mixer::send_ports(*send).expect("validated send");
            for (port, member) in ports.into_iter().zip([sends[*send], rights[*send]]) {
                cables.push(((mix, member), (strip, port)));
            }
            let sides = ports.into_iter().zip(inputs);
            cables.extend(sides.map(|(port, &input)| ((strip, port), input)));
        }
    }
    cables.extend([((mix, "l"), (bus, "l")), ((mix, "r"), (bus, "r"))]);
    for (send, inputs, output) in &returns {
        let ports = mixer::send_ports(*send).expect("validated send");
        let sides = ports.into_iter().zip(inputs);
        cables.extend(sides.map(|(port, &input)| ((mix, port), input)));
        if let Some((l, r)) = *output {
            let master = &confu_modules::master::DESCRIPTOR;
            let (ml, mr) = (
                master.inputs[2 + 2 * send].id,
                master.inputs[3 + 2 * send].id,
            );
            cables.extend([(l, (bus, ml)), (r, (bus, mr))]);
        }
    }

    // A pedal with a key hears its key track's notes, or a sound.
    for effect in routing.inserts().filter(|e| !e.is_missing()) {
        let to = slots[&effect.id];
        let sound = match effect.key {
            Some(KeySource::Notes(track)) => {
                cables.push(((slots[&track], "events"), (to, "events")));
                None
            }
            Some(KeySource::Sound(id)) => {
                let track = project.tracks.iter().find(|t| t.seq == id);
                track.and_then(|t| ends.get(&t.target)).copied()
            }
            Some(KeySource::Return(send)) => (returns.iter())
                .find(|r| r.0 == send)
                .and_then(|r| r.2)
                .map(|(l, r)| (l, Some(r))),
            None => None,
        };
        if let Some((l, r)) = sound {
            cables.extend([(l, (to, "key_l")), (r.unwrap_or(l), (to, "key_r"))]);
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
    let midi = project.tracks.iter().map(|t| route(t, &slots)).collect();
    Patch {
        assets: keyed((project.sounding()).map(|sample| (sample.hash.clone(), sample.bytes))),
        tempo: song.tempo,
        meter: cue.meter(project),
        slots,
        modules,
        cables,
        output: (output.0.0, output.0.1, right.1),
        cue: None,
        record: None,
        input: None,
        midi,
    }
}

/// The cents its track tunes `block`, an instrument, by.
fn tuning(project: &Project, block: &Block) -> f64 {
    plays(project, block).map_or(0.0, |track| track.fine)
}

/// The track whose notes `block`, an instrument, plays, if they can be tuned.
fn plays<'a>(project: &'a Project, block: &Block) -> Option<&'a Track> {
    let mut tracks = project.tracks.iter();
    tracks.find(|t| t.target == block.id && t.tunes())
}

/// How MIDI input plays `track`: on its instrument, from the channel it
/// claims, a drum track as its own voice on every key and a kit from C2 up,
/// where pad boxes start. A keyboard's modulation wheel is the stick pushed
/// to the right.
fn route(track: &Track, slots: &BTreeMap<BlockId, u32>) -> Route {
    Route {
        track: track.seq,
        slot: slots[&track.target],
        channel: track.midi_channel,
        pitch: track.voice(),
        up: if track.kind == crate::TrackKind::Kit {
            2.0
        } else {
            0.0
        },
        wheel: track.pushed(crate::stick::Way::Right),
    }
}

/// The engine slot [`compile`] gives the block or track sequencer `id`,
/// if `project` has it; for a frame's lookup, without allocating.
pub fn slot_of(project: &Project, id: BlockId) -> Option<u32> {
    let ids = || {
        (project.topology().blocks())
            .filter(|block| !block.is_missing())
            .map(|block| block.id)
            .chain(project.tracks().iter().map(|track| track.seq))
    };
    let below = ids().filter(|&other| other < id).count();
    ids()
        .any(|other| other == id)
        .then(|| u32::try_from(below).expect("slots fit the engine"))
}

pub(crate) fn slots(project: &Project) -> BTreeMap<BlockId, u32> {
    let mut ids: Vec<_> = project
        .topology()
        .blocks()
        .filter(|block| !block.is_missing())
        .map(|block| block.id)
        .chain(project.tracks().iter().map(|track| track.seq))
        .collect();
    sort_few(&mut ids);
    keyed(ids.into_iter().zip(0..))
}

fn outputs(block: Block, slots: &BTreeMap<BlockId, u32>) -> (Endpoint, Option<Endpoint>) {
    let mut ports = audio_outputs(descriptor(block.module).expect("validated module"));
    let slot = slots[&block.id];
    (
        (slot, ports.next().expect("block has an audio output")),
        ports.next().map(|r| (slot, r)),
    )
}

/// The data a block takes from the song: a modulator's shape, a key's track.
fn own_data(project: &Project, block: &Block) -> Vec<(u32, Vec<f64>)> {
    match project.topology.modulator(block.id) {
        Some(modulator) => {
            let points = modulator.shape.iter().map(|p| [p.at, p.value, p.tension]);
            vec![lfo::write_shape(points)]
        }
        None => key_data(project, block),
    }
}

/// The pieces of `sound`, one entry each, as a sampler reads them
/// ([`confu_modules::sampler`]): the recording's digest in sixteen words, then
/// the pad (-1: the keys), the first and the end frame as two words each
/// (an end of 0: the recording's), the tune and the gain.
fn sound_data(project: &Project, sound: &Sound) -> Vec<(u32, Vec<f64>)> {
    let entry = |region: &Region| {
        let hash = &project.recordings[&region.recording].hash;
        let key = confu_assets::parse_key(hash).expect("validated sample hash");
        let words = key.chunks_exact(2);
        let mut data: Vec<f64> = words
            .map(|p| f64::from(u16::from_le_bytes([p[0], p[1]])))
            .collect();
        data.push(region.pad.map_or(-1.0, f64::from));
        for frame in [region.start, region.end.unwrap_or(0)] {
            data.extend([f64::from(frame & 0xffff), f64::from(frame >> 16)]);
        }
        data.extend([region.tune, region.gain]);
        data
    };
    (0..).zip(sound.regions.iter().map(entry)).collect()
}

/// What a compressor is told of its key: the number of the track whose notes
/// it follows, 0 for a sound, its own or the key's, and -1 for a return that
/// is silent now, which has no cable.
fn key_data(project: &Project, block: &Block) -> Vec<(u32, Vec<f64>)> {
    if block.module != confu_modules::compressor::DESCRIPTOR.id {
        return Vec::new();
    }
    let track = match block.key {
        Some(KeySource::Notes(id)) => (project.tracks.iter())
            .position(|t| t.seq == id)
            .map_or(-1.0, |at| (at + 1) as f64),
        Some(KeySource::Return(send)) => {
            let pedal = (project.topology().return_on(send)).and_then(|r| r.effects.first());
            let sounds = pedal.is_some_and(|p| {
                !p.is_missing() && (!p.bypass || has_trails(p.module) && p.trails)
            });
            if sounds { 0.0 } else { -1.0 }
        }
        Some(KeySource::Sound(_)) | None => 0.0,
    };
    vec![(0, vec![track])]
}

pub(crate) fn wire_chain(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    #[test]
    fn steps_encode_to_the_engine_record_layout() {
        let project = Project::factory();
        let kick = &project.tracks()[0];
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
        let bass = project.tracks().iter().find(|t| t.name == "Bass").unwrap();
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
        assert_eq!(step_offset(PatternId(2), 5), 133);
    }

    #[test]
    fn a_blocks_slot_is_the_one_the_patch_gives_it() {
        let project = Project::factory();
        let slots = slots(&project);
        assert!(slots.len() > 4);
        for (&id, &slot) in &slots {
            assert_eq!(slot_of(&project, id), Some(slot));
        }
        let past = slots.keys().max().unwrap() + 1;
        assert_eq!(slot_of(&project, past), None);
    }

    #[test]
    fn accent_round_trips_and_boosts_only_the_compiled_trigger() {
        let mut project = Project::factory();
        let step = Step {
            accent: true,
            ..Step::new(0.6)
        };
        crate::Command::SetStep {
            track: 0,
            pattern: PatternId(0),
            step: 0,
            value: Some(step),
        }
        .apply(&mut project)
        .unwrap();
        let reloaded = Project::from_json(&project.to_json()).unwrap();
        let track = &reloaded.tracks()[0];
        let steps = &reloaded.sequence(track.seq, PatternId(0)).unwrap().steps;
        let step = steps[0].as_ref().unwrap();
        assert_eq!(step.velocity, 0.6);
        assert!(step.accent);
        assert_eq!(encode_step(track, step)[1], 0.75);
    }

    #[test]
    fn an_accent_circuit_receives_the_step_accent_as_its_first_lock() {
        let mut project = Project::factory();
        let bass = project
            .tracks()
            .iter()
            .position(|t| t.name == "Bass")
            .unwrap();
        crate::Command::Topology(crate::TopologyEdit::ReplaceInstrument {
            block: project.tracks()[bass].target,
            module: "confu.acid",
        })
        .apply(&mut project)
        .unwrap();
        let track = &project.tracks()[bass];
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
        let project = Project::factory();
        let patch = compile(&project, Cue::first(&project));
        let kick = patch.modules.iter().find(|m| m.slot == 0).unwrap();
        let offsets: Vec<u32> = kick.data.iter().map(|(o, _)| *o).collect();
        // The steps, then the one write of the bank's lengths.
        assert_eq!(offsets, [0, 4, 8, 12, 15, seq::LENGTH_BASE as u32]);
        assert_eq!(kick.data[0].1.len(), seq::FIELDS - seq::CHORD);
    }
}
