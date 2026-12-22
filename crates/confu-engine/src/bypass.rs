//! Insert bypass, as a footswitch: a click-free crossfade between an effect
//! and its dry input, decided by the engine so the graph never changes.
//!
//! - **Cut** crossfades the effect's output to the dry signal over
//!   [`FADE_MS`]; once faded the module stops running and the slot passes its
//!   input through bit-exactly.
//! - **Trails** fades the effect's *input* instead and keeps its output on
//!   top of the dry signal, so a delay or reverb tail rings out naturally.
//!   When the tail has been below [`QUIET`] for [`QUIET_MS`], the module
//!   stops at the next [`GRID`] frame and the slot passes through.
//!
//! A policy change during a fade or a ringing tail also takes [`FADE_MS`].
//! Cutting a tail that is already ringing leaves its input closed.
//!
//! The dry signal is delayed by the effect's latency, so the slot's
//! output keeps one timing whatever the footswitch does (B5). **Held** is
//! the exception, for playing live: the graph is built without the
//! effect's latency, its input passes straight through, and the
//! footswitch waits until a graph brings the effect back.
//!
//! Everything is counted in samples from integer state and decided on an
//! absolute frame grid, so a render is bit-identical at any block size.
//! Waking a stopped module resets it (its state is silence by then) and
//! fades it back in.

use std::vec;
use std::vec::Vec;

use confu_sdk::ModuleDescriptor;

use crate::latency::Ring;

/// Crossfade length.
pub const FADE_MS: f32 = 10.0;
/// Tail level below which a trailing effect counts as silent (−100 dBFS).
pub const QUIET: f32 = 1e-5;
/// How long a tail must stay silent before the module stops.
pub const QUIET_MS: f32 = 50.0;
/// Frames between the points where a silent tail may stop its module.
pub const GRID: u64 = 1024;

/// How an insert is bypassed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// The effect runs.
    #[default]
    Active,
    /// Bypassed; the effect's output fades out at once.
    Cut,
    /// Bypassed; the effect's input fades out and its tail rings on.
    Trails,
    /// Left out while playing live, its latency with it. Only a new graph
    /// starts or ends it.
    Held,
}

impl Mode {
    /// The protocol code: 0 active, 1 cut, 2 trails, 3 held.
    pub fn code(self) -> u16 {
        match self {
            Self::Active => 0,
            Self::Cut => 1,
            Self::Trails => 2,
            Self::Held => 3,
        }
    }

    /// The mode a footswitch record asks for; held comes with a graph only.
    pub fn from_code(code: u16) -> Option<Self> {
        match code {
            0 => Some(Self::Active),
            1 => Some(Self::Cut),
            2 => Some(Self::Trails),
            _ => None,
        }
    }
}

/// Bypass state of one insert slot.
#[derive(Debug)]
pub struct Bypass {
    /// `(input port, output port)` pairs with the same port id.
    pairs: Vec<(usize, usize)>,
    on: bool,
    /// Held back for as long as this graph runs.
    held_back: bool,
    trails: bool,
    /// Blend from Cut to Trails, on the same scale as `pos`.
    trail_pos: u32,
    /// Keep a ringing tail's input closed while cutting it, then use the
    /// main fade to reopen the input if the pedal is re-enabled.
    close_input: bool,
    /// Effect gain as a position on the fade, `0..=len` (len = fully on).
    pos: u32,
    len: u32,
    /// The module is stopped and the slot passes its input through.
    idle: bool,
    /// Consecutive silent tail samples.
    quiet: u32,
    quiet_len: u32,
    /// Copies of the paired inputs, for the dry side of a fade.
    dry: Vec<Vec<f32>>,
    /// One delay per pair, by the effect's latency; empty with none.
    delay: Vec<Ring>,
    /// `dry` holds this block's dry signal (the module may have heard its
    /// input scaled, and with latency it is delayed).
    held: bool,
}

/// Each output with an input of the same name, as `(input, output)`.
fn pairs(d: &ModuleDescriptor) -> impl Iterator<Item = (usize, usize)> {
    let input = |id| d.inputs.iter().position(move |i| i.id == id);
    (d.outputs.iter().enumerate()).filter_map(move |(o, out)| Some((input(out.id)?, o)))
}

impl Bypass {
    /// Whether every output of the module has an input to pass through.
    pub fn fits(d: &ModuleDescriptor) -> bool {
        pairs(d).count() == d.outputs.len()
    }

