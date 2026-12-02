//! `confu.echo`: Marsattack, a tape echo.
//!
//! One loop of tape passes a record head and three playback heads spaced 1×,
//! 2× and 3× the Time apart (Time is tempo-synced). The principles:
//!
//! - **Heads:** any combination of the three plays and feeds back, so the
//!   repeats fall into rhythms rather than a single echo.
//! - **Saturation on the record head:** input and feedback are written
//!   through a soft `tanh` (antiderivative anti-aliased). Small signals pass
//!   clean; Intensity above 100% builds into self-oscillation that the tape
//!   holds at a steady level instead of running away.
//! - **Bandwidth follows speed:** a longer Time means slower tape, and the
//!   heads lose more top (the gap loss), so long echoes are darker. Tone
//!   tilts that corner; a 90 Hz high-pass in the loop keeps repeats from
//!   piling up low end.
//! - **Wear:** wow (slow, partly random) and flutter (fast) modulate the
//!   tape's travel time, the deviation growing with the length of tape
//!   between heads, as on a real loop; worn tape is also darker. All seeded:
//!   renders repeat exactly.
//! - **Echo** adds the repeats to the dry signal, which passes untouched, so
//!   Echo at zero is a wire.
//!
//! Time changes glide: the tape speeds up or slows down, and the repeats
//! bend in pitch.

use confu_dsp::{
    bbd::Bbd,
    filter::OnePole,
    interp, math,
    noise::Rng,
    saturate::{Adaa, Tanh},
    smooth::{self, Smoother},
};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

use crate::delay::DIVISIONS;

const TIME: usize = 0;
const HEADS: usize = 1;
const INTENSITY: usize = 2;
const TONE: usize = 3;
const WEAR: usize = 4;
const ECHO: usize = 5;
const MODE: usize = 6;

/// Active heads (bit 0 = head 1) for each `heads` position.
const HEAD_SETS: [u8; 7] = [0b001, 0b010, 0b100, 0b011, 0b110, 0b101, 0b111];

/// Longest tape travel from the record head to head 3, in seconds.
pub const MAX_SECONDS: f32 = 4.0;
/// Saturation level of the tape, full-scale.
const TAPE_LEVEL: f32 = 1.0;
/// Loop high-pass.
const LOOP_HP_HZ: f32 = 90.0;
/// Most wow and flutter, as fractions of the travel time at Wear 1: about
/// 15 and 5 cents of pitch deviation on a half-second echo.
const WOW: f32 = 0.0048;
const FLUTTER: f32 = 0.000_14;
const WOW_HZ: f32 = 0.6;
const FLUTTER_HZ: f32 = 7.1;
/// Time glide: how fast the tape changes speed.
const GLIDE_MS: f32 = 150.0;
/// BBD mode: buckets between taps (head 1 is one span, head 3 three), and
/// the top of the line's filters.
const SPAN: usize = 4_096;
const BBD_TOP_HZ: f32 = 9_000.0;
/// The wow's random drift.
const SEED: u32 = 0x7A9E;
/// Coefficients follow the knobs every this many frames.
const CHUNK: u64 = 16;

const PARAMS: [ParamDescriptor; 7] = [
    ParamDescriptor {
        id: "time",
        name: "Time",
        unit: Unit::None,
        min: 0.0,
        max: 5.0,
        default: 1.0,
        curve: Curve::Stepped(6),
        smoothing: Smoothing::None,
        labels: &["1/16", "1/8", "3/16", "1/4", "3/8", "1/2"],
    },
    ParamDescriptor {
        id: "heads",
        name: "Heads",
        unit: Unit::None,
        min: 0.0,
        max: 6.0,
        default: 5.0,
        curve: Curve::Stepped(7),
        smoothing: Smoothing::None,
        labels: &["1", "2", "3", "1+2", "2+3", "1+3", "1+2+3"],
    },
    ParamDescriptor {
        id: "intensity",
        name: "Intensity",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.2,
        default: 0.45,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 30.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "tone",
        name: "Tone",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.5,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 30.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "wear",
        name: "Wear",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.3,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 50.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "echo",
        name: "Echo",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.5,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "mode",
        name: "Mode",
        unit: Unit::None,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Stepped(2),
        smoothing: Smoothing::None,
        labels: &["Tape", "BBD"],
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

/// Descriptor for `confu.echo`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.echo",
    name: "Marsattack",
    version: 2,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &PORTS,
    outputs: &PORTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["time", "intensity", "wear", "echo", "heads", "tone", "mode"],
        pages: &[Page {
            name: "Tape",
            params: &["mode", "time", "heads", "intensity", "tone", "wear", "echo"],
        }],
    },
};

