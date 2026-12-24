//! `confu.limiter`: the final stage of the master chain.
//!
//! A lookahead limiter with a 4× reconstructed peak detector. It sits after
//! the master bus and the master inserts and targets −1 dBTP by default.
//! Latency is [`Limiter::latency`] samples (4 ms plus the detector's).

use confu_dsp::{math, oversample::Oversampler4x};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Transport, Unit,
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

/// One smoothing stage at 48 kHz (2 ms). The gain passes through two
/// such moving averages in series, so it reaches full reduction over two
/// stages (4 ms) along an S-curve: its modulation sidebands fall off at
/// 12 dB per octave instead of the 6 dB of a single linear ramp, so the
/// attack does not click on dense mixes. Other rates scale it to the same
/// time.
const STAGE_48K: usize = 96;
/// Longest stage, for 192 kHz.
const STAGE_MAX: usize = 4 * STAGE_48K;
/// Samples of detector latency the delay covers (the 4× interpolator's).
const DETECTOR_SLACK: usize = 24;
/// Longest sliding-minimum window: both stages plus twice the slack.
const HOLD_MAX: usize = 2 * STAGE_MAX + 2 * DETECTOR_SLACK;
/// Longest audio delay.
const DELAY_MAX: usize = 2 * STAGE_MAX + DETECTOR_SLACK;
/// The ceiling glides to a new setting over this time constant, so a
/// moving knob never steps the gain.
const CEILING_SECONDS: f32 = 0.030;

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

    /// Holds only unity, pushed last: a unity push leaves it the same but
    /// for the clock.
    fn rests(&self) -> bool {
        self.len == 1 && self.value[self.head] == 1.0 && self.index[self.head] + 1 == self.now
    }

    /// `frames` unity pushes at rest.
    fn skip(&mut self, frames: u64) {
        self.now += frames;
        self.index[self.head] = self.now - 1;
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

/// Moving average over the last `len` values, re-summed once per cycle so
/// rounding never accumulates.
#[derive(Clone, Copy, Debug)]
struct MovingAverage {
    values: [f32; STAGE_MAX],
    len: usize,
    pos: usize,
    sum: f32,
}

impl MovingAverage {
    fn new(len: usize) -> Self {
        Self {
            values: [1.0; STAGE_MAX],
            len,
            pos: 0,
            sum: len as f32,
        }
    }

    /// All `v` with an exact sum: a push of `v` leaves it the same but for
    /// the ring, whose position times the exact re-sum.
    fn rests_at(&self, v: f32) -> bool {
        let values = &self.values[..self.len];
        values.iter().all(|&x| x == v) && self.sum == values.iter().sum()
    }

    /// `frames` pushes of the value it rests at.
    fn skip(&mut self, frames: usize) {
        self.pos = (self.pos + frames % self.len) % self.len;
    }

    #[inline]
    fn push(&mut self, v: f32) -> f32 {
        let slot = self.pos;
        self.pos = if slot + 1 == self.len { 0 } else { slot + 1 };
        self.sum += v - self.values[slot];
        self.values[slot] = v;
        if slot == 0 {
            self.sum = self.values[..self.len].iter().sum();
        }
        self.sum / self.len as f32
    }

    fn mean(&self) -> f32 {
        self.sum / self.len as f32
    }
}

/// Lookahead limiter.
///
/// The gain applied to an output sample is the envelope through two
/// `stage`-sample moving averages, a kernel `2 * stage - 1` samples long.
/// The envelope never exceeds the held required gain (the minimum over the
/// last `2 * stage + 2 * slack` detections), so every term of the kernel is
/// at most the required gain of any sample detected within the window
/// before it, and the audio delay places each output sample's detection
/// inside every term's window: the output never exceeds the ceiling (up to
/// the detector's accuracy).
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
    stages: [MovingAverage; 2],
    block_gain: f32,
    delay: [[f32; DELAY_MAX]; 2],
    delay_len: usize,
    /// Write position in the delay line. Kept apart from any counter that
    /// wraps (usize is 32 bits in WASM).
    delay_pos: usize,
}

