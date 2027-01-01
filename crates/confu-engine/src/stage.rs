//! Staged graph installs (B2).
//!
//! A [`Stager`] builds the next graph away from the audio thread, one
//! module per [`Staging::step`], so a single-threaded host can spread the
//! work over blocks under a budget and a native host can do it all on a
//! worker. [`Engine::install`] then switches to the finished [`Graph`] whole
//! between blocks: it moves the carried modules into place and swaps
//! vectors, without allocating or freeing, and hands the old graph to a
//! [`Trash`] so the control side drops it.

use super::*;
use crate::latency::{self, Source};
use crate::patch::PatchModule;
use crate::seam::Seam;
use confu_rt::trash::Trash;
use confu_sdk::PortKind;

/// Builds graphs for one engine. Get it from [`Engine::stager`] and keep
/// it on the control side; it remembers the module type in each slot of
/// the last graph it began, so it knows which carried modules can keep
/// running. Graphs must be installed in the order they were begun.
pub struct Stager {
    factory: &'static dyn ModuleFactory,
    prepare: PrepareContext,
    /// Module type in each slot of the graph the next one replaces.
    kinds: Vec<Option<&'static str>>,
    /// Module latency in each slot of the last graph finished.
    latency: Vec<usize>,
}

/// A graph being built. [`Staging::step`] builds one module at a time;
/// [`Staging::finish`] builds the rest.
pub struct Staging {
    factory: &'static dyn ModuleFactory,
    prepare: PrepareContext,
    patch: Patch,
    /// Module latency in each slot of the graph this one replaces.
    old_latency: Vec<usize>,
    /// Next index into `patch.modules` to look at.
    next: usize,
    /// Per slot: the old slot of a module that keeps running.
    carried_from: Vec<Option<usize>>,
    /// Per slot: inputs from the patch's cables.
    wiring: Vec<Wiring>,
    graph: Box<Graph>,
}

/// A graph ready for [`Engine::install`]. After the install it holds what
/// the old graph left behind, for the control side to drop.
pub struct Graph {
    /// New modules in their slots; carried slots fill in at the install.
    slots: Vec<Option<Slot>>,
    carried: Vec<Carried>,
    /// Slots of new modules, to bind resident samples to.
    fresh: Vec<usize>,
    /// Per old slot: where its module moves, for scheduled changes.
    new_for_old: Vec<Option<usize>>,
    order: Vec<usize>,
    output: Option<PatchOutput>,
    cue: Option<PatchOutput>,
    record: Option<PatchOutput>,
    input: Option<PatchInput>,
    /// How late the program output is against the sequencers' clock, and
    /// each slot's.
    latency: usize,
    arrival: Vec<usize>,
    /// Per slot: the frames after the install before its output is whole;
    /// `None` when silence comes first. Filled in at the install.
    whole: Vec<Option<usize>>,
    /// A cycle runs through a latent module (see `latency::compensate`).
    ambiguous: bool,
    tempo: f64,
    meter: Meter,
    /// Keeps the transport running (the patch had `carry`).
    live: bool,
    /// The patch's MIDI routes; the old ones after the install.
    routes: Vec<Route>,
    /// Room for the samples no module uses any more.
    samples: Vec<(Key, Asset)>,
}

/// A running module's new wiring and modulation.
struct Carried {
    from: usize,
    to: usize,
    id: &'static str,
    wiring: Wiring,
    modulation: Vec<Live>,
    bypass: BypassMode,
    fine: f32,
}

#[derive(Default)]
struct Wiring {
    /// Sources of each input port.
    sources: Vec<Vec<Source>>,
    connected_inputs: u64,
    event_sources: Vec<usize>,
    hears: Vec<usize>,
    later: Later,
}

/// Why [`Engine::install`] kept the running graph.
pub enum Refused {
    /// The trash had no room for the old graph: install this one again
    /// after the collector has run.
    Full(Box<Graph>),
    /// The graph carries modules the running graph does not have where it
    /// expects them: it was begun against another graph. It went to the
    /// trash.
    Stale,
}