/// The playback low-pass corner for a head-1 time in seconds, Tone and
/// Wear: about 10 kHz at 1/8 note at 120 BPM, 5 kHz at 1/2 note, an octave
/// and a half either way with Tone, down to half with full Wear.
pub fn bandwidth(seconds: f32, tone: f32, wear: f32) -> f32 {
    let speed = math::sqrt(0.25 / seconds.max(0.01));
    let tilt = math::exp2((tone - 0.5) * 3.0);
    (7_000.0 * speed * tilt * (1.0 - 0.5 * wear)).clamp(800.0, 16_000.0)
}

/// BBD mode's output corner: the line's filters are fixed parts in a real
/// unit, sized for its shortest delays; here they follow the clock partway
/// down (0.6 of it, so a slow clock still aliases a little, the grit of a
/// long BBD echo) and Tone and Wear tilt the post filter as on tape.
fn bbd_cutoff(clock_hz: f32) -> f32 {
    (0.6 * clock_hz).clamp(1_000.0, BBD_TOP_HZ)
}

/// The heads on for a `heads` param value.
pub fn heads(param: f32) -> u8 {
    HEAD_SETS[(libm::roundf(param).max(0.0) as usize).min(HEAD_SETS.len() - 1)]
}

/// The echo.
#[derive(Debug)]
pub struct Echo {
    sample_rate: f32,
    tape: Vec<f32>,
    write: usize,
    /// Head-1 travel time in samples; glides like a tape changing speed.
    travel: smooth::OnePole,
    intensity: Smoother,
    tone: Smoother,
    wear: Smoother,
    echo: Smoother,
    record: Adaa<Tanh>,
    playback: OnePole,
    loop_hp: OnePole,
    /// Wow and flutter phases (cycles) and the wow's random drift.
    wow: f32,
    flutter: f32,
    drift: f32,
    drift_target: f32,
    rng: Rng,
    bbd: Bbd,
    buckets: Vec<f32>,
    /// The last wet sample (BBD mode's loop is one sample behind).
    last_wet: f32,
}

impl Default for Echo {
    fn default() -> Self {
        Self::new()
    }
}

