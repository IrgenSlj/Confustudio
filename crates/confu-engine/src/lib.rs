//! The realtime engine: owns time, the module graph and DSP.
//!
//! - **Graph.** Modules live in numbered slots and connect by `(slot, port)`.
//!   Execution follows a topological order computed when the patch loads; a
//!   cable that closes a cycle reads the previous block (one block of delay).
//! - **Events.** Sequencers write events into their output queue; event
//!   cables deliver them to instruments in the same block (sequencers run
//!   first). Live notes carry the engine frame they belong to and wait for
//!   the block that holds it ([`Engine::live`]). Every queue is sorted by
//!   offset, and instruments split their rendering at offsets, so timing is
//!   sample-accurate.
//! - **Transport.** Tempo, play state and an anchored tick clock
//!   ([`Transport`]), so musical timing never depends on block slicing.
//! - **Realtime.** [`Engine::process`], [`Engine::install`] and every
//!   setter never allocate or free. A [`Stager`] builds the next graph off
//!   the audio thread; [`Engine::load`] stages and installs in one call.

#![forbid(unsafe_code)]

pub mod bypass;
pub mod counters;
pub mod guard;
pub mod heap_guard;
pub mod hello;
mod live;
pub mod load;
pub mod metronome;
pub mod midi;
pub mod modulation;
pub mod patch;
pub mod protocol;
mod receive;
pub mod repeat;
mod stage;
pub mod status;

use std::{cmp::Reverse, collections::BinaryHeap, sync::Arc};

use confu_assets::{Key, MAX_PROJECT_BYTES, Sample};

use confu_sdk::{
    Event, EventKind, EventQueue, Expr, Flags, Module, ModuleDescriptor, ModuleFactory, ModuleKind,
    NoteId, PrepareContext, ProcessContext, Quality, Transport,
};

use bypass::Bypass;
pub use bypass::Mode as BypassMode;
use guard::Guard;
pub use guard::RUNAWAY;
pub use live::LIVE_EVENTS;
pub use load::Step;
pub use midi::{MIDI_QUEUE, MidiEvent};
use modulation::Live;
use repeat::NoteRepeat;

/// The JSON reader patches are parsed with.
pub use confu_json as json;
pub use patch::{Cable, MAX_SLOTS, Patch, PatchOutput, PreparedPatch};
pub use receive::{MIDI_HELD, MIDI_INPUTS, Route};
pub use stage::{Graph, Refused, Stager, Staging};

/// Default largest block, matching the Web Audio render quantum.
pub const DEFAULT_MAX_BLOCK: usize = 128;

/// Most param changes that can wait for their tick at once
/// ([`Engine::schedule`]).
pub const MAX_SCHEDULED: usize = 256;

/// A param change waiting for its musical position.
#[derive(Clone, Copy, Debug)]
struct Scheduled {
    slot: usize,
    param: u16,
    value: f32,
    tick: f64,
}

/// Most ports a module may declare in each direction: the input mask
/// (`connected_inputs`) is 64 bits.
pub const MAX_PORTS: usize = 64;

struct Slot {
    module: Box<dyn Module>,
    /// Base param values, as the host set them.
    params: Vec<f32>,
    /// Per-param overrides from `Lock` events, until `Unlock`.
    locks: Vec<Option<f32>>,
    /// `params` with `locks` applied: what the module sees.
    effective: Vec<f32>,
    /// One buffer per output port.
    outputs: Vec<Vec<f32>>,
    /// One buffer per input port: the sum of its sources.
    inputs: Vec<Vec<f32>>,
    /// Sources of each input port.
    sources: Vec<Vec<(usize, usize)>>,
    connected_inputs: u64,
    /// Slots whose events this slot receives.
    event_sources: Vec<usize>,
    events_out: Box<EventQueue>,
    /// Notes from the host for the next block.
    host_events: Box<EventQueue>,
    /// Peak of the first two outputs since the meters were last read.
    peak: [f32; 2],
    /// Lanes and LFOs on this slot's params (see [`modulation`]).
    modulation: Vec<Live>,
    /// Tick of the last note-on this slot received, for note-retriggered LFOs.
    note_tick: f64,
    /// Modulation changed: evaluate at the next piece, on the grid or not.
    stale_modulation: bool,
    /// Footswitch state of an insert (effects only).
    bypass: Option<Bypass>,
    /// Live notes retriggered on the grid (see [`repeat`]).
    repeat: NoteRepeat,
    /// Bad-audio state (see [`guard`]).
    guard: Guard,
    /// The params the module last processed or was reset with, so a host
    /// change wakes it (see [`Activity`]).
    heard: Vec<f32>,
    /// Output ports whose last block was all zeros, one bit each.
    silent: u64,
    /// The outputs hold +0.0 written for a skipped block.
    zeroed: bool,
    /// What the slot did in the last block.
    activity: Activity,
    /// The overload step last applied to the module (`None`: not yet).
    step: Option<Step>,
}

/// What a slot did in the last block (B11).
///
/// A module that declares itself at rest ([`Module::at_rest`]) is skipped
/// while its inputs are silent, it receives no events or modulation, the
/// params it last heard stand, its footswitch is settled on and the
/// transport is steady. Skipping is exact: the outputs are what processing
/// would have written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    /// Processed with sound or events coming in.
    #[default]
    Active,
    /// Processed with silent inputs and no events: a tail ringing out.
    Tail,
    /// Skipped.
    Asleep,
}

/// The engine.
pub struct Engine {
    /// Makes the modules a patch names.
    factory: &'static dyn ModuleFactory,
    sample_rate: f32,
    max_block: usize,
    slots: Vec<Option<Slot>>,
    order: Vec<usize>,
    output: Option<PatchOutput>,
    cue: Option<PatchOutput>,
    record: Option<PatchOutput>,
    transport: Transport,
    /// The transport of the last block: a change wakes every slot.
    last_transport: Transport,
    /// Idle slots may sleep (B11); off, every slot runs every block.
    sleeping: bool,
    /// What the engine gives up to keep time (B10).
    step: Step,
    frame: u64,
    pending_restart: bool,
    /// Scratch shared by all slots, which render one at a time.
    events_in: Box<EventQueue>,
    /// The current piece's non-param events, rebased to its first sample.
    module_events: Box<EventQueue>,
    /// Ordered by tick. Capacity [`MAX_SCHEDULED`] is reserved up front.
    scheduled: Vec<Scheduled>,
    /// Events lost to full queues since the engine was created.
    dropped_events: u64,
    trips: u32,
    samples: Vec<(Key, Arc<Sample>)>,
    /// Runtime click and count-in, beside the program.
    metronome: metronome::Metronome,
    /// The notes note repeat played, newest last (see [`Engine::repeat_hits`]).
    repeat_log: Box<[RepeatHit; REPEAT_LOG]>,
    /// Hits ever logged; the newest is at `(repeat_logged - 1) % REPEAT_LOG`.
    repeat_logged: u64,
    /// MIDI for host ports until the host drains it, in frame order (H2).
    midi: midi::MidiQueue,
    /// Live notes waiting for their frame.
    live: live::LiveQueue,
    /// Which tracks MIDI in plays, and where its held notes went.
    receive: receive::Receive,
}

/// Grid-line notes the engine remembers for recording.
pub const REPEAT_LOG: usize = 1024;

/// One note a slot's note repeat played on a grid line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RepeatHit {
    /// The instrument's slot.
    pub slot: u32,
    /// Engine frame of the note's start.
    pub frame: u64,
    /// Pitch in octaves, as the host plays it.
    pub pitch: f32,
    /// Velocity 0–1.
    pub velocity: f32,
}

/// A [`RepeatHit`] placed on its sequencer step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RecordedHit {
    /// The note.
    pub hit: RepeatHit,
    /// Pattern index of the step.
    pub pattern: u8,
    /// Step index.
    pub step: u8,
}

impl Engine {
    /// An engine with no modules (it renders silence) that makes modules
    /// with `factory`. Allocates.
    ///
    /// `max_block` is clamped to at least 1.
    pub fn new(factory: &'static dyn ModuleFactory, sample_rate: f32, max_block: usize) -> Self {
        Self {
            factory,
            sample_rate,
            max_block: max_block.max(1),
            slots: Vec::new(),
            order: Vec::new(),
            output: None,
            cue: None,
            record: None,
            transport: Transport {
                sample_rate: f64::from(sample_rate),
                ..Transport::default()
            },
            last_transport: Transport {
                sample_rate: f64::from(sample_rate),
                ..Transport::default()
            },
            sleeping: true,
            step: Step::Full,
            frame: 0,
            pending_restart: false,
            events_in: Box::default(),
            module_events: Box::default(),
            scheduled: Vec::with_capacity(MAX_SCHEDULED),
            dropped_events: 0,
            trips: 0,
            samples: Vec::new(),
            metronome: metronome::Metronome::new(sample_rate, max_block.max(1)),
            repeat_log: Box::new([RepeatHit::default(); REPEAT_LOG]),
            repeat_logged: 0,
            midi: midi::MidiQueue::new(),
            live: live::LiveQueue::new(),
            receive: receive::Receive::new(),
        }
    }

    /// Builds an engine running `patch`. Allocates.
    pub fn with_patch(
        factory: &'static dyn ModuleFactory,
        sample_rate: f32,
        max_block: usize,
        patch: &Patch,
    ) -> Self {
        let mut engine = Self::new(factory, sample_rate, max_block);
        engine.load(patch);
        engine
    }

    /// Replaces everything with `patch`. Allocates and frees: call between
    /// blocks, never inside `process`. A real-time host stages instead
    /// ([`Engine::stager`]) and installs ([`Engine::install`]).
    ///
    /// Without [`Patch::carry`] this is a fresh load: every module starts
    /// from the patch and the transport stops at tick 0. With it, this is a
    /// live edit ([`Engine::replace`]): the listed modules keep running and
    /// the transport continues.
    pub fn load(&mut self, patch: &Patch) {
        self.load_ordered(patch.clone(), None);
    }