impl core::fmt::Debug for Refused {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Full(_) => "Full",
            Self::Stale => "Stale",
        })
    }
}

impl Engine {
    /// A stager for graphs that replace the running one. Allocates.
    pub fn stager(&self) -> Stager {
        Stager {
            factory: self.factory,
            prepare: PrepareContext {
                sample_rate: self.sample_rate,
                max_block: self.max_block,
            },
            kinds: self
                .slots
                .iter()
                .map(|s| s.as_ref().map(|s| s.module.descriptor().id))
                .collect(),
            latency: self
                .slots
                .iter()
                .map(|s| s.as_ref().map_or(0, Slot::latency))
                .collect(),
        }
    }

    /// Switches to `graph` between blocks and defers the old graph to
    /// `trash`. Real-time safe: moves and swaps, never allocates or frees.
    ///
    /// With a live graph the transport keeps playing, the carried modules
    /// keep their state, and the tempo glides to the graph's. Otherwise
    /// every module starts fresh and the transport stops at tick 0.
    pub fn install(
        &mut self,
        mut graph: Box<Graph>,
        trash: &mut Trash<Box<Graph>>,
    ) -> Result<(), Refused> {
        let _scope = heap_guard::Scope::enter("Engine::install");
        if !trash.has_room(1) {
            return Err(Refused::Full(graph));
        }
        let fits = self.fits(&graph);
        if fits {
            self.switch(&mut graph);
        }
        let deferred = trash.defer(graph);
        debug_assert!(deferred.is_ok(), "room was checked");
        if fits { Ok(()) } else { Err(Refused::Stale) }
    }

    /// Whether every module `graph` carries is running where it expects.
    fn fits(&self, graph: &Graph) -> bool {
        graph.carried.iter().all(|c| {
            self.slots
                .get(c.from)
                .and_then(Option::as_ref)
                .is_some_and(|s| s.module.descriptor().id == c.id)
        })
    }

