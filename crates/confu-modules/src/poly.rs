//! `confu.poly`: an eight-voice polysynth, one digital-clock oscillator per
//! voice, an OTA four-pole low-pass, and a stereo bucket-brigade chorus.
//!
//! ```text
//!            ┌──────────── per voice (6, round-robin) ────────────┐
//! note ─►    │ saw ┐                                               │
//!            │ pulse (PW: manual | LFO | env) ┼─► OTA LP 24 dB ─► ×amp ─┐
//!            │ sub (square, −1 oct) ┤   cutoff·2^(±env, LFO, keys, vel, bend)
//!            │ noise (shared) ┘                                     │
//!            └──────────────────────────────────────────────────────┘
//! Σ voices ─► high-pass (boost | flat | 240 Hz | 720 Hz) ─► ×level ─► DC blocker
//!          ─► chorus (off | I | II | I+II) ─► l, r
//! ```
//!
//! - **Oscillator.** Saw and pulse switch on independently; the sub is a
//!   square one octave down, all three phase-locked as one counter divides
//!   them. A voice's start phase is seeded per note, as a free-running
//!   oscillator's would be, so an octave in a chord never cancels the
//!   lower note's second harmonic. Range 16′, 8′, 4′.
//! - **Filter.** [`OtaLadder`], each voice a hair apart (a fixed spread of
//!   ±2% in cutoff, as matched parts never quite are). One ADSR drives the
//!   filter (either polarity) and, in Env mode, the amplifier; Gate mode
//!   gives the amplifier an organ-like on/off.
//! - **LFO.** One triangle, free or synced to the transport's anchored
//!   clock, faded in over Delay after the first key from silence. It moves
//!   pitch, pulse width and cutoff.
//! - **Voices.** Poly (round-robin, so release tails ring under the next
//!   chord), Unison (six on one note, detuned symmetrically), Mono
//!   (one voice, last-note priority, legato). Portamento glides every note.
//! - **Arpeggio.** Up, down, up-down or random over 1–4 octaves of the keys
//!   held, at a note division of the transport's anchored clock while
//!   playing (identical at any block size) and of its tempo while stopped.
//!   Hold latches the last chord through rests. A chord step plays as a
//!   figure.
//! - **Velocity** takes up to two octaves of cutoff and the whole level
//!   from soft notes; both off by default.

use crate::bends::{self, Bends};
use confu_dsp::{
    chorus::{Chorus, Mode as ChorusMode},
    env::Adsr,
    filter::{OtaFour, OtaLadder, Svf, SvfMode},
    math,
    noise::{Rng, WhiteNoise},
    osc::{self, Oscillator, Waveform},
    oversample::{self, Halfband, LATENCY_2X},
    saturate::DcBlocker,
    smooth::Smoother,
    voice::{Fade, Start, Voices},
};
use confu_sdk::{
    Block, Curve, Event, EventKind, Family, Module, ModuleDescriptor, ModuleKind, Notch, PPQ, Page,
    ParamDescriptor, PortDescriptor, PortKind, PrepareContext, ProcessContext, Segment, Smoothing,
    Transport, Unit, segments,
};

/// Voices.
pub const VOICES: usize = 8;
// The voices' filters run four at a time.
const _: () = assert!(VOICES.is_multiple_of(4));
/// Voices a note takes in Unison.
const UNISON: usize = 6;
/// Samples between pitch and filter updates.
pub const CONTROL_RATE: u32 = 8;

