//! `confu.limiter`: the final stage of the master chain.
//!
//! A lookahead limiter with a 4× reconstructed peak detector. It sits after
//! the master bus and the master inserts and targets −1 dBTP by default.
//! Latency is [`Limiter::latency`] samples (1.33 ms plus the detector's).

use confu_dsp::{math, oversample::Oversampler4x};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

const CEILING: usize = 0;
/// Headroom for interpolation error and peaks between detector samples.
const DETECTOR_MARGIN_DB: f32 = 0.2;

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

/// Gain ramp at 48 kHz: the limiter reaches full reduction over this many
/// samples (1.33 ms) before a peak. Other rates scale it to the same time.
const RAMP_48K: usize = 64;
/// Longest ramp, for 192 kHz.
const RAMP_MAX: usize = 4 * RAMP_48K;
/// Samples of detector latency the delay covers (the 4× interpolator's).
const DETECTOR_SLACK: usize = 24;
/// Longest sliding-minimum window: twice the longest ramp.
const HOLD_MAX: usize = 2 * RAMP_MAX;
/// Longest audio delay.
const DELAY_MAX: usize = RAMP_MAX + DETECTOR_SLACK;

/// After a reduction, the gain holds this long before it releases. Longer
/// than half a period of 40 Hz, so the gain cannot recover between the
/// peaks of a bass note and modulate its waveform.
const HOLD_SECONDS: f32 = 0.020;
/// Peaks within 0.25 dB of the held reduction restart the hold.
const HOLD_HYSTERESIS: f32 = 1.029;
/// Release of the fast stage: transients recover quickly.
const FAST_RELEASE_SECONDS: f32 = 0.080;
/// The slow stage follows sustained reduction over this time constant...
const SLOW_ATTACK_SECONDS: f32 = 1.0;
/// ...and recovers over this one, so dense limiting does not pump.
const SLOW_RELEASE_SECONDS: f32 = 0.500;

/// One-pole coefficient for a time constant in seconds.
fn coefficient(seconds: f32, sr: f32) -> f32 {
    1.0 - math::exp(-1.0 / (seconds * sr))
}

/// Sliding minimum over the last `window` values (monotonic deque in a ring).
#[derive(Clone, Copy, Debug)]
struct SlidingMin {
    index: [u64; HOLD_MAX],
    value: [f32; HOLD_MAX],
    head: usize,
    len: usize,
    now: u64,
    window: u64,
}

impl SlidingMin {
    const fn new(window: usize) -> Self {
        Self {
            index: [0; HOLD_MAX],
            value: [1.0; HOLD_MAX],
            head: 0,
            len: 0,
            now: 0,
            window: window as u64,
        }
    }

    fn push(&mut self, v: f32) -> f32 {
        // Expire the head first so a full ring has room for this sample.
        if self.len > 0 && self.now - self.index[self.head] >= self.window {
            self.head = (self.head + 1) % HOLD_MAX;
            self.len -= 1;
        }
        while self.len > 0 {
            let back = (self.head + self.len - 1) % HOLD_MAX;
            if self.value[back] >= v {
                self.len -= 1;
            } else {
                break;
            }
        }
        let at = (self.head + self.len) % HOLD_MAX;
        self.index[at] = self.now;
        self.value[at] = v;
        self.len += 1;
        self.now += 1;
        self.value[self.head]
    }
}