    /// Makes `graph` current; `graph` keeps the old one. The caller checked
    /// [`Engine::fits`].
    fn switch(&mut self, graph: &mut Graph) {
        self.ear
            .follow(|slot| graph.new_for_old.get(slot).copied().flatten());
        for c in &mut graph.carried {
            let Some(mut slot) = self.slots[c.from].take() else {
                continue;
            };
            core::mem::swap(&mut slot.sources, &mut c.wiring.sources);
            // A cable that stays keeps the audio inside its delay.
            let lasts = !slot.seam.sums && slot.seam.rests();
            slot.seam.was.fill(None);
            let ports = slot.sources.iter_mut().zip(&mut c.wiring.sources);
            let kinds = slot.module.descriptor().inputs;
            for (port, (new, old)) in ports.enumerate() {
                let audio = kinds[port].kind == PortKind::Audio;
                let mut kept = 0;
                if let [only] = &old[..]
                    && lasts
                    && only.delay.len() == 0
                {
                    let now = graph.new_for_old.get(only.slot).copied().flatten();
                    slot.seam.was[port] = now.map(|now| (now, only.port));
                }
                for n in new {
                    let stays = old.iter_mut().find(|o| {
                        o.port == n.port
                            && graph.new_for_old.get(o.slot).copied().flatten() == Some(n.slot)
                    });
                    match stays {
                        Some(o) if o.delay.len() == n.delay.len() => {
                            kept += 1;
                            core::mem::swap(&mut o.delay, &mut n.delay);
                            n.empty = 0;
                        }
                        Some(o) => {
                            n.empty = n.delay.take_over(&o.delay);
                        }
                        // It is due if this brings sound: see `sew`.
                        None => n.new = audio,
                    }
                }
                slot.seam.due |= audio && kept < old.len();
            }
            core::mem::swap(&mut slot.event_sources, &mut c.wiring.event_sources);
            core::mem::swap(&mut slot.hears, &mut c.wiring.hears);
            c.wiring.later.follow(&slot.later);
            core::mem::swap(&mut slot.later, &mut c.wiring.later);
            slot.connected_inputs = c.wiring.connected_inputs;
            // The host's input comes to it or leaves it.
            let heard = self.input.filter(|to| to.slot == c.from);
            let hears = graph.input.filter(|to| to.slot == c.to);
            let ports = |to: PatchInput| [to.left, to.right];
            slot.seam.due |= heard.map(ports) != hears.map(ports);
            // Modulation always follows the new patch; an unchanged spec
            // keeps its held values, so nothing jumps off-grid.
            let same = slot.modulation.len() == c.modulation.len()
                && slot
                    .modulation
                    .iter()
                    .zip(&c.modulation)
                    .all(|(l, s)| l.spec == s.spec);
            if !same {
                core::mem::swap(&mut slot.modulation, &mut c.modulation);
                slot.stale_modulation = true;
            }
            // The footswitch follows the new patch, fading from where it is.
            if slot.bypass.as_mut().is_some_and(|b| b.set(c.bypass)) {
                slot.module.reset(&slot.effective);
                slot.heard.copy_from_slice(&slot.effective);
                slot.guard.wake(self.frame);
            }
            slot.fine.set(c.fine);
            graph.slots[c.to] = Some(slot);
        }
        core::mem::swap(&mut self.slots, &mut graph.slots);
        core::mem::swap(&mut self.order, &mut graph.order);
        // An external instrument that leaves lets go of its keys.
        for slot in graph.slots.iter_mut().flatten() {
            if let Some(out) = slot.module.midi_out() {
                out.release_all(0);
                self.midi.take(slot.module.as_mut(), self.frame);
            }
        }
        self.input = graph.input;
        self.sew(graph);
        self.output = graph.output;
        core::mem::swap(&mut self.latency, &mut graph.latency);
        core::mem::swap(&mut self.arrival, &mut graph.arrival);
        core::mem::swap(&mut self.latency_ambiguous, &mut graph.ambiguous);
        self.metronome.late = self.latency as u64;
        self.cue = graph.cue;
        self.record = graph.record;
        for &i in &graph.fresh {
            let Some(slot) = self.slots[i].as_mut() else {
                continue;
            };
            slot.module.meter_before_fader(self.prefader);
            for (key, sample) in &self.samples {
                sample.bind(key, slot.module.as_mut());
            }
        }
        // Samples no module uses leave with the old graph.
        let mut i = 0;
        while i < self.samples.len() {
            let key = self.samples[i].0;
            let used = self
                .slots
                .iter()
                .flatten()
                .any(|slot| slot.module.sample_keys().contains(&key));
            if used || graph.samples.len() == graph.samples.capacity() {
                i += 1;
            } else {
                graph.samples.push(self.samples.swap_remove(i));
            }
        }
        core::mem::swap(self.receive.routes(), &mut graph.routes);
        self.meter = graph.meter;
        for slot in self.slots.iter_mut().flatten() {
            slot.module.follow_meter(&self.meter);
        }
        let moved = |slot: usize| {
            let to = graph.new_for_old.get(slot).copied().flatten();
            to.filter(|_| graph.live)
        };
        if let Some(watch) = &mut self.watch {
            watch.follow(moved);
        }
        if let Some(listeners) = &mut self.listeners {
            listeners.follow(moved);
        }
        if graph.live {
            self.live.remap(&graph.new_for_old);
            self.receive.remap(&graph.new_for_old);
            self.scheduled.retain_mut(|s| {
                let Some(new) = graph.new_for_old.get(s.slot).copied().flatten() else {
                    return false;
                };
                s.slot = new;
                true
            });
            if self.transport.tempo != graph.tempo {
                self.song_tempo(graph.tempo);
            }
        } else {
            self.scheduled.clear();
            self.live.clear();
            self.receive.remap(&[]);
            self.transport.playing = false;
            self.transport.tempo = graph.tempo;
            self.transport.anchor_frame = self.frame;
            self.transport.anchor_tick = 0.0;
            self.follow.part();
            self.song_tempo(graph.tempo);
        }
        self.turn_wheels();
    }