const LFO_RATE: usize = 0;
const LFO_DELAY: usize = 1;
const LFO_SYNC: usize = 2;
const RANGE: usize = 3;
const OSC_LFO: usize = 4;
const PW: usize = 5;
const PWM_SOURCE: usize = 6;
const PULSE: usize = 7;
const SAW: usize = 8;
const SUB: usize = 9;
const NOISE: usize = 10;
const HPF: usize = 11;
const CUTOFF: usize = 12;
const RESONANCE: usize = 13;
const ENV_POLARITY: usize = 14;
const ENV_AMOUNT: usize = 15;
const FILTER_LFO: usize = 16;
const KEY_TRACK: usize = 17;
const VEL_CUTOFF: usize = 18;
const AMP_MODE: usize = 19;
const AMP_LEVEL: usize = 20;
const VEL_AMP: usize = 21;
const ATTACK: usize = 22;
const DECAY: usize = 23;
const SUSTAIN: usize = 24;
const RELEASE: usize = 25;
const VOICE_MODE: usize = 26;
const DETUNE: usize = 27;
const GLIDE: usize = 28;
const ARP: usize = 29;
const ARP_RANGE: usize = 30;
const ARP_RATE: usize = 31;
const ARP_HOLD: usize = 32;
const CHORUS: usize = 33;
const BEND: usize = 34;
const BEND_RANGE: usize = 35;
const BEND_FILTER: usize = 36;
const LEVEL: usize = 37;

/// Octaves the envelope sweeps the cutoff at full amount.
pub const ENV_SPAN: f32 = 6.0;
/// Octaves of cutoff the LFO moves at full Filter LFO.
const FILTER_LFO_OCTAVES: f32 = 2.0;
/// Octaves of pitch the LFO moves at full Osc LFO (the param is cubic).
const OSC_LFO_OCTAVES: f32 = 0.5;
/// Octaves of cutoff full Velocity → Cutoff takes from a soft note.
const VEL_CUTOFF_OCTAVES: f32 = 2.0;
/// Octaves of cutoff full Bend → Filter moves.
const BEND_FILTER_OCTAVES: f32 = 2.0;
/// Narrowest pulse at full width (the manual width runs 50% → 5%).
const PW_SPAN: f32 = 0.45;
/// Footage multipliers: 16′, 8′, 4′.
const RANGES: [f32; 3] = [0.5, 1.0, 2.0];
/// Each voice's cutoff, as matched parts never quite match.
const SPREAD: [f32; VOICES] = [1.0, 1.013, 0.988, 1.02, 0.993, 1.007, 0.984, 1.016];
/// Unison detune at full Detune, cents either side.
const DETUNE_CENTS: f32 = 25.0;
const UNISON_SPREAD: [f32; UNISON] = [-1.0, -0.6, -0.2, 0.2, 0.6, 1.0];
/// Unison sums six uncorrelated voices; this keeps it near one voice's
/// level plus a few dB of size.
const UNISON_GAIN: f32 = 0.57;
/// Source mix into the filter.
const MIX: f32 = 0.5;
/// High-pass corners for positions 2 and 3, and the boost of position 0.
const HPF_HZ: [f32; 2] = [240.0, 720.0];
const BOOST_HZ: f32 = 100.0;
const BOOST: f32 = 0.5;
/// LFO divisions when synced, in quarter notes per cycle (0 is Free).
const LFO_BEATS: [f64; 8] = [0.0, 4.0, 2.0, 1.0, 0.5, 0.25, 2.0 / 3.0, 1.0 / 3.0];
/// Arpeggio rates in quarter notes per step.
const ARP_BEATS: [f64; 6] = [1.0, 0.5, 1.0 / 3.0, 0.25, 1.0 / 6.0, 0.125];
/// Arpeggio gate, as a fraction of the step.
const ARP_GATE: f64 = 0.5;
/// Bend Range choices in semitones.
const BEND_RANGES: [f32; 7] = [1.0, 2.0, 3.0, 4.0, 5.0, 7.0, 12.0];
/// Keys the arpeggio and the mono modes remember.
const KEYS: usize = 16;
/// How long the chorus keeps running after the last voice ends, in ms.
const TAIL_MS: f32 = 20.0;
/// Output gain, matched to `confu.synth` by rendered peak.
const OUTPUT: f32 = 0.8;

const OFF_ON: [&str; 2] = ["Off", "On"];

const fn param(
    id: &'static str,
    name: &'static str,
    unit: Unit,
    range: (f32, f32, f32),
    curve: Curve,
    smoothing: Smoothing,
) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit,
        min: range.0,
        max: range.1,
        default: range.2,
        curve,
        smoothing,
        labels: &[],
    }
}

