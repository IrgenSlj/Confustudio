//! The engine in a browser's audio worklet.
//!
//! Plain `extern "C"` exports and no imports: the worklet instantiates the
//! module with `{}`, and `cargo xtask web` refuses a build that imports
//! anything. Every pointer is an offset into the module's memory.
//!
//! From the worklet:
//!
//! ```text
//! const web = confu_create(sampleRate, renderQuantumSize);  // 0: refused
//! hello at confu_hello(web), hello::LEN bytes                 (F5)
//! write a patch's JSON at confu_input(web, n); confu_load(web, n)
//! each block: confu_stage(web)
//!             write records at confu_input(web, n); confu_apply(web, n)
//!             t = clock; confu_process(web, frames); confu_timed(web, clock - t)
//!             the MIDI that leaves with it: confu_midi(web)
//!             read channel c of the block at confu_output(web, c)
//!           confu_callback(web, frames, clock - start of the callback)
//! a take of what plays: confu_capture(web, bars), then each block
//!             what it gave at confu_captured(web)
//! on a dropout the page heard of: confu_underrun(web, frames)
//! once the page moved it to another context: confu_settle(web)
//! now and then: status at confu_status(web), status::LEN bytes, and the
//!             pages of long takes: confu_want(web), confu_page(web, n)
//! ```
//!
//! The hello names the output channels, in port order (the program pair,
//! then the headphones'). The clock is whatever the worklet scope has, in seconds: the
//! engine learns its step and times blocks in windows it resolves (B10,
//! [`Timing`]).
//!
//! A load builds one new module per block and switches whole once all are
//! built (B2): the worklet's clock is too coarse to time a budget, and one
//! module is the smallest step there is.
//!
//! `confu_create`, `confu_input`, `confu_load`, `confu_stage`, `confu_take`,
//! `confu_want` and `confu_capture` can allocate.
//! The memory `confu_create` reserves holds the loads of any demo; one
//! beyond it grows the memory, which detaches every view on it: the
//! worklet makes its views again after those calls. Nothing else
//! allocates.

#![allow(unsafe_code, reason = "the C ABI the worklet calls, over a raw handle")]

mod capture;
mod ear;
mod midi;
mod pages;
mod recall;
mod stems;
mod take;

pub use capture::{Captured, NO_BAR, confu_capture, confu_captured};
pub use confu_engine::status;
pub use midi::confu_midi;
pub use pages::{confu_page, confu_want};
pub use stems::{confu_tap, confu_tap_late, confu_tapped, confu_untapped};
pub use take::confu_take;

use confu_engine::counters::{HostCounters, LOAD_BINS};
use confu_engine::load::{Load, Mode, Overload, Timed, Timing};
use confu_engine::{Engine, Graph, MISFIT, Patch, Redraw, Stager, Staging, hello, protocol};
use confu_rt::trash::{self, Collector, Trash};
use status::{Gains, HeardNotes, Levels, Playheads, Status};

/// The largest block a host may ask for.
pub const MAX_BLOCK: u32 = 1 << 14;

/// Memory the engine takes when it is made, in seconds of one channel of
/// audio at the device's rate: delay lines are most of a graph. Two
/// graphs of the heaviest demo, the most a load holds at once, measured
/// 186 s at their high-water. Loads within it never grow the memory (F4).
pub const RESERVE_SECONDS: f32 = 256.0;

/// One engine and the buffers it shares with the worklet.
pub struct Web {
    engine: Engine,
    take: take::Take,
    asked: pages::Asked,
    capture: capture::Capture,
    captured: Captured,
    midi: midi::Outgoing,
    recall: recall::Recall,
    /// What [`confu_line`] says.
    line: i32,
    stager: Stager,
    /// The load being built.
    staging: Option<Staging>,
    /// The graph the last install replaced, until the next one.
    trash: Trash<Box<Graph>>,
    collector: Collector<Box<Graph>>,
    sample_rate: f32,
    /// One block per output channel the hello names.
    outputs: Vec<Vec<f32>>,
    /// The headphones have outputs of their own ([`confu_apart`]).
    apart: bool,
    /// What the device's input brings.
    ear: ear::Ear,
    /// Frames the last [`confu_process`] rendered and no
    /// [`confu_timed`] has timed yet.
    untimed: usize,
    timing: Timing,
    overload: Overload,
    /// The output's gain: down to silence for a break (B10), and up after.
    gain: f32,
    /// The whole callback's windows and meter, beside the render's.
    callback_timing: Timing,
    callback_load: Load,
    host: HostCounters,
    /// Patch JSON or control records from the worklet.
    input: Vec<u8>,
    /// Why the last load failed, as UTF-8.
    error: Vec<u8>,
    hello: [u8; hello::LEN],
    status: [u8; status::LEN],
    /// The largest output sample on each side since the last status.
    peak: [f32; 2],
    /// Reports whose peak reached full scale ([`status::next_clip`]).
    clips: u8,
}

