//! `confu.punch`: hold-to-punch performance effects for the master bus.
//!
//! Four effects in series, each made to be played: held from a pad or key,
//! released to return. Stereo in, stereo out.
//!
//! 1. **Repeat** (hold): loops a slice of the music, `repeat_div` beats
//!    long. The slice starts on the last grid line, so a press anywhere in a
//!    beat repeats the beat you are in, in time. The first pass of the loop
//!    *is* the live signal (it is recorded while it plays), so engaging never
//!    clicks; each wrap crossfades the slice's continuation into its start.
//!    With `arp` set, every pass after the first replays the slice pitched
//!    to the next note of an arpeggio on 0, +7, +12 and +19 semitones (up,
//!    down, up-down or random): the slice is read that much faster and
//!    loops inside the grid line, and each pass and inner loop is gated by
//!    a short fade, so the steps never click.
//! 2. **Tape** (hold): a tape stop. Speed falls linearly to zero over
//!    `tape_time` beats; level follows speed, as a slowing playback head's
//!    does, so it ends in silence instead of a held DC value.
//! 3. **Crush** (`0..1`): bit depth from 16 down to 4 and sample-rate
//!    reduction up to 16×.
//! 4. **Filter** (`-1..1`): one knob. Left of centre a low-pass sweeps down
//!    to 80 Hz, right of centre a high-pass sweeps up to 8 kHz.
//! 5. **Cut** (`0..1`): blends the whole output into silence, gain
//!    `(1 - cut)²`, so a held repeat can be played as a gate.
//!
//! Changing `repeat_div` while a repeat is held starts a new slice on the
//! new grid line in a second slice buffer and crossfades into it, so the
//! rate can be swept during a hold without a click.
//!
//! It sits on the master bus before `confu.limiter`, so the final true-peak
//! ceiling holds while any effect plays (a resonant sweep or a crush can
//! overshoot); at rest nothing touches the signal.
//!
//! **Returns exactly.** At rest every stage is bypassed, so the output is
//! the input, bit for bit. Releases crossfade with ramps that land exactly
//! on their end values, and continuous controls fade their effect in over
//! the first 5% of travel from centre, so stages switch in and out without
//! a click.

use confu_dsp::{
    filter::{Svf, SvfMode},
    math,
    smooth::{LinearRamp, OnePole},
};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, PPQ, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Transport, Unit,
};

const REPEAT: usize = 0;
const REPEAT_DIV: usize = 1;
const TAPE: usize = 2;
const TAPE_TIME: usize = 3;
const FILTER: usize = 4;
const CRUSH: usize = 5;
const CUT: usize = 6;
const ARP: usize = 7;

/// Repeat lengths in beats for `repeat_div`: 1/32, 1/16, 1/8, 1/4 note,
/// then the 1/16 and 1/32 triplets (appended, so saved indices keep their
/// meaning).
pub const REPEAT_DIVISIONS: [f64; 6] = [0.125, 0.25, 0.5, 1.0, 1.0 / 6.0, 1.0 / 12.0];
/// Ticks of the grid every repeat division's lines fall on (1/24 beat).
const LINE_TICKS: f64 = PPQ / 24.0;
/// Grid lines logged: more than the longest division (one beat) holds.
const LINES: usize = 32;
/// Arpeggio notes of a pitched repeat, in semitones.
pub const ARP_SEMITONES: [f32; 4] = [0.0, 7.0, 12.0, 19.0];
/// Tape stop lengths in beats for `tape_time`.
pub const TAPE_BEATS: [f64; 4] = [0.5, 1.0, 2.0, 4.0];
/// Longest repeat slice, in seconds (slow tempos are clamped to it).
pub const MAX_SLICE_SECONDS: f32 = 2.0;
/// Longest tape stop, in seconds.
pub const MAX_TAPE_SECONDS: f32 = 4.0;
/// Crossfade at loop wraps and releases, in ms.
pub const FADE_MS: f32 = 4.0;
/// Release fade of the tape stop, in ms (longer: the tape is far from live).
const TAPE_RELEASE_MS: f32 = 12.0;
/// Continuous controls reach full effect at this distance from rest.
const FADE_IN_TRAVEL: f32 = 0.05;
/// Filter knob glide. A sweep is a gesture: even a jump (a scene, a MIDI
/// controller) glides, so the cutoff never rips across eight octaves.
const FILTER_GLIDE_MS: f32 = 40.0;
/// Cut glide: fast enough to play as a gate, slow enough not to click.
const CUT_GLIDE_MS: f32 = 6.0;
/// Filter cutoff is recomputed every this many samples.
const CONTROL_RATE: usize = 16;

const fn switch(id: &'static str, name: &'static str) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit: Unit::None,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Stepped(2),
        smoothing: Smoothing::None,
        labels: &[],
    }
}