impl Echo {
    /// An echo at default params; `prepare` sizes the tape for the real rate.
    pub fn new() -> Self {
        let smoother = |i: usize| Smoother::new(PARAMS[i].smoothing, PARAMS[i].default, 48_000.0);
        let mut e = Self {
            sample_rate: 48_000.0,
            tape: Vec::new(),
            write: 0,
            travel: smooth::OnePole::default(),
            intensity: smoother(INTENSITY),
            tone: smoother(TONE),
            wear: smoother(WEAR),
            echo: smoother(ECHO),
            record: Adaa::default(),
            playback: OnePole::default(),
            loop_hp: OnePole::default(),
            wow: 0.0,
            flutter: 0.0,
            drift: 0.0,
            drift_target: 0.0,
            rng: Rng::new(SEED),
            bbd: Bbd::default(),
            buckets: Vec::new(),
            last_wet: 0.0,
        };
        e.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: 128,
        });
        e.reset(&PARAMS.map(|p| p.default));
        e
    }

    fn travel_samples(&self, params: &[f32], tempo: f64) -> f32 {
        let index = (libm::roundf(params[TIME]).max(0.0) as usize).min(DIVISIONS.len() - 1);
        let seconds = (DIVISIONS[index] * 60.0 / tempo) as f32;
        // Head 3 at its deepest wow must stay on the tape.
        let longest = (self.tape.len() as f32 - 8.0) / (3.0 * (1.0 + WOW + FLUTTER));
        (seconds * self.sample_rate).clamp(4.0, longest)
    }

    fn tune(&mut self, travel: f32, tone: f32, wear: f32, bbd: bool) {
        let seconds = travel / self.sample_rate;
        let corner = if bbd {
            let clock = SPAN as f32 / seconds;
            self.bbd.set_cutoff(bbd_cutoff(clock), self.sample_rate);
            // The tape's speed loss doesn't apply; Tone and Wear still tilt.
            bandwidth(0.06, tone, wear)
        } else {
            bandwidth(seconds, tone, wear)
        };
        self.playback.set(corner, self.sample_rate);
    }

    /// Wow and flutter for the next sample, as a fraction of travel time.
    fn modulation(&mut self, wear: f32) -> f32 {
        let step = 1.0 / self.sample_rate;
        self.wow = (self.wow + WOW_HZ * step).fract();
        self.flutter = (self.flutter + FLUTTER_HZ * step).fract();
        // The wow wanders: a new random target each cycle, approached slowly.
        if self.wow < WOW_HZ * step {
            self.drift_target = self.rng.next_bipolar();
        }
        self.drift += (self.drift_target - self.drift) * (WOW_HZ * step);
        let wow = 0.7 * math::sin(math::TAU * self.wow) + 0.3 * self.drift;
        let flutter = math::sin(math::TAU * self.flutter);
        wear * (WOW * wow + FLUTTER * flutter)
    }
}