    /// Loads a validated graph with its precomputed routing order, like
    /// [`Engine::load`].
    pub fn load_prepared(&mut self, prepared: PreparedPatch) {
        self.load_ordered(prepared.patch, Some(prepared.order));
    }

    /// Swaps in a new graph while playing. Each `(old slot, new slot)` pair
    /// in `carry` moves that module, with its state, params, locks and data,
    /// to its new slot, provided the module type is unchanged; every other
    /// module is built from `patch`, whose param values and data it takes.
    /// Carried modules ignore the patch's params and data: the host sends
    /// records for what changed. The transport keeps playing, and the tempo
    /// changes to the patch's continuously. Scheduled changes follow their
    /// module or are dropped with it. Allocates and frees.
    pub fn replace(&mut self, patch: &Patch, carry: &[(usize, usize)]) {
        let mut patch = patch.clone();
        patch.carry = Some(carry.to_vec());
        self.load_ordered(patch, None);
    }

    /// Whether this canonical asset is already resident.
    pub fn has_sample(&self, key: &Key) -> bool {
        self.samples.iter().any(|(id, _)| id == key)
    }

    /// Check the sample budget before reserving an upload buffer.
    pub fn can_install_sample(&self, bytes: usize) -> bool {
        bytes
            <= MAX_PROJECT_BYTES.saturating_sub(
                self.samples
                    .iter()
                    .map(|(_, sample)| sample.header().pcm_bytes())
                    .sum(),
            )
    }

    /// Publish an immutable asset and bind it to each matching instrument.
    /// Call between engine renders.
    pub fn install_sample(&mut self, key: Key, sample: Sample) -> bool {
        if self.has_sample(&key) {
            return true;
        }
        if self.samples.len() >= MAX_SLOTS || !self.can_install_sample(sample.header().pcm_bytes())
        {
            return false;
        }
        let sample = Arc::new(sample);
        for slot in self.slots.iter_mut().flatten() {
            if slot.module.sample_key() == Some(key) {
                slot.module.bind_sample(Arc::clone(&sample));
            }
        }
        self.samples.push((key, sample));
        true
    }

    /// Sample rate.
    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    /// Largest block `process` renders at once internally.
    pub fn max_block(&self) -> usize {
        self.max_block
    }

    /// What this engine tells its host at boot (F5).
    pub fn hello(&self) -> hello::Hello {
        hello::Hello {
            protocol: protocol::VERSION,
            engine: hello::ENGINE,
            flags: hello::FLAGS,
            sample_rate: self.sample_rate,
            max_block: u32::try_from(self.max_block).unwrap_or(u32::MAX),
            memory_pages: hello::memory_pages(),
            outputs: 2,
            inputs: 0,
        }
    }

    /// Execution order of the occupied slots.
    pub fn order(&self) -> &[usize] {
        &self.order
    }

