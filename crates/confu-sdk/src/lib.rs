//! The module contract.
//!
//! A module is a descriptor (what it is, which params and ports it has) plus a
//! realtime `process` function. Descriptors are the single source of truth:
//! UI controls, document schemas, automation targets and MIDI learn are all
//! generated from them.
//!
//! Keep this crate small. A change here must serve at least two modules.

#![no_std]
#![forbid(unsafe_code)]

#[cfg(test)]
extern crate std;

extern crate alloc;

use alloc::{boxed::Box, sync::Arc};
use confu_assets::pages::Want;
use confu_assets::{Header, Key, Sample};

mod descriptor;
pub mod midi;

pub use confu_dsp::smooth::SmoothingKind as Smoothing;
pub use descriptor::{
    Block, Curve, FADER_LAW, FADER_OFF_DB, Family, ModuleDescriptor, ModuleKind, Notch, Page,
    ParamDescriptor, PortDescriptor, PortKind, Unit, fader_db, fader_gain, fader_travel, fits,
};

/// Where the data of an instrument begins that the engine keeps itself: how
/// far each of the 128 MIDI keys is off its pitch, in octaves. No module sees
/// it, so an instrument's own data stays below.
pub const TUNING: u32 = 1 << 31;

/// The furthest a track is tuned either way, in cents: to the next key.
pub const FINE: f32 = 100.0;

/// How a module trades quality for time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// Its normal algorithms: what renders and the oracle hear.
    #[default]
    Full,
    /// Live, while the engine is short of time: cheaper algorithms with the
    /// same latency and level. Never set for a render.
    Draft,
}

/// Fixed facts about the environment a module runs in. Passed to
/// [`Module::prepare`], which is the only place a module may allocate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrepareContext {
    /// Samples per second.
    pub sample_rate: f32,
    /// Largest number of frames any single `process` call will ask for.
    pub max_block: usize,
}

impl PrepareContext {
    /// An output event queue sized for this block size.
    pub fn event_queue(&self) -> EventQueue {
        EventQueue::for_block(self.max_block)
    }
}

pub mod curve;
mod events;
mod meter;
mod taps;
pub mod track;
mod transport;

pub use events::{Event, EventKind, EventQueue, Expr, Flags, NoteId, Segment, segments};
pub use meter::{Bar, MAX_RUNS, Meter, Signature};
pub use taps::{TapPoint, Taps};
pub use transport::{CONTROL_GRID, Over, PPQ, Placed, Section, Transport};

/// Everything a module sees during one `process` call.
///
/// Two lifetimes on purpose: `'a` is this call's borrow of the port arrays and
/// `'io` is the life of the buffers themselves. With a single lifetime a host
/// could not reuse one port array across blocks, because `&mut [&mut T]` is
/// invariant in its inner lifetime.
pub struct ProcessContext<'a, 'io> {
    /// Frames to produce. Every buffer below holds at least this many.
    pub frames: usize,
    /// Current param values, in descriptor order, already clamped to range.
    /// Modules smooth them as their descriptor's [`Smoothing`] says.
    pub params: &'a [f32],
    /// Events for this block, sorted by offset, every offset `< frames`.
    pub events: &'a [Event],
    /// Where a module that emits events (a sequencer) writes them, sorted by
    /// offset. The host clears it before each call.
    pub events_out: &'a mut EventQueue,
    /// Musical time for this block.
    pub transport: &'a Transport,
    /// Bit mask of input ports with a source. Disconnected ports still have a
    /// zero-filled buffer. Modules can distinguish a mono route from stereo.
    pub connected_inputs: u64,
    /// One buffer per input port, in descriptor order.
    pub inputs: &'a [&'io [f32]],
    /// One buffer per output port, in descriptor order.
    pub outputs: &'a mut [&'io mut [f32]],
}

impl ProcessContext<'_, '_> {
    /// Whether an input port has a source connected.
    pub fn input_connected(&self, port: usize) -> bool {
        port < u64::BITS as usize && self.connected_inputs & (1 << port) != 0
    }
}

