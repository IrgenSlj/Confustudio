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
//!   Echo at zero is a wire. **Dry** at zero leaves only the repeats, for a
//!   send return.
//! - **Spread** pans head 1 left and head 2 right (head 3 stays centred),
//!   so a two-head rhythm alternates sides. Each side has its own playback
//!   filter; the tape is still one mono track, and the loop hears the mean
//!   of the sides, which is the centred mix whatever the spread. The output
//!   keeps the heads' total power as they spread; at zero it is the mono
//!   echo, bit for bit.
//!
//! Time changes glide: the tape speeds up or slows down, and the repeats
//! bend in pitch.

use confu_dsp::{
    bbd::BbdLine,
    filter::OnePole,
    interp, math,
    noise::Rng,
    rest::Stillness,
    saturate::{Adaa, Tanh},
    smooth::{Multiplicative, Smoother},
};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Transport, Unit,
};

use crate::delay;

const TIME: usize = 0;
const HEADS: usize = 1;
const INTENSITY: usize = 2;
const TONE: usize = 3;
const WEAR: usize = 4;
const ECHO: usize = 5;
const MODE: usize = 6;
const SPREAD: usize = 7;
const DRY: usize = 8;

/// Active heads (bit 0 = head 1) for each `heads` position.
pub const HEAD_SETS: [u8; 7] = [0b001, 0b010, 0b100, 0b011, 0b110, 0b101, 0b111];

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

