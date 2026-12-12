//! `confu.poly`: a six-voice polysynth, one digital-clock oscillator per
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
//!   chord), Unison (all six on one note, detuned symmetrically), Mono
//!   (one voice, last-note priority, legato). Portamento glides every note.
//! - **Arpeggio.** Up, down, up-down or random over 1–4 octaves of the keys
//!   held, at a note division of the transport's anchored clock while
//!   playing (identical at any block size) and of its tempo while stopped.
//!   Hold latches the last chord through rests. A chord step plays as a
//!   figure.
//! - **Velocity** takes up to two octaves of cutoff and the whole level
//!   from soft notes; both off by default.

use confu_dsp::{
    chorus::{Chorus, Mode as ChorusMode},
    env::Adsr,
    filter::{OtaLadder, Svf, SvfMode},
    math,
    noise::{Rng, WhiteNoise},
    osc::{self, Oscillator, Waveform},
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
pub const VOICES: usize = 6;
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
const SPREAD: [f32; VOICES] = [1.0, 1.013, 0.988, 1.02, 0.993, 1.007];
/// Unison detune at full Detune, cents either side.
const DETUNE_CENTS: f32 = 25.0;
const UNISON_SPREAD: [f32; VOICES] = [-1.0, -0.6, -0.2, 0.2, 0.6, 1.0];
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
    filter: OtaLadder,
    env: Adsr,
    gate: Adsr,
    /// The note's pitch and where it sounds now (gliding), in octaves.
    pitch: f32,
    sounding: f32,
    /// Unison offset in octaves.
    offset: f32,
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
            filter: OtaLadder::default(),
            env: Adsr::default(),
            gate: Adsr::default(),
            pitch: 0.0,
            sounding: 0.0,
            offset: 0.0,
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
    alloc: Voices<VOICES>,
    /// Notes reaching the unison and mono modes, last on top.
    stack: Keys,
    noise: WhiteNoise,
    phases: Rng,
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

impl Poly {
    /// A silent polysynth at default params.
    pub fn new() -> Self {
        let mut alloc = Voices::new(48_000.0);
        alloc.set_round_robin(true);
        let mut s = Self {
            params: PARAMS.map(|p| p.default),
            smoothers: SMOOTHED
                .map(|i| Smoother::new(PARAMS[i].smoothing, PARAMS[i].default, 48_000.0)),
            sample_rate: 48_000.0,
            control: 0,
            voices: [Voice::new(); VOICES],
            alloc,
            stack: Keys::EMPTY,
            noise: WhiteNoise::new(0x706f_6c79),
            phases: Rng::new(0x7068_6173),
            hpf: Svf::default(),
            dc: DcBlocker::default(),
            chorus: Chorus::new(48_000.0),
            quiet: u32::MAX,
            lfo_phase: 0.0,
            lfo_fade: 1.0,
            lfo: 0.0,
            arp: Arp::IDLE,
            last_pitch: None,
            frame: 0,
        };
        s.apply_params();
        s
    }

    fn gate_mode(&self) -> bool {
        self.params[AMP_MODE] >= 0.5
    }

    fn mode(&self) -> usize {
        index(self.params[VOICE_MODE], 2)
    }

    fn apply_params(&mut self) {
        let p = self.params;
        let sr = self.sample_rate;
        for v in &mut self.voices {
            v.env.set(p[ATTACK], p[DECAY], p[SUSTAIN], p[RELEASE], sr);
            v.gate.set(1.0, 1.0, 1.0, 5.0, sr);
        }
        match index(p[HPF], 3) {
            0 => self.hpf.set(BOOST_HZ, core::f32::consts::FRAC_1_SQRT_2, sr),
            2 => self
                .hpf
                .set(HPF_HZ[0], core::f32::consts::FRAC_1_SQRT_2, sr),
            3 => self
                .hpf
                .set(HPF_HZ[1], core::f32::consts::FRAC_1_SQRT_2, sr),
            _ => {}
        }
        self.chorus.set_mode(ChorusMode::from_index(p[CHORUS]));
    }

    fn any_active(&self) -> bool {
        let gate = self.gate_mode();
        self.voices.iter().any(|v| v.active(gate))
    }

    /// Starts voice `i` on `pitch`, gliding from the last note played.
    fn start(&mut self, i: usize, pitch: f32, velocity: f32, offset: f32) {
        let gate = self.gate_mode();
        let phase = self.phases.next_unit();
        let v = &mut self.voices[i];
        if !v.active(gate) {
            // A fresh voice: a free-running oscillator's phase (seeded per
            // note), the three waves locked as one counter divides them.
            v.saw.reset(phase);
            v.pulse.reset(phase);
            v.sub.reset(0.5 * phase);
            v.filter.reset();
            v.sounding = if self.params[GLIDE] > 0.0 {
                self.last_pitch.unwrap_or(pitch)
            } else {
                pitch
            };
        }
        v.pitch = pitch;
        v.offset = offset;
        v.velocity = velocity;
        v.gate_on();
        self.last_pitch = Some(pitch);
        self.control = 0;
    }

    /// The first key after silence restarts the LFO's fade-in.
    fn wake_lfo(&mut self) {
        if !self.any_active() {
            self.lfo_fade = if self.params[LFO_DELAY] > 0.0 {
                0.0
            } else {
                1.0
            };
        }
    }

    /// A note reaches the voices (from a key, or from the arpeggio).
    fn play(&mut self, pitch: f32, velocity: f32) {
        self.wake_lfo();
        match self.mode() {
            0 => {
                let (voices, gate) = (&self.voices, self.gate_mode());
                match self.alloc.note_on(
                    pitch,
                    velocity,
                    |i| voices[i].active(gate),
                    |i| voices[i].amp(gate).value(),
                ) {
                    Start::Fresh(i) | Start::Retrigger(i) => self.start(i, pitch, velocity, 0.0),
                    Start::Stealing(_) => {}
                }
            }
            mode => {
                let first = self.stack.len == 0;
                self.stack.push(pitch, velocity);
                let unison = mode == 1;
                let detune = self.params[DETUNE] * DETUNE_CENTS / 1_200.0;
                let count = if unison { VOICES } else { 1 };
                for (i, spread) in UNISON_SPREAD.iter().enumerate().take(count) {
                    let offset = if unison { spread * detune } else { 0.0 };
                    if first {
                        self.start(i, pitch, velocity, offset);
                    } else {
                        // Legato: a new key moves the pitch, no retrigger.
                        let v = &mut self.voices[i];
                        v.pitch = pitch;
                        v.velocity = velocity;
                    }
                }
                self.last_pitch = Some(pitch);
            }
        }
    }

    fn stop(&mut self, pitch: f32) {
        match self.mode() {
            0 => {
                let voices = &mut self.voices;
                self.alloc.note_off(pitch, |i| voices[i].gate_off());
            }
            mode => {
                if !self.stack.remove(pitch) {
                    return;
                }
                let count = if mode == 1 { VOICES } else { 1 };
                match self.stack.last() {
                    Some((back, _)) => {
                        for v in &mut self.voices[..count] {
                            v.pitch = back;
                        }
                    }
                    None => {
                        for v in &mut self.voices[..count] {
                            v.gate_off();
                        }
                    }
                }
            }
        }
    }

    fn release_everything(&mut self) {
        let voices = &mut self.voices;
        self.alloc.all_off(|i| voices[i].gate_off());
        for v in &mut self.voices {
            v.gate_off();
        }
        self.stack = Keys::EMPTY;
        self.arp = Arp::IDLE;
    }

    fn arp_on(&self) -> bool {
        self.params[ARP] >= 0.5
    }

    fn key_on(&mut self, pitch: f32, velocity: f32) {
        if !self.arp_on() {
            self.play(pitch, velocity);
            return;
        }
        let a = &mut self.arp;
        if a.held.len == 0 {
            // A fresh chord replaces a latched one.
            a.pattern = Keys::EMPTY;
        }
        if a.pattern.len == 0 {
            a.start = None;
            a.free = 0;
        }
        a.held.push(pitch, velocity);
        a.pattern.push(pitch, velocity);
    }

    fn key_off(&mut self, pitch: f32) {
        if !self.arp_on() {
            self.stop(pitch);
            return;
        }
        let hold = self.params[ARP_HOLD] >= 0.5;
        let a = &mut self.arp;
        a.held.remove(pitch);
        if !hold {
            a.pattern.remove(pitch);
        }
    }

    /// The arpeggio's note for step `n` of its pattern.
    fn arp_note(&self, n: i64) -> (f32, f32) {
        let keys = &self.arp.pattern;
        let mut sorted = [(0.0f32, 0.0f32); KEYS];
        for (slot, i) in sorted.iter_mut().zip(0..keys.len) {
            *slot = (keys.pitch[i], keys.velocity[i]);
        }
        let sorted = &mut sorted[..keys.len];
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
        let octaves = index(self.params[ARP_RANGE], 3) as i64 + 1;
        let count = keys.len as i64 * octaves;
        let at = |i: i64| {
            let (pitch, velocity) = sorted[(i % keys.len as i64) as usize];
            (pitch + (i / keys.len as i64) as f32, velocity)
        };
        let n = n.max(0);
        match index(self.params[ARP], 4) {
            2 => at(count - 1 - n % count),
            3 if count > 1 => {
                let cycle = 2 * count - 2;
                let i = n % cycle;
                at(if i < count { i } else { cycle - i })
            }
            4 => at(((roll(n) * count as f32) as i64).min(count - 1)),
            _ => at(n % count),
        }
    }

    /// One sample of the arpeggio at engine frame `frame`.
    fn arp_tick(&mut self, transport: &Transport, frame: u64) {
        let rate = index(self.params[ARP_RATE], 5);
        let beats = ARP_BEATS[rate];
        if let Some(note) = self.arp.note
            && frame >= self.arp.off
        {
            self.arp.note = None;
            self.stop(note);
        }
        let k = if transport.playing {
            libm::floor(transport.tick_at(frame).max(0.0) / (beats * PPQ)) as i64
        } else {
            let step = beats * 60.0 / transport.tempo.max(1.0) * f64::from(self.sample_rate);
            let k = libm::floor(self.arp.free as f64 / step) as i64;
            self.arp.free += 1;
            k
        };
        if self.arp.last == Some(k) {
            return;
        }
        self.arp.last = Some(k);
        if self.arp.pattern.len == 0 {
            return;
        }
        let start = *self.arp.start.get_or_insert(k);
        let (pitch, velocity) = self.arp_note(k - start);
        if let Some(note) = self.arp.note.take() {
            self.stop(note);
        }
        self.play(pitch, velocity);
        self.arp.note = Some(pitch);
        self.arp.off = if transport.playing {
            transport.frame_of((k as f64 + ARP_GATE) * beats * PPQ)
        } else {
            let step = beats * 60.0 / transport.tempo.max(1.0) * f64::from(self.sample_rate);
            frame + (ARP_GATE * step) as u64
        }
        .max(frame + 1);
    }

    fn event(&mut self, e: &Event) {
        match e.kind {
            EventKind::NoteOn {
                pitch, velocity, ..
            } if velocity > 0.0 => {
                self.key_on(pitch, velocity);
            }
            EventKind::NoteOn { pitch, .. } | EventKind::NoteOff { pitch, .. } => {
                self.key_off(pitch)
            }
            EventKind::AllNotesOff => self.release_everything(),
            // Params are applied by the host; per-note ids arrive with M6.
            _ => {}
        }
    }

    /// Advances the LFO by `samples` and returns it, `-1..=1`. Synced, its
    /// phase is read from the anchored clock while playing.
    fn lfo_tick(&mut self, transport: &Transport, frame: u64, samples: u32) -> f32 {
        let p = &self.params;
        let division = index(p[LFO_SYNC], 7);
        if division > 0 && transport.playing {
            let cycles = transport.tick_at(frame).max(0.0) / (LFO_BEATS[division] * PPQ);
            self.lfo_phase = cycles - libm::floor(cycles);
        } else {
            let hz = if division > 0 {
                transport.tempo / 60.0 / LFO_BEATS[division]
            } else {
                f64::from(p[LFO_RATE])
            };
            let next = self.lfo_phase + hz * f64::from(samples) / f64::from(self.sample_rate);
            self.lfo_phase = next - libm::floor(next);
        }
        if self.lfo_fade < 1.0 {
            let ms = p[LFO_DELAY].max(1.0);
            self.lfo_fade =
                (self.lfo_fade + samples as f32 * 1_000.0 / (ms * self.sample_rate)).min(1.0);
        }
        self.lfo_fade * (1.0 - 4.0 * (self.lfo_phase as f32 - 0.5).abs())
    }

    // One index addresses the voice, its allocation state and its spread.
    #[allow(clippy::needless_range_loop)]
    fn render(&mut self, left: &mut [f32], right: &mut [f32], transport: &Transport) {
        let sr = self.sample_rate;
        let p = self.params;
        let gate_mode = self.gate_mode();
        let arp = self.arp_on();
        let range = RANGES[index(p[RANGE], 2)];
        let (pulse_on, saw_on) = (p[PULSE] >= 0.5, p[SAW] >= 0.5);
        let pwm = index(p[PWM_SOURCE], 2);
        let polarity = if p[ENV_POLARITY] >= 0.5 { -1.0 } else { 1.0 };
        let env_amount = polarity * p[ENV_AMOUNT] * ENV_SPAN;
        let key_track = p[KEY_TRACK];
        let bend_range = BEND_RANGES[index(p[BEND_RANGE], 6)];
        let hpf = index(p[HPF], 3);
        let glide = if p[GLIDE] > 0.0 {
            coefficient(p[GLIDE] * 0.001 / 3.0, sr / CONTROL_RATE as f32)
        } else {
            1.0
        };
        let unison = self.mode() == 1;
        let tail = (TAIL_MS * 0.001 * sr) as u32;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let [
                pw,
                sub,
                noise_level,
                cutoff,
                resonance,
                filter_lfo,
                osc_lfo,
                amp_level,
                bend,
                level,
            ] = self.smoothers.each_mut().map(Smoother::tick);
            let frame = self.frame;
            self.frame += 1;
            if arp {
                self.arp_tick(transport, frame);
            }
            let update = self.control == 0;
            self.control = (self.control + 1) % CONTROL_RATE;
            if update {
                self.lfo = self.lfo_tick(transport, frame, CONTROL_RATE);
            }
            let noise = self.noise.tick();
            let makeup = 1.0 + 0.5 * resonance * OtaLadder::MAX_FEEDBACK;
            let mut sum = 0.0;
            let mut sounding = false;
            for i in 0..VOICES {
                if !self.voices[i].active(gate_mode) && !self.alloc.stealing(i) {
                    continue;
                }
                let fade = match self.alloc.fade(i) {
                    Fade::Gain(gain) => gain,
                    end => {
                        let v = &mut self.voices[i];
                        v.env.reset();
                        v.gate.reset();
                        if let Fade::Start(pitch, velocity) = end {
                            self.start(i, pitch, velocity, 0.0);
                        }
                        continue;
                    }
                };
                let lfo = self.lfo;
                let v = &mut self.voices[i];
                if !v.active(gate_mode) {
                    continue;
                }
                sounding = true;
                let env = v.env.tick();
                let amp = if gate_mode { v.gate.tick() } else { env };
                if update {
                    v.sounding += (v.pitch - v.sounding) * glide;
                    if (v.pitch - v.sounding).abs() < 1.0e-5 {
                        v.sounding = v.pitch;
                    }
                    let bent = bend * bend_range / 12.0;
                    let octaves = v.sounding + v.offset + lfo * osc_lfo * OSC_LFO_OCTAVES + bent;
                    v.hz = math::pitch_to_hz(octaves) * range;
                    v.saw.set_frequency(v.hz, sr);
                    v.pulse.set_frequency(v.hz, sr);
                    v.sub.set_frequency(0.5 * v.hz, sr);
                    let depth = match pwm {
                        0 => pw * (0.5 + 0.5 * lfo),
                        2 => pw * env,
                        _ => pw,
                    };
                    v.pulse.set_pulse_width(0.5 - PW_SPAN * depth);
                    let soft = 1.0 - v.velocity;
                    let swept = env * env_amount
                        + lfo * filter_lfo * FILTER_LFO_OCTAVES
                        + key_track * v.sounding
                        - p[VEL_CUTOFF] * VEL_CUTOFF_OCTAVES * soft
                        + bend * p[BEND_FILTER] * BEND_FILTER_OCTAVES;
                    v.cutoff_hz = (cutoff * SPREAD[i] * math::exp2(swept)).clamp(20.0, 0.45 * sr);
                    v.filter.set(v.cutoff_hz, resonance, sr);
                }
                let saw = v.saw.tick();
                let pulse = v.pulse.tick();
                let square = v.sub.tick();
                let mut x = sub * square + noise_level * noise;
                if saw_on {
                    x += saw;
                }
                if pulse_on {
                    x += pulse;
                }
                let gain = amp * amp_level * (1.0 - p[VEL_AMP] * (1.0 - v.velocity)) * fade;
                sum += v.filter.tick(MIX * x) * makeup * gain;
            }
            if unison {
                sum *= UNISON_GAIN;
            }
            if sounding {
                self.quiet = 0;
            } else {
                self.quiet = self.quiet.saturating_add(1);
                if self.quiet > tail {
                    // Silent past the chorus tail: exactly zero, and cheap.
                    *l = 0.0;
                    *r = 0.0;
                    continue;
                }
            }
            let shaped = match hpf {
                0 => sum + BOOST * self.hpf.tick(sum, SvfMode::Lowpass),
                1 => sum,
                _ => self.hpf.tick(sum, SvfMode::Highpass),
            };
            let y = self.dc.tick(OUTPUT * level * shaped);
            (*l, *r) = self.chorus.tick(y, sounding);
        }
    }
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

/// Chorus delay sweep over one LFO cycle. Off has zero delay and no cycle.
pub fn chorus_delays(params: &[f32], left: &mut [f32], right: &mut [f32]) -> f64 {
    let mode = ChorusMode::from_index(params[CHORUS]);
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

impl Module for Poly {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn latency_frames(&self) -> usize {
        osc::LATENCY
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        self.alloc.set_sample_rate(ctx.sample_rate);
        self.dc.set(10.0, ctx.sample_rate);
        self.chorus.set_sample_rate(ctx.sample_rate);
        self.smoothers =
            SMOOTHED.map(|i| Smoother::new(PARAMS[i].smoothing, self.params[i], ctx.sample_rate));
        self.apply_params();
    }

    fn reset(&mut self, params: &[f32]) {
        self.params.copy_from_slice(params);
        for (s, &i) in self.smoothers.iter_mut().zip(&SMOOTHED) {
            s.reset(params[i]);
        }
        self.voices = [Voice::new(); VOICES];
        self.alloc.reset();
        self.stack = Keys::EMPTY;
        self.noise = WhiteNoise::new(0x706f_6c79);
        self.phases = Rng::new(0x7068_6173);
        self.hpf.reset();
        self.dc.reset();
        self.chorus.reset();
        self.quiet = u32::MAX;
        self.lfo_phase = 0.0;
        self.lfo_fade = 1.0;
        self.lfo = 0.0;
        self.arp = Arp::IDLE;
        self.last_pitch = None;
        self.control = 0;
        self.apply_params();
    }

    fn display_pitch(&self) -> f32 {
        self.loudest().map_or(0.0, |v| v.hz)
    }

    fn voices(&self) -> (usize, usize) {
        let gate_mode = self.gate_mode();
        (
            self.alloc.sounding(|i| self.voices[i].active(gate_mode)),
            VOICES,
        )
    }

    fn limit_voices(&mut self, limit: usize) {
        let (voices, gate) = (&self.voices, self.gate_mode());
        self.alloc.set_limit(
            limit,
            |i| voices[i].active(gate),
            |i| voices[i].amp(gate).value(),
        );
    }

    /// [`TELEMETRY`] values: the loudest voice's cutoff in Hz and its
    /// amplifier level. Nothing while silent.
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let Some(v) = self.loudest() else { return 0 };
        let values = [v.cutoff_hz, v.amp(self.gate_mode()).value()];
        let n = values.len().min(out.len());
        out[..n].copy_from_slice(&values[..n]);
        n
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        if self.params[..] != ctx.params[..] {
            // A new voice mode or arpeggio state starts from silence, so no
            // note is left held by a path that no longer exists.
            let mode_changed = index(self.params[VOICE_MODE], 2)
                != index(ctx.params[VOICE_MODE], 2)
                || (self.params[ARP] >= 0.5) != (ctx.params[ARP] >= 0.5);
            if mode_changed {
                self.release_everything();
            }
            self.params.copy_from_slice(ctx.params);
            self.apply_params();
        }
        for (s, &i) in self.smoothers.iter_mut().zip(&SMOOTHED) {
            s.set_target(ctx.params[i]);
        }
        let transport = *ctx.transport;
        if transport.restarted {
            self.lfo_phase = 0.0;
            if let Some(note) = self.arp.note.take() {
                self.stop(note);
            }
            self.arp.last = None;
            self.arp.start = None;
        }
        let events = ctx.events;
        let [left, right] = &mut ctx.outputs[..] else {
            return;
        };
        segments(ctx.frames, events, |seg| match seg {
            Segment::Render { start, end } => {
                self.frame = transport.frame + start as u64;
                self.render(&mut left[start..end], &mut right[start..end], &transport);
            }
            Segment::Event(e) => self.event(e),
        });
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec;
    use std::vec::Vec;

    const SR: f32 = 48_000.0;

    fn synth() -> Poly {
        let mut m = Poly::new();
        m.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: 128,
        });
        m.reset(&m.params.clone());
        m
    }

    /// Renders `ms` with the transport stopped; returns (left, right).
    fn run(m: &mut Poly, ms: f32) -> (Vec<f32>, Vec<f32>) {
        let n = (ms * 0.001 * SR) as usize;
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        m.render(&mut l, &mut r, &Transport::default());
        (l, r)
    }

    fn with(params: &[(usize, f32)]) -> Poly {
        let mut m = synth();
        for &(i, v) in params {
            m.params[i] = v;
        }
        m.reset(&m.params.clone());
        m
    }

    fn sounding(m: &Poly) -> usize {
        m.voices.iter().filter(|v| v.active(m.gate_mode())).count()
    }

    #[test]
    fn a_six_note_chord_takes_six_voices_and_a_seventh_steals_cleanly() {
        let mut m = synth();
        for n in 0..6 {
            m.key_on(n as f32 / 12.0, 1.0);
        }
        run(&mut m, 50.0);
        assert_eq!(sounding(&m), 6);
        m.key_on(0.5, 1.0);
        let (l, _) = run(&mut m, 50.0);
        assert_eq!(sounding(&m), 6);
        // The steal fades: no sample-to-sample jump bigger than the wave's.
        let jump = l
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(jump < 0.2, "{jump}");
    }

    #[test]
    fn round_robin_lets_the_previous_release_ring_under_the_next_note() {
        let mut m = with(&[(RELEASE, 2_000.0)]);
        m.key_on(0.0, 1.0);
        run(&mut m, 100.0);
        m.key_off(0.0);
        m.key_on(0.0, 1.0); // the same pitch retriggers its own voice
        m.key_off(0.0);
        m.key_on(0.25, 1.0);
        run(&mut m, 10.0);
        assert_eq!(sounding(&m), 2, "the tail rings on its own voice");
    }

    #[test]
    fn an_octave_does_not_cancel_the_lower_notes_harmonic() {
        // Two octaves of saws with no filter: the upper note's fundamental
        // and the lower's second harmonic must not cancel, whatever the
        // seeded phases. The 2nd-harmonic bin stays within 6 dB of the sum
        // of the two levels' powers.
        let mut m = with(&[
            (CUTOFF, 20_000.0),
            (CHORUS, 0.0),
            (SUB, 0.0),
            (ENV_AMOUNT, 0.0),
        ]);
        m.key_on(-0.75, 1.0); // A3
        m.key_on(0.25, 1.0); // A4
        run(&mut m, 200.0);
        let (l, _) = run(&mut m, 1_000.0);
        let bin = |f: f64| {
            let w = core::f64::consts::TAU * f / f64::from(SR);
            let (mut a, mut b) = (0.0, 0.0);
            for (i, s) in l.iter().enumerate() {
                a += f64::from(*s) * libm::sin(w * i as f64);
                b += f64::from(*s) * libm::cos(w * i as f64);
            }
            libm::sqrt(a * a + b * b)
        };
        let fundamental = bin(220.0);
        let octave = bin(440.0);
        // A lone saw's 2nd harmonic is half its fundamental; with the upper
        // note on top the bin must hold more than that.
        assert!(octave > 0.6 * fundamental, "{octave} vs {fundamental}");
    }

    #[test]
    fn unison_stacks_all_voices_and_mono_plays_one_legato() {
        let mut m = with(&[(VOICE_MODE, 1.0)]);
        m.key_on(0.0, 1.0);
        run(&mut m, 20.0);
        assert_eq!(sounding(&m), 6);
        let offsets: Vec<f32> = m.voices.iter().map(|v| v.offset).collect();
        assert!(offsets[0] < 0.0 && offsets[5] > 0.0 && (offsets[0] + offsets[5]).abs() < 1.0e-6);

        let mut m = with(&[(VOICE_MODE, 2.0)]);
        m.key_on(0.0, 1.0);
        run(&mut m, 300.0);
        let level = m.voices[0].env.value();
        m.key_on(0.5, 1.0);
        run(&mut m, 5.0);
        assert_eq!(sounding(&m), 1);
        assert_eq!(m.voices[0].pitch, 0.5);
        assert!(
            m.voices[0].env.value() <= level + 1.0e-3,
            "legato: no retrigger"
        );
        m.key_off(0.5);
        assert_eq!(m.voices[0].pitch, 0.0, "back to the held key");
    }

    #[test]
    fn the_arpeggio_walks_up_down_and_both_over_its_range() {
        let notes = |mode: f32, range: f32, steps: i64| {
            let mut m = with(&[(ARP, mode), (ARP_RANGE, range)]);
            for p in [0.0, 4.0 / 12.0, 7.0 / 12.0] {
                m.key_on(p, 1.0);
            }
            (0..steps)
                .map(|n| libm::roundf(m.arp_note(n).0 * 12.0) as i32)
                .collect::<Vec<_>>()
        };
        assert_eq!(notes(1.0, 1.0, 7), [0, 4, 7, 12, 16, 19, 0]);
        assert_eq!(notes(2.0, 0.0, 4), [7, 4, 0, 7]);
        assert_eq!(notes(3.0, 0.0, 6), [0, 4, 7, 4, 0, 4]);
        let random = notes(4.0, 1.0, 64);
        assert!(random.iter().all(|n| [0, 4, 7, 12, 16, 19].contains(n)));
        assert!(random.windows(2).any(|w| w[0] != w[1]));
    }

    #[test]
    fn hold_latches_the_chord_until_a_new_one() {
        let mut m = with(&[(ARP, 1.0), (ARP_HOLD, 1.0)]);
        m.key_on(0.0, 1.0);
        m.key_on(0.25, 1.0);
        m.key_off(0.0);
        m.key_off(0.25);
        assert_eq!(m.arp.pattern.len, 2, "latched");
        m.key_on(0.5, 1.0);
        assert_eq!(m.arp.pattern.len, 1, "a new chord replaces it");
    }

    /// Plays a held chord with the arpeggio through `process` at `block`,
    /// transport running at 120 BPM.
    fn arpeggiate(block: usize) -> (Vec<f32>, Vec<f32>) {
        let mut m = with(&[
            (ARP, 3.0),
            (ARP_RANGE, 1.0),
            (LFO_SYNC, 4.0),
            (FILTER_LFO, 0.5),
        ]);
        let params = m.params;
        let frames = 48_000;
        let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
        let chord = [0.0f32, 0.25, 7.0 / 12.0].map(|pitch| {
            Event::new(
                0,
                EventKind::NoteOn {
                    id: confu_sdk::NoteId(0),
                    pitch,
                    velocity: 0.9,
                },
            )
        });
        let mut frame = 0;
        while frame < frames {
            let n = block.min(frames - frame);
            let transport = Transport {
                playing: true,
                tempo: 120.0,
                sample_rate: f64::from(SR),
                frame: frame as u64,
                restarted: frame == 0,
                ..Transport::default()
            };
            let mut outs = [&mut l[frame..frame + n], &mut r[frame..frame + n]];
            let mut q = confu_sdk::EventQueue::new();
            m.process(&mut ProcessContext {
                connected_inputs: 0,
                frames: n,
                params: &params,
                events: if frame == 0 { &chord } else { &[] },
                events_out: &mut q,
                transport: &transport,
                inputs: &[],
                outputs: &mut outs,
            });
            frame += n;
        }
        (l, r)
    }

    #[test]
    fn the_arpeggio_and_synced_lfo_are_identical_at_any_block_size() {
        let a = arpeggiate(128);
        let b = arpeggiate(41);
        let same = |x: &[f32], y: &[f32]| x.iter().zip(y).all(|(p, q)| p.to_bits() == q.to_bits());
        assert!(same(&a.0, &b.0) && same(&a.1, &b.1));
        // 1/16 at 120 BPM: a new note every 6000 frames, sounding half.
        let onsets =
            a.0.chunks(6_000)
                .filter(|c| c[..2_900].iter().any(|s| s.abs() > 0.01))
                .count();
        assert_eq!(onsets, 8);
    }

    #[test]
    fn silence_after_the_tail_is_exact_and_the_chorus_is_stereo() {
        let mut m = synth();
        m.key_on(0.0, 1.0);
        let (l, r) = run(&mut m, 300.0);
        assert!(l.iter().zip(&r).any(|(a, b)| a != b), "chorus I is stereo");
        m.key_off(0.0);
        run(&mut m, 2_000.0);
        let (l, r) = run(&mut m, 100.0);
        assert!(l.iter().chain(&r).all(|&s| s == 0.0));
    }

    #[test]
    fn velocity_is_off_by_default_and_takes_level_when_on() {
        let peak = |vel_amp: f32, velocity: f32| {
            let mut m = with(&[(VEL_AMP, vel_amp), (CHORUS, 0.0)]);
            m.key_on(0.0, velocity);
            let (l, _) = run(&mut m, 300.0);
            l.iter().fold(0.0f32, |a, s| a.max(s.abs()))
        };
        assert_eq!(peak(0.0, 0.3), peak(0.0, 1.0));
        let ratio = peak(1.0, 0.5) / peak(1.0, 1.0);
        assert!((ratio - 0.5).abs() < 0.05, "{ratio}");
    }

    #[test]
    fn the_lfo_waits_out_its_delay_after_the_first_key() {
        let mut m = with(&[(LFO_DELAY, 500.0), (OSC_LFO, 1.0)]);
        m.key_on(0.0, 1.0);
        run(&mut m, 100.0);
        assert!(m.lfo_fade > 0.15 && m.lfo_fade < 0.25, "{}", m.lfo_fade);
        run(&mut m, 500.0);
        assert_eq!(m.lfo_fade, 1.0);
    }
}