/// An engine with no patch, for a device at `sample_rate` that asks for
/// blocks of `block` frames, or null when either is out of range. Allocates.
#[unsafe(no_mangle)]
pub extern "C" fn confu_create(sample_rate: f32, block: u32) -> *mut Web {
    if !(sample_rate.is_finite() && sample_rate > 0.0 && (1..=MAX_BLOCK).contains(&block)) {
        return core::ptr::null_mut();
    }
    let block = block as usize;
    reserve(sample_rate);
    let mut engine = Engine::new(&confu_modules::MODULES, sample_rate, block);
    engine.prepare_watch();
    let channels = usize::from(engine.hello().outputs);
    let (trash, collector) = trash::channel(1);
    Box::into_raw(Box::new(Web {
        stager: engine.stager(),
        staging: None,
        trash,
        collector,
        engine,
        take: take::Take::default(),
        asked: pages::Asked::default(),
        capture: capture::Capture::default(),
        captured: Captured::default(),
        midi: midi::Outgoing::new(),
        recall: recall::Recall::new(sample_rate),
        line: STOPPED,
        sample_rate,
        outputs: vec![vec![0.0; block]; channels],
        apart: false,
        ear: ear::Ear::new(block),
        untimed: 0,
        timing: Timing::default(),
        overload: Overload::default(),
        gain: 1.0,
        callback_timing: Timing::default(),
        callback_load: Load::default(),
        host: HostCounters::default(),
        input: Vec::new(),
        error: Vec::new(),
        hello: [0; hello::LEN],
        status: [0; status::LEN],
        peak: [0.0; 2],
        clips: 0,
    }))
}

/// Grows the memory once by [`RESERVE_SECONDS`] and hands it to the
/// allocator, which keeps what is freed: loads take it from there. On a
/// device that will not give that much, the memory grows as loads need it.
fn reserve(sample_rate: f32) {
    if cfg!(target_arch = "wasm32") {
        let mut room = Vec::<f32>::new();
        let samples = (RESERVE_SECONDS * sample_rate) as usize;
        if room.try_reserve_exact(samples).is_ok() {
            // Kept, or the compiler drops the allocation with the free.
            drop(core::hint::black_box(room));
        }
    }
}

/// Frees an engine.
///
/// # Safety
/// `web` comes from [`confu_create`] and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_destroy(web: *mut Web) {
    if !web.is_null() {
        // SAFETY: the caller hands back a pointer from `Box::into_raw`.
        drop(unsafe { Box::from_raw(web) });
    }
}

/// The engine's hello (F5), [`hello::LEN`] bytes.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_hello(web: *mut Web) -> *const u8 {
    // SAFETY: the caller passes a live engine, used by one thread.
    let Some(web) = (unsafe { web.as_mut() }) else {
        return core::ptr::null();
    };
    web.hello = web.engine.hello().encode();
    web.hello.as_ptr()
}

/// Room for `len` bytes of input, for the next [`confu_load`] or
/// [`confu_apply`]. Allocates only past every earlier request.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_input(web: *mut Web, len: u32) -> *mut u8 {
    // SAFETY: the caller passes a live engine, used by one thread.
    let Some(web) = (unsafe { web.as_mut() }) else {
        return core::ptr::null_mut();
    };
    web.input.resize(len as usize, 0);
    web.input.as_mut_ptr()
}

/// Begins loading the patch JSON in the first `len` input bytes; then
/// [`confu_stage`] builds it. A fresh load stops the transport at tick 0.
/// Curves alone ([`Redraw`]) are in place at once.
/// 0 when the patch was good; otherwise the length of the reason at
/// [`confu_error`], and the engine plays on as it was. A load still being
/// built is finished first. Allocates.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_load(web: *mut Web, len: u32) -> u32 {
    // SAFETY: the caller passes a live engine, used by one thread.
    let Some(web) = (unsafe { web.as_mut() }) else {
        return 0;
    };
    let text = web
        .input
        .get(..len as usize)
        .ok_or_else(|| "the patch is longer than the input".to_owned())
        .and_then(|b| core::str::from_utf8(b).map_err(|e| format!("the patch is not UTF-8: {e}")));
    let curves = text.as_ref().is_ok_and(|text| Redraw::is(text));
    let begun = if curves {
        let redraw = text.and_then(|t| Redraw::from_json(t, &confu_modules::MODULES));
        redraw.and_then(|mut redraw| {
            web.install();
            let fits = web.engine.redraw(&mut redraw);
            fits.then_some(()).ok_or_else(|| MISFIT.to_owned())
        })
    } else {
        let patch = text.and_then(|t| Patch::from_json(t, &confu_modules::MODULES));
        patch.map(|patch| {
            web.install();
            web.staging = Some(web.stager.begin(patch));
        })
    };
    match begun {
        Ok(()) => {
            web.error.clear();
            0
        }
        Err(why) => {
            web.error = why.into_bytes();
            u32::try_from(web.error.len()).unwrap_or(u32::MAX).max(1)
        }
    }
}