/// Lookahead limiter.
///
/// The gain applied to an output sample is a `ramp`-sample moving average
/// of the envelope. The envelope never exceeds the held required gain (the
/// minimum over the last `2 * ramp` detections), so every term of that
/// average is at most the required gain of any sample detected within the
/// window before it, and the audio delay places each output sample's
/// detection inside every term's window: the output never exceeds the
/// ceiling (up to the detector's accuracy).
///
/// The envelope is the lower of two stages. The fast one drops at once,
/// holds for [`HOLD_SECONDS`] after the last reduction and then recovers
/// over [`FAST_RELEASE_SECONDS`]. The slow one follows the fast stage's
/// sustained reduction and recovers over [`SLOW_RELEASE_SECONDS`], so a
/// lone transient releases quickly and dense limiting stays steady.
#[derive(Clone, Copy, Debug)]
struct Lookahead {
    detectors: [Oversampler4x; 2],
    hold: SlidingMin,
    fast: f32,
    slow: f32,
    hold_left: u32,
    hold_len: u32,
    fast_release: f32,
    slow_attack: f32,
    slow_release: f32,
    ramp: [f32; RAMP_MAX],
    ramp_len: usize,
    ramp_sum: f32,
    block_gain: f32,
    delay: [[f32; DELAY_MAX]; 2],
    delay_len: usize,
    /// Write positions in the ramp and the delay line. Kept separately so
    /// neither depends on a counter that wraps (usize is 32 bits in WASM).
    ramp_pos: usize,
    delay_pos: usize,
}

impl Lookahead {
    fn new(sr: f32) -> Self {
        let ramp_len = ramp_len(sr);
        Self {
            detectors: [Oversampler4x::new(); 2],
            hold: SlidingMin::new(2 * ramp_len),
            fast: 1.0,
            slow: 1.0,
            hold_left: 0,
            hold_len: (HOLD_SECONDS * sr) as u32,
            fast_release: coefficient(FAST_RELEASE_SECONDS, sr),
            slow_attack: coefficient(SLOW_ATTACK_SECONDS, sr),
            slow_release: coefficient(SLOW_RELEASE_SECONDS, sr),
            ramp: [1.0; RAMP_MAX],
            ramp_len,
            ramp_sum: ramp_len as f32,
            block_gain: 1.0,
            delay: [[0.0; DELAY_MAX]; 2],
            delay_len: ramp_len + DETECTOR_SLACK,
            ramp_pos: 0,
            delay_pos: 0,
        }
    }

    #[inline]
    fn tick(&mut self, l: f32, r: f32, ceiling: f32) -> (f32, f32) {
        let mut peak = 0.0_f32;
        for (detector, sample) in self.detectors.iter_mut().zip([l, r]) {
            for value in detector.interpolated(sample) {
                peak = peak.max(math::abs(value));
            }
        }
        let required = if peak > ceiling { ceiling / peak } else { 1.0 };
        let held = self.hold.push(required);
        if held < self.fast {
            self.fast = held;
            self.hold_left = self.hold_len;
        } else if held < 1.0 && held < self.fast * HOLD_HYSTERESIS {
            // A peak as deep as the held one (within the detector's spread)
            // restarts the hold: a sustained note keeps one steady gain.
            self.hold_left = self.hold_len;
        } else if self.hold_left > 0 {
            self.hold_left -= 1;
        } else {
            self.fast += (held - self.fast) * self.fast_release;
        }
        let rate = if self.fast < self.slow {
            self.slow_attack
        } else {
            self.slow_release
        };
        self.slow += (self.fast - self.slow) * rate;
        let envelope = self.fast.min(self.slow);

        let slot = self.ramp_pos;
        self.ramp_pos = if slot + 1 == self.ramp_len {
            0
        } else {
            slot + 1
        };
        self.ramp_sum += envelope - self.ramp[slot];
        self.ramp[slot] = envelope;
        if slot == 0 {
            // Re-sum once per ramp so rounding never accumulates.
            self.ramp_sum = self.ramp[..self.ramp_len].iter().sum();
        }
        let gain = (self.ramp_sum / self.ramp_len as f32).min(1.0);

        self.block_gain = self.block_gain.min(gain);
        let at = self.delay_pos;
        self.delay_pos = if at + 1 == self.delay_len { 0 } else { at + 1 };
        let out = (self.delay[0][at] * gain, self.delay[1][at] * gain);
        self.delay[0][at] = l;
        self.delay[1][at] = r;
        out
    }
}

