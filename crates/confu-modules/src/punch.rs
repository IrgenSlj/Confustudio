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
//! 2. **Tape** (hold): a tape stop. Speed falls linearly to zero over
//!    `tape_time` beats; level follows speed, as a slowing playback head's
//!    does, so it ends in silence instead of a held DC value.
//! 3. **Crush** (`0..1`): bit depth from 16 down to 4 and sample-rate
//!    reduction up to 16×.
//! 4. **Filter** (`-1..1`): one knob. Left of centre a low-pass sweeps down
//!    to 80 Hz, right of centre a high-pass sweeps up to 8 kHz.
//!
//! It sits after the master's limiter, so while any effect is active the
//! output is clipped at 0 dBFS (crushing can round past the ceiling); at
//! rest nothing touches the signal.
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
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

const REPEAT: usize = 0;
const REPEAT_DIV: usize = 1;
const TAPE: usize = 2;
const TAPE_TIME: usize = 3;
const FILTER: usize = 4;
const CRUSH: usize = 5;

/// Repeat lengths in beats for `repeat_div`: 1/32, 1/16, 1/8, 1/4 note.
pub const REPEAT_DIVISIONS: [f64; 4] = [0.125, 0.25, 0.5, 1.0];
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

const PARAMS: [ParamDescriptor; 6] = [
    switch("repeat", "Repeat"),
    ParamDescriptor {
        labels: &["1/32", "1/16", "1/8", "1/4"],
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
    version: 2,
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
                params: &["repeat", "repeat_div", "tape", "tape_time"],
            },
            Page {
                name: "Sweep",
                params: &["filter", "crush"],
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

/// The punch effects.
#[derive(Debug)]
pub struct Punch {
    sample_rate: f32,
    fade: usize,

    /// Input history, so a repeat can start on the last grid line.
    history: Ring,
    /// The repeat slice and the `fade` samples after it.
    slice: [Vec<f32>; 2],
    repeating: bool,
    capturing: bool,
    slice_len: usize,
    /// Samples since the slice start (kept below `2 * slice_len` once the
    /// slice is captured).
    slice_pos: usize,
    repeat_mix: LinearRamp,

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
            slice: [Vec::new(), Vec::new()],
            repeating: false,
            capturing: false,
            slice_len: 0,
            slice_pos: 0,
            repeat_mix: LinearRamp::new(0.0),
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

    /// Starts a repeat at engine frame `frame`.
    fn engage_repeat(&mut self, ctx: &ProcessContext<'_, '_>, frame: u64) {
        let t = ctx.transport;
        let div = pick(&REPEAT_DIVISIONS, ctx.params[REPEAT_DIV]);
        let max = self.slice[0].len() - self.fade;
        let len = (self.beats_to_samples(div, t.tempo) as usize).clamp(2 * self.fade, max);
        // How far back the current grid line is (0 when stopped).
        let back = if t.playing {
            let grid = div * PPQ;
            let line = libm::floor(t.tick_at(frame) / grid) * grid;
            frame.saturating_sub(t.frame_of(line)) as usize
        } else {
            0
        };
        let back = back.min(len - 1).min(self.history.len() - 1);
        for ch in 0..2 {
            for k in 0..back {
                self.slice[ch][k] = self.history.at(ch, back - 1 - k);
            }
        }
        self.slice_len = len;
        self.slice_pos = back;
        self.repeating = true;
        self.capturing = true;
        // The first pass is the live signal, so full mix at once is seamless.
        self.repeat_mix.reset(1.0);
        self.repeat_mix.set_target(1.0);
    }

    #[inline]
    fn repeat(&mut self, x: [f32; 2]) -> [f32; 2] {
        let (len, fade) = (self.slice_len, self.fade);
        // Capture the slice and its continuation once. It continues through
        // a release fade, so a release never reads samples not yet recorded.
        if self.capturing {
            for (ch, &v) in x.iter().enumerate() {
                self.slice[ch][self.slice_pos] = v;
            }
            self.capturing = self.slice_pos + 1 < len + fade;
        }
        let k = self.slice_pos % len;
        let mut out = [0.0; 2];
        for (ch, o) in out.iter_mut().enumerate() {
            let s = &self.slice[ch];
            *o = if self.slice_pos >= len && k < fade {
                let g = k as f32 / fade as f32;
                s[len + k] + (s[k] - s[len + k]) * g
            } else {
                s[k]
            };
        }
        self.slice_pos += 1;
        if self.slice_pos >= 2 * len {
            self.slice_pos -= len;
        }
        let m = self.repeat_mix.tick();
        if !self.repeating && m == 0.0 {
            self.slice_len = 0;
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
        self.slice = [vec![0.0; slice], vec![0.0; slice]];
        // A linear stop of T seconds lags T/2 seconds behind live.
        self.tape_ring
            .allocate((MAX_TAPE_SECONDS * 0.5 * sr) as usize + 4);
        self.repeat_mix.set_time(FADE_MS, sr);
        self.tape_mix.set_time(TAPE_RELEASE_MS, sr);
        self.crush.set_time(20.0, sr);
        self.filter.set_time(FILTER_GLIDE_MS, sr);
    }

    fn reset(&mut self, params: &[f32]) {
        self.history.clear();
        for s in &mut self.slice {
            s.fill(0.0);
        }
        self.tape_ring.clear();
        self.repeating = false;
        self.capturing = false;
        self.slice_len = 0;
        self.slice_pos = 0;
        self.repeat_mix.reset(0.0);
        self.taping = false;
        self.tape_speed = 1.0;
        self.tape_lag = 0.0;
        self.tape_mix.reset(0.0);
        self.crush.reset(params[CRUSH]);
        self.crush_held = [0.0; 2];
        self.crush_phase = 0.0;
        self.filter.reset(params[FILTER]);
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
        if self.slice[0].is_empty() {
            return;
        }
        self.tape_gain = 1.0;
        let frame = ctx.transport.frame;
        let repeat_on = ctx.params[REPEAT] >= 0.5;
        if repeat_on && !self.repeating {
            self.engage_repeat(ctx, frame);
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

        let [in_l, in_r] = ctx.inputs else { return };
        let [out_l, out_r] = ctx.outputs else { return };
        for i in 0..ctx.frames {
            let dry = [in_l[i], in_r[i]];
            let mut x = dry;
            self.history.push(x);
            if self.slice_len > 0 {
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
            if x != dry {
                x = [x[0].clamp(-1.0, 1.0), x[1].clamp(-1.0, 1.0)];
            }
            out_l[i] = x[0];
            out_r[i] = x[1];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_sdk::{EventQueue, Transport};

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
}
