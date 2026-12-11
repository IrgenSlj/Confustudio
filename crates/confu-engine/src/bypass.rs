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
//! Everything is counted in samples from integer state and decided on an
//! absolute frame grid, so a render is bit-identical at any block size.
//! Waking a stopped module resets it (its state is silence by then) and
//! fades it back in.

use std::vec;
use std::vec::Vec;

use confu_sdk::ModuleDescriptor;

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
}

impl Mode {
    /// The protocol code: 0 active, 1 cut, 2 trails.
    pub fn code(self) -> u16 {
        match self {
            Self::Active => 0,
            Self::Cut => 1,
            Self::Trails => 2,
        }
    }

    /// The mode for a protocol code.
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
    /// `dry` holds this block's input (the module may have heard it scaled).
    held: bool,
}

impl Bypass {
    /// Bypass state for an effect, settled in `mode` (no fade on load).
    /// `None` for a module with no input and output of the same name.
    pub fn new(
        d: &ModuleDescriptor,
        mode: Mode,
        sample_rate: f32,
        max_block: usize,
    ) -> Option<Self> {
        let pairs: Vec<(usize, usize)> = d
            .outputs
            .iter()
            .enumerate()
            .filter_map(|(o, out)| Some((d.inputs.iter().position(|i| i.id == out.id)?, o)))
            .collect();
        if pairs.is_empty() {
            return None;
        }
        let len = (sample_rate * FADE_MS / 1000.0).round().max(1.0) as u32;
        let on = mode != Mode::Active;
        Some(Self {
            dry: vec![vec![0.0; max_block]; pairs.len()],
            held: false,
            pairs,
            on,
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
        self.held = !(self.idle || self.transparent());
        if !self.held {
            return;
        }
        for (dry, &(i, _)) in self.dry.iter_mut().zip(&self.pairs) {
            dry[..n].copy_from_slice(&inputs[i][..n]);
        }
        if self.close_input || self.trails || self.trail_pos != 0 {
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
            // the original for this block when the module ran.
            let src = if from > 0 {
                &dry[from..n]
            } else {
                &inputs[i][from..n]
            };
            outputs[o][from..n].copy_from_slice(src);
        }
    }
}