const PARAMS: [ParamDescriptor; 9] = [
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
    ParamDescriptor {
        id: "spread",
        name: "Spread",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 30.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "dry",
        name: "Dry",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 1.0,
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

/// Descriptor for `confu.echo`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.echo",
    name: "Marsattack",
    version: 3,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &PORTS,
    outputs: &PORTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["time", "intensity", "wear", "echo", "heads", "tone", "mode"],
        pages: &[
            Page {
                name: "Tape",
                params: &["mode", "time", "heads", "intensity", "tone", "wear", "echo"],
            },
            Page {
                name: "Output",
                params: &["spread", "dry"],
            },
        ],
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

/// Each head's left and right weights at a Spread, and the output gain that
/// keeps the active heads' total power as they spread.
#[derive(Debug)]
struct SideWeights {
    weights: [[f32; 2]; 3],
    gain: f32,
}

/// Head 1 pans left, head 2 right, head 3 stays centred. The weights of a
/// head sum to 2, so the mean of the sides is the centred mix; at zero
/// spread every weight is exactly 1 and the gain exactly 1.
fn side_weights(spread: f32, on: u8) -> SideWeights {
    let pans = [-spread, spread, 0.0];
    let mut power = 0.0;
    let mut count = 0.0;
    for (head, &p) in pans.iter().enumerate() {
        if on & (1 << head) != 0 {
            power += 1.0 + p * p;
            count += 1.0;
        }
    }
    SideWeights {
        weights: pans.map(|p| [1.0 - p, 1.0 + p]),
        gain: if power > 0.0 {
            math::sqrt(count / power)
        } else {
            1.0
        },
    }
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
    still: Stillness,
    /// Head-1 travel time in samples; glides like a tape changing speed.
    travel: Multiplicative,
    intensity: Smoother,
    tone: Smoother,
    wear: Smoother,
    echo: Smoother,
    spread: Smoother,
    dry: Smoother,
    /// Side weights for `pan_spread`, the last Spread they were built for.
    pan: SideWeights,
    pan_spread: f32,
    record: Adaa<Tanh>,
    /// Left and right playback filters (one per side, for Spread).
    playback: [OnePole; 2],
    loop_hp: OnePole,
    /// Wow and flutter phases (cycles) and the wow's random drift.
    wow: f32,
    flutter: f32,
    drift: f32,
    drift_target: f32,
    rng: Rng,
    bbd: BbdLine<2>,
    buckets: Vec<f32>,
    /// The last wet sample (BBD mode's loop is one sample behind).
    last_wet: f32,
    /// What the filters are tuned for: travel, Tone, Wear and the mode.
    tuned: ([u32; 3], bool),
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
            still: Stillness::default(),
            travel: Multiplicative::default(),
            intensity: smoother(INTENSITY),
            tone: smoother(TONE),
            wear: smoother(WEAR),
            echo: smoother(ECHO),
            spread: smoother(SPREAD),
            dry: smoother(DRY),
            pan: side_weights(0.0, 0),
            pan_spread: 0.0,
            record: Adaa::default(),
            playback: [OnePole::default(); 2],
            loop_hp: OnePole::default(),
            wow: 0.0,
            flutter: 0.0,
            drift: 0.0,
            drift_target: 0.0,
            rng: Rng::new(SEED),
            bbd: BbdLine::default(),
            buckets: Vec::new(),
            last_wet: 0.0,
            tuned: ([u32::MAX; 3], false),
        };
        e.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: 128,
        });
        e.reset(&PARAMS.map(|p| p.default));
        e
    }

    fn travel_samples(&self, params: &[f32], tempo: f64) -> f32 {
        // Head 3 at its deepest wow must stay on the tape.
        let longest = (self.tape.len() as f32 - 8.0) / (3.0 * (1.0 + WOW + FLUTTER));
        delay::frames(params[TIME], tempo, self.sample_rate).clamp(4.0, longest)
    }

    fn tune(&mut self, travel: f32, tone: f32, wear: f32, bbd: bool) {
        let to = ([travel, tone, wear].map(f32::to_bits), bbd);
        if core::mem::replace(&mut self.tuned, to) == to {
            return;
        }
        let seconds = travel / self.sample_rate;
        let corner = if bbd {
            let clock = SPAN as f32 / seconds;
            self.bbd.set_cutoff(bbd_cutoff(clock), self.sample_rate);
            // The tape's speed loss doesn't apply; Tone and Wear still tilt.
            bandwidth(0.06, tone, wear)
        } else {
            bandwidth(seconds, tone, wear)
        };
        for side in &mut self.playback {
            side.set(corner, self.sample_rate);
        }
    }

    /// The tape's unevenness moves on by a sample.
    #[inline]
    fn wander(&mut self) {
        let step = 1.0 / self.sample_rate;
        self.wow = (self.wow + WOW_HZ * step).fract();
        self.flutter = (self.flutter + FLUTTER_HZ * step).fract();
        // The wow wanders: a new random target each cycle, approached slowly.
        if self.wow < WOW_HZ * step {
            self.drift_target = self.rng.next_bipolar();
        }
        self.drift += (self.drift_target - self.drift) * (WOW_HZ * step);
    }

    /// Wow and flutter for the next sample, as a fraction of travel time.
    #[inline]
    fn modulation(&mut self, wear: f32) -> f32 {
        self.wander();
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
        self.spread = Smoother::new(PARAMS[SPREAD].smoothing, PARAMS[SPREAD].default, sr);
        self.dry = Smoother::new(PARAMS[DRY].smoothing, PARAMS[DRY].default, sr);
        self.loop_hp.set(LOOP_HP_HZ, sr);
        // A switch to the bucket line may run it before its first tuning.
        self.bbd.set_cutoff(BBD_TOP_HZ, sr);
        self.tuned = ([u32::MAX; 3], false);
    }

    fn reset(&mut self, params: &[f32]) {
        self.tape.fill(0.0);
        self.still.clear();
        self.buckets.fill(0.0);
        self.bbd.reset();
        self.last_wet = 0.0;
        self.write = 0;
        self.record.reset();
        for side in &mut self.playback {
            side.reset();
        }
        self.loop_hp.reset();
        (self.wow, self.flutter, self.drift, self.drift_target) = (0.0, 0.25, 0.0, 0.0);
        self.rng = Rng::new(SEED);
        // Any time will do: the first block finds the tape empty.
        let travel = self.travel_samples(params, 120.0);
        self.travel.reset(travel);
        self.intensity.reset(params[INTENSITY]);
        self.tone.reset(params[TONE]);
        self.wear.reset(params[WEAR]);
        self.echo.reset(params[ECHO]);
        self.spread.reset(params[SPREAD]);
        self.dry.reset(params[DRY]);
        self.tune(travel, params[TONE], params[WEAR], params[MODE] >= 0.5);
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        if self.tape.is_empty() {
            return;
        }
        let p = ctx.params;
        let target = self.travel_samples(p, ctx.transport.tempo);
        let empty = self.still.fills(self.tape.len());
        delay::follow(&mut self.travel, target, empty);
        self.intensity.set_target(p[INTENSITY]);
        self.tone.set_target(p[TONE]);
        self.wear.set_target(p[WEAR]);
        self.echo.set_target(p[ECHO]);
        self.spread.set_target(p[SPREAD]);
        self.dry.set_target(p[DRY]);
        let on = heads(p[HEADS]);
        // The weights follow Spread; refresh them for the heads now on.
        self.pan = side_weights(self.pan_spread, on);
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
            let dry = self.dry.tick();
            let spread = self.spread.tick();
            if spread != self.pan_spread {
                self.pan_spread = spread;
                self.pan = side_weights(spread, on);
            }
            let (side, pan_gain) = (self.pan.weights, self.pan.gain);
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
                let mut weights = [[1.0; 2]; 3];
                for (w, &tap) in weights.iter_mut().zip(&taps[..active]) {
                    *w = side[tap / SPAN - 1];
                }
                let [line_l, line_r] = self.bbd.tick_weighted(
                    &mut self.buckets,
                    written,
                    period,
                    &taps[..active],
                    &weights,
                    norm,
                );
                let left = self.playback[0].lowpass(line_l);
                let sides = if spread == 0.0 {
                    self.playback[1] = self.playback[0];
                    [left, left]
                } else {
                    [left, self.playback[1].lowpass(line_r)]
                };
                self.last_wet = 0.5 * (sides[0] + sides[1]);
                sides
            } else {
                let (mut sum_l, mut sum_r) = (0.0, 0.0);
                for (head, [wl, wr]) in side.into_iter().enumerate() {
                    if on & (1 << head) != 0 {
                        let delay = travel * (head + 1) as f32 * stretch;
                        let y = interp::read_delay(&self.tape, self.write, delay);
                        sum_l += wl * y;
                        sum_r += wr * y;
                    }
                }
                let left = self.playback[0].lowpass(sum_l * norm);
                let sides = if spread == 0.0 {
                    // Centred: one filter, the other follows its state.
                    self.playback[1] = self.playback[0];
                    [left, left]
                } else {
                    [left, self.playback[1].lowpass(sum_r * norm)]
                };
                // The loop hears the centred mix: the sides' weights sum to 2.
                let wet = 0.5 * (sides[0] + sides[1]);
                let back = intensity * self.loop_hp.highpass(wet);
                let written = TAPE_LEVEL * self.record.tick((0.5 * (l + r) + back) / TAPE_LEVEL);
                // Below the denormal range the tape is silent.
                self.tape[self.write] = if math::abs(written) < 1.0e-20 {
                    0.0
                } else {
                    written
                };
                self.write = (self.write + 1) % len;
                sides
            };
            out_l[i] = dry * l + echo * pan_gain * wet[0];
            out_r[i] = dry * r + echo * pan_gain * wet[1];
        }
        if bbd {
            // The bucket line keeps its own sound: never called empty.
            self.still = Stillness::default();
        } else {
            self.still.hear(&self.tape, self.write, ctx.frames);
        }
    }

    /// The bucket line's clock runs on with the wobble, sample by sample:
    /// that mode stays awake.
    fn at_rest(&self) -> bool {
        let smoothers = [
            &self.intensity,
            &self.tone,
            &self.wear,
            &self.echo,
            &self.spread,
            &self.dry,
        ];
        let aims = [self.travel.value(), self.tone.value(), self.wear.value()];
        self.tuned == (aims.map(f32::to_bits), false)
            && self.still.fills(self.tape.len())
            && self.record.rests_at(0.0)
            && self.playback.iter().all(OnePole::is_silent)
            && self.loop_hp.is_silent()
            && self.travel.settled()
            && smoothers.iter().all(|s| s.settled())
    }

    fn skip(&mut self, _: &Transport, frames: usize) {
        self.write = (self.write + frames) % self.tape.len().max(1);
        for _ in 0..frames {
            self.wander();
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
        run_stereo(params, input, block).0
    }

    /// Both outputs; params past those given take their defaults.
    fn run_stereo(given: &[f32], input: &[f32], block: usize) -> (Vec<f32>, Vec<f32>) {
        let mut params = PARAMS.map(|p| p.default);
        params[..given.len()].copy_from_slice(given);
        let params = &params[..];
        let mut e = Echo::new();
        e.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: block,
        });
        e.reset(params);
        let mut out = vec![0.0; input.len()];
        let mut right = vec![0.0; input.len()];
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
                    &mut right[start..start + chunk.len()],
                ],
            });
        }
        (out, right)
    }

    /// The filters are tuned every [`CHUNK`] frames; a switch to the bucket
    /// line between two of those must not run it untuned.
    #[test]
    fn switching_to_the_bucket_line_off_the_tuning_grid_stays_finite() {
        const BLOCK: usize = 128;
        let mut params = PARAMS.map(|p| p.default);
        let mut e = Echo::new();
        e.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: BLOCK,
        });
        e.reset(&params);
        let input = [0.25; BLOCK];
        let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
        for block in 0..8 {
            params[MODE] = if block < 4 { 0.0 } else { 1.0 };
            let transport = confu_sdk::Transport {
                frame: (block * BLOCK + 5) as u64,
                ..confu_sdk::Transport::default()
            };
            e.process(&mut ProcessContext {
                frames: BLOCK,
                params: &params,
                events: &[],
                events_out: &mut confu_sdk::EventQueue::new(),
                transport: &transport,
                connected_inputs: 0b11,
                inputs: &[&input, &input],
                outputs: &mut [&mut left, &mut right],
            });
            assert!(
                left.iter().chain(&right).all(|y| y.is_finite()),
                "block {block}"
            );
        }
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
    fn spread_pans_head_one_left_and_head_two_right_at_equal_power() {
        // Heads 1+2, no feedback, no wear, full spread, wet only.
        for mode in [0.0, 1.0] {
            let params = [1.0, 3.0, 0.0, 0.5, 0.0, 1.0, mode, 1.0, 0.0];
            let (l, r) = run_stereo(&params, &impulse(30_000), 128);
            let (first_l, first_r) = (peak(&l, 11_500..12_500), peak(&r, 11_500..12_500));
            let (second_l, second_r) = (peak(&l, 23_500..24_500), peak(&r, 23_500..24_500));
            assert!(
                first_r.1 < 1.0e-3 && second_l.1 < 1.0e-3,
                "mode {mode}: leak"
            );
            // Each side carries its head at the level one centred head has.
            let mono = run(&[1.0, 0.0, 0.0, 0.5, 0.0, 1.0, mode], &impulse(30_000), 128);
            let centred = peak(&mono, 11_500..12_500).1;
            for level in [first_l.1, second_r.1] {
                assert!(
                    (level / centred - 1.0).abs() < 0.02,
                    "mode {mode}: {level} vs {centred}"
                );
            }
        }
    }

    #[test]
    fn spread_keeps_the_loop_centred() {
        // With feedback the repeats decay alike at any spread: the loop
        // hears the mean of the sides.
        let feed = |spread: f32| {
            let params = [0.0, 3.0, 0.6, 0.5, 0.0, 1.0, 0.0, spread, 0.0];
            let (l, r) = run_stereo(&params, &impulse(60_000), 128);
            l.iter()
                .zip(&r)
                .map(|(a, b)| 0.5 * (a + b))
                .collect::<Vec<_>>()
        };
        let (narrow, wide) = (feed(0.0), feed(1.0));
        let energy = |x: &[f32]| x[30_000..].iter().map(|v| v * v).sum::<f32>();
        // The centred sum of a spread echo is quieter (its sides differ),
        // but the tail's decay must match: compare late against early.
        let ratio = |x: &[f32]| energy(x) / x[..30_000].iter().map(|v| v * v).sum::<f32>();
        assert!((ratio(&narrow) / ratio(&wide) - 1.0).abs() < 0.05);
    }

    #[test]
    fn dry_at_zero_leaves_only_the_repeats() {
        let params = [1.0, 0.0, 0.0, 0.5, 0.0, 1.0, 0.0, 0.0, 0.0];
        let out = run(&params, &impulse(13_000), 128);
        assert!(out[..11_000].iter().all(|&y| y.abs() < 1.0e-6));
        assert!(peak(&out, 11_500..12_500).1 > 0.05);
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