    /// Descriptor of the module in `slot`.
    pub fn descriptor(&self, slot: usize) -> Option<&'static ModuleDescriptor> {
        self.slot(slot).map(|s| s.module.descriptor())
    }

    /// Current param values of `slot`.
    pub fn params(&self, slot: usize) -> Option<&[f32]> {
        self.slot(slot).map(|s| &s.params[..])
    }

    fn slot(&self, slot: usize) -> Option<&Slot> {
        self.slots.get(slot).and_then(Option::as_ref)
    }

    fn slot_mut(&mut self, slot: usize) -> Option<&mut Slot> {
        self.slots.get_mut(slot).and_then(Option::as_mut)
    }

    /// Steps on an insert's footswitch: the effect fades in or out over
    /// [`bypass::FADE_MS`] (see [`bypass`]). Returns false if `slot` holds no
    /// bypassable effect.
    pub fn set_bypass(&mut self, slot: usize, mode: BypassMode) -> bool {
        let frame = self.frame;
        let Some(s) = self.slot_mut(slot) else {
            return false;
        };
        let Some(b) = s.bypass.as_mut() else {
            return false;
        };
        if b.set(mode) {
            s.module.reset(&s.effective);
            s.heard.copy_from_slice(&s.effective);
            s.guard.wake(frame);
        }
        true
    }

    /// Sets a param immediately, clamping the value to its range and replacing
    /// pending changes for that param. Returns false for an unknown target.
    pub fn set_param(&mut self, slot: usize, index: usize, value: f32) -> bool {
        let Some(s) = self.slot_mut(slot) else {
            return false;
        };
        match s.module.descriptor().params.get(index) {
            Some(p) => {
                s.params[index] = p.clamp(value);
                self.scheduled
                    .retain(|pending| pending.slot != slot || usize::from(pending.param) != index);
                true
            }
            None => false,
        }
    }

    /// Sets a param by id. Returns `false` if the slot or id does not exist.
    pub fn set_param_by_id(&mut self, slot: usize, id: &str, value: f32) -> bool {
        match self.descriptor(slot).and_then(|d| d.param_index(id)) {
            Some(index) => self.set_param(slot, index, value),
            None => false,
        }
    }

    /// Sets a param when the playhead reaches `tick`, on that exact sample
    /// (immediately if the transport is stopped or `tick` has passed). This
    /// is how quantized gestures (a mute on the next bar) land in time.
    /// A new request for the same param and tick replaces the pending value.
    /// Returns `false` for an unknown slot or param, or when
    /// [`MAX_SCHEDULED`] changes are already waiting. Never allocates.
    pub fn schedule(&mut self, slot: usize, index: usize, value: f32, tick: f64) -> bool {
        let known = self
            .descriptor(slot)
            .is_some_and(|d| index < d.params.len());
        let Ok(param) = u16::try_from(index) else {
            return false;
        };
        if !known || !tick.is_finite() {
            return false;
        }
        let end = self.scheduled.partition_point(|p| p.tick <= tick);
        if let Some(pending) = self.scheduled[..end]
            .iter_mut()
            .rev()
            .take_while(|p| p.tick == tick)
            .find(|p| p.slot == slot && p.param == param)
        {
            pending.value = value;
            return true;
        }
        if self.scheduled.len() == MAX_SCHEDULED {
            return false;
        }
        self.scheduled.insert(
            end,
            Scheduled {
                slot,
                param,
                value,
                tick,
            },
        );
        true
    }

    /// Plays or releases a note on `slot` on the next block's first frame,
    /// under the pitch's live id (see [`Engine::live`]).
    pub fn note(&mut self, slot: usize, on: bool, pitch: f32, velocity: f32) -> bool {
        let id = NoteId::live(pitch);
        let kind = if on {
            EventKind::NoteOn {
                id,
                pitch,
                velocity,
            }
        } else {
            EventKind::NoteOff { id, pitch }
        };
        self.live(slot, self.frame, kind)
    }

    /// Shapes the live note at `pitch` on `slot` (see [`Engine::note`]) on
    /// the next block's first frame: `expr` to `value`, absolute. Returns
    /// `false` as [`Engine::live`] does, or for a value that is not finite.
    pub fn note_expr(&mut self, slot: usize, pitch: f32, expr: Expr, value: f32) -> bool {
        let id = NoteId::live(pitch);
        self.live(slot, self.frame, EventKind::NoteExpr { id, expr, value })
    }

    /// Plays a live note event (a start, release, choke or expression) on
    /// `slot` at engine `frame` (see [`Engine::frame`]): a frame already
    /// rendered plays at the next block's start and counts in
    /// [`Engine::late_events`]. A live note lasts at least one frame: a
    /// release stamped on or before its waiting start moves just past it.
    /// Note repeat follows live notes on their frames.
    ///
    /// At most [`LIVE_EVENTS`] events wait at once. A full store loses
    /// starts and expression, never a release: one whose start still waits
    /// takes the start with it, any other plays at the next block's start.
    ///
    /// Returns `false` for an empty slot, another kind of event, a start
    /// with a pitch or velocity that is not finite, or an event the full
    /// store lost. Velocity is clamped to `0..=1`. Never allocates.
    pub fn live(&mut self, slot: usize, frame: u64, kind: EventKind) -> bool {
        let now = self.frame;
        deliver(
            &mut self.slots,
            &mut self.live,
            &self.transport,
            now,
            slot,
            frame,
            kind,
        )
    }

    /// Plays one MIDI 1.0 channel message from input `port` (from 0, below
    /// [`MIDI_INPUTS`]) due at engine `frame`, on the tracks the patch's
    /// routes, the selection and the port's settings pick (see
    /// [`receive`]). Its notes play as live notes ([`Engine::live`]);
    /// controllers, program changes and system messages are left for later.
    /// Never allocates.
    pub fn receive_midi(&mut self, port: u8, frame: u64, message: &[u8]) {
        let Self {
            slots,
            live,
            transport,
            frame: now,
            receive,
            ..
        } = self;
        receive.receive(port, frame, message, &mut |slot, at, kind| {
            deliver(slots, live, transport, *now, slot, at, kind)
        });
    }

    /// Names the selected track, a MIDI route's `track`: MIDI on a channel
    /// no track claims plays it. `None` selects nothing.
    pub fn select_track(&mut self, track: Option<u32>) {
        self.receive.select(track);
    }

    /// Sets whether MIDI input `port` plays notes and its auto channel
    /// (0–15; `None` is omni, the default, as is playing notes). Turning a
    /// port off ends the notes it holds on the next block's first frame: a
    /// host does it when the port's device goes. Returns false for a port
    /// or channel out of range.
    pub fn set_midi_input(&mut self, port: u8, notes: bool, auto: Option<u8>) -> bool {
        let Self {
            slots,
            live,
            transport,
            frame: now,
            receive,
            ..
        } = self;
        receive.set_input(port, notes, auto, *now, &mut |slot, at, kind| {
            deliver(slots, live, transport, *now, slot, at, kind)
        })
    }

    /// MIDI starts lost since the engine was created: more than
    /// [`MIDI_HELD`] held at once, or a full live store.
    pub fn midi_lost(&self) -> u64 {
        self.receive.lost()
    }

    /// Retriggers the live notes held on `slot` every `interval` ticks on
    /// the engine clock, all of them or one at a time as `pattern` says;
    /// `0` turns note repeat off (see [`repeat`]). Returns false if the
    /// slot is empty.
    pub fn set_repeat(&mut self, slot: usize, interval: f32, pattern: repeat::Pattern) -> bool {
        self.slot_mut(slot)
            .map(|s| {
                s.repeat.set_interval(interval);
                s.repeat.set_pattern(pattern);
            })
            .is_some()
    }

    /// Writes module data (see [`Module::write_data`]).
    pub fn write_data(&mut self, slot: usize, offset: usize, data: &[f32]) -> bool {
        self.slot_mut(slot)
            .is_some_and(|s| s.module.write_data(offset, data))
    }

    /// Starts playback from the current position (and cancels a count-in).
    pub fn play(&mut self) {
        self.metronome.cancel();
        if !self.transport.playing {
            let tick = self.position();
            self.transport.playing = true;
            self.anchor(tick);
        }
    }

    /// Stops playback, keeping the position, and releases every note. Also
    /// cancels a count-in.
    pub fn stop(&mut self) {
        self.metronome.cancel();
        if self.transport.playing {
            let tick = self.position();
            self.transport.playing = false;
            self.anchor(tick);
            for s in self.slots.iter_mut().flatten() {
                s.host_events.push(Event::new(0, EventKind::AllNotesOff));
            }
        }
    }

    /// Clicks every beat while playing (runtime only, never in a song).
    pub fn set_click(&mut self, on: bool) {
        self.metronome.enabled = on;
    }

    /// `true` when the beat click is on.
    pub fn click(&self) -> bool {
        self.metronome.enabled
    }

    /// Clicks `beats` beats at the current tempo, then starts playback on
    /// the exact frame the next beat would fall. Ignored while playing; a
    /// `Play` or `Stop` cancels it.
    pub fn count_in(&mut self, beats: u64) {
        if !self.transport.playing {
            self.metronome
                .count_in(self.frame, beats, self.transport.tempo);
        }
    }

    /// `true` while a count-in runs.
    pub fn counting_in(&self) -> bool {
        self.metronome.counting()
    }

    /// The click rendered with the most recent [`Engine::process`] call,
    /// aligned with its output when the call was at most `max_block`
    /// frames. Hosts add it to the monitored output only.
    pub fn click_buffer(&self) -> &[f32] {
        self.metronome.buffer()
    }

    /// Moves the playhead to `tick` (960 per quarter note).
    pub fn seek(&mut self, tick: f64) {
        self.anchor(tick.max(0.0));
    }

    /// Sets the tempo, clamped to [`patch::TEMPO_RANGE`]. The musical position
    /// is continuous across the change.
    ///
    /// While playing, the new segment starts at the last frame already
    /// rendered, whose tick both segments share. A tick at or before it
    /// maps to a frame before the next block and a later one to a frame
    /// inside it or after, so a change never replays or skips a step. A
    /// segment that has rendered nothing yet just takes the new tempo.
    pub fn set_tempo(&mut self, bpm: f64) {
        let bpm = bpm.clamp(patch::TEMPO_RANGE.0, patch::TEMPO_RANGE.1);
        let t = &mut self.transport;
        if !t.playing {
            // Stopped, the anchor tick is the position.
            t.anchor_frame = self.frame;
        } else if !self.pending_restart {
            // Taking the restart renders at least one frame of the segment.
            debug_assert!(t.anchor_frame < self.frame);
            let last = self.frame - 1;
            t.anchor_tick = t.tick_at(last);
            t.anchor_frame = last;
        }
        t.tempo = bpm;
    }

    fn anchor(&mut self, tick: f64) {
        self.transport.anchor_frame = self.frame;
        self.transport.anchor_tick = tick;
        self.pending_restart = true;
    }

    /// `true` while playing.
    pub fn playing(&self) -> bool {
        self.transport.playing
    }

    /// Tempo in BPM.
    pub fn tempo(&self) -> f64 {
        self.transport.tempo
    }

    /// The playhead in ticks. Holds still while stopped.
    pub fn position(&self) -> f64 {
        if self.transport.playing {
            self.transport.tick_at(self.frame)
        } else {
            self.transport.anchor_tick
        }
    }

    /// Frames rendered since the engine was created.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Offset of the first bar line among the most recently rendered frames.
    /// Uses the same anchored tick-to-frame conversion as scheduled controls.
    pub fn last_bar_offset(&self, frames: usize) -> Option<usize> {
        if !self.playing() || frames == 0 {
            return None;
        }
        let transport = self.transport;
        let start = self.frame.saturating_sub(frames as u64);
        let bar_ticks = 4.0 * confu_sdk::PPQ;
        let bar = (transport.tick_at(start) / bar_ticks) as u64 as f64;
        for line in [bar, bar + 1.0] {
            let tick = line * bar_ticks;
            // Before the anchor, frame_of clamps to it. A seek into the
            // middle of a bar must not produce a cue at the seek position.
            if tick < transport.anchor_tick {
                continue;
            }
            let frame = transport.frame_of(tick);
            if (start..self.frame).contains(&frame) {
                return Some((frame - start) as usize);
            }
        }
        None
    }

    /// The output port buffer of a slot. The most recent render's frames
    /// start at index zero. Callers must only read that many frames.
    pub fn output_buffer(&self, slot: usize, port: usize) -> Option<&[f32]> {
        self.slot(slot)?.outputs.get(port).map(Vec::as_slice)
    }

    /// Whether the slot emitted a note-on during the most recent block.
    /// This reflects the sequencer's actual output after timing, chance,
    /// conditions, and mute have been applied.
    pub fn emitted_note_on(&self, slot: usize) -> bool {
        self.slot(slot).is_some_and(|s| {
            s.events_out
                .as_slice()
                .iter()
                .any(|event| matches!(event.kind, EventKind::NoteOn { .. }))
        })
    }

    /// Quantized recording destination in a sequencer's rendered history.
    /// A note struck up to an eighth before a count-in's downbeat records
    /// on the downbeat: players lean into the first note.
    pub fn record_target(&self, slot: usize, frame: u64) -> Option<(u8, u8)> {
        let eighth = (30.0 / self.transport.tempo * f64::from(self.sample_rate)) as u64;
        let frame = match self.metronome.last_start() {
            Some(start) if self.transport.playing && frame < start && start - frame <= eighth => {
                start
            }
            _ => frame,
        };
        self.slot(slot)?.module.record_target(frame)
    }

    /// The notes `slot`'s note repeat played after `since` (an engine
    /// frame), oldest first, each on the step of sequencer `seq` it records
    /// to (as [`Engine::record_target`] places a press). Stops at the first
    /// note whose step is not decided yet: ask again once more has rendered,
    /// with `since` the last frame returned. Notes the sequencer no longer
    /// remembers are passed over. Returns how many of `out` it filled.
    pub fn repeat_hits(
        &self,
        slot: usize,
        seq: usize,
        since: u64,
        out: &mut [RecordedHit],
    ) -> usize {
        let oldest = self.repeat_logged.saturating_sub(REPEAT_LOG as u64);
        let recent = self
            .frame
            .saturating_sub(u64::from(self.sample_rate as u32 / 2));
        let mut n = 0;
        for index in oldest..self.repeat_logged {
            let hit = self.repeat_log[(index % REPEAT_LOG as u64) as usize];
            if hit.slot as usize != slot || hit.frame <= since {
                continue;
            }
            let Some(entry) = out.get_mut(n) else {
                // Full: hand back only whole frames, so a chord split here
                // is asked for again from the frame before it.
                let last = out[n - 1].hit.frame;
                if hit.frame == last && out[0].hit.frame != last {
                    while out[n - 1].hit.frame == last {
                        n -= 1;
                    }
                }
                break;
            };
            match self.record_target(seq, hit.frame) {
                Some((pattern, step)) => {
                    *entry = RecordedHit { hit, pattern, step };
                    n += 1;
                }
                None if hit.frame >= recent => break,
                None => {}
            }
        }
        n
    }

    /// Fundamental frequency of the monitored module.
    pub fn display_pitch(&self, slot: usize) -> f32 {
        self.slot(slot).map_or(0.0, |s| s.module.display_pitch())
    }

    /// Display gain multiplier of the monitored module.
    pub fn display_gain(&self, slot: usize) -> f32 {
        self.slot(slot).map_or(1.0, |s| s.module.display_gain())
    }

    /// A module channel's last-block level (see [`Module::channel_meter`]).
    pub fn channel_meter(&self, slot: usize, channel: usize) -> Option<[f32; 3]> {
        self.slot(slot)
            .and_then(|s| s.module.channel_meter(channel))
    }

    /// Lets idle slots sleep, the default. Off, every slot runs every
    /// block: for measuring what sleep saves and checking it is exact.
    pub fn set_sleeping(&mut self, on: bool) {
        self.sleeping = on;
    }

    /// Sets what the engine gives up to keep time, from the next block
    /// (see [`load`]). Renders leave it at [`Step::Full`].
    pub fn set_step(&mut self, step: Step) {
        self.step = step;
    }

    /// The overload step in force.
    pub fn step(&self) -> Step {
        self.step
    }

    /// What `slot` did in the last block; `None` for an empty slot.
    pub fn activity(&self, slot: usize) -> Option<Activity> {
        self.slot(slot).map(|s| s.activity)
    }

    /// Voices sounding and voices available in `slot`'s instrument;
    /// `(0, 0)` without one.
    pub fn voices(&self, slot: usize) -> (usize, usize) {
        self.slots
            .get(slot)
            .and_then(Option::as_ref)
            .map_or((0, 0), |s| s.module.voices())
    }

    /// Where each sequencer is at the last frame rendered, or at the
    /// parked position while stopped, in slot order (see
    /// [`Module::loop_at`]). Those past `out`'s room go unreported.
    pub fn playheads(&self, out: &mut status::Playheads) {
        out.clear();
        let t = &self.transport;
        let tick = if t.playing && self.frame > t.anchor_frame {
            t.tick_at(self.frame - 1)
        } else {
            t.anchor_tick
        };
        for (slot, s) in self.slots.iter().enumerate() {
            let Some(s) = s else { continue };
            let Some((pattern, at)) = s.module.loop_at(tick) else {
                continue;
            };
            let Ok(slot) = u16::try_from(slot) else { break };
            let head = status::Playhead {
                slot,
                pattern,
                // The whole steps of a fraction never past the pattern.
                step: at as u8,
                hits: s.module.hits(),
            };
            if !out.push(head) {
                break;
            }
        }
    }

    /// The module's display readout (see [`Module::telemetry`]).
    pub fn telemetry(&self, slot: usize, out: &mut [f32]) -> usize {
        self.slot(slot).map_or(0, |s| s.module.telemetry(out))
    }

    /// The values the slot's modulated params last took, as `[param, value]`
    /// pairs (params not yet evaluated are skipped). Returns the pair count.
    pub fn modulated(&self, slot: usize, out: &mut [[f32; 2]]) -> usize {
        let Some(s) = self.slot(slot) else { return 0 };
        let mut n = 0;
        for live in s.modulation.iter().filter(|l| !l.shown.is_nan()) {
            let Some(o) = out.get_mut(n) else { break };
            *o = [live.spec.param as f32, live.shown];
            n += 1;
        }
        n
    }

    /// The engine's counts since it was made (G3). Does not allocate.
    pub fn counters(&self) -> counters::Counters {
        counters::Counters {
            frames: self.frame,
            late_events: self.late_events(),
            dropped_events: self.dropped_events,
            dropped_midi: self.dropped_midi(),
            lost_midi: self.midi_lost(),
            trips: self.trips,
        }
    }

    /// Live events that played after their frame since the engine was
    /// created (G3): the host stamped a frame already rendered.
    pub fn late_events(&self) -> u64 {
        self.live.late()
    }

    /// Events lost to full per-block queues since the engine was created.
    /// Releases displace starts and locks when a queue is full (see
    /// [`EventQueue::push`]), so a loss here costs notes, never hangs one.
    pub fn dropped_events(&self) -> u64 {
        self.dropped_events
    }

    /// Takes the MIDI for host ports, oldest first (H2). Hosts drain after
    /// every `process` call and after an install: past [`MIDI_QUEUE`]
    /// undrained messages, starts are lost and releases wait (see
    /// [`midi`]). Dropping the iterator early still empties the queue.
    /// Does not allocate.
    pub fn drain_midi(&mut self) -> impl Iterator<Item = MidiEvent> + '_ {
        self.midi.drain()
    }

    /// Releases every key held on every host port now, at the next block's
    /// frame: for a lost device or a closing host. Does not allocate.
    pub fn release_midi(&mut self) {
        for slot in self.slots.iter_mut().flatten() {
            if let Some(out) = slot.module.midi_out() {
                out.release_all(0);
            }
            self.midi.take(slot.module.as_mut(), self.frame);
        }
    }

    /// MIDI messages that missed their frame to a full queue since the
    /// engine was created: lost starts, and releases sent late.
    pub fn dropped_midi(&self) -> u64 {
        self.midi.dropped()
    }

    /// Times the guard has silenced a slot since the engine was created
    /// (wrapping). Poll it cheaply; when it moves, ask each slot with
    /// [`Engine::take_trip`].
    pub fn trips(&self) -> u32 {
        self.trips
    }

    /// Whether the guard silenced `slot` since the last call, then clears
    /// it (see [`guard`]).
    pub fn take_trip(&mut self, slot: usize) -> bool {
        self.slot_mut(slot)
            .is_some_and(|s| core::mem::take(&mut s.guard.tripped))
    }

    /// The params a fault on `slot` restores: those that last played
    /// [`guard::CLEAN_MS`] clean, or its defaults (see [`guard`]). A tripped
    /// insert takes them when the host switches it on; other slots already
    /// have.
    pub fn clean_params(&self, slot: usize) -> &[f32] {
        self.slot(slot).map_or(&[], |s| s.guard.clean())
    }

    /// Slot positions in the current patch, occupied or not.
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    /// Peak level of `slot`'s first two outputs since the last call, then
    /// resets it.
    pub fn take_peak(&mut self, slot: usize) -> [f32; 2] {
        self.slot_mut(slot)
            .map(|s| core::mem::take(&mut s.peak))
            .unwrap_or_default()
    }

    /// Clears every module's state and jumps to current params unsmoothed
    /// and footswitches to where they were fading.
    pub fn reset(&mut self) {
        self.scheduled.clear();
        self.live.clear();
        self.receive.forget();
        for s in self.slots.iter_mut().flatten() {
            s.locks.fill(None);
            s.repeat.forget();
            s.module.reset(&s.params);
            s.heard.copy_from_slice(&s.params);
            if let Some(b) = s.bypass.as_mut() {
                b.settle();
            }
            s.host_events.clear();
            s.events_out.clear();
        }
    }

    /// Renders stereo audio. `left` and `right` must have equal lengths.
    /// Realtime-safe: never allocates.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.render_outputs([left, right], None, None);
    }

    /// Renders program, headphones and capture from the same engine frames.
    /// All six slices must have matching lengths. A patch without cue
    /// produces silence there, and capture defaults to stereo program.
    pub fn process_buses(
        &mut self,
        program: [&mut [f32]; 2],
        cue: [&mut [f32]; 2],
        record: [&mut [f32]; 2],
    ) {
        self.render_outputs(program, Some(cue), Some(record));
    }

    fn render_outputs(
        &mut self,
        [left, right]: [&mut [f32]; 2],
        mut cue: Option<[&mut [f32]; 2]>,
        mut record: Option<[&mut [f32]; 2]>,
    ) {
        let _scope = heap_guard::Scope::enter("Engine::process");
        let frames = left.len();
        assert_eq!(frames, right.len(), "channel lengths differ");
        for bus in [&cue, &record].into_iter().flatten() {
            assert!(
                bus.iter().all(|side| side.len() == frames),
                "channel lengths differ"
            );
        }
        let mut done = 0;
        while done < left.len() {
            if self.metronome.finish(self.frame) {
                self.play();
            }
            let mut n = (left.len() - done).min(self.max_block);
            if let Some(left) = self.metronome.frames_left(self.frame) {
                // Split the block so playback starts on its exact frame.
                n = n.min(usize::try_from(left).unwrap_or(usize::MAX).max(1));
            }
            self.process_block(n);
            let transport = self.transport;
            self.metronome
                .render(self.frame - n as u64, n, done, &transport);
            let end = done + n;
            self.copy_bus(self.output, &mut left[done..end], &mut right[done..end]);
            if let Some([l, r]) = cue.as_mut() {
                self.copy_bus(self.cue, &mut l[done..end], &mut r[done..end]);
            }
            if let Some([l, r]) = record.as_mut() {
                self.copy_bus(
                    self.record.or(self.output),
                    &mut l[done..end],
                    &mut r[done..end],
                );
            }
            done = end;
        }
    }

    fn copy_bus(&self, port: Option<PatchOutput>, left: &mut [f32], right: &mut [f32]) {
        if let Some((o, slot)) = port.and_then(|o| self.slot(o.slot).map(|slot| (o, slot))) {
            left.copy_from_slice(&slot.outputs[o.left][..left.len()]);
            right.copy_from_slice(&slot.outputs[o.right][..right.len()]);
        } else {
            left.fill(0.0);
            right.fill(0.0);
        }
    }

    fn process_block(&mut self, n: usize) {
        let midi_start = self.midi.len();
        self.midi.pay(self.frame);
        self.transport.frame = self.frame;
        self.transport.restarted = core::mem::take(&mut self.pending_restart);
        let transport = self.transport;
        let steady = steady(&self.last_transport, &transport);
        self.last_transport = transport;

        // Musical order breaks ties when different ticks hit the same
        // sample, including after a seek. A full event queue keeps changes
        // that could not be delivered for the next block.
        let frame = self.frame;
        let when = |s: &Scheduled| {
            if transport.playing {
                transport.frame_of(s.tick)
            } else {
                frame
            }
        };
        let due = self
            .scheduled
            .partition_point(|s| when(s) < frame + n as u64);
        for _ in self.scheduled.extract_if(..due, |s| {
            let event = Event::new(
                when(s).saturating_sub(frame) as u32,
                EventKind::Set {
                    param: s.param,
                    value: s.value,
                },
            );
            self.slots[s.slot]
                .as_mut()
                .is_none_or(|slot| slot.host_events.push(event))
        }) {}

        // Live notes due in this block, which note repeat follows.
        let slots = &mut self.slots;
        self.live
            .take(frame, frame + n as u64, |slot, offset, kind| {
                if let Some(s) = slots.get_mut(slot).and_then(Option::as_mut) {
                    s.repeat.note(&transport, frame, offset, &kind);
                    s.host_events.push(Event {
                        offset,
                        kind,
                        flags: Flags::LIVE,
                    });
                }
            });

        // Note repeat retriggers join the host notes of this block; their
        // starts are logged, so recording writes what was heard.
        for (index, slot) in self.slots.iter_mut().enumerate() {
            let Some(slot) = slot else { continue };
            let before = slot.host_events.as_slice().len();
            if !slot
                .repeat
                .render(&transport, frame, n, &mut slot.host_events)
            {
                self.dropped_events += 1;
            }
            for event in &slot.host_events.as_slice()[before..] {
                if let EventKind::NoteOn {
                    pitch, velocity, ..
                } = event.kind
                {
                    self.repeat_log[(self.repeat_logged % REPEAT_LOG as u64) as usize] =
                        RepeatHit {
                            slot: index as u32,
                            frame: frame + u64::from(event.offset),
                            pitch,
                            velocity,
                        };
                    self.repeat_logged += 1;
                }
            }
        }

        for k in 0..self.order.len() {
            let i = self.order[k];
            // Move the slot out so the others stay readable. Moving a `Slot`
            // copies a few pointers; nothing is allocated.
            let Some(mut slot) = self.slots[i].take() else {
                continue;
            };
            // MIDI sent between blocks (a reset) plays at the block's start,
            // whether or not the module runs.
            self.midi.take(slot.module.as_mut(), self.frame);

            // Inputs: sum each port's sources. A source that has not run yet
            // this block (a cycle) still holds the previous block. A sum of
            // silent sources is +0.0 throughout.
            let mut quiet = true;
            for (port, sources) in slot.sources.iter().enumerate() {
                let sum = &mut slot.inputs[port][..n];
                sum.fill(0.0);
                for &(src, src_port) in sources {
                    let (buf, silent) = if src == i {
                        (&slot.outputs[src_port], slot.silent)
                    } else if let Some(s) = self.slots[src].as_ref() {
                        (&s.outputs[src_port], s.silent)
                    } else {
                        continue;
                    };
                    quiet &= silent >> src_port & 1 == 1;
                    for (a, b) in sum.iter_mut().zip(&buf[..n]) {
                        *a += b;
                    }
                }
            }

            // Events: host notes, then every event source, sorted.
            let events_in = &mut self.events_in;
            let module_events = &mut self.module_events;
            events_in.clear();
            for e in slot.host_events.as_slice() {
                events_in.push(*e);
            }
            slot.host_events.clear();
            for &src in &slot.event_sources {
                let queue = if src == i {
                    &slot.events_out
                } else if let Some(s) = self.slots[src].as_ref() {
                    &s.events_out
                } else {
                    continue;
                };
                for e in queue.as_slice() {
                    events_in.push(Event {
                        offset: e.offset.min(n as u32 - 1),
                        ..*e
                    });
                }
            }
            events_in.sort();
            slot.events_out.clear();
            if let Some(b) = slot.bypass.as_mut() {
                b.before(&mut slot.inputs, n);
            }
            if slot.step != Some(self.step) {
                slot.step = Some(self.step);
                slot.apply_step(self.step);
            }
            let run = slot.bypass.as_ref().is_none_or(Bypass::runs) && !slot.guard.holding();
            let quiet = quiet && events_in.as_slice().is_empty();
            let sleep = run
                && self.sleeping
                && quiet
                && steady
                && slot.modulation.is_empty()
                && slot.bypass.as_ref().is_none_or(Bypass::transparent)
                && slot.hears_its_params()
                && slot.module.at_rest();
            let run = run && !sleep;
            if sleep {
                slot.module.skip(n);
                if !core::mem::replace(&mut slot.zeroed, true) {
                    slot.outputs.iter_mut().for_each(|o| o.fill(0.0));
                }
            }

            let Slot {
                module,
                params,
                locks,
                effective,
                outputs,
                inputs,
                connected_inputs,
                events_out,
                peak,
                modulation,
                note_tick,
                stale_modulation,
                bypass,
                guard,
                heard,
                silent,
                zeroed,
                activity,
                ..
            } = &mut slot;
            let descriptor = module.descriptor();
            let mut events = events_in.as_slice();
            let mut param_events = events.iter().filter(|e| e.kind.is_param()).peekable();
            // Read the sorted events in order. Each piece runs with the
            // params in force from its first sample.
            let mut start = 0;
            loop {
                while let Some(e) = param_events.next_if(|e| e.offset as usize == start) {
                    match e.kind {
                        EventKind::Lock { param, value } => {
                            if let Some(l) = locks.get_mut(usize::from(param)) {
                                *l = Some(value);
                            }
                        }
                        EventKind::Unlock { param } => {
                            if let Some(l) = locks.get_mut(usize::from(param)) {
                                *l = None;
                            }
                        }
                        EventKind::Set { param, value } => {
                            let i = usize::from(param);
                            if let (Some(p), Some(d)) =
                                (params.get_mut(i), descriptor.params.get(i))
                            {
                                *p = d.clamp(value);
                            }
                        }
                        _ => {}
                    }
                }
                let mut end = param_events.peek().map_or(n, |e| e.offset as usize);
                for (k, e) in effective.iter_mut().enumerate() {
                    *e = match locks[k] {
                        Some(v) => descriptor.params[k].clamp(v),
                        None => params[k],
                    };
                }
                if !modulation.is_empty() {
                    // Evaluate on the absolute 32-sample grid only, never at
                    // a block's edge, so any block size renders the same.
                    let frame = transport.frame + start as u64;
                    if frame.is_multiple_of(modulation::RATE) || *stale_modulation {
                        let tick = modulation::tick_of(&transport, frame);
                        // A note exactly at the evaluation resets phase
                        // immediately, before the module plays it.
                        if events
                            .iter()
                            .take_while(|e| e.offset as usize == start)
                            .any(|e| matches!(e.kind, EventKind::NoteOn { .. }))
                        {
                            *note_tick = tick;
                        }
                        // The sequencer feeding the slot ran first (it is
                        // an event source), so it knows this block's steps.
                        for live in modulation.iter_mut() {
                            let place = live
                                .spec
                                .seq
                                .and_then(|s| self.slots.get(s)?.as_ref())
                                .and_then(|s| s.module.loop_at(tick));
                            live.evaluate(tick, *note_tick, place);
                        }
                        *stale_modulation = false;
                    }
                    let to_grid = (modulation::RATE - frame % modulation::RATE) as usize;
                    end = end.min(start + to_grid);
                    for live in modulation.iter_mut() {
                        let k = live.spec.param;
                        effective[k] = live.apply(descriptor, effective[k], locks[k].is_some());
                        live.shown = effective[k];
                    }
                }
                module_events.clear();
                let piece_len = events
                    .iter()
                    .position(|e| e.offset as usize >= end)
                    .unwrap_or(events.len());
                let (piece_events, remaining) = events.split_at(piece_len);
                events = remaining;
                let mut last_note = None;
                for e in piece_events {
                    if !e.kind.is_param() {
                        module_events.push(Event {
                            offset: e.offset - start as u32,
                            ..*e
                        });
                        if matches!(e.kind, EventKind::NoteOn { .. }) {
                            last_note = Some(e.offset);
                        }
                    }
                }
                // Remember an off-grid note for the next evaluation even
                // when this piece ends the host block.
                if let Some(offset) = last_note
                    && !modulation.is_empty()
                {
                    *note_tick =
                        modulation::tick_of(&transport, transport.frame + u64::from(offset));
                }
                events_out.mark();
                let (n_in, n_out) = (inputs.len(), outputs.len());
                let mut in_refs: [&[f32]; MAX_PORTS] = [&[]; MAX_PORTS];
                for (r, b) in in_refs.iter_mut().zip(inputs.iter()) {
                    *r = &b[start..end];
                }
                let mut out_refs: [&mut [f32]; MAX_PORTS] =
                    core::array::from_fn(|_| <&mut [f32]>::default());
                for (r, b) in out_refs.iter_mut().zip(outputs.iter_mut()) {
                    *r = &mut b[start..end];
                }
                let piece = Transport {
                    frame: transport.frame + start as u64,
                    restarted: transport.restarted && start == 0,
                    ..transport
                };
                if run {
                    module.process(&mut ProcessContext {
                        frames: end - start,
                        params: effective,
                        events: module_events.as_slice(),
                        events_out,
                        transport: &piece,
                        connected_inputs: *connected_inputs,
                        inputs: &in_refs[..n_in],
                        outputs: &mut out_refs[..n_out],
                    });
                    self.midi.take(module.as_mut(), piece.frame);
                }
                events_out.shift_marked(start as u32);
                if end >= n {
                    break;
                }
                start = end;
            }
            events_out.sort();
            if let Some(b) = bypass.as_mut() {
                b.after(inputs, outputs, n, transport.frame);
            }
            if guard.holding() {
                outputs.iter_mut().for_each(|o| o[..n].fill(0.0));
                guard.count_hold(n, transport.frame + n as u64);
            }
            let (mut level, bad, mut quiet_outputs) = if sleep {
                ([0.0; 2], false, u64::MAX)
            } else {
                guard::scan(outputs, n)
            };
            if run {
                heard.copy_from_slice(effective);
                *zeroed = false;
            }
            if bad {
                // Silent from the block's first sample, state cleared.
                let frame = transport.frame;
                match bypass.as_mut() {
                    Some(b) => {
                        guard.trip(frame, false);
                        module.reset(effective);
                        b.trip(inputs, outputs, n);
                    }
                    None => {
                        params.copy_from_slice(guard.trip(frame, true));
                        module.reset(params);
                        heard.copy_from_slice(params);
                        outputs.iter_mut().for_each(|o| o[..n].fill(0.0));
                    }
                }
                (level, _, quiet_outputs) = guard::scan(outputs, n);
                self.trips = self.trips.wrapping_add(1);
            } else if run || sleep {
                guard.played(params, n);
            }
            *silent = quiet_outputs;
            *activity = match (sleep, quiet) {
                (true, _) => Activity::Asleep,
                (false, true) => Activity::Tail,
                (false, false) => Activity::Active,
            };
            for (p, l) in peak.iter_mut().zip(level) {
                *p = p.max(l);
            }
            // A piece's events are a subset of `events_in`, and their queue
            // is as large, so only these can overflow.
            self.dropped_events += u64::from(
                slot.host_events.take_dropped()
                    + events_in.take_dropped()
                    + slot.events_out.take_dropped(),
            );
            self.slots[i] = Some(slot);
        }
        // Each module's messages are in order; merge the block's by frame,
        // keeping slot order at equal frames.
        self.midi.sort_from(midi_start);
        self.frame += n as u64;
    }
}

