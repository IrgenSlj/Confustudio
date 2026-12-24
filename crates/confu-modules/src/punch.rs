//! `confu.punch`: hold-to-punch performance effects for the master bus.
//!
//! Effects in series, each made to be played: held from a pad or key,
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
//!    `resonance` lifts the corner.
//! 5. **Gate** (`0..1`): each `gate_div` of the song plays its first half.
//! 6. **Echo** (`0..1`): throws the sound into a dotted-eighth echo.
//! 7. **Wash** (`0..1`): throws it into a long reverb and takes the dry
//!    sound down. Both ring out once let go.
//! 8. **Cut** (`0..1`): blends the whole output into silence, gain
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
    rest::Stillness,
    smooth::{LinearRamp, OnePole},
};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, PPQ, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Transport, Unit,
};

mod throws;

use throws::{Echo, Gate, Wash};

const REPEAT: usize = 0;
const REPEAT_DIV: usize = 1;
const TAPE: usize = 2;
const TAPE_TIME: usize = 3;
const FILTER: usize = 4;
const CRUSH: usize = 5;
const CUT: usize = 6;
const ARP: usize = 7;
const RESONANCE: usize = 8;
const GATE: usize = 9;
const GATE_DIV: usize = 10;
const ECHO: usize = 11;
const ECHO_FEEDBACK: usize = 12;
const WASH: usize = 13;
const WASH_DECAY: usize = 14;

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
/// A full resonance is this many octaves of Q over none, and the filtered
/// sound comes down by this much under it.
const RESONANCE_OCTAVES: f32 = 2.8;
const RESONANCE_DUCK: f32 = 0.45;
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

/// A share of an effect, smoothed by the effect itself.
const fn share(id: &'static str, name: &'static str, default: f32) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default,
        curve: Curve::Linear,
        smoothing: Smoothing::None,
        labels: &[],
    }
}

const PARAMS: [ParamDescriptor; 15] = [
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
    share("resonance", "Resonance", 0.0),
    share("gate", "Gate", 0.0),
    ParamDescriptor {
        max: 5.0,
        curve: Curve::Stepped(6),
        labels: &["1/32", "1/16", "1/8", "1/4", "1/16T", "1/32T"],
        ..choice("gate_div", "Gate Length", 1.0)
    },
    share("echo", "Echo Throw", 0.0),
    share("echo_feedback", "Echo Feedback", 0.5),
    share("wash", "Reverb Wash", 0.0),
    share("wash_decay", "Wash Decay", 0.5),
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
    version: 5,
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
                params: &["filter", "resonance", "crush", "cut"],
            },
            Page {
                name: "Throw",
                params: &[
                    "echo",
                    "echo_feedback",
                    "wash",
                    "wash_decay",
                    "gate",
                    "gate_div",
                ],
            },
        ],
    },
};

/// A circular buffer that always holds the latest input.
#[derive(Debug, Default)]
struct Ring {
    data: [Vec<f32>; 2],
    write: usize,
    still: [Stillness; 2],
}

impl Ring {
    fn allocate(&mut self, len: usize) {
        self.data = [vec![0.0; len], vec![0.0; len]];
        self.clear();
    }

    fn clear(&mut self) {
        for d in &mut self.data {
            d.fill(0.0);
        }
        self.write = 0;
        self.still.iter_mut().for_each(Stillness::clear);
    }

    /// After a block: whether it took in silence.
    fn listen(&mut self, frames: usize) {
        for (still, d) in self.still.iter_mut().zip(&self.data) {
            still.hear(d, self.write, frames);
        }
    }

    fn is_silent(&self) -> bool {
        self.still.iter().all(|s| s.fills(self.len()))
    }

    /// `frames` of silence, holding only silence.
    fn skip(&mut self, frames: usize) {
        self.write = (self.write + frames) % self.len().max(1);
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
    resonance: OnePole,
    gate: Gate,
    echo: Echo,
    wash: Wash,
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
            resonance: OnePole::new(0.0),
            gate: Gate::default(),
            echo: Echo::default(),
            wash: Wash::default(),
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
        let resonance = self.resonance.value();
        let mut q = core::f32::consts::FRAC_1_SQRT_2;
        if resonance != 0.0 {
            q *= math::exp2(RESONANCE_OCTAVES * resonance);
        }
        for f in &mut self.svf {
            f.set(hz, q, self.sample_rate);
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
        let level = 1.0 - RESONANCE_DUCK * self.resonance.tick();
        let y = [self.svf[0].tick(x[0], mode), self.svf[1].tick(x[1], mode)].map(|y| y * level);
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
        self.resonance.set_time(FILTER_GLIDE_MS, sr);
        self.gate.prepare(sr);
        self.echo.prepare(sr);
        self.wash.prepare(ctx);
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
        self.resonance.reset(params[RESONANCE]);
        self.gate.reset();
        self.echo.reset();
        self.wash.reset();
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
        self.resonance.set_target(ctx.params[RESONANCE]);
        let mut gating = self.gate.takes(
            ctx.params[GATE],
            pick(&REPEAT_DIVISIONS, ctx.params[GATE_DIV]),
            ctx.transport,
            ctx.frames,
        );
        let mut echoing = self.echo.takes(
            ctx.params[ECHO],
            ctx.params[ECHO_FEEDBACK],
            ctx.transport.tempo,
        );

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
            if gating {
                x = self.gate.tick(x);
                gating = self.gate.awake();
            }
            if echoing {
                x = self.echo.tick(x);
                echoing = self.echo.awake();
            }
            out_l[i] = x[0];
            out_r[i] = x[1];
        }
        self.history.listen(ctx.frames);
        self.tape_ring.listen(ctx.frames);
        let throw = (ctx.params[WASH], ctx.params[WASH_DECAY]);
        let around = (ctx.transport, &mut *ctx.events_out);
        self.wash
            .play(throw, &mut [&mut **out_l, &mut **out_r], around);
        if ctx.params[CUT] != 0.0 || self.cut.value() != 0.0 {
            for i in 0..ctx.frames {
                let cut = self.cut.tick();
                if cut != 0.0 {
                    let g = (1.0 - cut) * (1.0 - cut);
                    out_l[i] *= g;
                    out_r[i] *= g;
                }
            }
        }
    }

    /// No effect held or ringing, and nothing to catch in its memory.
    fn at_rest(&self) -> bool {
        let still = |s: &OnePole| s.value() == 0.0 && s.settled();
        !self.repeating
            && self.slicers[self.active].len == 0
            && !self.taping
            && self.tape_mix.value() == 0.0
            && self.tape_gain == 1.0
            && [&self.crush, &self.filter, &self.cut]
                .into_iter()
                .all(still)
            && !self.filtering
            && !(self.gate.awake() || self.echo.awake() || self.wash.awake())
            && self.history.is_silent()
            && self.tape_ring.is_silent()
    }

    fn skip(&mut self, transport: &Transport, frames: usize) {
        self.log_lines(transport, transport.frame, frames);
        self.history.skip(frames);
        self.tape_ring.skip(frames);
    }
}

#[cfg(test)]
mod tests;