const fn stepped(
    id: &'static str,
    name: &'static str,
    labels: &'static [&'static str],
    default: f32,
) -> ParamDescriptor {
    ParamDescriptor {
        labels,
        ..param(
            id,
            name,
            Unit::None,
            (0.0, (labels.len() - 1) as f32, default),
            Curve::Stepped(labels.len() as u16),
            Smoothing::None,
        )
    }
}

const fn amount(id: &'static str, name: &'static str, default: f32) -> ParamDescriptor {
    param(
        id,
        name,
        Unit::Percent,
        (0.0, 1.0, default),
        Curve::Linear,
        Smoothing::Linear { ms: 10.0 },
    )
}

const fn time(id: &'static str, name: &'static str, max: f32, default: f32) -> ParamDescriptor {
    param(
        id,
        name,
        Unit::Ms,
        (0.5, max, default),
        Curve::Exponential,
        Smoothing::None,
    )
}

const PARAMS: [ParamDescriptor; 38] = [
    param(
        "lfo_rate",
        "LFO Rate",
        Unit::Hz,
        (0.1, 30.0, 3.0),
        Curve::Exponential,
        Smoothing::None,
    ),
    param(
        "lfo_delay",
        "LFO Delay",
        Unit::Ms,
        (0.0, 3_000.0, 0.0),
        Curve::Cubic,
        Smoothing::None,
    ),
    stepped(
        "lfo_sync",
        "LFO Sync",
        &["Free", "1 bar", "1/2", "1/4", "1/8", "1/16", "1/4T", "1/8T"],
        0.0,
    ),
    stepped("range", "Range", &["16'", "8'", "4'"], 1.0),
    param(
        "osc_lfo",
        "Osc LFO",
        Unit::Percent,
        (0.0, 1.0, 0.0),
        Curve::Cubic,
        Smoothing::Linear { ms: 10.0 },
    ),
    amount("pw", "Pulse Width", 0.0),
    stepped("pwm_source", "PWM Source", &["LFO", "Manual", "Env"], 1.0),
    stepped("pulse", "Pulse", &OFF_ON, 0.0),
    stepped("saw", "Saw", &OFF_ON, 1.0),
    amount("sub", "Sub", 0.3),
    amount("noise", "Noise", 0.0),
    stepped("hpf", "High-pass", &["Boost", "Flat", "240", "720"], 1.0),
    param(
        "cutoff",
        "Cutoff",
        Unit::Hz,
        (20.0, 20_000.0, 2_500.0),
        Curve::Exponential,
        Smoothing::Exponential { ms: 8.0 },
    ),
    param(
        "resonance",
        "Resonance",
        Unit::Percent,
        (0.0, 1.0, 0.15),
        Curve::Linear,
        Smoothing::Exponential { ms: 8.0 },
    ),
    stepped("env_polarity", "Env Polarity", &["+", "-"], 0.0),
    amount("env_amount", "Env Amount", 0.25),
    amount("filter_lfo", "Filter LFO", 0.0),
    amount("key_track", "Key Track", 0.5),
    amount("vel_cutoff", "Vel Cutoff", 0.0),
    stepped("amp_mode", "Amp Mode", &["Env", "Gate"], 0.0),
    amount("amp_level", "Amp Level", 0.8),
    amount("vel_amp", "Vel Level", 0.0),
    time("attack", "Attack", 3_000.0, 5.0),
    time("decay", "Decay", 12_000.0, 600.0),
    param(
        "sustain",
        "Sustain",
        Unit::Percent,
        (0.0, 1.0, 0.6),
        Curve::Linear,
        Smoothing::None,
    ),
    time("release", "Release", 12_000.0, 400.0),
    stepped("voice_mode", "Voices", &["Poly", "Unison", "Mono"], 0.0),
    amount("detune", "Detune", 0.3),
    param(
        "glide",
        "Glide",
        Unit::Ms,
        (0.0, 3_000.0, 0.0),
        Curve::Cubic,
        Smoothing::None,
    ),
    stepped(
        "arp",
        "Arpeggio",
        &["Off", "Up", "Down", "Up-Down", "Random"],
        0.0,
    ),
    stepped("arp_range", "Arp Range", &["1", "2", "3", "4"], 0.0),
    stepped(
        "arp_rate",
        "Arp Rate",
        &["1/4", "1/8", "1/8T", "1/16", "1/16T", "1/32"],
        3.0,
    ),
    stepped("arp_hold", "Arp Hold", &OFF_ON, 0.0),
    stepped("chorus", "Chorus", &["Off", "I", "II", "I+II"], 1.0),
    param(
        "bend",
        "Bend",
        Unit::None,
        (-1.0, 1.0, 0.0),
        Curve::Linear,
        Smoothing::Linear { ms: 10.0 },
    ),
    stepped(
        "bend_range",
        "Bend Range",
        &["1", "2", "3", "4", "5", "7", "12"],
        1.0,
    ),
    amount("bend_filter", "Bend Filter", 0.0),
    param(
        "level",
        "Level",
        Unit::Percent,
        (0.0, 1.0, 0.7),
        Curve::Fader,
        Smoothing::Linear { ms: 10.0 },
    ),
];