impl Slot {
    /// Tells the module what `step` gives up: half its voices from
    /// [`Step::Shed`], draft algorithms at [`Step::Draft`].
    fn apply_step(&mut self, step: Step) {
        let (_, capacity) = self.module.voices();
        if capacity > 1 {
            let limit = if step >= Step::Shed {
                capacity.div_ceil(2)
            } else {
                capacity
            };
            self.module.limit_voices(limit);
        }
        self.module.set_quality(if step == Step::Draft {
            Quality::Draft
        } else {
            Quality::Full
        });
    }

    /// The params in force are the ones the module last heard.
    fn hears_its_params(&self) -> bool {
        let d = self.module.descriptor().params;
        self.heard.iter().enumerate().all(|(k, &h)| {
            let now = match self.locks[k] {
                Some(v) => d[k].clamp(v),
                None => self.params[k],
            };
            now.to_bits() == h.to_bits()
        })
    }
}

/// The transport only moved on: nothing restarted and every field but the
/// frame is as it was, so a field added later counts as a change.
fn steady(last: &Transport, now: &Transport) -> bool {
    let moved_on = Transport {
        frame: last.frame,
        restarted: last.restarted,
        ..*now
    };
    !now.restarted && moved_on == *last
}

fn slot_span(patch: &Patch) -> usize {
    patch.modules.iter().map(|m| m.slot + 1).max().unwrap_or(0)
}