impl Module for Echo {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        let sr = ctx.sample_rate;
        self.sample_rate = sr;
        self.tape = vec![0.0; (MAX_SECONDS * sr) as usize + 16];
        self.buckets = vec![0.0; 3 * SPAN + 1];
        self.travel.set_time(GLIDE_MS, sr);
        self.intensity = Smoother::new(PARAMS[INTENSITY].smoothing, PARAMS[INTENSITY].default, sr);
        self.tone = Smoother::new(PARAMS[TONE].smoothing, PARAMS[TONE].default, sr);
        self.wear = Smoother::new(PARAMS[WEAR].smoothing, PARAMS[WEAR].default, sr);
        self.echo = Smoother::new(PARAMS[ECHO].smoothing, PARAMS[ECHO].default, sr);
        self.loop_hp.set(LOOP_HP_HZ, sr);
    }

    fn reset(&mut self, params: &[f32]) {
        self.tape.fill(0.0);
        self.buckets.fill(0.0);
        self.bbd.reset();
        self.last_wet = 0.0;
        self.write = 0;
        self.record.reset();
        self.playback.reset();
        self.loop_hp.reset();
        (self.wow, self.flutter, self.drift, self.drift_target) = (0.0, 0.25, 0.0, 0.0);
        self.rng = Rng::new(SEED);
        // No transport yet: start at 120 BPM; the first block glides to tempo.
        let travel = self.travel_samples(params, 120.0);
        self.travel.reset(travel);
        self.intensity.reset(params[INTENSITY]);
        self.tone.reset(params[TONE]);
        self.wear.reset(params[WEAR]);
        self.echo.reset(params[ECHO]);
        self.tune(travel, params[TONE], params[WEAR], params[MODE] >= 0.5);
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        if self.tape.is_empty() {
            return;
        }
        let p = ctx.params;
        let target = self.travel_samples(p, ctx.transport.tempo);
        self.travel.set_target(target);
        self.intensity.set_target(p[INTENSITY]);
        self.tone.set_target(p[TONE]);
        self.wear.set_target(p[WEAR]);
        self.echo.set_target(p[ECHO]);
        let on = heads(p[HEADS]);
        let bbd = p[MODE] >= 0.5;
        let mut taps = [0usize; 3];
        let mut active = 0;
        for head in 0..3 {
            if on & (1 << head) != 0 {
                taps[active] = (head + 1) * SPAN;
                active += 1;
            }
        }
        // Summed heads are scaled so three at once play about as loud as one.
        let norm = 1.0 / math::sqrt(on.count_ones() as f32);
        let inp = ctx.inputs;
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        let len = self.tape.len();
        for i in 0..ctx.frames {
            let travel = self.travel.tick();
            let (intensity, tone, wear) =
                (self.intensity.tick(), self.tone.tick(), self.wear.tick());
            let echo = self.echo.tick();
            if (ctx.transport.frame + i as u64).is_multiple_of(CHUNK) {
                self.tune(travel, tone, wear, bbd);
            }
            let stretch = 1.0 + self.modulation(wear);
            let (l, r) = (inp[0][i], inp[1][i]);
            let wet = if bbd {
                // The clock wobbles with Wear; the line ticks every
                // `travel / SPAN` samples, so head 1 sits one Time behind.
                let back = intensity * self.loop_hp.highpass(self.last_wet);
                let written = TAPE_LEVEL * self.record.tick((0.5 * (l + r) + back) / TAPE_LEVEL);
                let period = f64::from(travel * stretch) / SPAN as f64;
                let line = self
                    .bbd
                    .tick(&mut self.buckets, written, period, &taps[..active], norm);
                self.last_wet = self.playback.lowpass(line);
                self.last_wet
            } else {
                let mut sum = 0.0;
                for head in 0..3 {
                    if on & (1 << head) != 0 {
                        let delay = travel * (head + 1) as f32 * stretch;
                        sum += interp::read_delay(&self.tape, self.write, delay);
                    }
                }
                let wet = self.playback.lowpass(sum * norm);
                let back = intensity * self.loop_hp.highpass(wet);
                let written = TAPE_LEVEL * self.record.tick((0.5 * (l + r) + back) / TAPE_LEVEL);
                // Below the denormal range the tape is silent.
                self.tape[self.write] = if math::abs(written) < 1.0e-20 {
                    0.0
                } else {
                    written
                };
                self.write = (self.write + 1) % len;
                wet
            };
            out_l[i] = l + echo * wet;
            out_r[i] = r + echo * wet;
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    use super::*;

    const SR: f32 = 48_000.0;

    /// Renders at 120 BPM in blocks of `block` frames.
    fn run(params: &[f32], input: &[f32], block: usize) -> Vec<f32> {
        let mut e = Echo::new();
        e.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: block,
        });
        e.reset(params);
        let mut out = vec![0.0; input.len()];
        let mut right = vec![0.0; block];
        let mut queue = confu_sdk::EventQueue::new();
        for (start, chunk) in (0..input.len()).step_by(block).zip(input.chunks(block)) {
            let transport = confu_sdk::Transport {
                frame: start as u64,
                ..confu_sdk::Transport::default()
            };
            e.process(&mut ProcessContext {
                frames: chunk.len(),
                params,
                events: &[],
                events_out: &mut queue,
                transport: &transport,
                connected_inputs: 0b11,
                inputs: &[chunk, chunk],
                outputs: &mut [
                    &mut out[start..start + chunk.len()],
                    &mut right[..chunk.len()],
                ],
            });
        }
        out
    }

    fn impulse(n: usize) -> Vec<f32> {
        let mut x = vec![0.0; n];
        x[0] = 0.5;
        x
    }

    /// Where the wet signal peaks in `window`, and the peak.
    fn peak(out: &[f32], window: core::ops::Range<usize>) -> (usize, f32) {
        let start = window.start;
        out[window]
            .iter()
            .enumerate()
            .fold((0, 0.0f32), |best, (i, &y)| {
                if y.abs() > best.1 {
                    (start + i, y.abs())
                } else {
                    best
                }
            })
    }

    #[test]
    fn heads_repeat_at_one_two_and_three_times_the_time() {
        // 1/8 at 120 BPM: 0.25 s = 12 000 samples. No wear, no feedback.
        let params = [1.0, 6.0, 0.0, 0.5, 0.0, 1.0, 0.0];
        let out = run(&params, &impulse(48_000), 128);
        for head in 1..=3 {
            let at = 12_000 * head;
            let (where_, level) = peak(&out, at - 500..at + 500);
            assert!(where_.abs_diff(at) <= 3, "head {head} at {where_}");
            assert!(level > 0.05, "head {head}: {level}");
        }
        // Head 1 alone: nothing at 2×.
        let one = run(&[1.0, 0.0, 0.0, 0.5, 0.0, 1.0, 0.0], &impulse(48_000), 128);
        assert!(peak(&one, 23_000..25_000).1 < 1.0e-3);
    }

    #[test]
    fn echo_at_zero_is_a_wire_and_silence_stays_silent() {
        let x: Vec<f32> = (0..9_600)
            .map(|i| math::sin(i as f32 * 0.05) * 0.5)
            .collect();
        assert_eq!(run(&[2.0, 6.0, 0.8, 0.5, 1.0, 0.0, 0.0], &x, 128), x);
        let quiet = run(&PARAMS.map(|p| p.default), &vec![0.0; 9_600], 128);
        assert!(quiet.iter().all(|&y| y == 0.0));
    }

    #[test]
    fn self_oscillation_is_held_by_the_tape() {
        // Intensity 120%, all heads: the repeats build, then saturate.
        let params = [0.0, 6.0, 1.2, 0.5, 0.3, 1.0, 0.0];
        let out = run(&params, &impulse(240_000), 128);
        assert!(out.iter().all(|y| y.is_finite() && y.abs() < 3.0));
        assert!(peak(&out, 200_000..240_000).1 > 0.1, "it does oscillate");
    }

    #[test]
    fn the_bbd_taps_the_line_at_one_two_and_three_times_the_time() {
        let params = [1.0, 6.0, 0.0, 0.5, 0.0, 1.0, 1.0];
        let out = run(&params, &impulse(48_000), 128);
        for head in 1..=3 {
            let at = 12_000 * head;
            let (where_, level) = peak(&out, at - 500..at + 500);
            // Plus the line filters' group delay, a few samples.
            assert!((at..at + 12).contains(&where_), "head {head} at {where_}");
            assert!(level > 0.03, "head {head}: {level}");
        }
        let quiet = run(&params, &vec![0.0; 9_600], 128);
        assert!(quiet.iter().all(|&y| y == 0.0));
    }

    #[test]
    fn the_bbd_holds_its_oscillation_and_ignores_block_size() {
        let params = [5.0, 6.0, 1.2, 0.5, 1.0, 1.0, 1.0];
        let out = run(&params, &impulse(200_000), 128);
        assert!(out.iter().all(|y| y.is_finite() && y.abs() < 3.0));
        let x: Vec<f32> = (0..30_000)
            .map(|i| {
                if i % 4_000 < 200 {
                    math::sin(i as f32 * 0.3)
                } else {
                    0.0
                }
            })
            .collect();
        let params = [2.0, 6.0, 0.7, 0.4, 1.0, 0.8, 1.0];
        assert_eq!(run(&params, &x, 128), run(&params, &x, 37));
    }

    #[test]
    fn longer_time_is_darker() {
        assert!(bandwidth(0.125, 0.5, 0.0) > 9_000.0);
        assert!(bandwidth(1.0, 0.5, 0.0) < 4_000.0);
        assert!(bandwidth(0.25, 0.5, 1.0) < bandwidth(0.25, 0.5, 0.0));
        assert!(bandwidth(0.25, 1.0, 0.0) > bandwidth(0.25, 0.0, 0.0));
    }

    #[test]
    fn block_size_does_not_change_the_sound() {
        let params = [2.0, 6.0, 0.7, 0.4, 1.0, 0.8, 0.0];
        let x: Vec<f32> = (0..30_000)
            .map(|i| {
                if i % 4_000 < 200 {
                    math::sin(i as f32 * 0.3)
                } else {
                    0.0
                }
            })
            .collect();
        assert_eq!(run(&params, &x, 128), run(&params, &x, 37));
    }
}