    /// Opens the seam of every module that kept running on other cables, for
    /// as long as the new modules above it take to bring their sound.
    fn sew(&mut self, graph: &mut Graph) {
        let Some(last) = self.block.checked_sub(1).filter(|_| graph.live) else {
            // Another song, or nothing heard yet: no sound to carry over.
            for slot in self.slots.iter_mut().flatten() {
                slot.seam.due = false;
            }
            return;
        };
        for &i in &self.order {
            let Some(slot) = self.slots[i].as_ref() else {
                continue;
            };
            let kinds = slot.module.descriptor().inputs;
            let audio = kinds.iter().zip(&slot.sources);
            let audio = audio.filter(|(port, _)| port.kind == PortKind::Audio);
            let (mut late, mut joined) = (None, false);
            for c in audio.flat_map(|(_, sources)| sources) {
                let silent = (self.slots[c.slot].as_ref())
                    .is_none_or(|from| from.silent >> c.port & 1 == 1 && c.delay.holds_silence());
                if let (false, Some(whole)) = (silent, graph.whole[c.slot]) {
                    late = late.max(Some(whole + c.empty));
                    joined |= c.new;
                }
            }
            let fresh = graph.fresh.contains(&i);
            graph.whole[i] = if fresh {
                late.map(|late| late + slot.latency())
            } else {
                Some(0)
            };
            // A new pedal in a running sound begins from silence.
            // So does one that hears the host, which may sound already.
            let hosted = self.input.is_some_and(|to| to.slot == i);
            let begins = fresh && (hosted || late.is_some() && !slot.seam.sums);
            if let Some(slot) = self.slots[i].as_mut()
                && (core::mem::take(&mut slot.seam.due) || joined || begins)
            {
                for was in &mut slot.seam.was {
                    let ahead = |j| self.order.iter().take_while(|&&k| k != i).any(|&k| k == j);
                    *was = was.filter(|&(j, _)| ahead(j));
                }
                slot.sew(last, late.unwrap_or(0));
            }
        }
    }

    /// Stages and switches in one go, dropping the old graph here: the
    /// allocating path behind [`Engine::load`] and [`Engine::replace`].
    pub(crate) fn load_ordered(&mut self, patch: Patch, order: Option<Vec<usize>>) {
        let mut stager = self.stager();
        let staging = stager.begin_ordered(patch, order);
        let mut graph = stager.finish(staging);
        self.switch(&mut graph);
    }
}

impl Stager {
    /// Starts building `patch`. Allocates.
    pub fn begin(&mut self, patch: Patch) -> Staging {
        self.begin_ordered(patch, None)
    }

    /// Builds all of `patch` at once.
    pub fn stage(&mut self, patch: Patch) -> Box<Graph> {
        let staging = self.begin(patch);
        self.finish(staging)
    }

    /// Builds whatever is left of `staging`, then delays every cable so
    /// parallel paths meet in time (B5). Graphs are finished in the order
    /// they were begun. Allocates.
    pub fn finish(&mut self, mut staging: Staging) -> Box<Graph> {
        while staging.step() {}
        let graph = &mut *staging.graph;
        let mut latency = vec![0; graph.slots.len()];
        let mut wiring: Vec<Option<&mut Vec<Vec<Source>>>> =
            (0..graph.slots.len()).map(|_| None).collect();
        for (s, slot) in graph.slots.iter_mut().enumerate() {
            if let Some(slot) = slot {
                latency[s] = slot.latency();
                wiring[s] = Some(&mut slot.sources);
            }
        }
        for c in &mut graph.carried {
            latency[c.to] = staging.old_latency.get(c.from).copied().unwrap_or(0);
            wiring[c.to] = Some(&mut c.wiring.sources);
        }
        let (arrival, ambiguous) = latency::compensate(&graph.order, &latency, &mut wiring);
        // Events off the clock wait for the sound of the slot they enter.
        for (s, slot) in graph.slots.iter_mut().enumerate() {
            if let Some(slot) = slot.as_mut().filter(|s| !s.event_sources.is_empty()) {
                slot.later = Later::new(arrival[s] - latency[s]);
            }
        }
        for c in &mut graph.carried {
            if !c.wiring.event_sources.is_empty() {
                c.wiring.later = Later::new(arrival[c.to] - latency[c.to]);
            }
        }
        graph.latency = graph
            .output
            .and_then(|o| arrival.get(o.slot).copied())
            .unwrap_or(0);
        graph.whole = vec![None; arrival.len()];
        graph.arrival = arrival;
        graph.ambiguous = ambiguous;
        self.latency = latency;
        staging.graph
    }