/// Topological order of occupied slots (Kahn's algorithm, lowest slot first
/// among ready ones, so the order is deterministic). Slots on cycles are
/// appended in slot order; their back edges read the previous block.
fn execution_order(len: usize, cables: &[Cable], occupied: impl Fn(usize) -> bool) -> Vec<usize> {
    // Each source links to its outgoing edges in a single allocation.
    let mut first_edge = vec![None; len];
    let mut edges = Vec::with_capacity(cables.len());
    let mut indegree = vec![0_usize; len];
    for cable in cables {
        let (src, dst) = match *cable {
            Cable::Audio { from, to } => (from.0, to.0),
            Cable::Events { from, to } => (from, to),
        };
        if src != dst && occupied(src) && occupied(dst) {
            edges.push((dst, first_edge[src].replace(edges.len())));
            indegree[dst] += 1;
        }
    }
    let mut ready = BinaryHeap::with_capacity(len);
    ready.extend(
        (0..len)
            .filter(|&i| occupied(i) && indegree[i] == 0)
            .map(Reverse),
    );
    let mut order = Vec::with_capacity(len);
    while let Some(Reverse(slot)) = ready.pop() {
        order.push(slot);
        let mut edge = first_edge[slot];
        while let Some(index) = edge {
            let (dst, next) = edges[index];
            indegree[dst] -= 1;
            if indegree[dst] == 0 {
                ready.push(Reverse(dst));
            }
            edge = next;
        }
    }
    order.extend((0..len).filter(|&i| occupied(i) && indegree[i] != 0));
    order
}