const OUTPUTS: [PortDescriptor; 2] = [
    PortDescriptor {
        id: "l",
        name: "Left",
        kind: PortKind::Audio,
        channels: 1,
    },
    PortDescriptor {
        id: "r",
        name: "Right",
        kind: PortKind::Audio,
        channels: 1,
    },
];

/// Descriptor for `confu.poly`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.poly",
    name: "PolyPragmon",
    version: 2,
    kind: ModuleKind::Instrument,
    params: &PARAMS,
    inputs: &[],
    outputs: &OUTPUTS,
    block: Block {
        family: Family::Sound,
        input: Some(Notch::Events),
        output: Some(Notch::Sound),
        controls: &[
            "cutoff",
            "resonance",
            "env_amount",
            "filter_lfo",
            "attack",
            "release",
            "chorus",
            "level",
        ],
        pages: &[
            Page {
                name: "LFO",
                params: &["lfo_rate", "lfo_delay", "lfo_sync"],
            },
            Page {
                name: "Oscillator",
                params: &[
                    "range",
                    "osc_lfo",
                    "pw",
                    "pwm_source",
                    "pulse",
                    "saw",
                    "sub",
                    "noise",
                ],
            },
            Page {
                name: "High-pass",
                params: &["hpf"],
            },
            Page {
                name: "Filter",
                params: &[
                    "cutoff",
                    "resonance",
                    "env_polarity",
                    "env_amount",
                    "filter_lfo",
                    "key_track",
                    "vel_cutoff",
                ],
            },
            Page {
                name: "Amp",
                params: &["amp_mode", "amp_level", "vel_amp"],
            },
            Page {
                name: "Envelope",
                params: &["attack", "decay", "sustain", "release"],
            },
            Page {
                name: "Voice",
                params: &["voice_mode", "detune", "glide"],
            },
            Page {
                name: "Arpeggio",
                params: &["arp", "arp_range", "arp_rate", "arp_hold"],
            },
            Page {
                name: "Chorus",
                params: &["chorus"],
            },
            Page {
                name: "Bender",
                params: &["bend", "bend_range", "bend_filter"],
            },
            Page {
                name: "Output",
                params: &["level"],
            },
        ],
    },
};

/// One voice.
#[derive(Clone, Copy, Debug)]
struct Voice {
    saw: Oscillator,
    pulse: Oscillator,
    sub: Oscillator,
    /// Doubles the rate of what the filter hears, when the poly runs so.
    up: Halfband,
    env: Adsr,
    gate: Adsr,
    /// The note's pitch and where it sounds now (gliding), in octaves.
    pitch: f32,
    sounding: f32,
    /// Unison offset, and its key's own bend as it follows it, in octaves.
    offset: f32,
    bent: Option<f32>,
    velocity: f32,
    cutoff_hz: f32,
    hz: f32,
}