const fn choice(id: &'static str, name: &'static str, default: f32) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit: Unit::None,
        min: 0.0,
        max: 3.0,
        default,
        curve: Curve::Stepped(4),
        smoothing: Smoothing::None,
        labels: &[],
    }
}

const PARAMS: [ParamDescriptor; 8] = [
    switch("repeat", "Repeat"),
    ParamDescriptor {
        max: 5.0,
        curve: Curve::Stepped(6),
        labels: &["1/32", "1/16", "1/8", "1/4", "1/16T", "1/32T"],
        ..choice("repeat_div", "Repeat Length", 1.0)
    },
    switch("tape", "Tape Stop"),
    ParamDescriptor {
        labels: &["1/8", "1/4", "1/2", "1 bar"],
        ..choice("tape_time", "Tape Time", 1.0)
    },
    ParamDescriptor {
        id: "filter",
        name: "Filter",
        unit: Unit::None,
        min: -1.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential {
            ms: FILTER_GLIDE_MS,
        },
        labels: &[],
    },
    ParamDescriptor {
        id: "crush",
        name: "Crush",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "cut",
        name: "Cut",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: CUT_GLIDE_MS },
        labels: &[],
    },
    ParamDescriptor {
        max: 4.0,
        curve: Curve::Stepped(5),
        labels: &["Off", "Up", "Down", "Up-Down", "Random"],
        ..choice("arp", "Repeat Arp", 0.0)
    },
];

const fn port(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

const PORTS: [PortDescriptor; 2] = [port("l", "Left"), port("r", "Right")];

/// Descriptor for `confu.punch`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.punch",
    name: "Punch FX",
    version: 4,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &PORTS,
    outputs: &PORTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["repeat", "tape", "filter", "crush"],
        pages: &[
            Page {
                name: "Hold",
                params: &["repeat", "repeat_div", "arp", "tape", "tape_time"],
            },
            Page {
                name: "Sweep",
                params: &["filter", "crush", "cut"],
            },
        ],
    },
};

/// A circular buffer that always holds the latest input.
#[derive(Debug, Default)]
struct Ring {
    data: [Vec<f32>; 2],
    write: usize,
}

impl Ring {
    fn allocate(&mut self, len: usize) {
        self.data = [vec![0.0; len], vec![0.0; len]];
        self.write = 0;
    }

    fn clear(&mut self) {
        for d in &mut self.data {
            d.fill(0.0);
        }
        self.write = 0;
    }

    fn len(&self) -> usize {
        self.data[0].len()
    }

    #[inline]
    fn push(&mut self, x: [f32; 2]) {
        let w = self.write;
        self.data[0][w] = x[0];
        self.data[1][w] = x[1];
        self.write = (w + 1) % self.len();
    }

    /// The sample `back` samples before the newest (0 = newest).
    #[inline]
    fn at(&self, ch: usize, back: usize) -> f32 {
        let len = self.len();
        self.data[ch][(self.write + len - 1 - back % len) % len]
    }

    /// Linear interpolation `lag` samples before the newest.
    #[inline]
    fn read(&self, ch: usize, lag: f64) -> f32 {
        let i = lag as usize;
        let frac = (lag - i as f64) as f32;
        let a = self.at(ch, i);
        let b = self.at(ch, i + 1);
        a + (b - a) * frac
    }
}

/// One repeat slice: captured from the input history back to a grid line,
/// then live until it holds a whole slice and the `fade` samples after it.
#[derive(Debug, Default)]
struct Slicer {
    /// The slice and the `fade` samples after it.
    data: [Vec<f32>; 2],
    capturing: bool,
    len: usize,
    /// Samples since the slice start (kept below `2 * len` once the slice
    /// is captured).
    pos: usize,
    /// Playback speed of this pass (1 plays the slice as captured).
    ratio: f32,
    /// Fade every pass in and out (an arpeggio is playing).
    gated: bool,
    /// A pass just ended: the next one may take a new ratio.
    wrapped: bool,
}

impl Slicer {
    fn allocate(&mut self, len: usize) {
        self.data = [vec![0.0; len], vec![0.0; len]];
        self.clear();
    }

    fn clear(&mut self) {
        for d in &mut self.data {
            d.fill(0.0);
        }
        self.capturing = false;
        self.len = 0;
        self.pos = 0;
        self.ratio = 1.0;
        self.wrapped = false;
    }

    /// Starts a slice of `len` samples whose first `back` samples are
    /// already in `history`.
    fn start(&mut self, history: &Ring, len: usize, back: usize) {
        for ch in 0..2 {
            for k in 0..back {
                self.data[ch][k] = history.at(ch, back - 1 - k);
            }
        }
        self.len = len;
        self.pos = back;
        self.capturing = true;
        self.ratio = 1.0;
        self.wrapped = false;
    }