    /// Bypass state for an effect, settled in `mode` (no fade on load),
    /// whose output trails its input by `latency` frames, which a held one
    /// does not wait for. `None` for a module with no input and output of
    /// the same name.
    pub fn new(
        d: &ModuleDescriptor,
        mode: Mode,
        sample_rate: f32,
        max_block: usize,
        latency: usize,
    ) -> Option<Self> {
        let pairs: Vec<(usize, usize)> = pairs(d).collect();
        if pairs.is_empty() {
            return None;
        }
        let len = (sample_rate * FADE_MS / 1000.0).round().max(1.0) as u32;
        let on = mode != Mode::Active;
        Some(Self {
            dry: vec![vec![0.0; max_block]; pairs.len()],
            delay: if latency == 0 || mode == Mode::Held {
                Vec::new()
            } else {
                (0..pairs.len()).map(|_| Ring::new(latency)).collect()
            },
            held: false,
            pairs,
            on,
            held_back: mode == Mode::Held,
            trails: mode == Mode::Trails,
            trail_pos: if mode == Mode::Trails { len } else { 0 },
            close_input: false,
            pos: if on { 0 } else { len },
            len,
            idle: on,
            quiet: 0,
            quiet_len: (sample_rate * QUIET_MS / 1000.0).round() as u32,
        })
    }

    /// Moves toward `mode`. Returns `true` when a stopped module wakes, so
    /// the caller resets it before it runs again.
    pub fn set(&mut self, mode: Mode) -> bool {
        if self.held_back {
            return false;
        }
        if mode != Mode::Active {
            self.trails = mode == Mode::Trails;
            if self.idle || self.transparent() {
                self.trail_pos = if self.trails { self.len } else { 0 };
                self.close_input = false;
            } else if mode == Mode::Cut && self.on && self.pos == 0 && self.trail_pos == self.len {
                self.close_input = true;
            }
        } else {
            self.quiet = 0;
        }
        self.on = mode != Mode::Active;
        if self.on || !self.idle {
            return false;
        }
        self.idle = false;
        self.quiet = 0;
        self.pos = 0;
        true
    }

    /// Ends any fade where it leads: the state a load in the current mode
    /// starts from, with the dry delay emptied. For a reset, which clears
    /// what the module rang.
    pub fn settle(&mut self) {
        self.trail_pos = if self.trails { self.len } else { 0 };
        self.close_input = false;
        self.pos = if self.on { 0 } else { self.len };
        self.idle = self.on;
        self.quiet = 0;
        self.held = false;
        self.delay.iter_mut().for_each(Ring::clear);
    }

    /// Whether the effect is held back, and its latency with it.
    pub fn held_back(&self) -> bool {
        self.held_back
    }

    /// Whether the module runs this block.
    pub fn runs(&self) -> bool {
        !self.idle
    }

    /// Settled on, with no fade under way: the slot is the bare effect.
    pub fn transparent(&self) -> bool {
        !self.on && self.pos == self.len
    }

    /// Effect gain after `k + 1` more samples.
    fn gain(&self, k: usize) -> (u32, f32) {
        let k = k as u32 + 1;
        let pos = if self.on {
            self.pos.saturating_sub(k)
        } else {
            (self.pos + k).min(self.len)
        };
        (pos, pos as f32 / self.len as f32)
    }

    fn trail_position(&self, k: usize) -> u32 {
        let k = k as u32 + 1;
        if self.trails {
            (self.trail_pos + k).min(self.len)
        } else {
            self.trail_pos.saturating_sub(k)
        }
    }

    /// Before the module runs: keeps the dry input and, for trails, fades
    /// the input the module hears.
    pub fn before(&mut self, inputs: &mut [Vec<f32>], n: usize) {
        // A delayed dry signal is fed every block, so it is ready the
        // moment the footswitch moves.
        let fading = !(self.idle || self.transparent());
        self.held = fading || !self.delay.is_empty();
        if !self.held {
            return;
        }
        if self.delay.is_empty() {
            for (dry, &(i, _)) in self.dry.iter_mut().zip(&self.pairs) {
                dry[..n].copy_from_slice(&inputs[i][..n]);
            }
        } else {
            for ((dry, ring), &(i, _)) in self.dry.iter_mut().zip(&mut self.delay).zip(&self.pairs)
            {
                ring.run(&inputs[i][..n], &mut dry[..n]);
            }
        }
        if fading && (self.close_input || self.trails || self.trail_pos != 0) {
            for &(i, _) in &self.pairs {
                for (k, x) in inputs[i][..n].iter_mut().enumerate() {
                    let (_, g) = self.gain(k);
                    let trails = self.trail_position(k);
                    let input_gain = if self.close_input || trails == self.len {
                        g
                    } else {
                        1.0 - (trails as f32 / self.len as f32) * (1.0 - g)
                    };
                    *x *= input_gain;
                }
            }
        }
    }