/// Makes modules by descriptor id. The engine is handed one, so it never
/// depends on a module crate, and a build can ship any set of modules.
pub trait ModuleFactory: Sync {
    /// Every module type this factory makes, in a stable order.
    fn descriptors(&self) -> &'static [&'static ModuleDescriptor];

    /// A new module of type `id`, or `None` if this factory does not make
    /// it. Allocates: never call it on the audio thread.
    fn create(&self, id: &str) -> Option<alloc::boxed::Box<dyn Module>>;

    /// The descriptor of type `id`.
    fn descriptor(&self, id: &str) -> Option<&'static ModuleDescriptor> {
        self.descriptors().iter().copied().find(|d| d.id == id)
    }
}

/// A unit of DSP.
pub trait Module: Send {
    /// The static description of this module type.
    fn descriptor(&self) -> &'static ModuleDescriptor;

    /// Called off the realtime path whenever the sample rate or block size
    /// changes. Allocate everything the module needs here.
    fn prepare(&mut self, ctx: &PrepareContext);

    /// Clears state (voices, delay lines, phases) without allocating, and
    /// jumps to `params` with no smoothing.
    fn reset(&mut self, params: &[f32]);

    /// Realtime. Must not allocate, lock, block, or do I/O.
    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>);

    /// Whole frames by which the output trails the input and events that
    /// make it (an oversampler's round trip, a lookahead), so the host can
    /// delay parallel paths to match. Changes only in `prepare`.
    fn latency_frames(&self) -> usize {
        0
    }

    /// Writes module data (a sequencer's steps; later, sample frames)
    /// starting at `offset`. Called between blocks; must not allocate.
    /// Returns `false` if the module has no data or the range does not fit.
    fn write_data(&mut self, offset: usize, data: &[f32]) -> bool {
        let _ = (offset, data);
        false
    }

    /// The assets this module binds to. Read during graph or asset updates.
    fn sample_keys(&self) -> &[Key] {
        &[]
    }

    /// Bind the immutable asset `key`, one of [`Module::sample_keys`], between
    /// host render calls.
    fn bind_sample(&mut self, _key: &Key, _sample: Arc<Sample>) {}

    /// Plays the asset `key`, one of [`Module::sample_keys`], from pages from
    /// here on, unless it does; none are there yet. Between host render calls;
    /// may allocate.
    fn bind_pages(&mut self, _key: &Key, _header: Header) {}

    /// The page this module needs most, of those that `asked` does not say are
    /// on their way.
    fn wants_page(&self, _asked: &dyn Fn(&Key, u32) -> bool) -> Option<Want> {
        None
    }

    /// Takes `page` of the asset `key` ([`Pages::put`]), between host render
    /// calls; must not allocate. False when it has no use for it, or it is no
    /// good: a page it needs is one it wants again.
    ///
    /// [`Pages::put`]: confu_assets::pages::Pages::put
    fn put_page(&mut self, _key: &Key, _page: u32, _pcm: &[u8]) -> bool {
        false
    }

    /// The step a note played at `tick` belongs to, once the block with
    /// that tick has rendered.
    fn record_target(&self, _tick: f64) -> Option<Placed> {
        None
    }

    /// The pattern a sequencer plays at `tick`, and the steps (fractional)
    /// since that pattern's loop began: what positions the pattern's
    /// automation.
    /// Answers for the ticks of the block just rendered and, while stopped,
    /// for the parked position. Called between modules; must not allocate.
    fn loop_at(&self, _tick: f64) -> Option<(u8, f64)> {
        None
    }

    /// Where a sequencer that plays the song's sections is at `tick`; none
    /// while it loops a pattern. Answers for the ticks [`Self::loop_at`] does.
    fn section_at(&self, _tick: f64) -> Option<Section> {
        None
    }

    /// The hits a sequencer has played since it was built, wrapping: one
    /// a ratchet's repeat, however many notes its chord holds, and none for
    /// a step its condition, chance or mute skips. A screen lights on each.
    /// Moves with the module on a replace. Called between blocks; must not
    /// allocate.
    fn hits(&self) -> u16 {
        0
    }

    /// Fundamental frequency for the display trigger. Zero means no stable pitch.
    fn display_pitch(&self) -> f32 {
        0.0
    }

    /// Gain multiplier reported to the display. Unity means no gain reduction.
    fn display_gain(&self) -> f32 {
        1.0
    }

    /// How far a module that turns down low, mid and high apart holds each
    /// back, in decibels. None for any other.
    fn display_cuts(&self) -> [f32; 3] {
        [0.0; 3]
    }

    /// The signatures the song plays through, whenever they may have
    /// changed. A module that keeps bars reads them; any other ignores it.
    fn follow_meter(&mut self, meter: &Meter) {
        let _ = meter;
    }

    /// Has [`Module::channel_meter`] measure each channel before its fader,
    /// pan and mute (`on`) or after them, as a new module does. A module
    /// without channels ignores it.
    fn meter_before_fader(&mut self, on: bool) {
        let _ = on;
    }

    /// Level of one of the module's own channels (a mixer strip, a return
    /// or a group) over the last `process`, after its fader unless
    /// [`Module::meter_before_fader`] says before: `[peak_left,
    /// peak_right, energy]`, where energy is the mean of `(l² + r²) / 2`.
    /// `None` when the module has no such channel. The engine calls it after
    /// each `process`; must not allocate.
    fn channel_meter(&self, channel: usize) -> Option<[f32; 3]> {
        let _ = channel;
        None
    }

    /// Where a module keeps the room to hand out its own channels' sound
    /// ([`Taps`]), for places no port carries: `process` writes every
    /// channel it finds there. `None` for a module without such channels.
    /// Called before and after each `process`; must not allocate.
    fn taps(&mut self) -> Option<&mut Option<Box<Taps>>> {
        None
    }

    /// A small readout of state for the host's display (a sequencer's
    /// playhead). Writes up to `out.len()` values and returns how many.
    /// Called between blocks; must not allocate.
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let _ = out;
        0
    }

    /// Where a module that plays one recording from its own playhead is in
    /// it; none for any other. Called between blocks; must not allocate.
    fn track(&self) -> Option<track::Track> {
        None
    }

    /// The module rests: with silent inputs, no events and the params it
    /// last heard, `process` would write +0.0 to every output and change
    /// nothing that [`Module::skip`] does not advance. The engine then calls
    /// `skip` in place of `process` until something arrives. Exact, never
    /// close: a quiet tail is not at rest, so decaying state snaps to zero
    /// first; rest may also be a steady state that silence leaves alone.
    /// Called between blocks; must not allocate.
    fn at_rest(&self) -> bool {
        false
    }

    /// Advances what runs on in silence (a ring position, a counter) by
    /// `frames`, as `process` of that much silence would, so a woken module
    /// continues exactly where a running one would be. `transport` is the
    /// block's, never one that restarted. Cheap: at most a step or two a
    /// frame. Called only at rest, from the audio thread: same rules as
    /// `process`.
    fn skip(&mut self, transport: &Transport, frames: usize) {
        let _ = (transport, frames);
    }

    /// Voices sounding and voices the instrument has: `(0, 0)` for modules
    /// without voices. Called between blocks; must not allocate.
    fn voices(&self) -> (usize, usize) {
        (0, 0)
    }

    /// How much work the module may spend (see [`Quality`]). Called between
    /// blocks; must not allocate.
    fn set_quality(&mut self, quality: Quality) {
        let _ = quality;
    }

    /// The MIDI this module sends to a host port (H2), if it plays an
    /// external instrument. The engine takes the messages after each
    /// `process` call, and releases every held key when the module leaves
    /// the graph. Must not allocate.
    fn midi_out(&mut self) -> Option<&mut midi::MidiOut> {
        None
    }
}