    #[inline]
    fn tick(&mut self, x: [f32; 2], fade: usize) -> [f32; 2] {
        let len = self.len;
        // Capture the slice and its continuation once. It continues through
        // a release fade, so a release never reads samples not yet recorded.
        if self.capturing {
            for (ch, &v) in x.iter().enumerate() {
                self.data[ch][self.pos] = v;
            }
            self.capturing = self.pos + 1 < len + fade;
        }
        let k = self.pos % len;
        let mut out = [0.0; 2];
        if self.ratio != 1.0 && self.pos >= len {
            // A pitched pass: the slice read `ratio` times as fast, looping
            // inside the grid line, each inner loop gated.
            let q = (k as f32 * self.ratio) % len as f32;
            let i = (q as usize).min(len - 1);
            let frac = q - i as f32;
            let j = if i + 1 < len { i + 1 } else { 0 };
            let e = ((len as f32 - q) / fade as f32)
                .min(q / fade as f32)
                .min(1.0);
            for (ch, o) in out.iter_mut().enumerate() {
                let s = &self.data[ch];
                *o = (s[i] + (s[j] - s[i]) * frac) * e;
            }
        } else {
            for (ch, o) in out.iter_mut().enumerate() {
                let s = &self.data[ch];
                *o = if self.pos >= len && k < fade {
                    let g = k as f32 / fade as f32;
                    s[len + k] + (s[k] - s[len + k]) * g
                } else {
                    s[k]
                };
            }
        }
        if self.gated {
            let mut e = ((len - k) as f32 / fade as f32).min(1.0);
            if self.pos >= len {
                e = e.min(k as f32 / fade as f32);
            }
            out = [out[0] * e, out[1] * e];
        }
        self.pos += 1;
        if self.pos >= 2 * len {
            self.pos -= len;
        }
        self.wrapped = self.pos.is_multiple_of(len);
        out
    }
}

/// The punch effects.
#[derive(Debug)]
pub struct Punch {
    sample_rate: f32,
    fade: usize,

    /// Input history, so a repeat can start on the last grid line.
    history: Ring,
    /// The frame each recent line of the 1/24-beat grid played on, by line
    /// index modulo [`LINES`]: a repeat finds its grid line across tempo
    /// changes, where the anchored clock no longer reaches.
    lines: [(i64, u64); LINES],
    /// Two slices: a rate change mid-hold crossfades into the other one.
    slicers: [Slicer; 2],
    /// The slicer being faded in (or playing).
    active: usize,
    /// `repeat_div` of the active slice.
    division: f32,
    /// 0 plays the other slicer, 1 the active one.
    swap: LinearRamp,
    repeating: bool,
    repeat_mix: LinearRamp,
    /// `arp` style (0 off) and the passes it has played since the press.
    arp_style: u8,
    arp_pass: usize,
    arp_note: usize,
    /// Xorshift state for the random style; never zero.
    arp_seed: u32,

    /// Post-repeat history the tape reads from.
    tape_ring: Ring,
    taping: bool,
    tape_speed: f64,
    tape_decel: f64,
    tape_lag: f64,
    tape_mix: LinearRamp,
    tape_gain: f32,

    crush: OnePole,
    crush_held: [f32; 2],
    crush_phase: f32,

    filter: OnePole,
    cut: OnePole,
    svf: [Svf; 2],
    filter_mode: SvfMode,
    filtering: bool,
    control: usize,
}

impl Default for Punch {
    fn default() -> Self {
        Self {
            sample_rate: 48_000.0,
            fade: 1,
            history: Ring::default(),
            lines: [(-1, 0); LINES],
            slicers: [Slicer::default(), Slicer::default()],
            active: 0,
            division: 0.0,
            swap: LinearRamp::new(1.0),
            repeating: false,
            repeat_mix: LinearRamp::new(0.0),
            arp_style: 0,
            arp_pass: 0,
            arp_note: 0,
            arp_seed: 0x2545_F491,
            tape_ring: Ring::default(),
            taping: false,
            tape_speed: 1.0,
            tape_decel: 0.0,
            tape_lag: 0.0,
            tape_mix: LinearRamp::new(0.0),
            tape_gain: 1.0,
            crush: OnePole::new(0.0),
            crush_held: [0.0; 2],
            crush_phase: 0.0,
            filter: OnePole::new(0.0),
            cut: OnePole::new(0.0),
            svf: [Svf::default(); 2],
            filter_mode: SvfMode::Lowpass,
            filtering: false,
            control: 0,
        }
    }
}

/// Crossfade from `dry` to `wet`, exact at both ends.
#[inline]
fn mix(dry: f32, wet: f32, m: f32) -> f32 {
    if m >= 1.0 {
        wet
    } else if m <= 0.0 {
        dry
    } else {
        dry + (wet - dry) * m
    }
}

fn pick(table: &[f64], value: f32) -> f64 {
    table[(libm::roundf(value).max(0.0) as usize).min(table.len() - 1)]
}