impl Voice {
    fn new() -> Self {
        let mut pulse = Oscillator::new(Waveform::Pulse);
        pulse.set_pulse_width(0.5);
        let mut sub = Oscillator::new(Waveform::Pulse);
        sub.set_pulse_width(0.5);
        Self {
            saw: Oscillator::new(Waveform::Saw),
            pulse,
            sub,
            up: Halfband::new(),
            env: Adsr::default(),
            gate: Adsr::default(),
            pitch: 0.0,
            sounding: 0.0,
            offset: 0.0,
            bent: None,
            velocity: 1.0,
            cutoff_hz: 0.0,
            hz: 0.0,
        }
    }

    fn amp(&self, gate_mode: bool) -> &Adsr {
        if gate_mode { &self.gate } else { &self.env }
    }

    fn active(&self, gate_mode: bool) -> bool {
        !self.amp(gate_mode).is_idle()
    }

    fn gate_on(&mut self) {
        self.env.gate_on();
        self.gate.gate_on();
    }

    fn gate_off(&mut self) {
        self.env.gate_off();
        self.gate.gate_off();
    }
}

/// A small ordered set of keys with their velocities.
#[derive(Clone, Copy, Debug)]
struct Keys {
    pitch: [f32; KEYS],
    velocity: [f32; KEYS],
    len: usize,
}

impl Keys {
    const EMPTY: Self = Self {
        pitch: [0.0; KEYS],
        velocity: [0.0; KEYS],
        len: 0,
    };

    fn push(&mut self, pitch: f32, velocity: f32) {
        self.remove(pitch);
        if self.len == KEYS {
            self.pitch.copy_within(1.., 0);
            self.velocity.copy_within(1.., 0);
            self.len -= 1;
        }
        self.pitch[self.len] = pitch;
        self.velocity[self.len] = velocity;
        self.len += 1;
    }

    fn remove(&mut self, pitch: f32) -> bool {
        let Some(i) = self.pitch[..self.len].iter().position(|&p| p == pitch) else {
            return false;
        };
        self.pitch.copy_within(i + 1..self.len, i);
        self.velocity.copy_within(i + 1..self.len, i);
        self.len -= 1;
        true
    }

    fn last(&self) -> Option<(f32, f32)> {
        self.len
            .checked_sub(1)
            .map(|i| (self.pitch[i], self.velocity[i]))
    }
}

/// The arpeggiator's state.
#[derive(Clone, Copy, Debug)]
struct Arp {
    /// The keys held now.
    held: Keys,
    /// What it plays: the held keys, or the last chord when latched.
    pattern: Keys,
    /// The step the pattern started on, set at its first step.
    start: Option<i64>,
    /// The step last played.
    last: Option<i64>,
    /// The note sounding and the frame it ends.
    note: Option<f32>,
    off: u64,
    /// Samples since the pattern started while the transport is stopped.
    free: u64,
}

impl Arp {
    const IDLE: Self = Self {
        held: Keys::EMPTY,
        pattern: Keys::EMPTY,
        start: None,
        last: None,
        note: None,
        off: 0,
        free: 0,
    };
}

