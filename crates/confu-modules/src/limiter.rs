//! `confu.limiter`: the final stage of the master chain.
//!
//! A true-peak-safe lookahead limiter: peaks are detected on a 4× oversampled
//! copy of the signal, so inter-sample peaks stay under the ceiling too. It
//! sits after the master bus and the master inserts, so nothing (Punch
//! included) can pass the ceiling: −1 dBTP by default, the maximum true peak
//! AES TD1008 and EBU R 128 recommend for delivery. Latency is
//! [`Limiter::LATENCY`] samples.

use confu_dsp::{math, oversample::Oversampler4x};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

const CEILING: usize = 0;

const PARAMS: [ParamDescriptor; 1] = [ParamDescriptor {
    id: "ceiling",
    name: "Ceiling",
    unit: Unit::Db,
    min: -12.0,
    max: 0.0,
    default: -1.0,
    curve: Curve::Linear,
    smoothing: Smoothing::None,
    labels: &[],
}];

const fn port(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

const INPUTS: [PortDescriptor; 2] = [port("l", "Left"), port("r", "Right")];
const OUTPUTS: [PortDescriptor; 2] = [port("l", "Left"), port("r", "Right")];

/// Descriptor for `confu.limiter`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.limiter",
    name: "Limiter",
    version: 1,
    kind: ModuleKind::Mixer,
    params: &PARAMS,
    inputs: &INPUTS,
    outputs: &OUTPUTS,
    block: Block {
        family: Family::Utility,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["ceiling"],
        pages: &[Page {
            name: "Limiter",
            params: &["ceiling"],
        }],
    },
};

/// Gain ramp length; the limiter reaches full reduction over this many
/// samples before a peak.
const RAMP: usize = 64;
/// Hold window of the required gain: covers the ramp plus the detector's
/// latency uncertainty (see `Lookahead`).
const HOLD: usize = 2 * RAMP;
/// Audio delay. Safe for any detector latency in `0..=DELAY - RAMP + 1`.
const DELAY: usize = RAMP + 24;

/// Sliding minimum over the last `HOLD` values (monotonic deque in a ring).
#[derive(Clone, Copy, Debug)]
struct SlidingMin {
    index: [u64; HOLD],
    value: [f32; HOLD],
    head: usize,
    len: usize,
    now: u64,
}

impl SlidingMin {
    const fn new() -> Self {
        Self {
            index: [0; HOLD],
            value: [1.0; HOLD],
            head: 0,
            len: 0,
            now: 0,
        }
    }

    fn push(&mut self, v: f32) -> f32 {
        // Expire the head first so a full ring has room for this sample.
        if self.len > 0 && self.now - self.index[self.head] >= HOLD as u64 {
            self.head = (self.head + 1) % HOLD;
            self.len -= 1;
        }
        while self.len > 0 {
            let back = (self.head + self.len - 1) % HOLD;
            if self.value[back] >= v {
                self.len -= 1;
            } else {
                break;
            }
        }
        let at = (self.head + self.len) % HOLD;
        self.index[at] = self.now;
        self.value[at] = v;
        self.len += 1;
        self.now += 1;
        self.value[self.head]
    }
}

/// Lookahead limiter.
///
/// The gain applied to an output sample is a `RAMP`-sample moving average
/// of the held required gain. Every term of that average is at most the
/// required gain of any sample detected within `HOLD` samples before it, and
/// the audio delay places each output sample's detection inside every term's
/// window, so the output never exceeds the ceiling (up to the detector's
/// accuracy).
#[derive(Clone, Copy, Debug)]
struct Lookahead {
    detectors: [Oversampler4x; 2],
    hold: SlidingMin,
    envelope: f32,
    release: f32,
    ramp: [f32; RAMP],
    ramp_sum: f32,
    block_gain: f32,
    delay: [[f32; DELAY]; 2],
    /// Write positions in the ramp and the delay line. Kept separately so
    /// neither depends on a counter that wraps (usize is 32 bits in WASM).
    ramp_pos: usize,
    delay_pos: usize,
}