impl Punch {
    /// The effects; call `prepare` before use.
    pub fn new() -> Self {
        Self::default()
    }

    fn beats_to_samples(&self, beats: f64, tempo: f64) -> f64 {
        beats * 60.0 / tempo * f64::from(self.sample_rate)
    }

    /// Starts a slice in the active slicer at engine frame `frame`, on the
    /// last grid line of the current `repeat_div`.
    fn start_slice(&mut self, ctx: &ProcessContext<'_, '_>, frame: u64) {
        let t = ctx.transport;
        self.division = ctx.params[REPEAT_DIV];
        let div = pick(&REPEAT_DIVISIONS, self.division);
        let max = self.slicers[self.active].data[0].len() - self.fade;
        let len = (self.beats_to_samples(div, t.tempo) as usize).clamp(2 * self.fade, max);
        // How far back the current grid line is (0 when stopped).
        let back = if t.playing {
            let grid = div * PPQ;
            let line = libm::floor(t.tick_at(frame) / grid) * grid;
            let at = if line >= t.anchor_tick {
                t.frame_of(line)
            } else {
                // Before the last tempo change: the logged frame. Before a
                // restart nothing is logged, and the line clamps to it.
                let k = libm::round(line / LINE_TICKS) as i64;
                match self.lines[k.rem_euclid(LINES as i64) as usize] {
                    (id, at) if id == k => at,
                    _ => t.frame_of(line),
                }
            };
            frame.saturating_sub(at) as usize
        } else {
            0
        };
        let back = back.min(len - 1).min(self.history.len() - 1);
        self.slicers[self.active].start(&self.history, len, back);
    }

    /// Logs the grid lines that play in this block: those after the tick of
    /// the frame before it, up to its last frame.
    fn log_lines(&mut self, t: &Transport, frame: u64, frames: usize) {
        if t.restarted {
            self.lines = [(-1, 0); LINES];
        }
        if !t.playing {
            return;
        }
        let end = frame + frames as u64;
        let mut k = libm::floor(t.tick_at(frame.saturating_sub(1)) / LINE_TICKS) as i64;
        loop {
            let at = t.frame_of(k as f64 * LINE_TICKS);
            if at >= end {
                break;
            }
            if at >= frame {
                self.lines[k.rem_euclid(LINES as i64) as usize] = (k, at);
            }
            k += 1;
        }
    }

    /// Starts a repeat at engine frame `frame`.
    fn engage_repeat(&mut self, ctx: &ProcessContext<'_, '_>, frame: u64) {
        self.slicers[1 - self.active].clear();
        self.start_slice(ctx, frame);
        self.swap.reset(1.0);
        self.repeating = true;
        self.arp_pass = 0;
        self.arp_note = 0;
        // The first pass is the live signal, so full mix at once is seamless.
        self.repeat_mix.reset(1.0);
        self.repeat_mix.set_target(1.0);
    }

    /// A new rate mid-hold: a fresh slice in the other slicer, faded in.
    fn change_rate(&mut self, ctx: &ProcessContext<'_, '_>, frame: u64) {
        self.active = 1 - self.active;
        self.start_slice(ctx, frame);
        self.swap.reset(0.0);
        self.swap.set_target(1.0);
    }

    /// The playback speed of the next arpeggio pass.
    fn next_ratio(&mut self) -> f32 {
        self.arp_pass += 1;
        let n = self.arp_pass;
        let count = ARP_SEMITONES.len();
        self.arp_note = match self.arp_style {
            0 => 0,
            1 => n % count,
            2 => (count - n % count) % count,
            3 => [0, 1, 2, 3, 2, 1][n % 6],
            _ => {
                let mut x = self.arp_seed;
                loop {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    if (x as usize) % count != self.arp_note {
                        break;
                    }
                }
                self.arp_seed = x;
                (x as usize) % count
            }
        };
        math::exp2(ARP_SEMITONES[self.arp_note] / 12.0)
    }

    #[inline]
    fn repeat(&mut self, x: [f32; 2]) -> [f32; 2] {
        let fade = self.fade;
        let out = self.slicers[self.active].tick(x, fade);
        if self.slicers[self.active].wrapped {
            let ratio = self.next_ratio();
            let slicer = &mut self.slicers[self.active];
            slicer.ratio = ratio;
            slicer.gated = self.arp_style != 0 || ratio != 1.0;
        }
        let g = self.swap.tick();
        let out = if g < 1.0 && self.slicers[1 - self.active].len > 0 {
            let old = self.slicers[1 - self.active].tick(x, fade);
            [mix(old[0], out[0], g), mix(old[1], out[1], g)]
        } else {
            out
        };
        let m = self.repeat_mix.tick();
        if !self.repeating && m == 0.0 {
            for slicer in &mut self.slicers {
                slicer.len = 0;
            }
        }
        [mix(x[0], out[0], m), mix(x[1], out[1], m)]
    }