impl Lookahead {
    fn new(sr: f32) -> Self {
        let stage = stage_len(sr);
        Self {
            detectors: [Oversampler4x::new(); 2],
            hold: SlidingMin::new(2 * stage + 2 * DETECTOR_SLACK),
            fast: 1.0,
            slow: 1.0,
            hold_left: 0,
            hold_len: (HOLD_SECONDS * sr) as u32,
            fast_release: coefficient(FAST_RELEASE_SECONDS, sr),
            slow_attack: coefficient(SLOW_ATTACK_SECONDS, sr),
            slow_release: coefficient(SLOW_RELEASE_SECONDS, sr),
            stages: [MovingAverage::new(stage); 2],
            block_gain: 1.0,
            delay: [[0.0; DELAY_MAX]; 2],
            delay_len: 2 * stage + DETECTOR_SLACK,
            delay_pos: 0,
        }
    }

    /// Recovered with nothing in flight: silence in gives silence out and
    /// leaves it so. The gain stands at unity, or where the release stalls,
    /// a step too small for f32 short of it.
    fn rests(&self) -> bool {
        let fast = self.recovered(1.0);
        let slow = self.followed(fast);
        let envelope = fast.min(slow);
        let smoothed = self.stages[0].mean();
        (fast, slow) == (self.fast, self.slow)
            && self.hold_left == 0
            && self.block_gain == self.stages[1].mean().min(1.0)
            && self.hold.rests()
            && self.stages[0].rests_at(envelope)
            && self.stages[1].rests_at(smoothed)
            && self.detectors.iter().all(Oversampler4x::is_silent)
            && self
                .delay
                .iter()
                .all(|d| d[..self.delay_len].iter().all(|&x| x == 0.0))
    }

    /// The fast stage, a release step nearer the held gain.
    #[inline]
    fn recovered(&self, held: f32) -> f32 {
        self.fast + (held - self.fast) * self.fast_release
    }

    /// The slow stage, a step after the fast one.
    #[inline]
    fn followed(&self, fast: f32) -> f32 {
        let rate = if fast < self.slow {
            self.slow_attack
        } else {
            self.slow_release
        };
        self.slow + (fast - self.slow) * rate
    }

    /// `frames` of silence at rest.
    fn skip(&mut self, frames: usize) {
        self.hold.skip(frames as u64);
        for s in &mut self.stages {
            s.skip(frames);
        }
        self.delay_pos = (self.delay_pos + frames % self.delay_len) % self.delay_len;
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
            self.fast = self.recovered(held);
        }
        self.slow = self.followed(self.fast);
        let envelope = self.fast.min(self.slow);

        let smoothed = self.stages[0].push(envelope);
        let gain = self.stages[1].push(smoothed).min(1.0);

        self.block_gain = self.block_gain.min(gain);
        let at = self.delay_pos;
        self.delay_pos = if at + 1 == self.delay_len { 0 } else { at + 1 };
        let out = (self.delay[0][at] * gain, self.delay[1][at] * gain);
        self.delay[0][at] = l;
        self.delay[1][at] = r;
        out
    }
}

/// One stage's length at a sample rate: 2 ms, at least the 48 kHz length.
fn stage_len(sr: f32) -> usize {
    ((sr / 48_000.0 * STAGE_48K as f32).round() as usize).clamp(STAGE_48K, STAGE_MAX)
}

/// The detector threshold for a ceiling in dB.
fn ceiling_gain(db: f32) -> f32 {
    math::db_to_gain(db - DETECTOR_MARGIN_DB)
}

/// The final limiter.
#[derive(Debug)]
pub struct Limiter {
    state: Lookahead,
    sample_rate: f32,
    /// The ceiling in use (linear, detector margin applied) and its glide.
    ceiling: f32,
    ceiling_glide: f32,
    /// The ceiling it glides to.
    ceiling_target: f32,
}

impl Default for Limiter {
    fn default() -> Self {
        Self::new()
    }
}

impl Limiter {
    /// Latency in samples at a sample rate.
    pub fn latency(sample_rate: f32) -> usize {
        2 * stage_len(sample_rate) + DETECTOR_SLACK
    }