    /// After the module ran (or instead of it, when stopped): mixes the dry
    /// signal back in and advances the fade. `frame` is the block's first
    /// absolute frame.
    pub fn after(&mut self, inputs: &[Vec<f32>], outputs: &mut [Vec<f32>], n: usize, frame: u64) {
        if self.idle {
            self.pass(inputs, outputs, 0, n);
            return;
        }
        if self.transparent() {
            return;
        }
        let mut stop = n;
        let mut stopped = false;
        for k in 0..n {
            let (pos, g) = self.gain(k);
            let trails = self.trail_position(k);
            let wet_gain = if trails == self.len {
                1.0
            } else {
                g + (trails as f32 / self.len as f32) * (1.0 - g)
            };
            let mut loud = false;
            for (dry, &(_, o)) in self.dry.iter().zip(&self.pairs) {
                let wet = outputs[o][k];
                loud |= wet.abs() >= QUIET;
                outputs[o][k] = wet * wet_gain + dry[k] * (1.0 - g);
            }
            if pos == 0 && self.on {
                // Fully bypassed: a cut is dry from here; a tail may stop
                // on the grid once it has been silent long enough.
                self.quiet = if loud {
                    0
                } else {
                    self.quiet.saturating_add(1)
                };
                let on_grid = (frame + k as u64 + 1).is_multiple_of(GRID);
                if (!self.trails && trails == 0)
                    || (self.trails
                        && trails == self.len
                        && self.quiet >= self.quiet_len
                        && on_grid)
                {
                    stop = k + 1;
                    stopped = true;
                    break;
                }
            }
        }
        self.pos = self.gain(stop - 1).0;
        self.trail_pos = self.trail_position(stop - 1);
        if stopped {
            self.idle = true;
            self.quiet = 0;
            self.close_input = false;
            self.pass(inputs, outputs, stop, n);
        }
    }

    /// The guard found bad audio: switches off with no fade and passes the
    /// untouched input on the paired outputs for the whole block. Outputs
    /// with no paired input go silent. Switching on again wakes the module
    /// from a reset, as after any stop.
    pub fn trip(&mut self, inputs: &[Vec<f32>], outputs: &mut [Vec<f32>], n: usize) {
        for out in outputs.iter_mut() {
            out[..n].fill(0.0);
        }
        for (dry, &(i, o)) in self.dry.iter().zip(&self.pairs) {
            let src = if self.held {
                &dry[..n]
            } else {
                &inputs[i][..n]
            };
            outputs[o][..n].copy_from_slice(src);
        }
        self.on = true;
        self.trails = false;
        self.trail_pos = 0;
        self.close_input = false;
        self.pos = 0;
        self.idle = true;
        self.quiet = 0;
    }