    #[inline]
    fn tape(&mut self, x: [f32; 2]) -> [f32; 2] {
        self.tape_ring.push(x);
        // Read first: at speed 1 and no lag this is the live sample.
        let level = self.tape_speed as f32;
        let mut y = [0.0; 2];
        for (ch, v) in y.iter_mut().enumerate() {
            *v = self.tape_ring.read(ch, self.tape_lag) * level;
        }
        let max_lag = (self.tape_ring.len() - 2) as f64;
        self.tape_lag = (self.tape_lag + 1.0 - self.tape_speed).min(max_lag);
        self.tape_speed = (self.tape_speed - self.tape_decel).max(0.0);
        let m = self.tape_mix.tick();
        self.tape_gain = self.tape_gain.min(mix(1.0, level, m));
        [mix(x[0], y[0], m), mix(x[1], y[1], m)]
    }

    #[inline]
    fn crush(&mut self, x: [f32; 2], amount: f32) -> [f32; 2] {
        let hold = 1.0 + amount * 15.0;
        self.crush_phase += 1.0;
        if self.crush_phase >= hold {
            self.crush_phase -= hold;
            let levels = math::exp2(15.0 - 12.0 * amount);
            for (h, v) in self.crush_held.iter_mut().zip(x) {
                *h = libm::roundf(v * levels) / levels;
            }
        }
        let m = (amount / FADE_IN_TRAVEL).min(1.0);
        [
            mix(x[0], self.crush_held[0], m),
            mix(x[1], self.crush_held[1], m),
        ]
    }

    fn set_filter(&mut self, v: f32) {
        let (mode, hz) = if v < 0.0 {
            (SvfMode::Lowpass, 20_000.0 * math::pow(80.0 / 20_000.0, -v))
        } else {
            (SvfMode::Highpass, 20.0 * math::pow(8_000.0 / 20.0, v))
        };
        if mode != self.filter_mode {
            self.filter_mode = mode;
            for f in &mut self.svf {
                f.reset();
            }
        }
        for f in &mut self.svf {
            f.set(hz, core::f32::consts::FRAC_1_SQRT_2, self.sample_rate);
        }
    }

    #[inline]
    fn filter(&mut self, x: [f32; 2], v: f32) -> [f32; 2] {
        if self.control == 0 || !self.filtering {
            self.set_filter(v);
        }
        self.filtering = true;
        self.control = (self.control + 1) % CONTROL_RATE;
        let m = (math::abs(v) / FADE_IN_TRAVEL).min(1.0);
        let mode = self.filter_mode;
        let y = [self.svf[0].tick(x[0], mode), self.svf[1].tick(x[1], mode)];
        [mix(x[0], y[0], m), mix(x[1], y[1], m)]
    }
}

