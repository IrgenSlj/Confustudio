//! `confu.seq`: a 64-step note sequencer.
//!
//! Reads the transport and emits note events on its event output. Each step
//! holds five values, written with `write_data(step, [..])`:
//!
//! | field         | meaning                                             |
//! | ------------- | --------------------------------------------------- |
//! | `pitch`       | octaves relative to C4                              |
//! | `velocity`    | `0..=1`; `0` means the step is off                  |
//! | `probability` | `0..=1`, chance the step plays on a given loop      |
//! | `micro`       | `-0.5..=0.5` of a step, early or late               |
//! | `length`      | gate length in steps, `0.05..=64`                   |
//!
//! Timing is computed from the transport's anchored clock, never accumulated,
//! so a pattern renders identically at any block size. Probability rolls are
//! a pure hash of (seed, loop, step): every loop is repeatable and differs
//! from the previous one in a fixed way.

use confu_sdk::{
    Curve, Event, EventKind, Module, ModuleDescriptor, ModuleKind, PPQ, ParamDescriptor,
    PrepareContext, ProcessContext, Smoothing, Transport, Unit,
};

/// Steps in a pattern.
pub const STEPS: usize = 64;
/// Values per step.
pub const FIELDS: usize = 5;

const LENGTH: usize = 0;
const RATE: usize = 1;
const SWING: usize = 2;
const TRANSPOSE: usize = 3;
const SEED: usize = 4;

const PARAMS: [ParamDescriptor; 5] = [
    ParamDescriptor {
        id: "length",
        name: "Length",
        unit: Unit::None,
        min: 1.0,
        max: 64.0,
        default: 16.0,
        curve: Curve::Stepped(64),
        smoothing: Smoothing::None,
    },
    ParamDescriptor {
        id: "rate",
        name: "Rate",
        unit: Unit::None,
        min: 0.0,
        max: 2.0,
        default: 1.0,
        curve: Curve::Stepped(3),
        smoothing: Smoothing::None,
    },
    ParamDescriptor {
        id: "swing",
        name: "Swing",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Linear,
        smoothing: Smoothing::None,
    },
    ParamDescriptor {
        id: "transpose",
        name: "Transpose",
        unit: Unit::Semitones,
        min: -24.0,
        max: 24.0,
        default: 0.0,
        curve: Curve::Stepped(49),
        smoothing: Smoothing::None,
    },
    ParamDescriptor {
        id: "seed",
        name: "Seed",
        unit: Unit::None,
        min: 0.0,
        max: 255.0,
        default: 0.0,
        curve: Curve::Stepped(256),
        smoothing: Smoothing::None,
    },
];

/// Descriptor for `confu.seq`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.seq",
    name: "Step Sequencer",
    version: 1,
    kind: ModuleKind::Sequencer,
    params: &PARAMS,
    inputs: &[],
    outputs: &[],
};

/// One step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// Octaves relative to C4.
    pub pitch: f32,
    /// `0` = off.
    pub velocity: f32,
    /// Chance to play.
    pub probability: f32,
    /// Offset in steps, `-0.5..=0.5`.
    pub micro: f32,
    /// Gate length in steps.
    pub length: f32,
}

const OFF: Step = Step {
    pitch: 0.0,
    velocity: 0.0,
    probability: 1.0,
    micro: 0.0,
    length: 0.5,
};

/// Ticks per step for the `rate` param: 1/8, 1/16, 1/32.
fn step_ticks(rate: f32) -> f64 {
    match libm::roundf(rate) as i32 {
        i32::MIN..=0 => PPQ / 2.0,
        1 => PPQ / 4.0,
        _ => PPQ / 8.0,
    }
}

