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
mod clock;
pub mod counters;
pub mod fine;
mod follow;
mod guard;
pub mod heap_guard;
mod heard;
pub mod hello;
mod latency;
mod later;
mod live;
pub mod load;
pub mod metronome;
pub mod midi;
pub mod modulation;
pub mod patch;
pub mod protocol;
mod readout;
mod receive;
mod redraw;
pub mod repeat;
mod rest;
mod samples;
mod seam;
mod stage;
pub mod status;
mod tap;
pub mod tracks;
mod transport;
pub mod trip;
mod watch;

use std::{cmp::Reverse, collections::BinaryHeap};

use confu_assets::Key;

use confu_sdk::{
    Event, EventKind, EventQueue, Expr, Flags, Meter, Module, ModuleDescriptor, ModuleFactory,
    ModuleKind, NoteId, PrepareContext, ProcessContext, Quality, TUNING, Transport,
};

use bypass::Bypass;
pub use bypass::Mode as BypassMode;
use fine::Fine;
use guard::Guard;
pub use guard::RUNAWAY;
use later::Later;
pub use live::LIVE_EVENTS;
pub use load::Step;
pub use midi::{MIDI_QUEUE, MidiEvent};
use modulation::{Live, Pushes};
use repeat::NoteRepeat;
use samples::Asset;

/// The JSON reader patches are parsed with.
pub use confu_json as json;
pub use patch::{Cable, MAX_SLOTS, Patch, PatchInput, PatchOutput, PreparedPatch};
pub use receive::{MIDI_HELD, MIDI_INPUTS, MPE, Route};
pub use redraw::{MISFIT, Redraw};
pub use stage::{Graph, Refused, Stager, Staging};
pub use tap::Tapped;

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
pub const MAX_PORTS: usize = 96;

struct Slot {
    module: Box<dyn Module>,
    /// Base param values, as the host set them.
    params: Vec<f32>,
    /// For each param the player holds ([`Engine::hold_param`]), the value
    /// beneath the one held in `params`, which comes back.
    beneath: Vec<Option<f32>>,
    /// The params the player's hand has, whose lanes wait
    /// ([`Engine::hand_param`]).
    hands: Vec<bool>,
    /// Per-param overrides from `Lock` events, until `Unlock`.
    locks: Vec<Option<f32>>,
    /// `params` with `locks` applied: what the module sees.
    effective: Vec<f32>,
    /// One buffer per output port.
    outputs: Vec<Vec<f32>>,
    /// One buffer per input port: the sum of its sources.
    inputs: Vec<Vec<f32>>,
    /// Sources of each input port, each delayed to the slot's latest
    /// arrival (B5).
    sources: Vec<Vec<latency::Source>>,
    connected_inputs: u64,
    /// Slots whose events this slot receives.
    event_sources: Vec<usize>,
    /// Slots whose notes from the host this slot hears too.
    hears: Vec<usize>,
    /// Their events, held until the slot's sound is as late (B5).
    later: Later,
    events_out: Box<EventQueue>,
    /// Notes from the host for the next block.
    host_events: Box<EventQueue>,
    /// Peak of the first two outputs since the meters were last read.
    peak: [f32; 2],
    /// The module's own channels, those it meters ([`Module::channel_meter`]).
    channels: Box<[Channel]>,
    /// What modulates this slot's params (see [`modulation`]).
    modulation: Vec<Live>,
    /// What the player's hands add to them.
    pushes: Pushes,
    /// Modulation changed: evaluate at the next piece, on the grid or not.
    stale_modulation: bool,
    /// No block has passed since the module was made or reset.
    fresh: bool,
    /// Footswitch state of an insert (effects only).
    bypass: Option<Bypass>,
    /// The track's fine tuning (instruments only).
    fine: Fine,
    /// Live notes retriggered on the grid (see [`repeat`]).
    repeat: NoteRepeat,
    /// Carries the sound over a live edit (see [`seam`]).
    seam: seam::Seam,
    /// Bad-audio state (see [`guard`]).
    guard: Guard,
    /// The params the module last processed or was reset with, so a host
    /// change wakes it (see [`Activity`]).
    heard: Vec<f32>,
    /// Output ports whose last block was all zeros, one bit each.
    silent: u128,
    /// The outputs hold +0.0 written for a skipped block.
    zeroed: bool,
    /// Input ports whose buffers hold +0.0 throughout, one bit each.
    still: u64,
    /// What the slot did in the last block.
    activity: Activity,
    /// The overload step last applied to the module (`None`: not yet).
    step: Option<Step>,
}