    /// The dry input, untouched, on the paired outputs for `from..n`.
    fn pass(&self, inputs: &[Vec<f32>], outputs: &mut [Vec<f32>], from: usize, n: usize) {
        for (dry, &(i, o)) in self.dry.iter().zip(&self.pairs) {
            // Trails scaled the module's input in place: the dry copy holds
            // the original for this block when the module ran, and the
            // delayed signal when there is latency.
            let src = if self.held {
                &dry[from..n]
            } else {
                &inputs[i][from..n]
            };
            outputs[o][from..n].copy_from_slice(src);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `b` over `frames` with a varied dry input (peak 0.5 in every
    /// block) and a module that writes `wet` whenever it runs. Returns the
    /// first output and the input peak the module heard in each block it ran.
    fn run(b: &mut Bypass, frames: core::ops::Range<u64>, wet: f32) -> (Vec<f32>, Vec<f32>) {
        let d = confu_modules::create("confu.distortion")
            .unwrap()
            .descriptor();
        let mut inputs = vec![vec![0.0; 128]; d.inputs.len()];
        let mut outputs = vec![vec![0.0; 128]; d.outputs.len()];
        let (mut out, mut heard) = (Vec::new(), Vec::new());
        for frame in frames.step_by(128) {
            for i in &mut inputs {
                for (k, x) in i.iter_mut().enumerate() {
                    *x = ((frame + k as u64) % 97) as f32 / 97.0 - 0.5;
                }
            }
            b.before(&mut inputs, 128);
            if b.runs() {
                heard.push(inputs.iter().flatten().fold(0.0_f32, |m, x| m.max(x.abs())));
                outputs.iter_mut().for_each(|o| o.fill(wet));
            }
            b.after(&inputs, &mut outputs, 128, frame);
            out.extend_from_slice(&outputs[0]);
        }
        (out, heard)
    }

    fn bypass(mode: Mode) -> Bypass {
        let d = confu_modules::create("confu.distortion")
            .unwrap()
            .descriptor();
        Bypass::new(d, mode, 48_000.0, 128, 0).unwrap()
    }

    #[test]
    fn mixer_live_playing_only_what_passes_its_input_on_can_be_held_back() {
        let fits = |id| Bypass::fits(confu_modules::create(id).unwrap().descriptor());
        assert!(fits("confu.distortion"));
        assert!(!fits("confu.synth"), "nothing goes in that comes out");
    }

    #[test]
    fn mixer_live_playing_a_held_pedal_waits_for_no_latency_and_no_footswitch() {
        let d = confu_modules::create("confu.distortion")
            .unwrap()
            .descriptor();
        let mut b = Bypass::new(d, Mode::Held, 48_000.0, 128, 29).unwrap();
        assert!(!b.set(Mode::Active), "the footswitch wakes nothing");
        let (out, heard) = run(&mut b, 0..1_024, 0.25);
        assert!(heard.is_empty(), "the module never runs");
        let input: Vec<f32> = (0..1_024_u64)
            .map(|f| (f % 97) as f32 / 97.0 - 0.5)
            .collect();
        assert_eq!(out, input);
        assert_eq!(Mode::from_code(Mode::Held.code()), None);
    }

    #[test]
    fn a_pedal_loaded_off_passes_its_input_bit_exactly_late_by_its_latency() {
        let d = confu_modules::create("confu.distortion")
            .unwrap()
            .descriptor();
        let input: Vec<f32> = (0..1_024_u64)
            .map(|f| (f % 97) as f32 / 97.0 - 0.5)
            .collect();
        for mode in [Mode::Cut, Mode::Trails] {
            for latency in [0, 29] {
                let mut b = Bypass::new(d, mode, 48_000.0, 128, latency).unwrap();
                let (out, heard) = run(&mut b, 0..1_024, 0.25);
                assert!(heard.is_empty(), "{mode:?}: the module never runs");
                let mut late = vec![0.0; latency];
                late.extend_from_slice(&input[..1_024 - latency]);
                assert_eq!(out, late, "{mode:?}, {latency} frames");
            }
        }
    }

    #[test]
    fn how_a_pedal_reached_its_mode_does_not_change_its_next_fade() {
        // Trails until the tail stopped, then on again and settled…
        let mut travelled = bypass(Mode::Active);
        travelled.set(Mode::Trails);
        run(&mut travelled, 0..4_096, 0.0);
        assert!(!travelled.runs());
        assert!(travelled.set(Mode::Active));
        run(&mut travelled, 4_096..6_144, 0.25);
        // …cuts like a pedal that was always on.
        let mut fresh = bypass(Mode::Active);
        run(&mut fresh, 0..6_144, 0.25);
        travelled.set(Mode::Cut);
        fresh.set(Mode::Cut);
        assert_eq!(
            run(&mut travelled, 6_144..8_192, 0.25),
            run(&mut fresh, 6_144..8_192, 0.25)
        );

        // A stopped pedal moved from trails to cut wakes as a cut one.
        let mut moved = bypass(Mode::Trails);
        moved.set(Mode::Cut);
        let mut cut = bypass(Mode::Cut);
        assert!(moved.set(Mode::Active) && cut.set(Mode::Active));
        assert_eq!(
            run(&mut moved, 0..2_048, 0.25),
            run(&mut cut, 0..2_048, 0.25)
        );
    }

    #[test]
    fn cutting_a_ringing_tail_keeps_the_effect_input_closed() {
        let mut b = bypass(Mode::Active);
        b.set(Mode::Trails);
        run(&mut b, 0..1_024, 0.25);
        b.set(Mode::Cut);
        let (_, heard) = run(&mut b, 1_024..2_048, 0.25);
        assert!(heard.iter().all(|&h| h == 0.0), "{heard:?}");
        assert!(!b.runs());
    }

    #[test]
    fn cut_keeps_the_effect_input_open_unless_a_tail_was_ringing() {
        // Cut while fading in from a cut bypass, and again mid-fade: the
        // effect hears its whole input until it stops.
        let mut b = bypass(Mode::Cut);
        assert!(b.set(Mode::Active));
        run(&mut b, 0..256, 0.25);
        b.set(Mode::Cut);
        let (_, first) = run(&mut b, 256..384, 0.25);
        assert!(b.runs());
        b.set(Mode::Cut);
        let (_, rest) = run(&mut b, 384..1_024, 0.25);
        assert!(!b.runs());
        assert!(
            first.iter().chain(&rest).all(|&h| h == 0.5),
            "{first:?} {rest:?}"
        );

        // Cut while fading in from a trails bypass: nothing rang, so the
        // input reopens as the blend from trails ends.
        let mut b = bypass(Mode::Trails);
        assert!(b.set(Mode::Active));
        run(&mut b, 0..128, 0.25);
        b.set(Mode::Cut);
        let (_, heard) = run(&mut b, 128..1_024, 0.25);
        assert!(!b.runs());
        assert!(heard.last().is_some_and(|&h| h > 0.35), "{heard:?}");
    }

    #[test]
    fn every_footswitch_sequence_is_click_free() {
        // Left: the effect writes 1, the dry input is 0, so the output is
        // the effect gain. Right: the reverse, so the output is the dry gain
        // and the input the effect hears is its input gain.
        let d = confu_modules::create("confu.distortion")
            .unwrap()
            .descriptor();
        let len = (48_000.0 * FADE_MS / 1000.0).round();
        let step = 2.0 / len + 1e-6;
        let modes = [Mode::Active, Mode::Cut, Mode::Trails];
        let mut seed = 0x2545_f491_u32;
        let mut next = |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % n
        };
        for _ in 0..400 {
            let mut b = Bypass::new(d, modes[next(3) as usize], 48_000.0, 64, 0).unwrap();
            let mut inputs = vec![vec![0.0; 64]; 2];
            let mut outputs = vec![vec![0.0; 64]; 2];
            let mut last: Option<(f32, f32, Option<f32>)> = None;
            for frame in (0..4_096).step_by(64) {
                if next(5) == 0 && b.set(modes[next(3) as usize]) {
                    // A woken module starts from silence: no step to check.
                    last = None;
                }
                inputs[0].fill(0.0);
                inputs[1].fill(1.0);
                b.before(&mut inputs, 64);
                let ran = b.runs();
                if ran {
                    outputs[0].fill(1.0);
                    outputs[1].fill(0.0);
                }
                b.after(&inputs, &mut outputs, 64, frame);
                for k in 0..64 {
                    let heard = ran.then_some(inputs[1][k]);
                    let now = (outputs[0][k], outputs[1][k], heard);
                    if let Some((wet, dry, was)) = last {
                        assert!(
                            (now.0 - wet).abs() <= step,
                            "effect gain jumps at {frame}+{k}"
                        );
                        assert!((now.1 - dry).abs() <= step, "dry gain jumps at {frame}+{k}");
                        if let (Some(a), Some(b)) = (was, heard) {
                            assert!((b - a).abs() <= step, "input gain jumps at {frame}+{k}");
                        }
                    }
                    last = Some(now);
                }
            }
        }
    }

    #[test]
    fn a_trailing_tail_stops_after_fifty_silent_milliseconds_on_the_grid() {
        let d = confu_modules::create("confu.distortion")
            .unwrap()
            .descriptor();
        let mut b = Bypass::new(d, Mode::Active, 48_000.0, 128, 0).unwrap();
        b.set(Mode::Trails);
        // The tail sounds, pauses for 30 ms, sounds again until frame 9_888,
        // then falls silent: exactly 50 ms later the grid frame ends at
        // 12_288. Sound at the threshold counts; anything below is silence.
        let sounds = |f: u64| f < 4_800 || (6_240..9_888).contains(&f);
        let mut inputs = vec![vec![0.0; 128]; d.inputs.len()];
        let mut outputs = vec![vec![0.0; 128]; d.outputs.len()];
        for frame in (0..12_288).step_by(128) {
            assert!(b.runs(), "stopped before frame {frame}");
            inputs.iter_mut().for_each(|i| i.fill(0.0));
            b.before(&mut inputs, 128);
            for out in &mut outputs {
                for (k, x) in out.iter_mut().enumerate() {
                    *x = if sounds(frame + k as u64) {
                        QUIET
                    } else {
                        0.5 * QUIET
                    };
                }
            }
            b.after(&inputs, &mut outputs, 128, frame);
        }
        assert!(!b.runs(), "still running at frame 12_288");
    }
}