/// Uniform `[0, 1)` from a step index: the random arpeggio's choice.
fn roll(k: i64) -> f32 {
    let mut x = (k as u32).wrapping_mul(0x9E37_79B1) ^ 0x7f4a_7c15;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2c1b_3c6d);
    x ^= x >> 12;
    (x >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// The polysynth.
#[derive(Debug)]
pub struct Poly {
    params: [f32; PARAMS.len()],
    smoothers: [Smoother; 10],
    sample_rate: f32,
    control: u32,
    voices: [Voice; VOICES],
    /// The voices' filters, four at a time: voice `i` has lane `i % 4`.
    filters: [OtaFour; VOICES / 4],
    alloc: Voices<VOICES>,
    /// Notes reaching the unison and mono modes, last on top.
    stack: Keys,
    /// The keys' own bends.
    bends: Bends,
    noise: WhiteNoise,
    phases: Rng,
    /// Brings the doubled voices back to the sample rate.
    down: Halfband,
    hpf: Svf,
    dc: DcBlocker,
    chorus: Chorus,
    /// Samples since the last voice ended (the chorus tail).
    quiet: u32,
    lfo_phase: f64,
    /// The LFO's fade-in after the first key from silence, `0..=1`.
    lfo_fade: f32,
    lfo: f32,
    arp: Arp,
    /// The last note played: where portamento starts.
    last_pitch: Option<f32>,
    /// Engine frame of the sample being rendered.
    frame: u64,
}

impl Default for Poly {
    fn default() -> Self {
        Self::new()
    }
}

const SMOOTHED: [usize; 10] = [
    PW, SUB, NOISE, CUTOFF, RESONANCE, FILTER_LFO, OSC_LFO, AMP_LEVEL, BEND, LEVEL,
];

/// One-pole coefficient for a time constant of `tau` seconds.
fn coefficient(tau: f32, rate: f32) -> f32 {
    1.0 - math::exp(-1.0 / (tau.max(1.0e-5) * rate))
}

fn index(value: f32, max: usize) -> usize {
    libm::roundf(value).clamp(0.0, max as f32) as usize
}

/// Gain in dB at `freq_hz` of a voice's filter with the envelope at `env`
/// (`0` resting, `1` at its peak), makeup included, for a note at C4: what
/// the screen draws.
pub fn filter_response_db(params: &[f32], env: f32, freq_hz: f32, sample_rate: f32) -> f32 {
    let resonance = params[RESONANCE];
    let polarity = if params[ENV_POLARITY] >= 0.5 {
        -1.0
    } else {
        1.0
    };
    let cutoff = (params[CUTOFF] * math::exp2(polarity * env * params[ENV_AMOUNT] * ENV_SPAN))
        .clamp(20.0, 20_000.0);
    let makeup = 1.0 + 0.5 * resonance * OtaLadder::MAX_FEEDBACK;
    OtaLadder::response_db(cutoff, resonance, freq_hz, sample_rate) + math::gain_to_db(makeup)
}

/// Both channels' delay in milliseconds over one cycle for a chorus setting.
pub fn chorus_delay_sweep(setting: f32, left: &mut [f32], right: &mut [f32]) -> f64 {
    let mode = ChorusMode::from_index(setting);
    let span = left.len().saturating_sub(1).max(1) as f32;
    for (i, (l, r)) in left.iter_mut().zip(right).enumerate() {
        [*l, *r] = mode.delays_at(i as f32 / span);
    }
    mode.spec().0
}

/// The amplifier's contour for a key held `hold_ms`, sampled evenly over
/// `seconds` into `out`. Runs the module's own [`Adsr`] (or the gate).
pub fn amp_curve(params: &[f32], hold_ms: f32, seconds: f32, out: &mut [f32]) {
    const RATE: f32 = 48_000.0;
    let mut env = Adsr::default();
    if params[AMP_MODE] >= 0.5 {
        env.set(1.0, 1.0, 1.0, 5.0, RATE);
    } else {
        env.set(
            params[ATTACK],
            params[DECAY],
            params[SUSTAIN],
            params[RELEASE],
            RATE,
        );
    }
    env.gate_on();
    let total = (seconds * RATE) as usize;
    let release_at = (hold_ms * 0.001 * RATE) as usize;
    let columns = out.len().max(1);
    let mut sample = 0;
    for (column, level) in out.iter_mut().enumerate() {
        let end = (column + 1) * total / columns;
        let mut peak = 0.0f32;
        while sample < end {
            if sample == release_at {
                env.gate_off();
            }
            peak = peak.max(env.tick());
            sample += 1;
        }
        *level = peak;
    }
}

/// Values [`Poly`] writes from [`Module::telemetry`].
pub const TELEMETRY: usize = 2;

impl Poly {
    fn loudest(&self) -> Option<&Voice> {
        let gate = self.gate_mode();
        self.voices
            .iter()
            .filter(|v| v.active(gate))
            .max_by(|a, b| a.amp(gate).value().total_cmp(&b.amp(gate).value()))
    }
}

mod process;
mod voice;

#[cfg(test)]
mod tests;