/// How loud one of a module's own channels was.
#[derive(Clone, Copy, Debug, Default)]
struct Channel {
    /// Its peak since the levels were last taken.
    peak: f32,
    /// How often one was taken at full scale ([`status::next_clip`]).
    clips: u8,
}

/// What a slot did in the last block (B11).
///
/// A module that declares itself at rest ([`Module::at_rest`]) is skipped
/// while its inputs are silent, it receives no events or pushes, the params
/// it last heard stand, also under a curve, its footswitch is settled on and the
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
    /// Who hears the host's input.
    input: Option<PatchInput>,
    /// How late the program output is against the sequencers' clock: the
    /// playhead and the click wait this long (B5).
    latency: usize,
    /// A cycle in the graph runs through a latent module.
    latency_ambiguous: bool,
    transport: Transport,
    /// The transport of the last block: a change wakes every slot.
    last_transport: Transport,
    /// Idle slots may sleep (B11); off, every slot runs every block.
    sleeping: bool,
    /// What the engine gives up to keep time (B10).
    step: Step,
    frame: u64,
    /// Frames of the last block.
    block: usize,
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
    /// The trip the status reports ([`Engine::trip`]).
    report: trip::Report,
    samples: Vec<(Key, Asset)>,
    /// Runtime click and count-in, beside the program.
    metronome: metronome::Metronome,
    /// Where the bar lines fall.
    meter: Meter,
    /// Channels report their level before the fader (runtime only).
    prefader: bool,
    /// The module the interface watches, once a host made room for it.
    watch: Option<Box<watch::Watch>>,
    /// The places a host listens to ([`Engine::tap`]).
    listeners: Option<Box<tap::Listeners>>,
    /// Per slot: how late its output is against the sequencers' clock.
    arrival: Vec<usize>,
    /// What the player is heard to play, for recording ([`Engine::hear`]).
    ear: Box<heard::Ear>,
    /// MIDI for host ports until the host drains it, in frame order (H2).
    midi: midi::MidiQueue,
    /// The MIDI clock host ports hear.
    clock: clock::ClockOut,
    /// The MIDI clock the song follows.
    follow: follow::ClockIn,
    /// Live notes waiting for their frame.
    live: live::LiveQueue,
    /// Which tracks MIDI in plays, and where its held notes went.
    receive: receive::Receive,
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
            input: None,
            latency: 0,
            latency_ambiguous: false,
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
            block: 0,
            pending_restart: false,
            events_in: Box::default(),
            module_events: Box::default(),
            scheduled: Vec::with_capacity(MAX_SCHEDULED),
            dropped_events: 0,
            trips: 0,
            report: trip::Report::default(),
            samples: Vec::new(),
            metronome: metronome::Metronome::new(sample_rate, max_block.max(1)),
            meter: Meter::default(),
            prefader: false,
            watch: None,
            listeners: None,
            arrival: Vec::new(),
            ear: Box::default(),
            midi: midi::MidiQueue::new(),
            clock: clock::ClockOut::default(),
            follow: follow::ClockIn::new(Transport::default().tempo),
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
            outputs: 4,
            inputs: 2,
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

    /// Tunes the notes `slot` plays from now on by `cents`, up to
    /// [`confu_sdk::FINE`] either way (see [`fine`]). Returns false if `slot`
    /// holds no instrument or `cents` is not a number.
    pub fn set_fine(&mut self, slot: usize, cents: f32) -> bool {
        self.slot_mut(slot).is_some_and(|s| s.fine.set(cents))
    }

    /// Sets a param immediately, clamping the value to its range and replacing
    /// pending changes for that param. Returns false for an unknown target.
    pub fn set_param(&mut self, slot: usize, index: usize, value: f32) -> bool {
        let Some(s) = self.slot_mut(slot) else {
            return false;
        };
        match s.module.descriptor().params.get(index) {
            Some(p) => {
                *s.base(index) = p.clamp(value);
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
    /// [`receive`]). Its notes play as live notes ([`Engine::live`]), its
    /// modulation wheel pushes a param ([`Engine::push_param`]); other
    /// controllers and program changes are left for later. A system message
    /// is the clock's ([`Engine::follow_clock`]). Never allocates.
    pub fn receive_midi(&mut self, port: u8, frame: u64, message: &[u8]) {
        if message.first().is_some_and(|status| *status >= 0xF0) {
            return self.lead(port, frame, message);
        }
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
        self.turn_wheels();
    }

    /// Has the keyboards' modulation wheels push what they reach now.
    fn turn_wheels(&mut self) {
        let slots = &mut self.slots;
        self.receive.settle(&mut |slot, param, offset| {
            if let Some(s) = slots.get_mut(slot).and_then(Option::as_mut) {
                s.pushes.set(param, offset);
            }
        });
    }

    /// Names the selected track, a MIDI route's `track`: MIDI on a channel
    /// no track claims plays it. `None` selects nothing.
    pub fn select_track(&mut self, track: Option<u32>) {
        self.receive.select(track);
        self.turn_wheels();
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
        let known = receive.set_input(port, notes, auto, *now, &mut |slot, at, kind| {
            deliver(slots, live, transport, *now, slot, at, kind)
        });
        self.turn_wheels();
        known
    }

    /// Whether the keyboard on MIDI input `port` gives each finger a channel
    /// (MPE), for one that does not say so by itself.
    pub fn set_mpe(&mut self, port: u8, on: bool) {
        let Self {
            slots,
            live,
            transport,
            frame: now,
            receive,
            ..
        } = self;
        receive.set_mpe(port, on, *now, &mut |slot, at, kind| {
            deliver(slots, live, transport, *now, slot, at, kind)
        });
    }

    /// Sets how far the pitch wheel of MIDI input `port` bends its notes, in
    /// semitones: 2 until set, or until the device says by itself.
    pub fn set_bend_range(&mut self, port: u8, semitones: u8) {
        let Self {
            slots,
            live,
            transport,
            frame: now,
            receive,
            ..
        } = self;
        receive.set_range(port, semitones, *now, &mut |slot, at, kind| {
            deliver(slots, live, transport, *now, slot, at, kind)
        });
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

    /// Moves a param by `offset` of its range, `-1..=1`, on top of its value
    /// and all that modulates it, until told otherwise; 0 lets go and leaves
    /// the value as it was. It stays with the module through a live
    /// [`Patch::carry`]. Returns false for no such param, no number, or more
    /// than [`modulation::MAX_PUSHES`] on the slot.
    pub fn push_param(&mut self, slot: usize, param: usize, offset: f32) -> bool {
        self.slot_mut(slot)
            .is_some_and(|s| param < s.params.len() && s.pushes.set(param, offset))
    }

    /// Holds a param at `value` until told otherwise, over the value the
    /// host sets, step locks and lanes; `None` lets go, and what they say
    /// plays again. Modulators and pushes still move it. It stays with the
    /// module through a live [`Patch::carry`]. Returns false for no such
    /// param or no number.
    pub fn hold_param(&mut self, slot: usize, param: usize, value: Option<f32>) -> bool {
        let Some(s) = self.slot_mut(slot) else {
            return false;
        };
        let Some(p) = s.module.descriptor().params.get(param) else {
            return false;
        };
        match value {
            Some(value) if value.is_nan() => return false,
            Some(value) => {
                let was = core::mem::replace(&mut s.params[param], p.clamp(value));
                s.beneath[param].get_or_insert(was);
            }
            None => {
                if let Some(own) = s.beneath[param].take() {
                    s.params[param] = own;
                }
            }
        }
        true
    }

    /// Puts the player's hand on a param, or takes it off: under it the
    /// param plays what the host sets, and its lanes wait. Step locks and all
    /// that moves the param go on. It stays with the module through a live
    /// [`Patch::carry`]. Returns false for no such param.
    pub fn hand_param(&mut self, slot: usize, param: usize, on: bool) -> bool {
        let hand = self.slot_mut(slot).and_then(|s| s.hands.get_mut(param));
        hand.map(|hand| *hand = on).is_some()
    }

    /// Writes module data (see [`Module::write_data`]), or at
    /// [`TUNING`] how an instrument's keys are tuned (see [`fine`]).
    pub fn write_data(&mut self, slot: usize, offset: usize, data: &[f32]) -> bool {
        self.slot_mut(slot).is_some_and(|s| {
            if offset == TUNING as usize {
                s.fine.tune(data)
            } else {
                s.module.write_data(offset, data)
            }
        })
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

    /// Sets whether host port `port`, from 0, hears the song's MIDI clock:
    /// off at first, and for a port out of range.
    pub fn set_midi_clock(&mut self, port: u8, on: bool) {
        self.clock.set(port, on);
    }

    /// Takes the MIDI for host ports, oldest first (H2), each message on the
    /// frame that is heard with it: the program's latency after its place on
    /// the engine's clock. Hosts drain after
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

    /// Whether the guard silenced `slot` since the last call, then clears
    /// it (see [`guard`]).
    pub fn take_trip(&mut self, slot: usize) -> bool {
        self.slot_mut(slot)
            .is_some_and(|s| core::mem::take(&mut s.guard.tripped))
    }

    /// Peak level of `slot`'s first two outputs since the last call, then
    /// resets it.
    pub fn take_peak(&mut self, slot: usize) -> [f32; 2] {
        self.slot_mut(slot)
            .map(|s| core::mem::take(&mut s.peak))
            .unwrap_or_default()
    }

    /// Has every channel report its level before its fader, pan and mute
    /// (`on`) or after them (runtime only, never in a song).
    pub fn set_prefader(&mut self, on: bool) {
        self.prefader = on;
        for slot in self.slots.iter_mut().flatten() {
            slot.module.meter_before_fader(on);
        }
    }

    /// The peak of every module's own channels (mixer strips, returns,
    /// groups) since the last call, then resets them. One that was silent
    /// and has never clipped is left out, as are those past `out`'s room.
    /// Does not allocate.
    pub fn take_levels(&mut self, out: &mut status::Levels) {
        out.clear();
        for (slot, s) in self.slots.iter_mut().enumerate() {
            let Some(s) = s else { continue };
            for (channel, c) in s.channels.iter_mut().enumerate() {
                let peak = core::mem::take(&mut c.peak);
                if peak >= 1.0 {
                    c.clips = status::next_clip(c.clips);
                }
                if peak > 0.0 || c.clips > 0 {
                    out.push(status::Level {
                        slot: slot as u16,
                        channel: channel as u8,
                        clips: c.clips,
                        peak,
                    });
                }
            }
        }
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
            s.fine.forget();
            s.module.reset(&s.params);
            s.fresh = true;
            s.heard.copy_from_slice(&s.params);
            if let Some(b) = s.bypass.as_mut() {
                b.settle();
            }
            for c in s.sources.iter_mut().flatten() {
                c.delay.clear();
            }
            s.host_events.clear();
            s.events_out.clear();
            s.later.clear();
            s.seam.clear();
        }
    }
}

mod process;

impl Slot {
    /// Tells the module what `step` gives up: draft algorithms at
    /// [`Step::Draft`].
    fn apply_step(&mut self, step: Step) {
        self.module.set_quality(if step == Step::Draft {
            Quality::Draft
        } else {
            Quality::Full
        });
    }

    /// Where the host's value of param `k` goes: beneath the hand on it.
    fn base(&mut self, k: usize) -> &mut f32 {
        self.beneath[k].as_mut().unwrap_or(&mut self.params[k])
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

/// Topological order of occupied slots (Kahn's algorithm, sequencers first
/// among ready ones, then the lowest slot, so the order is deterministic and
/// any module can start to follow any sequencer). Slots on cycles are
/// appended in slot order; their back edges read the previous block.
fn execution_order(
    len: usize,
    cables: &[Cable],
    occupied: impl Fn(usize) -> bool,
    sequencer: impl Fn(usize) -> bool,
) -> Vec<usize> {
    let turn = |slot| Reverse((!sequencer(slot), slot));
    // Each source links to its outgoing edges in a single allocation.
    let mut first_edge = vec![None; len];
    let mut edges = Vec::with_capacity(cables.len());
    let mut indegree = vec![0_usize; len];
    for cable in cables {
        let (src, dst) = cable.order();
        if src != dst && occupied(src) && occupied(dst) {
            edges.push((dst, first_edge[src].replace(edges.len())));
            indegree[dst] += 1;
        }
    }
    let mut ready = BinaryHeap::with_capacity(len);
    ready.extend(
        (0..len)
            .filter(|&i| occupied(i) && indegree[i] == 0)
            .map(turn),
    );
    let mut order = Vec::with_capacity(len);
    while let Some(Reverse((_, slot))) = ready.pop() {
        order.push(slot);
        let mut edge = first_edge[slot];
        while let Some(index) = edge {
            let (dst, next) = edges[index];
            indegree[dst] -= 1;
            if indegree[dst] == 0 {
                ready.push(turn(dst));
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
mod tests;