    fn begin_ordered(&mut self, mut patch: Patch, order: Option<Vec<usize>>) -> Staging {
        let len = slot_span(&patch);
        let mut kinds = vec![None; len];
        let mut ports = vec![0; len];
        let mut sequencers = vec![false; len];
        for m in &patch.modules {
            let d = m.descriptor;
            assert!(
                d.inputs.len() <= u64::BITS as usize && d.outputs.len() <= MAX_PORTS,
                "{} declares more than {MAX_PORTS} ports",
                d.id
            );
            kinds[m.slot] = Some(d.id);
            ports[m.slot] = d.inputs.len();
            sequencers[m.slot] = d.kind == ModuleKind::Sequencer;
        }
        let mut wiring: Vec<Wiring> = ports
            .iter()
            .map(|&n| Wiring {
                sources: (0..n).map(|_| Vec::new()).collect(),
                ..Wiring::default()
            })
            .collect();
        if let Some(to) = patch.input
            && let Some(w) = wiring.get_mut(to.slot)
        {
            w.connected_inputs |= 1 << to.left | 1 << to.right;
        }
        for cable in &patch.cables {
            match *cable {
                Cable::Audio { from, to } => {
                    if let Some(w) = wiring.get_mut(to.0).filter(|w| to.1 < w.sources.len()) {
                        w.sources[to.1].push(Source::new(from));
                        w.connected_inputs |= 1u64 << to.1;
                    }
                }
                Cable::Events { from, to } => {
                    if kinds.get(to).is_some_and(Option::is_some) {
                        wiring[to].event_sources.push(from);
                    }
                }
                Cable::Notes { of, to } => {
                    if kinds.get(to).is_some_and(Option::is_some) {
                        wiring[to].hears.push(of);
                    }
                }
                Cable::Control { .. } => {}
            }
        }

        // A module keeps running when its old slot held the same type.
        let mut carried_from = vec![None; len];
        let mut new_for_old = vec![None; self.kinds.len()];
        for &(from, to) in patch.carry.as_deref().unwrap_or_default() {
            let same = kinds.get(to).copied().flatten().is_some()
                && self.kinds.get(from).copied().flatten() == kinds[to];
            if same && carried_from[to].is_none() && new_for_old[from].is_none() {
                carried_from[to] = Some(from);
                new_for_old[from] = Some(to);
            }
        }
        let carried = patch
            .modules
            .iter()
            .filter_map(|m| {
                Some(Carried {
                    from: carried_from[m.slot]?,
                    to: m.slot,
                    id: m.descriptor.id,
                    wiring: core::mem::take(&mut wiring[m.slot]),
                    modulation: Slot::modulated(m.descriptor, &m.modulation),
                    bypass: m.bypass,
                    fine: m.fine,
                })
            })
            .collect();
        let order = order.unwrap_or_else(|| {
            let sequencer = |i| sequencers[i];
            execution_order(len, &patch.cables, |i| kinds[i].is_some(), sequencer)
        });
        self.kinds = kinds;
        Staging {
            factory: self.factory,
            prepare: self.prepare,
            old_latency: self.latency.clone(),
            next: 0,
            carried_from,
            wiring,
            graph: Box::new(Graph {
                slots: (0..len).map(|_| None).collect(),
                carried,
                fresh: Vec::with_capacity(patch.modules.len()),
                new_for_old,
                order,
                output: patch.output,
                latency: 0,
                arrival: Vec::new(),
                whole: Vec::new(),
                ambiguous: false,
                cue: patch.cue,
                record: patch.record,
                input: patch.input,
                tempo: patch.tempo,
                meter: patch.meter,
                live: patch.carry.is_some(),
                routes: core::mem::take(&mut patch.midi),
                samples: Vec::with_capacity(confu_assets::MAX_PROJECT_SAMPLES),
            }),
            patch,
        }
    }
}