impl Module for Punch {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        let sr = ctx.sample_rate;
        self.sample_rate = sr;
        self.fade = ((FADE_MS * 0.001 * sr) as usize).max(1);
        let slice = (MAX_SLICE_SECONDS * sr) as usize + self.fade + 1;
        self.history.allocate(slice);
        for slicer in &mut self.slicers {
            slicer.allocate(slice);
        }
        self.swap.set_time(FADE_MS, sr);
        // A linear stop of T seconds lags T/2 seconds behind live.
        self.tape_ring
            .allocate((MAX_TAPE_SECONDS * 0.5 * sr) as usize + 4);
        self.repeat_mix.set_time(FADE_MS, sr);
        self.tape_mix.set_time(TAPE_RELEASE_MS, sr);
        self.crush.set_time(20.0, sr);
        self.filter.set_time(FILTER_GLIDE_MS, sr);
        self.cut.set_time(CUT_GLIDE_MS, sr);
    }

    fn reset(&mut self, params: &[f32]) {
        self.history.clear();
        self.lines = [(-1, 0); LINES];
        for slicer in &mut self.slicers {
            slicer.clear();
        }
        self.active = 0;
        self.swap.reset(1.0);
        self.tape_ring.clear();
        self.repeating = false;
        self.repeat_mix.reset(0.0);
        self.taping = false;
        self.tape_speed = 1.0;
        self.tape_lag = 0.0;
        self.tape_mix.reset(0.0);
        self.crush.reset(params[CRUSH]);
        self.crush_held = [0.0; 2];
        self.crush_phase = 0.0;
        self.filter.reset(params[FILTER]);
        self.cut.reset(params[CUT]);
        for f in &mut self.svf {
            f.reset();
        }
        self.filtering = false;
        self.control = 0;
    }

    fn display_gain(&self) -> f32 {
        self.tape_gain
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        if self.slicers[0].data[0].is_empty() {
            return;
        }
        self.tape_gain = 1.0;
        let frame = ctx.transport.frame;
        self.log_lines(ctx.transport, frame, ctx.frames);
        let repeat_on = ctx.params[REPEAT] >= 0.5;
        self.arp_style = libm::roundf(ctx.params[ARP]).clamp(0.0, 4.0) as u8;
        if self.arp_style != 0 {
            self.slicers[self.active].gated = true;
        }
        if repeat_on && !self.repeating {
            self.engage_repeat(ctx, frame);
        } else if repeat_on
            && pick(&REPEAT_DIVISIONS, ctx.params[REPEAT_DIV])
                != pick(&REPEAT_DIVISIONS, self.division)
            && self.swap.value() >= 1.0
        {
            // A change during a crossfade waits for it to finish (one or
            // two blocks), so a slice is never replaced while audible.
            self.change_rate(ctx, frame);
        } else if !repeat_on && self.repeating {
            self.repeating = false;
            self.repeat_mix.set_target(0.0);
        }
        let tape_on = ctx.params[TAPE] >= 0.5;
        if tape_on && !self.taping {
            let beats = pick(&TAPE_BEATS, ctx.params[TAPE_TIME]);
            let max = f64::from(MAX_TAPE_SECONDS * self.sample_rate);
            let samples = self.beats_to_samples(beats, ctx.transport.tempo).min(max);
            self.taping = true;
            self.tape_speed = 1.0;
            self.tape_decel = 1.0 / samples.max(1.0);
            self.tape_lag = 0.0;
            // At speed 1 and no lag the tape reads the live signal.
            self.tape_mix.reset(1.0);
        } else if !tape_on && self.taping {
            self.taping = false;
            self.tape_mix.set_target(0.0);
        }
        self.crush.set_target(ctx.params[CRUSH]);
        self.filter.set_target(ctx.params[FILTER]);
        self.cut.set_target(ctx.params[CUT]);

        let [in_l, in_r] = ctx.inputs else { return };
        let [out_l, out_r] = ctx.outputs else { return };
        for i in 0..ctx.frames {
            let mut x = [in_l[i], in_r[i]];
            self.history.push(x);
            if self.slicers[self.active].len > 0 {
                x = self.repeat(x);
            }
            if self.taping || self.tape_mix.value() > 0.0 {
                x = self.tape(x);
            } else {
                // Keep the tape's history current for the next press.
                self.tape_ring.push(x);
            }
            let crush = self.crush.tick();
            if crush != 0.0 {
                x = self.crush(x, crush);
            }
            let v = self.filter.tick();
            if v != 0.0 {
                x = self.filter(x, v);
            } else if self.filtering {
                // Back at rest: start clean next time.
                self.filtering = false;
                self.control = 0;
                for f in &mut self.svf {
                    f.reset();
                }
            }
            let cut = self.cut.tick();
            if cut != 0.0 {
                let g = (1.0 - cut) * (1.0 - cut);
                x = [x[0] * g, x[1] * g];
            }
            out_l[i] = x[0];
            out_r[i] = x[1];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_sdk::EventQueue;

    const SR: f32 = 48_000.0;
    /// At 187.5 BPM a beat is 15360 frames and a 1/16 note 3840.
    const TEMPO: f64 = 187.5;
    const BEAT: usize = 15_360;
    const BLOCK: usize = 128;

    fn params() -> Vec<f32> {
        PARAMS.iter().map(|p| p.default).collect()
    }

    fn noise(frames: usize, seed: u32) -> Vec<f32> {
        let mut x = seed;
        (0..frames)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x as f32 / u32::MAX as f32) - 0.5
            })
            .collect()
    }

    fn sine(frames: usize, hz: f32) -> Vec<f32> {
        (0..frames)
            .map(|n| 0.5 * math::sin(math::TAU * hz * n as f32 / SR))
            .collect()
    }

    /// Runs stereo `input` (same on both sides for sines, decorrelated for
    /// noise) through a fresh `Punch` in blocks; `params_at(frame)` gives the
    /// params of the block starting there.
    fn run(l: &[f32], r: &[f32], mut params_at: impl FnMut(usize) -> Vec<f32>) -> [Vec<f32>; 2] {
        let mut punch = Punch::new();
        punch.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: BLOCK,
        });
        punch.reset(&params_at(0));
        let mut out = [vec![0.0; l.len()], vec![0.0; l.len()]];
        let mut q = EventQueue::new();
        let mut frame = 0;
        while frame < l.len() {
            let n = BLOCK.min(l.len() - frame);
            let transport = Transport {
                playing: true,
                tempo: TEMPO,
                sample_rate: f64::from(SR),
                frame: frame as u64,
                ..Transport::default()
            };
            let p = params_at(frame);
            let [ol, or] = &mut out;
            punch.process(&mut ProcessContext {
                connected_inputs: 0,
                frames: n,
                params: &p,
                events: &[],
                events_out: &mut q,
                transport: &transport,
                inputs: &[&l[frame..frame + n], &r[frame..frame + n]],
                outputs: &mut [&mut ol[frame..frame + n], &mut or[frame..frame + n]],
            });
            frame += n;
        }
        out
    }

    fn with(changes: &[(usize, f32)]) -> Vec<f32> {
        let mut p = params();
        for &(i, v) in changes {
            p[i] = v;
        }
        p
    }

    fn fade() -> usize {
        (FADE_MS * 0.001 * SR) as usize
    }

    #[test]
    fn a_repeat_during_a_tempo_glide_starts_on_its_grid_line() {
        let mut punch = Punch::new();
        punch.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: BLOCK,
        });
        punch.reset(&params());
        let mut t = Transport {
            playing: true,
            tempo: 120.0,
            sample_rate: f64::from(SR),
            restarted: true,
            ..Transport::default()
        };
        let mut ticks = Vec::new();
        let mut q = EventQueue::new();
        let (mut ol, mut or) = ([0.0; BLOCK], [0.0; BLOCK]);
        let blocks = 400;
        for b in 0..blocks {
            let frame = (b * BLOCK) as u64;
            if b > 0 {
                // A tempo change, as the engine makes one: the new segment
                // starts at the last frame rendered.
                t.anchor_tick = t.tick_at(frame - 1);
                t.anchor_frame = frame - 1;
                t.tempo += 0.1;
                t.restarted = false;
            }
            t.frame = frame;
            ticks.extend((frame..frame + BLOCK as u64).map(|f| t.tick_at(f)));
            // Each input sample is its own frame number.
            let input: Vec<f32> = (frame..frame + BLOCK as u64).map(|f| f as f32).collect();
            // The last block presses a one-beat repeat.
            let p = if b + 1 == blocks {
                with(&[(REPEAT, 1.0), (REPEAT_DIV, 3.0)])
            } else {
                params()
            };
            punch.process(&mut ProcessContext {
                connected_inputs: 0,
                frames: BLOCK,
                params: &p,
                events: &[],
                events_out: &mut q,
                transport: &t,
                inputs: &[&input, &input],
                outputs: &mut [&mut ol, &mut or],
            });
        }
        let now = ticks[(blocks - 1) * BLOCK];
        let line = (now / PPQ).floor() * PPQ;
        let want = ticks.partition_point(|&x| x < line);
        assert!(
            want < (blocks - 1) * BLOCK - BLOCK,
            "the line is blocks back"
        );
        assert_eq!(punch.slicers[punch.active].data[0][0], want as f32);
    }

    #[test]
    fn at_rest_the_output_is_the_input() {
        let (l, r) = (noise(20_000, 1), noise(20_000, 2));
        let [ol, or] = run(&l, &r, |_| params());
        assert!(ol.iter().zip(&l).all(|(a, b)| a.to_bits() == b.to_bits()));
        assert!(or.iter().zip(&r).all(|(a, b)| a.to_bits() == b.to_bits()));
    }

    #[test]
    fn repeat_loops_the_slice_the_press_lands_in() {
        let (l, r) = (noise(4 * BEAT, 3), noise(4 * BEAT, 4));
        // 1/16 repeat pressed 1024 frames after the 1/16 line at 2 beats.
        let sixteenth = BEAT / 4;
        let line = 2 * BEAT;
        let press = line + 1024;
        let [ol, _] = run(&l, &r, |f| {
            with(&[(REPEAT, if f >= press { 1.0 } else { 0.0 })])
        });
        // Before and through the first pass: live.
        assert_eq!(&ol[..line + sixteenth], &l[..line + sixteenth]);
        // Then the slice [line, line + 1/16) again and again, past each
        // wrap's crossfade.
        for pass in 1..4 {
            let start = line + pass * sixteenth;
            for n in start + fade()..start + sixteenth {
                assert_eq!(ol[n], l[n - pass * sixteenth], "pass {pass}, frame {n}");
            }
        }
    }

    #[test]
    fn an_arp_repeat_steps_up_in_pitch_without_clicks() {
        let (l, r) = (sine(6 * BEAT, 400.0), sine(6 * BEAT, 400.0));
        let sixteenth = BEAT / 4;
        let line = 2 * BEAT;
        let [ol, _] = run(&l, &r, |f| {
            with(&[(REPEAT, if f >= line { 1.0 } else { 0.0 }), (ARP, 1.0)])
        });
        let rises = |from: usize| {
            ol[from..from + sixteenth]
                .windows(2)
                .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
                .count() as f32
        };
        // Passes 1, 2, 3: +7, +12 and +19 semitones over the live pass 0.
        let live = rises(line);
        for (pass, semis) in [(1, 7.0), (2, 12.0), (3, 19.0)] {
            let want = live * math::exp2(semis / 12.0);
            let got = rises(line + pass * sixteenth);
            assert!(
                (got - want).abs() <= want * 0.08 + 2.0,
                "pass {pass}: {got} rises, want {want}"
            );
        }
        // Each step and inner loop is gated: no sample jumps.
        let step = ol[line..line + 8 * sixteenth]
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(step < 0.15, "largest step {step}");
    }

    #[test]
    fn every_effect_returns_exactly_after_release() {
        let (l, r) = (noise(5 * BEAT, 5), noise(5 * BEAT, 6));
        let (on, off) = (BEAT / 2, BEAT);
        // Continuous controls settle (and snap) within a second.
        let settled = off + 48_000;
        for (name, changes) in [
            ("repeat", vec![(REPEAT, 1.0)]),
            ("tape", vec![(TAPE, 1.0)]),
            ("crush", vec![(CRUSH, 0.8)]),
            ("low-pass", vec![(FILTER, -0.9)]),
            ("high-pass", vec![(FILTER, 0.7)]),
            ("cut", vec![(CUT, 1.0)]),
            (
                "all",
                vec![(REPEAT, 1.0), (TAPE, 1.0), (CRUSH, 1.0), (FILTER, -1.0)],
            ),
        ] {
            let [ol, or] = run(&l, &r, |f| {
                if (on..off).contains(&f) {
                    with(&changes)
                } else {
                    params()
                }
            });
            assert_ne!(&ol[on..off], &l[on..off], "{name} did nothing");
            assert_eq!(&ol[settled..], &l[settled..], "{name}: left did not return");
            assert_eq!(
                &or[settled..],
                &r[settled..],
                "{name}: right did not return"
            );
        }
    }

    #[test]
    fn tape_stop_ends_in_silence_on_time() {
        let s = sine(3 * BEAT, 220.0);
        let press = BEAT / 2;
        // `tape_time` 1 = one beat.
        let [ol, _] = run(&s, &s, |f| {
            with(&[(TAPE, if f >= press { 1.0 } else { 0.0 })])
        });
        assert_eq!(ol[press], s[press]);
        let stopped = press + BEAT + 1;
        assert!(ol[stopped..].iter().all(|&v| v == 0.0));
        // Slowing down: half way through, the level is about half.
        let mid = press + BEAT / 2;
        let peak = ol[mid - 600..mid + 600]
            .iter()
            .fold(0.0f32, |m, v| m.max(v.abs()));
        assert!((0.2..0.3).contains(&peak), "peak {peak}");
    }

    #[test]
    fn presses_and_releases_do_not_click() {
        // On a sine, the largest sample-to-sample step stays near the
        // sine's own (crush is excluded: stepping is its sound).
        let s = sine(4 * BEAT, 220.0);
        let slope = 0.5 * math::TAU * 220.0 / SR;
        // Pressed mid-beat, released exactly on a loop wrap.
        let press = BEAT + (333 * BLOCK) % BEAT;
        for changes in [
            vec![(REPEAT, 1.0)],
            vec![(TAPE, 1.0)],
            vec![(FILTER, -1.0)],
            vec![(FILTER, 1.0)],
            vec![(CUT, 1.0)],
            vec![(REPEAT, 1.0), (CUT, 0.6)],
        ] {
            let [ol, _] = run(&s, &s, |f| {
                if (press..3 * BEAT).contains(&f) {
                    with(&changes)
                } else {
                    params()
                }
            });
            let worst = ol
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0, f32::max);
            assert!(
                worst < 3.0 * slope,
                "{changes:?}: step {worst} vs sine {slope}"
            );
        }
    }

    #[test]
    fn a_rate_change_mid_hold_crossfades_into_the_new_grid() {
        let (l, r) = (noise(5 * BEAT, 7), noise(5 * BEAT, 8));
        let sixteenth = BEAT / 4;
        let eighth = BEAT / 2;
        // 1/16 held from the 1/16 line at 1 beat; at 2 beats + 512 frames the
        // rate drops to 1/8 (index 2).
        let press = BEAT;
        let change = 2 * BEAT + 512;
        let [ol, _] = run(&l, &r, |f| {
            let div = if f >= change { 2.0 } else { 1.0 };
            with(&[
                (REPEAT, if f >= press { 1.0 } else { 0.0 }),
                (REPEAT_DIV, div),
            ])
        });
        // Before the change: the 1/16 slice from the press's line.
        let pass = 3 * sixteenth;
        for n in press + pass + fade()..press + pass + sixteenth {
            assert_eq!(ol[n], l[n - pass], "1/16 frame {n}");
        }
        // After the change: the new slice starts on the 1/8 line at 2 beats
        // (input there is live), then loops every 1/8, past each wrap fade.
        let line = 2 * BEAT;
        for n in line + eighth + fade()..line + 2 * eighth {
            assert_eq!(ol[n], l[n - eighth], "1/8 frame {n}");
        }
    }

    #[test]
    fn full_cut_is_silence() {
        let s = sine(BEAT, 220.0);
        let [ol, _] = run(&s, &s, |_| with(&[(CUT, 1.0)]));
        assert!(ol[4800..].iter().all(|&v| v == 0.0));
    }
}