/// [`Engine::live`] on the engine's parts, for callers that hold others.
fn deliver(
    slots: &mut [Option<Slot>],
    live: &mut live::LiveQueue,
    transport: &Transport,
    now: u64,
    slot: usize,
    frame: u64,
    mut kind: EventKind,
) -> bool {
    match &mut kind {
        EventKind::NoteOn {
            pitch, velocity, ..
        } => {
            if !(pitch.is_finite() && velocity.is_finite()) {
                return false;
            }
            *velocity = velocity.clamp(0.0, 1.0);
        }
        EventKind::NoteExpr { value, .. } if !value.is_finite() => return false,
        EventKind::NoteOff { .. } | EventKind::NoteChoke { .. } | EventKind::NoteExpr { .. } => {}
        _ => return false,
    }
    if slots.get(slot).is_none_or(Option::is_none) {
        return false;
    }
    match live.push(slot, frame, kind) {
        live::Push::Queued | live::Push::Cancelled => true,
        live::Push::Refused => false,
        live::Push::Now => {
            let s = slots[slot].as_mut().expect("checked above");
            s.repeat.note(transport, now, 0, &kind);
            s.host_events.push(Event {
                offset: 0,
                kind,
                flags: Flags::LIVE,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Wraps a real module and spoils one sample of its last output on
    /// demand: 1 NaN, 2 infinity, 3 a runaway level.
    struct Poison {
        inner: Box<dyn Module>,
        mode: Arc<AtomicU32>,
    }

    impl Module for Poison {
        fn descriptor(&self) -> &'static confu_sdk::ModuleDescriptor {
            self.inner.descriptor()
        }
        fn prepare(&mut self, ctx: &confu_sdk::PrepareContext) {
            self.inner.prepare(ctx);
        }
        fn reset(&mut self, params: &[f32]) {
            self.inner.reset(params);
        }
        fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
            self.inner.process(ctx);
            let bad = match self.mode.load(Ordering::Relaxed) {
                1 => f32::NAN,
                2 => f32::INFINITY,
                3 => RUNAWAY * 10.0,
                _ => return,
            };
            if let Some(out) = ctx.outputs.last_mut() {
                let k = out.len() / 2;
                out[k] = bad;
            }
        }
    }

    /// Wraps a real module: plays 0.5 on every output while `loud` is set,
    /// and is at rest otherwise, as a tail that ends inside a block is.
    struct Burst {
        inner: Box<dyn Module>,
        loud: Arc<AtomicU32>,
    }

    impl Module for Burst {
        fn descriptor(&self) -> &'static confu_sdk::ModuleDescriptor {
            self.inner.descriptor()
        }
        fn prepare(&mut self, ctx: &confu_sdk::PrepareContext) {
            self.inner.prepare(ctx);
        }
        fn reset(&mut self, params: &[f32]) {
            self.inner.reset(params);
        }
        fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
            self.inner.process(ctx);
            if self.loud.load(Ordering::Relaxed) == 1 {
                ctx.outputs.iter_mut().for_each(|o| o.fill(0.5));
            }
        }
        fn at_rest(&self) -> bool {
            self.loud.load(Ordering::Relaxed) == 0
        }
    }

    /// Records the transport of every block it processes.
    struct Listener {
        inner: Box<dyn Module>,
        heard: Arc<std::sync::Mutex<Vec<Transport>>>,
    }

    impl Module for Listener {
        fn descriptor(&self) -> &'static confu_sdk::ModuleDescriptor {
            self.inner.descriptor()
        }
        fn prepare(&mut self, ctx: &confu_sdk::PrepareContext) {
            self.inner.prepare(ctx);
        }
        fn reset(&mut self, params: &[f32]) {
            self.inner.reset(params);
        }
        fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
            self.heard.lock().unwrap().push(*ctx.transport);
            self.inner.process(ctx);
        }
        fn at_rest(&self) -> bool {
            self.inner.at_rest()
        }
    }

    #[test]
    fn a_sleeping_slot_wakes_to_hear_every_transport_change() {
        let patch = Patch::from_json(
            r#"{"modules": [{"slot": 0, "type": "confu.overdrive"}], "output": [0, "l", "r"]}"#,
            &confu_modules::MODULES,
        )
        .unwrap();
        let mut engine = Engine::new(&confu_modules::MODULES, 48_000.0, 128);
        engine.load(&patch);
        engine.set_sleeping(true);
        let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
        let s = engine.slot_mut(0).unwrap();
        let inner = core::mem::replace(
            &mut s.module,
            confu_modules::create("confu.overdrive").unwrap(),
        );
        s.module = Box::new(Listener {
            inner,
            heard: heard.clone(),
        });
        let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
        let mut block = |engine: &mut Engine| engine.process(&mut l, &mut r);
        // On the first block a seek to where the transport already is
        // changes nothing but the restart.
        engine.seek(0.0);
        block(&mut engine);
        assert!(heard.lock().unwrap().last().unwrap().restarted);
        block(&mut engine);
        assert_eq!(engine.activity(0), Some(Activity::Asleep));

        type Change = (&'static str, fn(&mut Engine));
        let changes: [Change; 4] = [
            ("tempo", |e| e.set_tempo(140.0)),
            ("play", Engine::play),
            ("seek", |e| e.seek(1920.0)),
            ("stop", Engine::stop),
        ];
        for (name, change) in changes {
            change(&mut engine);
            let now = engine.transport;
            heard.lock().unwrap().clear();
            block(&mut engine);
            let heard_now = heard.lock().unwrap().first().copied();
            assert_eq!(
                heard_now.map(|t| (t.playing, t.tempo, t.anchor_tick)),
                Some((now.playing, now.tempo, now.anchor_tick)),
                "{name}: the slot hears the change"
            );
            block(&mut engine);
            assert_eq!(
                engine.activity(0),
                Some(Activity::Asleep),
                "{name}: then sleeps"
            );
        }
    }

    #[test]
    fn a_slot_is_silent_from_its_first_sleeping_block() {
        let patch = Patch::from_json(
            r#"{"modules": [{"slot": 0, "type": "confu.overdrive"}], "output": [0, "l", "r"]}"#,
            &confu_modules::MODULES,
        )
        .unwrap();
        let mut engine = Engine::new(&confu_modules::MODULES, 48_000.0, 128);
        engine.load(&patch);
        engine.set_sleeping(true);
        let loud = Arc::new(AtomicU32::new(1));
        let s = engine.slot_mut(0).unwrap();
        let inner = core::mem::replace(
            &mut s.module,
            confu_modules::create("confu.overdrive").unwrap(),
        );
        s.module = Box::new(Burst {
            inner,
            loud: loud.clone(),
        });
        let (l, _) = block(&mut engine);
        assert!(l.iter().all(|&x| x == 0.5));
        loud.store(0, Ordering::Relaxed);
        let (l, r) = block(&mut engine);
        assert_eq!(engine.activity(0), Some(Activity::Asleep));
        assert!(
            l.iter().chain(&r).all(|&x| x == 0.0),
            "the last block repeats"
        );
    }

    /// Wraps a real module and emits `count` notes in every block.
    struct Flood {
        inner: Box<dyn Module>,
        count: Arc<AtomicU32>,
    }

    impl Module for Flood {
        fn descriptor(&self) -> &'static confu_sdk::ModuleDescriptor {
            self.inner.descriptor()
        }
        fn prepare(&mut self, ctx: &confu_sdk::PrepareContext) {
            self.inner.prepare(ctx);
        }
        fn reset(&mut self, params: &[f32]) {
            self.inner.reset(params);
        }
        fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
            self.inner.process(ctx);
            for k in 0..self.count.load(Ordering::Relaxed) {
                let kind = EventKind::NoteOn {
                    id: NoteId(k),
                    pitch: 0.0,
                    velocity: 1.0,
                };
                ctx.events_out.push(Event::new(0, kind));
            }
        }
    }

    #[test]
    fn events_beyond_a_full_queue_count_as_dropped() {
        // A sequencer, wrapped to flood, into a synth. Queues hold 256.
        let patch = Patch::from_json(
            r#"{"modules": [{"slot": 0, "type": "confu.seq"}, {"slot": 1, "type": "confu.synth"}],
            "cables": [{"from": [0, "events"], "to": [1, "events"]}],
            "output": [1, "out"]}"#,
            &confu_modules::MODULES,
        )
        .unwrap();
        let mut engine = Engine::new(&confu_modules::MODULES, 48_000.0, 128);
        engine.load(&patch);
        let count = Arc::new(AtomicU32::new(300));
        let s = engine.slot_mut(0).unwrap();
        let inner = core::mem::replace(&mut s.module, confu_modules::create("confu.seq").unwrap());
        s.module = Box::new(Flood {
            inner,
            count: count.clone(),
        });
        block(&mut engine);
        assert_eq!(engine.dropped_events(), 44, "the source's own queue");
        // 100 host notes and the source's 200 overflow the synth's input.
        count.store(200, Ordering::Relaxed);
        for k in 0..100 {
            assert!(engine.note(1, true, k as f32 / 12.0, 1.0));
        }
        block(&mut engine);
        assert_eq!(engine.dropped_events(), 88, "the synth's input");
        assert_eq!(engine.counters().dropped_events, 88);
    }

    /// An oscillator into an overdrive, with the slot `poisoned` wrapped.
    fn guarded(poisoned: usize) -> (Engine, Arc<AtomicU32>) {
        let patch = Patch::from_json(
            r#"{"modules": [
                {"slot": 0, "type": "confu.osc", "params": {"freq": 220, "level": 0.3}},
                {"slot": 1, "type": "confu.overdrive"}],
            "cables": [{"from": [0, "out"], "to": [1, "l"]}, {"from": [0, "out"], "to": [1, "r"]}],
            "output": [1, "l", "r"]}"#,
            &confu_modules::MODULES,
        )
        .unwrap();
        let mut engine = Engine::new(&confu_modules::MODULES, 48_000.0, 128);
        engine.load(&patch);
        let mode = Arc::new(AtomicU32::new(0));
        let s = engine.slot_mut(poisoned).unwrap();
        let id = s.module.descriptor().id;
        let spare = confu_modules::create(id).unwrap();
        let inner = core::mem::replace(&mut s.module, spare);
        s.module = Box::new(Poison {
            inner,
            mode: mode.clone(),
        });
        (engine, mode)
    }

    fn block(engine: &mut Engine) -> (Vec<f32>, Vec<f32>) {
        let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
        engine.process(&mut l, &mut r);
        (l, r)
    }

    #[test]
    fn an_insert_that_makes_bad_audio_switches_off_and_passes_its_input() {
        for bad in [1, 2, 3] {
            let (mut engine, mode) = guarded(1);
            block(&mut engine);
            assert_eq!(engine.trips(), 0);
            engine.take_peak(1);
            mode.store(bad, Ordering::Relaxed);
            let mut dry_peak = 0.0f32;
            for _ in 0..3 {
                // The trip block and the blocks after it are the dry input,
                // bit for bit, from the block's first sample.
                let (l, r) = block(&mut engine);
                let dry = &engine.slot(0).unwrap().outputs[0][..128];
                assert_eq!((&l[..], &r[..]), (dry, dry), "mode {bad}");
                dry_peak = dry.iter().fold(dry_peak, |m, x| m.max(x.abs()));
            }
            assert_eq!(engine.trips(), 1, "a switched-off pedal stops running");
            assert_eq!(engine.counters().trips, 1);
            assert!(engine.take_trip(1));
            assert!(!engine.take_trip(1) && !engine.take_trip(0));
            assert_eq!(
                engine.take_peak(1)[0],
                dry_peak,
                "the meter reads the dry input"
            );
            mode.store(0, Ordering::Relaxed);
            assert!(engine.set_bypass(1, BypassMode::Active));
            for _ in 0..8 {
                let (l, _) = block(&mut engine);
                assert!(l.iter().all(|x| x.is_finite()));
            }
            let (l, _) = block(&mut engine);
            assert_ne!(
                &l[..],
                &engine.slot(0).unwrap().outputs[0][..128],
                "it plays again"
            );
            assert_eq!(engine.trips(), 1);
        }
    }

    #[test]
    fn a_source_that_makes_bad_audio_restores_clean_params_and_holds_silent() {
        let (mut engine, mode) = guarded(0);
        let level = engine
            .slot(0)
            .unwrap()
            .module
            .descriptor()
            .param_index("level")
            .unwrap();
        // 2.1 s at level 0.3 make it clean; then a fresh move to 0.9 faults.
        for _ in 0..788 {
            block(&mut engine);
        }
        assert!(engine.set_param(0, level, 0.9));
        block(&mut engine);
        mode.store(3, Ordering::Relaxed);
        let source = |e: &Engine| e.slot(0).unwrap().outputs[0][..128].to_vec();
        block(&mut engine);
        assert!(source(&engine).iter().all(|&x| x == 0.0));
        assert_eq!(engine.trips(), 1);
        assert!(engine.take_trip(0) && !engine.take_trip(1));
        assert_eq!(
            engine.slot(0).unwrap().params[level],
            0.3,
            "clean params are back"
        );
        assert_eq!(engine.clean_params(0)[level], 0.3);
        mode.store(0, Ordering::Relaxed);
        // Silent for 0.5 s (188 blocks of 128 at 48 kHz), checked, no retry.
        for _ in 0..188 {
            block(&mut engine);
            assert!(source(&engine).iter().all(|&x| x == 0.0));
        }
        let (l, _) = block(&mut engine);
        assert!(source(&engine).iter().any(|&x| x != 0.0) && l.iter().all(|x| x.is_finite()));
        // The hold did not run the module: it starts again from its reset.
        let (mut fresh, _) = guarded(0);
        block(&mut fresh);
        assert_eq!(
            source(&engine),
            source(&fresh),
            "resumes from its reset state"
        );
        assert_eq!(engine.trips(), 1);
        // A second fault within 2 s of waking falls back to the defaults.
        mode.store(3, Ordering::Relaxed);
        block(&mut engine);
        let default = engine.slot(0).unwrap().module.descriptor().params[level].default;
        assert_eq!(engine.slot(0).unwrap().params[level], default);
    }

    #[test]
    fn a_fault_within_two_seconds_of_waking_falls_back_to_the_defaults() {
        // Faults `after` frames past the first block that runs after a hold.
        let level_after_fault = |after: u64| {
            let (mut engine, mode) = guarded(0);
            let level = engine.descriptor(0).unwrap().param_index("level").unwrap();
            // 2.1 s at the patch's 0.3 make it clean; then a fault holds.
            for _ in 0..788 {
                block(&mut engine);
            }
            mode.store(3, Ordering::Relaxed);
            block(&mut engine);
            mode.store(0, Ordering::Relaxed);
            for _ in 0..188 {
                block(&mut engine);
            }
            let woke = engine.frame();
            while engine.frame() < woke + after {
                block(&mut engine);
            }
            mode.store(3, Ordering::Relaxed);
            block(&mut engine);
            (
                engine.slot(0).unwrap().params[level],
                engine.descriptor(0).unwrap().params[level].default,
            )
        };
        // 2 s are 96000 frames: the last block inside starts 128 before.
        let (inside, default) = level_after_fault(96_000 - 128);
        assert_eq!(inside, default);
        let (outside, default) = level_after_fault(96_000);
        assert!(outside == 0.3 && default != 0.3, "the clean params");
    }

    #[test]
    fn bar_cues_share_the_anchored_sample_clock_across_seek_and_tempo_change() {
        let mut engine = Engine::new(&confu_modules::MODULES, 400.0, 128);
        let render = |engine: &mut Engine, n: usize| {
            engine.process(&mut [0.0; 8][..n], &mut [0.0; 8][..n]);
            engine.last_bar_offset(n)
        };
        engine.set_tempo(100.0); // 4 ticks per sample.
        engine.seek(3_821.0);
        engine.play();
        assert_eq!(render(&mut engine, 3), None);
        engine.set_tempo(125.0); // 5 ticks per sample, starting at tick 3833.
        assert_eq!(render(&mut engine, 2), None);
        assert_eq!(render(&mut engine, 2), Some(0));
        assert_eq!(render(&mut engine, 2), None);
        engine.seek(7_680.0);
        assert_eq!(render(&mut engine, 1), Some(0));
        engine.stop();
        engine.seek(0.0);
        assert_eq!(render(&mut engine, 1), None);
        engine.play();
        assert_eq!(render(&mut engine, 1), Some(0));
    }

    #[test]
    fn a_count_in_starts_playback_on_its_exact_frame_for_any_block_size() {
        // 120 BPM at 48 kHz: four beats are 96000 frames.
        for block in [1, 37, 128, 1000] {
            let mut engine = Engine::new(&confu_modules::MODULES, 48_000.0, block);
            engine.process(&mut vec![0.0; 77], &mut vec![0.0; 77]);
            engine.count_in(4);
            assert!(engine.counting_in());
            let mut clicked = 0;
            let mut started = None;
            let (mut l, mut r) = (vec![0.0; block], vec![0.0; block]);
            while engine.frame() < 77 + 100_000 {
                let before = engine.frame();
                engine.process(&mut l, &mut r);
                clicked += engine.click_buffer()[..block]
                    .iter()
                    .filter(|x| **x != 0.0)
                    .count();
                assert!(l.iter().chain(&r).all(|x| *x == 0.0), "click leaked");
                if started.is_none() && engine.playing() {
                    // The block where play began; the anchor is its frame.
                    started = Some((before, engine.transport.anchor_frame));
                }
            }
            let (_, anchor) = started.expect("playback started");
            assert_eq!(anchor, 77 + 96_000, "block {block}");
            assert!(!engine.counting_in());
            assert!(
                clicked > 4 * 1_000,
                "block {block}: {clicked} click samples"
            );
        }
    }

    #[test]
    fn a_note_just_before_the_count_in_downbeat_records_on_step_one() {
        let patch = Patch::from_json(
            r#"{"tempo":120,"modules":[{"slot":0,"type":"confu.seq"}],"cables":[]}"#,
            &confu_modules::MODULES,
        )
        .unwrap();
        let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
        engine.count_in(4);
        let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
        while !engine.playing() || engine.frame() < 96_000 + 24_000 {
            engine.process(&mut l, &mut r);
        }
        // An eighth at 120 BPM is 12000 frames.
        assert_eq!(engine.record_target(0, 96_000 - 12_000), Some((0, 0)));
        assert_eq!(engine.record_target(0, 96_000 - 12_001), None);
        assert_eq!(engine.record_target(0, 96_000 + 100), Some((0, 0)));
    }

    #[test]
    fn repeat_hits_hand_back_whole_chords_when_the_buffer_fills() {
        let patch = Patch::from_json(
            r#"{"tempo":120,"modules":[{"slot":0,"type":"confu.seq"},
                {"slot":1,"type":"confu.osc"}],"cables":[]}"#,
            &confu_modules::MODULES,
        )
        .unwrap();
        let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
        assert!(engine.set_repeat(1, (confu_sdk::PPQ / 4.0) as f32, repeat::Pattern::Repeat));
        engine.play();
        let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
        engine.process(&mut l, &mut r);
        let since = engine.frame();
        for pitch in [0.0, 0.25, 0.5] {
            engine.note(1, true, pitch, 0.8);
        }
        while engine.frame() < 6_000 * 8 {
            engine.process(&mut l, &mut r);
        }
        // Seven lines of three notes, polled four at a time.
        let mut out = [RecordedHit::default(); 4];
        let (mut last, mut found) = (since, Vec::new());
        loop {
            let n = engine.repeat_hits(1, 0, last, &mut out);
            if n == 0 {
                break;
            }
            assert_eq!(n, 3, "a chord comes back whole");
            last = out[n - 1].hit.frame;
            found.extend(out[..n].iter().map(|h| h.hit.frame));
        }
        assert_eq!(found.len(), 21);
        assert!(found.chunks(3).all(|c| c[0] == c[1] && c[1] == c[2]));
        // A buffer that fills on a chord boundary is handed back whole.
        let mut out = [RecordedHit::default(); 6];
        let (mut last, mut counts) = (since, Vec::new());
        loop {
            let n = engine.repeat_hits(1, 0, last, &mut out);
            if n == 0 {
                break;
            }
            last = out[n - 1].hit.frame;
            counts.push(n);
        }
        assert_eq!(counts, [6, 6, 6, 3]);
    }

    #[test]
    fn repeat_hits_wait_half_a_second_for_an_undecided_step() {
        // Repeats played while stopped fall before the sequencer's first
        // step: none records. Within half a second of the newest frame a
        // hit without a step may still get one, so the list stops there.
        let patch = Patch::from_json(
            r#"{"tempo":120,"modules":[{"slot":0,"type":"confu.seq"},
                {"slot":1,"type":"confu.osc"}],"cables":[]}"#,
            &confu_modules::MODULES,
        )
        .unwrap();
        let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
        assert!(engine.set_repeat(1, (confu_sdk::PPQ / 4.0) as f32, repeat::Pattern::Repeat));
        let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
        engine.note(1, true, 0.5, 0.8);
        while engine.repeat_logged < 3 {
            engine.process(&mut l, &mut r);
        }
        let stopped = engine.repeat_log[2].frame;
        engine.play();
        let mut buffer = vec![0.0; 128];
        let mut until = |engine: &mut Engine, frame: u64| {
            while engine.frame() < frame {
                let n = (frame - engine.frame()).min(128) as usize;
                let mut right = buffer.clone();
                engine.process(&mut buffer[..n], &mut right[..n]);
            }
        };
        let mut out = [RecordedHit::default(); 8];
        until(&mut engine, stopped + 24_000);
        assert_eq!(engine.repeat_hits(1, 0, 0, &mut out), 0);
        until(&mut engine, stopped + 24_001);
        let n = engine.repeat_hits(1, 0, 0, &mut out);
        assert!(n > 0 && out[0].hit.frame > stopped, "{n}");
        assert_eq!(out[0].step, 0);
    }

    #[test]
    fn repeat_hits_record_the_arpeggio_on_swung_steps() {
        // 120 BPM at 48 kHz: a 1/16 step is 6000 frames; swing delays the odd ones.
        let patch = Patch::from_json(
            r#"{"tempo":120,"modules":[{"slot":0,"type":"confu.seq","params":{"swing":0.5}},
                {"slot":1,"type":"confu.osc"}],"cables":[]}"#,
            &confu_modules::MODULES,
        )
        .unwrap();
        let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
        assert!(engine.set_repeat(1, (confu_sdk::PPQ / 4.0) as f32, repeat::Pattern::Up));
        engine.play();
        let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
        engine.process(&mut l, &mut r);
        let since = engine.frame();
        engine.note(1, true, 0.5, 0.8);
        engine.note(1, true, 0.25, 0.8);
        let mut out = [RecordedHit::default(); 16];
        let mut found = Vec::new();
        let mut last = since;
        while engine.frame() < 6_000 * 9 {
            engine.process(&mut l, &mut r);
            // Polled while held, as the host does.
            let n = engine.repeat_hits(1, 0, last, &mut out);
            if let Some(hit) = out[..n].last() {
                last = hit.hit.frame;
            }
            found.extend(out[..n].iter().map(|h| (h.step, h.hit.pitch)));
        }
        engine.note(1, false, 0.5, 0.0);
        engine.note(1, false, 0.25, 0.0);
        // One note per line, low then high, each on its own step from step 2.
        assert_eq!(
            found[..6],
            [
                (1, 0.25),
                (2, 0.5),
                (3, 0.25),
                (4, 0.5),
                (5, 0.25),
                (6, 0.5)
            ]
        );
        // Another slot's hits stay out.
        assert_eq!(engine.repeat_hits(0, 0, since, &mut out), 0);
    }

    #[test]
    fn pause_and_resume_play_every_step_once_on_the_same_ticks() {
        // 120 BPM at 48 kHz: a 1/16 step is 6000 frames.
        let patch = Patch::from_json(
            r#"{"tempo":120,"modules":[{"slot":0,"type":"confu.seq"}],"cables":[]}"#,
            &confu_modules::MODULES,
        )
        .unwrap();
        let step = confu_sdk::PPQ / 4.0;
        // Plays `frames` in uneven blocks, pausing at `pauses` (frames of
        // play), and lists the step each note-on fell on.
        let run = |pauses: &[u64]| {
            let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
            for i in 0..16 {
                assert!(engine.write_data(0, i, &[0.0, 1.0]));
            }
            engine.play();
            let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
            let (mut played, mut steps) = (0u64, Vec::new());
            let sizes = [128usize, 37, 101, 64, 5];
            let mut k = 0;
            let total = 6_000 * 12 - 3_000;
            while played < total {
                let next = pauses.iter().copied().find(|&p| p > played);
                let mut n = (sizes[k % sizes.len()] as u64).min(total - played);
                k += 1;
                if let Some(p) = next {
                    n = n.min(p - played);
                }
                let n = n as usize;
                engine.process(&mut l[..n], &mut r[..n]);
                played += n as u64;
                if engine.emitted_note_on(0) {
                    steps.push((engine.position() / step - 1e-6).floor() as i64);
                }
                if Some(played) == next {
                    let at = engine.position();
                    engine.stop();
                    for _ in 0..40 {
                        engine.process(&mut l, &mut r);
                    }
                    assert_eq!(engine.position(), at, "a pause keeps the playhead");
                    engine.play();
                }
            }
            (steps, engine.position())
        };
        let (straight, end) = run(&[]);
        assert_eq!(straight, (0..12).collect::<Vec<_>>());
        // Mid-step, a frame before a step, on a step and a frame after one.
        let (paused, paused_end) = run(&[1_000, 17_999, 30_000, 42_001]);
        assert_eq!(paused, straight);
        assert!((paused_end - end).abs() < 1e-6, "{paused_end} vs {end}");
    }

    #[test]
    fn stop_cancels_a_count_in() {
        let mut engine = Engine::new(&confu_modules::MODULES, 48_000.0, 128);
        engine.count_in(4);
        engine.process(&mut [0.0; 128], &mut [0.0; 128]);
        engine.stop();
        for _ in 0..1_000 {
            engine.process(&mut [0.0; 128], &mut [0.0; 128]);
        }
        assert!(!engine.playing() && !engine.counting_in());
    }

    #[test]
    fn order_is_topological_and_survives_cycles() {
        let audio = |a: usize, b: usize| Cable::Audio {
            from: (a, 0),
            to: (b, 0),
        };
        // 2 → 0 → 1, and 3 alone.
        let order = execution_order(4, &[audio(2, 0), audio(0, 1)], |_| true);
        assert_eq!(order, [2, 0, 1, 3]);
        // 0 ⇄ 1 is a cycle; 2 feeds it and runs first.
        let order = execution_order(3, &[audio(0, 1), audio(1, 0), audio(2, 0)], |_| true);
        assert_eq!(order, [2, 0, 1]);
        // Empty slots are skipped.
        let order = execution_order(3, &[], |i| i != 1);
        assert_eq!(order, [0, 2]);
        // Parallel edges count separately, and a self-edge reads the
        // previous block without excluding its slot from the ready heap.
        let cables = [
            audio(3, 0),
            Cable::Events { from: 3, to: 0 },
            audio(3, 1),
            audio(0, 0),
            audio(5, 6),
            audio(6, 5),
            audio(6, 2),
        ];
        assert_eq!(execution_order(7, &cables, |i| i != 4), [3, 0, 1, 2, 5, 6]);
    }
}