impl Staging {
    /// Builds the next new module: creates, prepares and resets it and
    /// writes its data. `false` once nothing is left to build. Allocates.
    pub fn step(&mut self) -> bool {
        while let Some(m) = self.patch.modules.get(self.next) {
            self.next += 1;
            if self.carried_from[m.slot].is_some() {
                continue;
            }
            let wiring = core::mem::take(&mut self.wiring[m.slot]);
            let slot = Slot::fresh(self.factory, &self.prepare, m, wiring);
            self.graph.slots[m.slot] = Some(slot);
            self.graph.fresh.push(m.slot);
            return true;
        }
        false
    }
}

impl Slot {
    /// How far its output trails its input: nothing for a pedal held back.
    fn latency(&self) -> usize {
        if self.bypass.as_ref().is_some_and(Bypass::held_back) {
            0
        } else {
            self.module.latency_frames()
        }
    }

    /// A new module in its first state, from `m`.
    fn fresh(
        factory: &dyn ModuleFactory,
        prepare: &PrepareContext,
        m: &PatchModule,
        wiring: Wiring,
    ) -> Self {
        let d = m.descriptor;
        let mut module = factory
            .create(d.id)
            .expect("the patch was parsed with this engine's factory");
        module.prepare(prepare);
        module.reset(&m.params);
        let mut fine = Fine::new(d.kind, m.fine);
        for (offset, values) in &m.data {
            if *offset == TUNING as usize {
                fine.tune(values);
            } else {
                module.write_data(*offset, values);
            }
        }
        let latency = module.latency_frames();
        let seam = Seam::new(module.as_ref(), prepare.sample_rate);
        let channels = (0..).take_while(|&c| module.channel_meter(c).is_some());
        Slot {
            channels: channels.map(|_| Channel::default()).collect(),
            module,
            params: m.params.clone(),
            beneath: vec![None; m.params.len()],
            hands: vec![false; m.params.len()],
            locks: vec![None; m.params.len()],
            effective: m.params.clone(),
            outputs: vec![vec![0.0; prepare.max_block]; d.outputs.len()],
            inputs: vec![vec![0.0; prepare.max_block]; d.inputs.len()],
            sources: wiring.sources,
            connected_inputs: wiring.connected_inputs,
            event_sources: wiring.event_sources,
            hears: wiring.hears,
            later: wiring.later,
            events_out: Box::default(),
            host_events: Box::default(),
            peak: [0.0; 2],
            guard: Guard::new(
                d.params.iter().map(|p| p.default).collect(),
                &m.params,
                prepare.sample_rate,
            ),
            modulation: Slot::modulated(m.descriptor, &m.modulation),
            pushes: Pushes::default(),
            stale_modulation: true,
            fresh: true,
            bypass: (d.kind == ModuleKind::Effect || m.bypass == BypassMode::Held)
                .then(|| Bypass::new(d, m.bypass, prepare.sample_rate, prepare.max_block, latency))
                .flatten(),
            fine,
            repeat: NoteRepeat::default(),
            seam,
            heard: m.params.clone(),
            silent: 0,
            zeroed: false,
            still: u64::MAX,
            activity: Activity::Active,
            step: None,
        }
    }
}