/// Builds the next new module of the load [`confu_load`] began: 1 while
/// more is left, 0 once the load is in place, or when none was waiting.
/// The install between blocks only moves and swaps; the call after it
/// frees the graph it replaced, so two graphs at most share the memory
/// (F4). Allocates.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_stage(web: *mut Web) -> u32 {
    // SAFETY: the caller passes a live engine, used by one thread.
    let Some(web) = (unsafe { web.as_mut() }) else {
        return 0;
    };
    let Some(staging) = web.staging.as_mut() else {
        web.collector.collect();
        return 0;
    };
    if staging.step() {
        return 1;
    }
    web.install();
    0
}

/// Seconds the sound takes to fade for a break, and to come back.
const FADE_SECONDS: f32 = 0.05;

impl Web {
    /// Fades the output's first `n` frames for a break, stopping the
    /// transport once they are silent, or back up when what plays has begun.
    fn fade(&mut self, n: usize) {
        let resting = self.overload.needs_break();
        if !resting && self.gain == 1.0 {
            return;
        }
        let by = if resting { -1.0 } else { 1.0 } / (FADE_SECONDS * self.sample_rate);
        let from = self.gain;
        let at = |i: usize| (from + by * (i + 1) as f32).clamp(0.0, 1.0);
        for out in &mut self.outputs {
            for (i, x) in out[..n].iter_mut().enumerate() {
                *x *= at(i);
            }
        }
        self.gain = at(n.max(1) - 1);
        // Once: a Play that comes before the player's pick stands.
        if from > 0.0 && self.gain == 0.0 {
            self.engine.stop();
        }
    }

    /// Finishes the load being built, if any, and switches to it.
    fn install(&mut self) {
        let Some(staging) = self.staging.take() else {
            return;
        };
        self.collector.collect();
        // The trash was just emptied, and the stager began this graph
        // against the one running: nothing refuses it.
        if let Err(refused) = self
            .engine
            .install(self.stager.finish(staging), &mut self.trash)
        {
            unreachable!("the engine refused a staged graph: {refused:?}");
        }
    }
}

/// Why the last [`confu_load`] failed, as UTF-8.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_error(web: *mut Web) -> *const u8 {
    // SAFETY: the caller passes a live engine, used by one thread.
    unsafe { web.as_ref() }.map_or(core::ptr::null(), |web| web.error.as_ptr())
}

/// Applies the control records in the first `len` input bytes
/// ([`protocol`]). Returns the bytes read: `len`, or the position of a
/// malformed record, where it stopped; the records before it took effect.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_apply(web: *mut Web, len: u32) -> u32 {
    // SAFETY: the caller passes a live engine, used by one thread.
    let Some(web) = (unsafe { web.as_mut() }) else {
        return 0;
    };
    let len = (len as usize).min(web.input.len());
    match protocol::apply(&mut web.engine, &web.input[..len]) {
        Ok(_) => len as u32,
        Err(at) => at as u32,
    }
}