    /// The ceiling after one step of its glide.
    #[inline]
    fn glide(&self) -> f32 {
        let (ceiling, target) = (self.ceiling, self.ceiling_target);
        if ceiling == target {
            return ceiling;
        }
        let next = ceiling + (target - ceiling) * self.ceiling_glide;
        if math::abs(target - next) < 1.0e-6 {
            target
        } else {
            next
        }
    }

    /// The glide is over: a step leaves the ceiling where it is, at the
    /// target or stalled a step too small for f32 short of it.
    fn glided(&self) -> bool {
        self.glide().to_bits() == self.ceiling.to_bits()
    }

    /// A limiter at default params.
    pub fn new() -> Self {
        Self {
            state: Lookahead::new(48_000.0),
            sample_rate: 48_000.0,
            ceiling: ceiling_gain(PARAMS[CEILING].default),
            ceiling_glide: coefficient(CEILING_SECONDS, 48_000.0),
            ceiling_target: ceiling_gain(PARAMS[CEILING].default),
        }
    }
}

impl Module for Limiter {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn latency_frames(&self) -> usize {
        Self::latency(self.sample_rate)
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        self.state = Lookahead::new(ctx.sample_rate);
        self.ceiling_glide = coefficient(CEILING_SECONDS, ctx.sample_rate);
    }

    fn reset(&mut self, params: &[f32]) {
        self.state = Lookahead::new(self.sample_rate);
        if let Some(&ceiling) = params.get(CEILING) {
            self.ceiling = ceiling_gain(ceiling);
            self.ceiling_target = self.ceiling;
        }
    }

    fn at_rest(&self) -> bool {
        self.glided() && self.state.rests()
    }

    fn skip(&mut self, _: &Transport, frames: usize) {
        self.state.skip(frames);
    }

    fn display_gain(&self) -> f32 {
        self.state.block_gain
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        self.state.block_gain = 1.0;
        let target = ceiling_gain(ctx.params[CEILING]);
        self.ceiling_target = target;
        let inp = ctx.inputs;
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        for i in 0..ctx.frames {
            self.ceiling = self.glide();
            (out_l[i], out_r[i]) = self.state.tick(inp[0][i], inp[1][i], self.ceiling);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The release stalls a step too small for f32 short of unity: that is
    /// rest too, and skipping from there is exact.
    #[test]
    fn a_limiter_that_worked_rests_again() {
        for sr in [24_000.0, 48_000.0, 192_000.0] {
            let mut a = Lookahead::new(sr);
            for i in 0..sr as usize {
                let x = 2.0 * math::sin(0.05 * i as f32);
                a.tick(x, -x, 0.9);
            }
            let quiet = (0..10 * sr as usize).position(|_| {
                // As each block starts.
                a.block_gain = 1.0;
                a.tick(0.0, 0.0, 0.9);
                a.rests()
            });
            assert!(quiet.is_some(), "{sr} Hz: {} and {}", a.fast, a.slow);
            let mut b = a;
            a.skip(1_001);
            for _ in 0..1_001 {
                assert_eq!(b.tick(0.0, 0.0, 0.9), (0.0, 0.0));
            }
            for i in 0..sr as usize {
                let x = 1.5 * math::sin(0.03 * i as f32);
                let (out, awake) = (a.tick(x, x, 0.9), b.tick(x, x, 0.9));
                assert_eq!(out, awake, "{sr} Hz, sample {i} after waking");
            }
        }
    }

    #[test]
    fn sliding_min_matches_the_last_hold_samples_across_ring_wraps() {
        const HOLD: usize = 2 * STAGE_48K + 2 * DETECTOR_SLACK;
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
        20.0 * state.stages[1].mean().log10()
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
                let gain = state.stages[1].mean();
                (lo, hi) = (lo.min(gain), hi.max(gain));
            }
        }
        assert!(20.0 * (hi / lo).log10() < 0.01, "gain ripples {lo}..{hi}");
    }

    #[test]
    fn the_lookahead_is_the_same_time_at_every_rate() {
        assert_eq!(Limiter::latency(48_000.0), 216);
        assert_eq!(Limiter::latency(44_100.0), 216);
        assert_eq!(Limiter::latency(96_000.0), 408);
        assert_eq!(Limiter::latency(192_000.0), 792);
    }
}