impl Lookahead {
    fn new() -> Self {
        Self {
            detectors: [Oversampler4x::new(); 2],
            hold: SlidingMin::new(),
            envelope: 1.0,
            release: 0.0,
            ramp: [1.0; RAMP],
            ramp_sum: RAMP as f32,
            block_gain: 1.0,
            delay: [[0.0; DELAY]; 2],
            ramp_pos: 0,
            delay_pos: 0,
        }
    }

    fn set_sample_rate(&mut self, sr: f32) {
        // Recover with an 80 ms time constant.
        self.release = 1.0 - math::exp(-1.0 / (0.080 * sr));
    }

    #[inline]
    fn tick(&mut self, l: f32, r: f32, ceiling: f32) -> (f32, f32) {
        let mut peak = 0.0_f32;
        for (d, x) in self.detectors.iter_mut().zip([l, r]) {
            d.process(x, |s| {
                peak = peak.max(math::abs(s));
                s
            });
        }
        let required = if peak > ceiling { ceiling / peak } else { 1.0 };
        let held = self.hold.push(required);
        self.envelope = if held < self.envelope {
            held
        } else {
            self.envelope + (held - self.envelope) * self.release
        };
        let slot = self.ramp_pos;
        self.ramp_pos = (slot + 1) % RAMP;
        self.ramp_sum += self.envelope - self.ramp[slot];
        self.ramp[slot] = self.envelope;
        if slot == 0 {
            // Re-sum once per ramp so rounding never accumulates.
            self.ramp_sum = self.ramp.iter().sum();
        }
        let gain = (self.ramp_sum / RAMP as f32).min(1.0);

        self.block_gain = self.block_gain.min(gain);
        let at = self.delay_pos;
        self.delay_pos = (at + 1) % DELAY;
        let out = (self.delay[0][at] * gain, self.delay[1][at] * gain);
        self.delay[0][at] = l;
        self.delay[1][at] = r;
        out
    }
}

/// The final limiter.
#[derive(Debug)]
pub struct Limiter {
    state: Lookahead,
    sample_rate: f32,
}

impl Default for Limiter {
    fn default() -> Self {
        Self::new()
    }
}

impl Limiter {
    /// Latency in samples.
    pub const LATENCY: usize = DELAY;

    /// A limiter at default params.
    pub fn new() -> Self {
        let mut state = Lookahead::new();
        state.set_sample_rate(48_000.0);
        Self {
            state,
            sample_rate: 48_000.0,
        }
    }
}

impl Module for Limiter {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        self.state.set_sample_rate(ctx.sample_rate);
    }

    fn reset(&mut self, _params: &[f32]) {
        self.state = Lookahead::new();
        self.state.set_sample_rate(self.sample_rate);
    }

    fn display_gain(&self) -> f32 {
        self.state.block_gain
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        self.state.block_gain = 1.0;
        let ceiling = math::db_to_gain(ctx.params[CEILING]);
        let inp = ctx.inputs;
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        for i in 0..ctx.frames {
            (out_l[i], out_r[i]) = self.state.tick(inp[0][i], inp[1][i], ceiling);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliding_min_matches_the_last_hold_samples_across_ring_wraps() {
        let count = 4 * HOLD;
        let mut seed = 0x1234_5678_u32;
        let random: Vec<_> = (0..count)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 24) as f32 / 255.0
            })
            .collect();
        let rising: Vec<_> = (1..=count).map(|i| i as f32 / count as f32).collect();
        let falling: Vec<_> = rising.iter().rev().copied().collect();

        for signal in [rising, falling, vec![0.5; count], random] {
            let mut queue = SlidingMin::new();
            for (i, &gain) in signal.iter().enumerate() {
                let start = (i + 1).saturating_sub(HOLD);
                let expected = signal[start..=i].iter().copied().fold(1.0, f32::min);
                assert_eq!(queue.push(gain), expected, "sample {i}");
                assert!(queue.len <= HOLD);
            }
        }
    }
}