/// Renders `frames`, at most the block size, into the output buffers and
/// returns how many it rendered. The program peak is measured before
/// the headphones replace device output, unless they have their own
/// ([`confu_apart`]), and the metronome click joins what the player hears.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_process(web: *mut Web, frames: u32) -> u32 {
    // SAFETY: the caller passes a live engine, used by one thread.
    let Some(web) = (unsafe { web.as_mut() }) else {
        return 0;
    };
    let [left, right, phones_l, phones_r] = web.outputs.as_mut_slice() else {
        return 0;
    };
    let n = (frames as usize).min(left.len());
    let (left, right) = (&mut left[..n], &mut right[..n]);
    let (phones_l, phones_r) = (&mut phones_l[..n], &mut phones_r[..n]);
    let (program, cue) = ([&mut *left, &mut *right], [&mut *phones_l, &mut *phones_r]);
    let monitoring = match web.ear.block(n) {
        Some(input) => web.engine.process_live(input, program, cue),
        None => web.engine.process_with_cue(program, cue),
    };
    for (peak, side) in web.peak.iter_mut().zip([&*left, &*right]) {
        *peak = side.iter().fold(*peak, |m, x| m.max(x.abs()));
    }
    let engine = &web.engine;
    let bar = engine.last_bar(n).map(|(at, ticks)| (at, ticks as u32));
    let line = (bar, engine.latency());
    let now = (engine.frame(), engine.playing());
    web.capture.hear([left, right], now, line);
    web.recall.hear([left, right], now, line);
    web.line = match line {
        _ if !now.1 => STOPPED,
        (Some((line, _)), late) => (line + late) as i32,
        (None, _) => NO_LINE,
    };
    let heard = if !monitoring {
        phones_l.fill(0.0);
        phones_r.fill(0.0);
        [left, right]
    } else if web.apart {
        [phones_l, phones_r]
    } else {
        left.copy_from_slice(phones_l);
        right.copy_from_slice(phones_r);
        [left, right]
    };
    // The click plays beside the music, in the headphones if they are in
    // use: heard, never metered.
    let click = web.engine.click_buffer();
    for side in heard {
        for (x, c) in side.iter_mut().zip(click) {
            *x += c;
        }
    }
    web.untimed = n;
    web.fade(n);
    n as u32
}

/// No bar line in the block.
pub const NO_LINE: i32 = -1;
/// The transport stands still.
pub const STOPPED: i32 = -2;

/// How many frames after the last block's first a bar line in it is heard,
/// or [`NO_LINE`] or [`STOPPED`].
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_line(web: *const Web) -> i32 {
    // SAFETY: the caller passes a live engine, used by one thread.
    unsafe { web.as_ref() }.map_or(STOPPED, |web| web.line)
}

/// The last block's samples on output `channel`, as many as the block
/// size; null past the channels the hello names.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_output(web: *mut Web, channel: u32) -> *const f32 {
    // SAFETY: the caller passes a live engine, used by one thread.
    unsafe { web.as_ref() }
        .and_then(|web| web.outputs.get(channel as usize))
        .map_or(core::ptr::null(), |out| out.as_ptr())
}

/// Frames the output lags the music by, on its slowest path: an export
/// leaves them out.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_latency(web: *const Web) -> u32 {
    // SAFETY: the caller passes a live engine, used by one thread.
    unsafe { web.as_ref() }.map_or(0, |web| web.engine.latency() as u32)
}

/// Whether the headphones have outputs of their own, channels 2 and 3 of
/// [`confu_output`]; if not, they are heard in place of the program.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_apart(web: *mut Web, apart: u32) {
    // SAFETY: the caller passes a live engine, used by one thread.
    if let Some(web) = unsafe { web.as_mut() } {
        web.apart = apart != 0;
    }
}

/// Where the samples of the device's input go, `side` 0 the left and 1 the
/// right, as many as the block size; null past them. [`confu_hear`] says that
/// they are there.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_ear(web: *mut Web, side: u32) -> *mut f32 {
    // SAFETY: the caller passes a live engine, used by one thread.
    unsafe { web.as_mut() }
        .and_then(|web| web.ear.side(side as usize))
        .map_or(core::ptr::null_mut(), <[f32]>::as_mut_ptr)
}

/// The next block hears the input's `sides` written into [`confu_ear`]: 1 is
/// heard on both sides. Without a call it hears none.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_hear(web: *mut Web, sides: u32) {
    // SAFETY: the caller passes a live engine, used by one thread.
    if let Some(web) = unsafe { web.as_mut() } {
        web.ear.hear(sides);
    }
}

/// How the player lets the engine use the device (B10): 0 auto, 1 full, 2
/// light; any other number is auto. It also ends a break, if one is on: the
/// player has chosen how to go on.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_mode(web: *mut Web, mode: u32) {
    // SAFETY: the caller passes a live engine, used by one thread.
    let Some(web) = (unsafe { web.as_mut() }) else {
        return;
    };
    let mode = match mode {
        1 => Mode::Full,
        2 => Mode::Light,
        _ => Mode::Auto,
    };
    let rested = web.overload.needs_break();
    web.overload.set_mode(mode);
    if rested {
        web.overload.settle();
    }
    if rested && !web.engine.playing() {
        // The tails went by unheard: the next note starts clean, and whole.
        web.engine.reset();
        web.gain = 1.0;
    }
    web.engine.set_step(mode.step());
}