/// The ramp length at a sample rate: 1.33 ms, at least the 48 kHz length.
fn ramp_len(sr: f32) -> usize {
    ((sr / 48_000.0 * RAMP_48K as f32).round() as usize).clamp(RAMP_48K, RAMP_MAX)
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
    /// Latency in samples at a sample rate.
    pub fn latency(sample_rate: f32) -> usize {
        ramp_len(sample_rate) + DETECTOR_SLACK
    }

    /// A limiter at default params.
    pub fn new() -> Self {
        Self {
            state: Lookahead::new(48_000.0),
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
        self.state = Lookahead::new(ctx.sample_rate);
    }

    fn reset(&mut self, _params: &[f32]) {
        self.state = Lookahead::new(self.sample_rate);
    }

    fn display_gain(&self) -> f32 {
        self.state.block_gain
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        self.state.block_gain = 1.0;
        let ceiling = math::db_to_gain(ctx.params[CEILING] - DETECTOR_MARGIN_DB);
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
        const HOLD: usize = 2 * RAMP_48K;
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
            let mut queue = SlidingMin::new(HOLD);
            for (i, &gain) in signal.iter().enumerate() {
                let start = (i + 1).saturating_sub(HOLD);
                let expected = signal[start..=i].iter().copied().fold(1.0, f32::min);
                assert_eq!(queue.push(gain), expected, "sample {i}");
                assert!(queue.len <= HOLD);
            }
        }
    }

    /// Gain (dB) the limiter applies `after` seconds past a burst of
    /// `burst` seconds at 6 dB over the ceiling.
    fn recovery_db(burst: f32, after: f32) -> f32 {
        let sr = 48_000.0;
        let mut state = Lookahead::new(sr);
        let ceiling = math::db_to_gain(-1.0);
        let loud = (burst * sr) as usize;
        let quiet = (after * sr) as usize;
        for i in 0..loud + quiet {
            let x = if i < loud {
                2.0 * ceiling * math::sin(core::f32::consts::TAU * 60.0 * i as f32 / sr)
            } else {
                0.01
            };
            state.tick(x, x, ceiling);
        }
        20.0 * (state.ramp_sum / state.ramp_len as f32).log10()
    }

    #[test]
    fn a_lone_transient_releases_fast_and_sustained_limiting_slowly() {
        let transient = recovery_db(0.010, 0.300);
        let sustained = recovery_db(2.0, 0.300);
        assert!(transient > -0.5, "transient still {transient:.2} dB down");
        assert!(sustained < -1.5, "sustained recovered to {sustained:.2} dB");
        assert!(recovery_db(2.0, 3.0) > -0.1, "sustained never recovers");
    }

    #[test]
    fn the_gain_holds_between_the_peaks_of_a_bass_note() {
        let sr = 48_000.0;
        let mut state = Lookahead::new(sr);
        let ceiling = math::db_to_gain(-1.0);
        let (mut lo, mut hi) = (f32::MAX, 0.0_f32);
        for i in 0..2 * sr as usize {
            let x = 2.0 * ceiling * math::sin(core::f32::consts::TAU * 40.0 * i as f32 / sr);
            state.tick(x, x, ceiling);
            if i > sr as usize {
                let gain = state.ramp_sum / state.ramp_len as f32;
                (lo, hi) = (lo.min(gain), hi.max(gain));
            }
        }
        assert!(20.0 * (hi / lo).log10() < 0.01, "gain ripples {lo}..{hi}");
    }

    #[test]
    fn the_lookahead_is_the_same_time_at_every_rate() {
        assert_eq!(Limiter::latency(48_000.0), 88);
        assert_eq!(Limiter::latency(44_100.0), 88);
        assert_eq!(Limiter::latency(96_000.0), 152);
        assert_eq!(Limiter::latency(192_000.0), 280);
    }
}