/// Uniform `[0, 1)` from (seed, loop, step); a fixed integer hash.
fn roll(seed: u32, lap: u64, step: usize) -> f32 {
    let mut x = (lap as u32)
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add((step as u32).wrapping_mul(0x85EB_CA77))
        .wrapping_add(seed.wrapping_mul(0xC2B2_AE3D));
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// Notes held at once; a note beyond this releases the oldest early.
const MAX_HELD: usize = 32;

#[derive(Clone, Copy, Debug, Default)]
struct Held {
    pitch: f32,
    /// Engine frame of the release.
    off_frame: u64,
}

/// The sequencer.
#[derive(Debug)]
pub struct Seq {
    steps: [Step; STEPS],
    held: [Held; MAX_HELD],
    held_len: usize,
}

impl Default for Seq {
    fn default() -> Self {
        Self::new()
    }
}

impl Seq {
    /// An empty pattern.
    pub fn new() -> Self {
        Self {
            steps: [OFF; STEPS],
            held: [Held::default(); MAX_HELD],
            held_len: 0,
        }
    }

    /// The step at `index`.
    pub fn step(&self, index: usize) -> Option<&Step> {
        self.steps.get(index)
    }

    fn emit(ctx: &mut ProcessContext<'_, '_>, offset: u64, kind: EventKind) {
        ctx.events_out.push(Event {
            offset: offset as u32,
            kind,
        });
    }

    fn release_all(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        for h in &self.held[..self.held_len] {
            Self::emit(ctx, 0, EventKind::NoteOff { pitch: h.pitch });
        }
        self.held_len = 0;
    }

    fn hold(&mut self, ctx: &mut ProcessContext<'_, '_>, at: u64, pitch: f32, off_frame: u64) {
        let start = ctx.transport.frame;
        // Same pitch already held: release it first, so the new note retriggers.
        if let Some(i) = self.held[..self.held_len]
            .iter()
            .position(|h| h.pitch == pitch)
        {
            Self::emit(ctx, at - start, EventKind::NoteOff { pitch });
            self.remove(i);
        }
        if self.held_len == MAX_HELD {
            Self::emit(
                ctx,
                at - start,
                EventKind::NoteOff {
                    pitch: self.held[0].pitch,
                },
            );
            self.remove(0);
        }
        self.held[self.held_len] = Held { pitch, off_frame };
        self.held_len += 1;
    }

    fn remove(&mut self, i: usize) {
        self.held.copy_within(i + 1..self.held_len, i);
        self.held_len -= 1;
    }
}

impl Module for Seq {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, _ctx: &PrepareContext) {}

    fn reset(&mut self, _params: &[f32]) {
        self.held_len = 0;
    }

    fn write_data(&mut self, offset: usize, data: &[f32]) -> bool {
        if !data.len().is_multiple_of(FIELDS) || offset + data.len() / FIELDS > STEPS {
            return false;
        }
        for (i, f) in data.chunks_exact(FIELDS).enumerate() {
            let finite = |v: f32, default: f32| if v.is_finite() { v } else { default };
            self.steps[offset + i] = Step {
                pitch: finite(f[0], 0.0).clamp(-5.0, 5.0),
                velocity: finite(f[1], 0.0).clamp(0.0, 1.0),
                probability: finite(f[2], 1.0).clamp(0.0, 1.0),
                micro: finite(f[3], 0.0).clamp(-0.5, 0.5),
                length: finite(f[4], 0.5).clamp(0.05, 64.0),
            };
        }
        true
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let t: Transport = *ctx.transport;
        if !t.playing || t.restarted {
            self.release_all(ctx);
            if !t.playing {
                return;
            }
        }
        let (first, end) = (t.frame, t.frame + ctx.frames as u64);

        // Steps starting in this block. Swing and micro-timing shift a step
        // by at most one step, so look one step either side.
        let len = libm::roundf(ctx.params[LENGTH]) as u64;
        let st = step_ticks(ctx.params[RATE]);
        let swing = f64::from(ctx.params[SWING]) * 0.5 * st;
        let transpose = ctx.params[TRANSPOSE] / 12.0;
        let seed = ctx.params[SEED] as u32;
        let (t0, t1) = (t.tick_at(first), t.tick_at(end));
        let k0 = (libm::floor(t0 / st) as i64 - 1).max(0) as u64;
        let k1 = libm::floor(t1 / st) as u64 + 1;
        for k in k0..=k1 {
            let index = (k % len) as usize;
            let step = self.steps[index];
            if step.velocity <= 0.0 {
                continue;
            }
            let shift = if index % 2 == 1 { swing } else { 0.0 };
            let tick = (k as f64 * st + shift + f64::from(step.micro) * st).max(0.0);
            let at = t.frame_of(tick);
            if at < first || at >= end {
                continue;
            }
            if roll(seed, k / len, index) >= step.probability {
                continue;
            }
            let pitch = step.pitch + transpose;
            let off = t.frame_of(tick + f64::from(step.length) * st).max(at + 1);
            self.hold(ctx, at, pitch, off);
            Self::emit(
                ctx,
                at - first,
                EventKind::NoteOn {
                    pitch,
                    velocity: step.velocity,
                },
            );
        }

        // Releases due in this block (after the steps, which release a held
        // pitch themselves when they retrigger it).
        let mut i = 0;
        while i < self.held_len {
            let h = self.held[i];
            if h.off_frame < end {
                Self::emit(
                    ctx,
                    h.off_frame.max(first) - first,
                    EventKind::NoteOff { pitch: h.pitch },
                );
                self.remove(i);
            } else {
                i += 1;
            }
        }
    }
}