/// The last [`confu_process`] read `seconds` on the worklet's clock. Feeds
/// the load (B10) and the histogram (G3).
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_timed(web: *mut Web, seconds: f32) {
    // SAFETY: the caller passes a live engine, used by one thread.
    let Some(web) = (unsafe { web.as_mut() }) else {
        return;
    };
    if web.untimed > 0 {
        let period = web.untimed as f32 / web.sample_rate;
        web.untimed = 0;
        let timed = web.timing.block(seconds, period);
        web.host.load.record_timed(timed);
        match timed {
            Timed::Window { elapsed, period } => web.overload.observe(elapsed, period),
            Timed::TimerError => web.overload.timer_error(period),
            Timed::Waiting => {}
        }
    }
}

/// The whole callback that played `frames` read `seconds` on the
/// worklet's clock: edits, staging, rendering, collecting and the status
/// (G3). Its meter and histogram sit beside the render's; only the
/// render's load calls for a break.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_callback(web: *mut Web, frames: u32, seconds: f32) {
    // SAFETY: the caller passes a live engine, used by one thread.
    let Some(web) = (unsafe { web.as_mut() }) else {
        return;
    };
    if frames > 0 {
        let timed = web
            .callback_timing
            .block(seconds, frames as f32 / web.sample_rate);
        web.host.callback.record_timed(timed);
        if let Timed::Window { elapsed, period } = timed {
            web.callback_load.observe(elapsed, period);
        }
    }
}

/// The page moved the engine to another context: what the device drops as
/// it starts there calls for no break.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_settle(web: *mut Web) {
    // SAFETY: the caller passes a live engine, used by one thread.
    if let Some(web) = unsafe { web.as_mut() } {
        web.overload.settle();
    }
}

/// The page heard the device play `frames` without audio (0 when it does
/// not know how many): counts it, toward a break while the song plays.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_underrun(web: *mut Web, frames: u32) {
    // SAFETY: the caller passes a live engine, used by one thread.
    let Some(web) = (unsafe { web.as_mut() }) else {
        return;
    };
    web.host.xruns = web.host.xruns.saturating_add(1);
    web.host.dropped_frames = web.host.dropped_frames.saturating_add(u64::from(frames));
    if web.engine.playing() {
        web.overload.underrun();
    }
}

/// The render-time histogram (G3): [`LOAD_BINS`] counts, for a debug
/// panel.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_load_bins(web: *mut Web) -> *const u64 {
    const _: () = assert!(LOAD_BINS == 23, "the page reads 23 bins");
    // SAFETY: the caller passes a live engine, used by one thread.
    unsafe { web.as_ref() }.map_or(core::ptr::null(), |web| web.host.load.bins().as_ptr())
}

/// The status now ([`status`]), [`status::LEN`] bytes; the output's and
/// the channels' peaks start again from silence.
///
/// # Safety
/// `web` comes from [`confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_status(web: *mut Web) -> *const u8 {
    // SAFETY: the caller passes a live engine, used by one thread.
    let Some(web) = (unsafe { web.as_mut() }) else {
        return core::ptr::null();
    };
    let mut levels = Levels::default();
    web.engine.take_levels(&mut levels);
    let bands = web.engine.bands();
    let loudness = web.engine.loudness();
    let sight = web.engine.sight();
    let peak = core::mem::take(&mut web.peak);
    if peak[0].max(peak[1]) >= 1.0 {
        web.clips = status::next_clip(web.clips);
    }
    let mut heard = HeardNotes::default();
    web.engine.heard(&mut heard);
    let trip = web.engine.trip();
    let e = &web.engine;
    let flags = if e.playing() { status::PLAYING } else { 0 }
        | if e.counting_in() {
            status::COUNTING_IN
        } else {
            0
        }
        | if web.overload.eased() {
            status::EASED
        } else {
            0
        }
        | if web.overload.needs_break() {
            status::RESTING
        } else {
            0
        }
        | status::step_flags(web.overload.mode().step());
    let host = &web.host;
    let mut playheads = Playheads::default();
    e.playheads(&mut playheads);
    let mut gains = Gains::default();
    e.gains(&mut gains);
    web.status = Status {
        flags,
        counters: e.counters(),
        ticks: e.playhead(),
        peak,
        load: web.overload.load(),
        worst: host.load.worst(),
        xruns: host.xruns,
        dropped_frames: host.dropped_frames,
        timer_errors: host.load.timer_errors(),
        playheads,
        callback_load: web.callback_load.value(),
        callback_worst: host.callback.worst(),
        callback_over: host.callback.over(),
        steady: web.overload.steady(),
        clips: web.clips,
        levels,
        gains,
        bands,
        loudness,
        sight,
        heard,
        trip,
        tracks: e.tracks(),
        led: e.led(),
    }
    .encode();
    web.status.as_ptr()
}
