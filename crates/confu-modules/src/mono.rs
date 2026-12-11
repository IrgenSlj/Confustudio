//! `confu.mono`: a three-oscillator monophonic synthesizer into a
//! transistor ladder.
//!
//! ```text
//! osc 1 ─┐
//! osc 2 ─┼─ mixer (levels, noise, Loop) ─► 2× [TransistorLadder] ─► amp contour ─► out
//! osc 3 ─┘   (osc 3 can leave the keys and run at LFO rate)
//! ```
//!
//! - **Oscillators.** Ranges in organ footage (Lo, 32', 16', 8', 4', 2';
//!   8' plays the note). Shapes: triangle, triangle-saw, saw, square, wide
//!   and narrow pulse. Oscillator 3 has a reverse saw in place of the
//!   triangle-saw, and with Osc 3 Keys off it holds its own pitch, so in
//!   the Lo range it is an LFO. The triangle-saw is the average of an
//!   in-phase triangle and saw, an approximation of the circuit's
//!   shark-tooth, not a model of it. Each oscillator drifts slowly from a
//!   seed (Drift), a few cents at most.
//! - **Mixer.** Levels sum into the mixer's own overload stage (a `tanh`
//!   with ADAA, at 2×), as an overdriven mixer does, then into the ladder.
//!   One oscillator at full is barely coloured, and two at full clip
//!   audibly. The ladder's per-stage `tanh`s cancel far below cutoff, so
//!   it is the mixer that overdrives a wide-open filter.
//!   **Loop** feeds the output back into the mixer through a 30 Hz
//!   high-pass, the classic patch of the output into the external input.
//!   Past about two thirds it saturates hard, and at full it can howl.
//! - **Filter.** 24 dB ladder with a `tanh` per stage. Emphasis rings in
//!   tune from about 95%. Contour sweeps up to five octaves. Key tracking
//!   is off, ⅓, ⅔ or full, relative to C4.
//! - **Contours.** Attack, decay, sustain for the filter and the amplifier.
//!   With Decay Release on, releasing a key uses the decay time; off, it
//!   stops in 8 ms.
//! - **Keys.** Low-note priority by default (Last and High too), single
//!   trigger: a key pressed while another is held changes the pitch and
//!   does not restart the contours. Glide is an RC lag on pitch: Glide
//!   is the time to cover 95% of the interval, on every note.
//! - **Modulation.** Mod Mix blends source A (osc 3, or the filter
//!   contour) and source B (noise, the LFO, or a sample-and-hold of noise
//!   clocked by the LFO). Mod Amount (the wheel) sends the blend to the
//!   oscillators' pitch (±½ octave) and/or the cutoff (±3 octaves). The
//!   LFO is a triangle or square, free (0.05–50 Hz) or locked to the
//!   transport's anchored clock at a note division.
//! - **Retrigger.** Legato (the default) is single trigger; Retrig restarts
//!   both contours on every new key.
//! - **Velocity** is off by default, as on the instrument family it
//!   follows. Each amount takes away from a full-velocity note: up to two
//!   octaves of cutoff, the whole contour amount, the whole loudness.
//! - **Bend** moves every keyed oscillator by up to Bend Range semitones.
//!
//! Version 2 appended the modulation sources, LFO, retrigger, velocity and
//! bend; at their defaults it renders bit-identically to version 1.

use confu_dsp::{
    env::Adsr,
    filter::{Ladder, OnePole, TransistorLadder},
    math,
    noise::{PinkNoise, Rng, WhiteNoise},
    osc::{self, Oscillator, Waveform},
    oversample::{self, Oversampler2x},
    saturate::{Adaa, DcBlocker, Tanh},
    smooth::Smoother,
};
use confu_sdk::{
    Block, Curve, Event, EventKind, Family, Module, ModuleDescriptor, ModuleKind, Notch, PPQ, Page,
    ParamDescriptor, PortDescriptor, PortKind, PrepareContext, ProcessContext, Segment, Smoothing,
    Transport, Unit, segments,
};

/// Samples between pitch and filter updates.
pub const CONTROL_RATE: u32 = 4;

const OSC1_RANGE: usize = 0;
const OSC1_WAVE: usize = 1;
const OSC1_LEVEL: usize = 2;
const OSC2_RANGE: usize = 3;
const OSC2_WAVE: usize = 4;
const OSC2_TUNE: usize = 5;
const OSC2_LEVEL: usize = 6;
const OSC3_RANGE: usize = 7;
const OSC3_WAVE: usize = 8;
const OSC3_TUNE: usize = 9;
const OSC3_LEVEL: usize = 10;
const OSC3_KEYS: usize = 11;
const NOISE_LEVEL: usize = 12;
const NOISE_COLOR: usize = 13;
const LOOP: usize = 14;
const CUTOFF: usize = 15;
const EMPHASIS: usize = 16;
const CONTOUR: usize = 17;
const KEY_TRACK: usize = 18;
const F_ATTACK: usize = 19;
const F_DECAY: usize = 20;
const F_SUSTAIN: usize = 21;
const A_ATTACK: usize = 22;
const A_DECAY: usize = 23;
const A_SUSTAIN: usize = 24;
const DECAY_RELEASE: usize = 25;
const GLIDE: usize = 26;
const PRIORITY: usize = 27;
const MOD_MIX: usize = 28;
const MOD_AMOUNT: usize = 29;
const MOD_OSC: usize = 30;
const MOD_FILTER: usize = 31;
const DRIFT: usize = 32;
const LEVEL: usize = 33;
const MOD_A: usize = 34;
const MOD_B: usize = 35;
const LFO_RATE: usize = 36;
const LFO_SHAPE: usize = 37;
const LFO_SYNC: usize = 38;
const RETRIGGER: usize = 39;
const VEL_CUTOFF: usize = 40;
const VEL_CONTOUR: usize = 41;
const VEL_LOUDNESS: usize = 42;
const BEND: usize = 43;
const BEND_RANGE: usize = 44;

/// Octaves of cutoff that full Velocity → Cutoff takes from a soft note.
const VEL_CUTOFF_OCTAVES: f32 = 2.0;
/// LFO divisions when synced, in quarter notes per cycle (index 0 is Free).
const LFO_BEATS: [f64; 8] = [0.0, 4.0, 2.0, 1.0, 0.5, 0.25, 2.0 / 3.0, 1.0 / 3.0];
/// Bend Range choices in semitones.
const BEND_RANGES: [f32; 7] = [1.0, 2.0, 3.0, 4.0, 5.0, 7.0, 12.0];

/// Octaves Contour sweeps at full envelope.
pub const CONTOUR_SPAN: f32 = 5.0;
/// Footage multipliers: Lo, 32', 16', 8', 4', 2'.
const RANGES: [f32; 6] = [1.0 / 128.0, 0.25, 0.5, 1.0, 2.0, 4.0];
/// Key tracking amounts.
const TRACKING: [f32; 4] = [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0];
/// Release when Decay Release is off, in ms.
const QUICK_RELEASE_MS: f32 = 8.0;
/// Mixer gain into the ladder: two oscillators at full already drive it.
const MIX_GAIN: f32 = 1.0;
/// Loop gain at Loop = 1, and its AC coupling.
const LOOP_GAIN: f32 = 2.0;
const LOOP_HP_HZ: f32 = 30.0;
/// Modulation depths at full Mod Amount.
const MOD_PITCH_OCTAVES: f32 = 0.5;
const MOD_FILTER_OCTAVES: f32 = 3.0;
/// Drift: largest excursion in cents, and how often a new target is drawn.
const DRIFT_CENTS: f32 = 4.0;
const DRIFT_PERIOD_S: f32 = 0.25;
/// Output gain, matched to `confu.synth` by rendered peak.
const OUTPUT: f32 = 0.5;
/// Most keys held at once.
const HELD: usize = 8;

const OSC_WAVES: [&str; 6] = ["Triangle", "Tri-Saw", "Saw", "Square", "Wide", "Narrow"];
const OSC3_WAVES: [&str; 6] = ["Triangle", "Rev Saw", "Saw", "Square", "Wide", "Narrow"];
const RANGE_LABELS: [&str; 6] = ["Lo", "32'", "16'", "8'", "4'", "2'"];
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

const fn level(id: &'static str, name: &'static str, default: f32) -> ParamDescriptor {
    param(
        id,
        name,
        Unit::Percent,
        (0.0, 1.0, default),
        Curve::Linear,
        Smoothing::Linear { ms: 10.0 },
    )
}

const fn tune(id: &'static str, name: &'static str, default: f32) -> ParamDescriptor {
    param(
        id,
        name,
        Unit::Semitones,
        (-7.0, 7.0, default),
        Curve::Linear,
        Smoothing::None,
    )
}

const fn time(id: &'static str, name: &'static str, default: f32) -> ParamDescriptor {
    param(
        id,
        name,
        Unit::Ms,
        (0.5, 10_000.0, default),
        Curve::Exponential,
        Smoothing::None,
    )
}

const PARAMS: [ParamDescriptor; 45] = [
    stepped("osc1_range", "Osc 1 Range", &RANGE_LABELS, 3.0),
    stepped("osc1_wave", "Osc 1 Wave", &OSC_WAVES, 2.0),
    level("osc1_level", "Osc 1 Level", 1.0),
    stepped("osc2_range", "Osc 2 Range", &RANGE_LABELS, 3.0),
    stepped("osc2_wave", "Osc 2 Wave", &OSC_WAVES, 2.0),
    tune("osc2_tune", "Osc 2 Tune", 0.08),
    level("osc2_level", "Osc 2 Level", 0.8),
    stepped("osc3_range", "Osc 3 Range", &RANGE_LABELS, 2.0),
    stepped("osc3_wave", "Osc 3 Wave", &OSC3_WAVES, 0.0),
    tune("osc3_tune", "Osc 3 Tune", -0.06),
    level("osc3_level", "Osc 3 Level", 0.0),
    stepped("osc3_keys", "Osc 3 Keys", &OFF_ON, 1.0),
    level("noise_level", "Noise", 0.0),
    stepped("noise_color", "Noise Color", &["White", "Pink"], 0.0),
    level("loop", "Loop", 0.0),
    param(
        "cutoff",
        "Cutoff",
        Unit::Hz,
        (20.0, 20_000.0, 700.0),
        Curve::Exponential,
        Smoothing::Exponential { ms: 8.0 },
    ),
    param(
        "emphasis",
        "Emphasis",
        Unit::Percent,
        (0.0, 1.0, 0.3),
        Curve::Linear,
        Smoothing::Exponential { ms: 8.0 },
    ),
    param(
        "contour",
        "Contour",
        Unit::Percent,
        (0.0, 1.0, 0.5),
        Curve::Linear,
        Smoothing::Exponential { ms: 8.0 },
    ),
    stepped(
        "key_track",
        "Key Track",
        &["Off", "1/3", "2/3", "Full"],
        2.0,
    ),
    time("f_attack", "Filter Attack", 5.0),
    time("f_decay", "Filter Decay", 400.0),
    level("f_sustain", "Filter Sustain", 0.3),
    time("a_attack", "Amp Attack", 2.0),
    time("a_decay", "Amp Decay", 600.0),
    level("a_sustain", "Amp Sustain", 0.8),
    stepped("decay_release", "Decay Release", &OFF_ON, 0.0),
    param(
        "glide",
        "Glide",
        Unit::Ms,
        (0.0, 3_000.0, 0.0),
        Curve::Cubic,
        Smoothing::None,
    ),
    stepped("priority", "Priority", &["Low", "Last", "High"], 0.0),
    level("mod_mix", "Mod Mix", 0.0),
    param(
        "mod_amount",
        "Mod Amount",
        Unit::Percent,
        (0.0, 1.0, 0.0),
        Curve::Cubic,
        Smoothing::Exponential { ms: 15.0 },
    ),
    stepped("mod_osc", "Mod Osc", &OFF_ON, 1.0),
    stepped("mod_filter", "Mod Filter", &OFF_ON, 0.0),
    level("drift", "Drift", 0.3),
    param(
        "level",
        "Level",
        Unit::Percent,
        (0.0, 1.0, 0.7),
        Curve::Fader,
        Smoothing::Linear { ms: 10.0 },
    ),
    stepped("mod_a", "Mod Source A", &["Osc 3", "Contour"], 0.0),
    stepped("mod_b", "Mod Source B", &["Noise", "LFO", "S&H"], 0.0),
    param(
        "lfo_rate",
        "LFO Rate",
        Unit::Hz,
        (0.05, 50.0, 5.0),
        Curve::Exponential,
        Smoothing::None,
    ),
    stepped("lfo_shape", "LFO Shape", &["Triangle", "Square"], 0.0),
    stepped(
        "lfo_sync",
        "LFO Sync",
        &["Free", "1 bar", "1/2", "1/4", "1/8", "1/16", "1/4T", "1/8T"],
        0.0,
    ),
    stepped("retrigger", "Retrigger", &["Legato", "Retrig"], 0.0),
    level("vel_cutoff", "Vel Cutoff", 0.0),
    level("vel_contour", "Vel Contour", 0.0),
    level("vel_loudness", "Vel Loudness", 0.0),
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
];

const OUTPUTS: [PortDescriptor; 1] = [PortDescriptor {
    id: "out",
    name: "Out",
    kind: PortKind::Audio,
    channels: 1,
}];

/// Descriptor for `confu.mono`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.mono",
    name: "MonoCeros",
    version: 3,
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
            "emphasis",
            "contour",
            "osc2_tune",
            "loop",
            "glide",
            "mod_amount",
            "level",
        ],
        pages: &[
            Page {
                name: "Controllers",
                params: &["glide", "mod_mix", "mod_amount"],
            },
            Page {
                name: "Oscillators",
                params: &[
                    "osc1_range",
                    "osc1_wave",
                    "osc2_range",
                    "osc2_tune",
                    "osc2_wave",
                    "osc3_range",
                    "osc3_tune",
                    "osc3_wave",
                    "osc3_keys",
                    "drift",
                ],
            },
            Page {
                name: "Mixer",
                params: &[
                    "osc1_level",
                    "osc2_level",
                    "osc3_level",
                    "noise_level",
                    "noise_color",
                    "loop",
                ],
            },
            Page {
                name: "Filter",
                params: &[
                    "cutoff",
                    "emphasis",
                    "contour",
                    "key_track",
                    "mod_filter",
                    "f_attack",
                    "f_decay",
                    "f_sustain",
                ],
            },
            Page {
                name: "Loudness",
                params: &["a_attack", "a_decay", "a_sustain", "decay_release"],
            },
            Page {
                name: "Output",
                params: &["level"],
            },
            Page {
                name: "Strip",
                params: &[
                    "mod_osc",
                    "mod_a",
                    "mod_b",
                    "lfo_rate",
                    "lfo_shape",
                    "lfo_sync",
                    "priority",
                    "retrigger",
                    "vel_cutoff",
                    "vel_contour",
                    "vel_loudness",
                    "bend",
                    "bend_range",
                ],
            },
        ],
    },
};

/// One oscillator: a band-limited core plus, for the triangle-saw, an
/// in-phase saw.
#[derive(Clone, Copy, Debug)]
struct Vco {
    core: Oscillator,
    saw: Oscillator,
    shape: usize,
    third: bool,
    drift: f32,
    drift_target: f32,
    rng: Rng,
    /// The frequency last set, in Hz.
    hz: f32,
}

impl Vco {
    fn new(seed: u32, third: bool) -> Self {
        Self {
            core: Oscillator::new(Waveform::Saw),
            saw: Oscillator::new(Waveform::Saw),
            shape: 2,
            third,
            drift: 0.0,
            drift_target: 0.0,
            rng: Rng::new(seed),
            hz: 0.0,
        }
    }

    fn set_shape(&mut self, shape: usize) {
        self.shape = shape;
        let (waveform, width) = match shape {
            0 => (Waveform::Triangle, 0.5),
            1 if self.third => (Waveform::Saw, 0.5),
            1 => (Waveform::Triangle, 0.5),
            2 => (Waveform::Saw, 0.5),
            3 => (Waveform::Pulse, 0.5),
            4 => (Waveform::Pulse, 0.3),
            _ => (Waveform::Pulse, 0.15),
        };
        self.core.set_waveform(waveform);
        self.core.set_pulse_width(width);
    }

    fn set_frequency(&mut self, hz: f32, sample_rate: f32) {
        self.hz = hz;
        self.core.set_frequency(hz, sample_rate);
        self.saw.set_frequency(hz, sample_rate);
    }

    fn reset(&mut self, seed: u32) {
        self.core.reset(0.0);
        self.saw.reset(0.0);
        self.drift = 0.0;
        self.drift_target = 0.0;
        self.rng = Rng::new(seed);
    }

    #[inline]
    fn tick(&mut self) -> f32 {
        let x = self.core.tick();
        match self.shape {
            1 if self.third => -x,
            1 => 0.5 * (x + self.saw.tick()),
            _ => x,
        }
    }
}

/// The mono synth.
#[derive(Debug)]
pub struct Mono {
    params: [f32; PARAMS.len()],
    smoothers: [Smoother; 10], // levels 1–3, noise, loop, cutoff, emphasis, contour, mod amount, bend
    output_level: Smoother,
    sample_rate: f32,
    control: u32,
    vcos: [Vco; 3],
    white: WhiteNoise,
    pink: PinkNoise,
    /// The mixer's own overload: a `tanh` with first-order ADAA, at 2×.
    mixer: Adaa<Tanh>,
    ladder: TransistorLadder,
    oversampler: Oversampler2x,
    loop_hp: OnePole,
    dc: DcBlocker,
    filter_env: Adsr,
    amp_env: Adsr,
    held: [f32; HELD],
    held_len: usize,
    target: f32,
    pitch: f32,
    /// A note has sounded since the last reset: glide starts from `pitch`.
    sounded: bool,
    /// Samples until each oscillator draws a new drift target.
    drift_clock: u32,
    /// The mixer's feedback: the last output sample, before Level.
    last: f32,
    /// The modulation source's latest value, `-1..=1`.
    modulation: f32,
    cutoff_hz: f32,
    /// LFO phase in cycles, `0..1`, and the sample-and-hold's held value.
    lfo_phase: f64,
    held_noise: f32,
    /// Velocity of the latest key, `0..=1`.
    velocity: f32,
    /// Engine frame of the block's first sample, for the synced LFO.
    frame: u64,
}

impl Default for Mono {
    fn default() -> Self {
        Self::new()
    }
}

const SMOOTHED: [usize; 10] = [
    OSC1_LEVEL,
    OSC2_LEVEL,
    OSC3_LEVEL,
    NOISE_LEVEL,
    LOOP,
    CUTOFF,
    EMPHASIS,
    CONTOUR,
    MOD_AMOUNT,
    BEND,
];

const SEEDS: [u32; 3] = [0x6d6f_6e31, 0x6d6f_6e32, 0x6d6f_6e33];

/// One-pole coefficient for a time constant of `tau` seconds.
fn coefficient(tau: f32, rate: f32) -> f32 {
    1.0 - math::exp(-1.0 / (tau.max(1.0e-5) * rate))
}

impl Mono {
    /// A silent synth at default params.
    pub fn new() -> Self {
        let mut s = Self {
            params: PARAMS.map(|p| p.default),
            smoothers: SMOOTHED
                .map(|i| Smoother::new(PARAMS[i].smoothing, PARAMS[i].default, 48_000.0)),
            output_level: Smoother::new(PARAMS[LEVEL].smoothing, PARAMS[LEVEL].default, 48_000.0),
            sample_rate: 48_000.0,
            control: 0,
            vcos: [
                Vco::new(SEEDS[0], false),
                Vco::new(SEEDS[1], false),
                Vco::new(SEEDS[2], true),
            ],
            white: WhiteNoise::new(0x6e6f_6973),
            pink: PinkNoise::new(0x7069_6e6b),
            mixer: Adaa::default(),
            ladder: TransistorLadder::default(),
            oversampler: Oversampler2x::new(),
            loop_hp: OnePole::default(),
            dc: DcBlocker::default(),
            filter_env: Adsr::default(),
            amp_env: Adsr::default(),
            held: [0.0; HELD],
            held_len: 0,
            target: 0.0,
            pitch: 0.0,
            sounded: false,
            drift_clock: 0,
            last: 0.0,
            modulation: 0.0,
            cutoff_hz: 0.0,
            lfo_phase: 0.0,
            held_noise: 0.0,
            velocity: 1.0,
            frame: 0,
        };
        s.apply_params();
        s
    }

    fn apply_params(&mut self) {
        let p = self.params;
        let sr = self.sample_rate;
        for (vco, wave) in self.vcos.iter_mut().zip([OSC1_WAVE, OSC2_WAVE, OSC3_WAVE]) {
            vco.set_shape(libm::roundf(p[wave]).clamp(0.0, 5.0) as usize);
        }
        let release = |decay: f32| {
            if p[DECAY_RELEASE] >= 0.5 {
                decay
            } else {
                QUICK_RELEASE_MS
            }
        };
        self.filter_env.set(
            p[F_ATTACK],
            p[F_DECAY],
            p[F_SUSTAIN],
            release(p[F_DECAY]),
            sr,
        );
        self.amp_env.set(
            p[A_ATTACK],
            p[A_DECAY],
            p[A_SUSTAIN],
            release(p[A_DECAY]),
            sr,
        );
        self.loop_hp.set(LOOP_HP_HZ, sr);
    }

    /// The key that sounds, by priority.
    fn chosen(&self) -> Option<f32> {
        let keys = &self.held[..self.held_len];
        match libm::roundf(self.params[PRIORITY]) as i32 {
            1 => keys.last().copied(),
            2 => keys.iter().copied().reduce(f32::max),
            _ => keys.iter().copied().reduce(f32::min),
        }
    }

    fn note_on(&mut self, pitch: f32, velocity: f32) {
        let first = self.held_len == 0;
        self.velocity = velocity.clamp(0.0, 1.0);
        if self.held_len == HELD {
            self.held.copy_within(1.., 0);
            self.held_len -= 1;
        }
        self.held[self.held_len] = pitch;
        self.held_len += 1;
        self.target = self.chosen().unwrap_or(pitch);
        if first {
            // Glide runs from the last pitch, even across a release; the
            // very first note has nothing to glide from.
            if self.params[GLIDE] <= 0.0 || !self.sounded {
                self.pitch = self.target;
            }
            self.sounded = true;
            // Single trigger: only the first key starts the contours.
            self.filter_env.gate_on();
            self.amp_env.gate_on();
            self.control = 0;
        } else if self.params[RETRIGGER] >= 0.5 {
            // Retrig: every new key restarts both contours from where they are.
            self.filter_env.gate_on();
            self.amp_env.gate_on();
            self.control = 0;
        }
    }

    fn note_off(&mut self, pitch: f32) {
        let Some(i) = self.held[..self.held_len].iter().rposition(|&p| p == pitch) else {
            return;
        };
        self.held.copy_within(i + 1..self.held_len, i);
        self.held_len -= 1;
        match self.chosen() {
            Some(p) => self.target = p,
            None => {
                self.filter_env.gate_off();
                self.amp_env.gate_off();
            }
        }
    }

    fn event(&mut self, e: &Event) {
        match e.kind {
            EventKind::NoteOn {
                pitch, velocity, ..
            } if velocity > 0.0 => {
                self.note_on(pitch, velocity);
            }
            EventKind::NoteOn { pitch, .. } | EventKind::NoteOff { pitch, .. } => {
                self.note_off(pitch)
            }
            EventKind::AllNotesOff => {
                self.held_len = 0;
                self.filter_env.gate_off();
                self.amp_env.gate_off();
            }
            // Params are applied by the host; per-note ids arrive with M6.
            _ => {}
        }
    }

    /// Advances the LFO by `samples` and returns its value, `-1..=1`. Free:
    /// accumulated phase. Synced: the phase is read from the transport's
    /// anchored clock while playing (identical at any block size), and runs
    /// at the division's rate while stopped.
    fn lfo(&mut self, transport: &Transport, frame: u64, samples: u32) -> f32 {
        let p = &self.params;
        let division = libm::roundf(p[LFO_SYNC]).clamp(0.0, 7.0) as usize;
        let before = self.lfo_phase;
        if division > 0 && transport.playing {
            let cycle = LFO_BEATS[division] * PPQ;
            let cycles = transport.tick_at(frame).max(0.0) / cycle;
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
        // A new cycle clocks the sample-and-hold.
        if self.lfo_phase < before {
            self.held_noise = self.white.tick();
        }
        let phase = self.lfo_phase as f32;
        if p[LFO_SHAPE] >= 0.5 {
            if phase < 0.5 { 1.0 } else { -1.0 }
        } else {
            1.0 - 4.0 * (phase - 0.5).abs()
        }
    }

    fn render(&mut self, out: &mut [f32], transport: &Transport) {
        let sr = self.sample_rate;
        let p = self.params;
        let mod_a_contour = p[MOD_A] >= 0.5;
        let mod_b = libm::roundf(p[MOD_B]).clamp(0.0, 2.0) as u32;
        let bend_range = BEND_RANGES[libm::roundf(p[BEND_RANGE]).clamp(0.0, 6.0) as usize];
        let soft = 1.0 - self.velocity;
        let vel_cutoff = -p[VEL_CUTOFF] * VEL_CUTOFF_OCTAVES * soft;
        let vel_contour = 1.0 - p[VEL_CONTOUR] * soft;
        let vel_loudness = 1.0 - p[VEL_LOUDNESS] * soft;
        let glide = if p[GLIDE] > 0.0 {
            coefficient(p[GLIDE] * 0.001 / 3.0, sr)
        } else {
            1.0
        };
        let drift_step = coefficient(2.0 * DRIFT_PERIOD_S, sr);
        let drift_period = (DRIFT_PERIOD_S * sr) as u32;
        let ranges = [OSC1_RANGE, OSC2_RANGE, OSC3_RANGE]
            .map(|i| RANGES[libm::roundf(p[i]).clamp(0.0, 5.0) as usize]);
        let tunes = [0.0, p[OSC2_TUNE] / 12.0, p[OSC3_TUNE] / 12.0];
        let tracking = TRACKING[libm::roundf(p[KEY_TRACK]).clamp(0.0, 3.0) as usize];
        let osc3_keys = p[OSC3_KEYS] >= 0.5;
        let pink = p[NOISE_COLOR] >= 0.5;
        let (mod_osc, mod_filter) = (p[MOD_OSC] >= 0.5, p[MOD_FILTER] >= 0.5);
        let mod_mix = p[MOD_MIX];
        for sample in out {
            let [
                l1,
                l2,
                l3,
                noise_level,
                feedback,
                cutoff,
                emphasis,
                contour,
                mod_amount,
                bend,
            ] = self.smoothers.each_mut().map(Smoother::tick);
            let level = self.output_level.tick();
            let frame = self.frame;
            self.frame += 1;
            if self.amp_env.is_idle() {
                self.last = 0.0;
                *sample = self.dc.tick(0.0);
                continue;
            }
            // Glide: an RC lag on pitch, snapped within 0.1 cent.
            let gap = self.target - self.pitch;
            self.pitch = if gap.abs() < 1.0e-4 {
                self.target
            } else {
                self.pitch + gap * glide
            };
            let filter_env = self.filter_env.tick();
            let amp = self.amp_env.tick();
            if self.drift_clock == 0 {
                for v in &mut self.vcos {
                    v.drift_target = v.rng.next_bipolar();
                }
                self.drift_clock = drift_period;
            }
            self.drift_clock -= 1;
            for v in &mut self.vcos {
                v.drift += (v.drift_target - v.drift) * drift_step;
            }
            let noise = if pink {
                self.pink.tick()
            } else {
                self.white.tick()
            };
            let x3 = self.vcos[2].tick();
            if self.control == 0 {
                let a = if mod_a_contour { filter_env } else { x3 };
                let b = match mod_b {
                    0 => noise,
                    1 => self.lfo(transport, frame, CONTROL_RATE),
                    _ => {
                        self.lfo(transport, frame, CONTROL_RATE);
                        self.held_noise
                    }
                };
                let m = (1.0 - mod_mix) * a + mod_mix * b;
                self.modulation = m * mod_amount;
                let wobble = if mod_osc {
                    self.modulation * MOD_PITCH_OCTAVES
                } else {
                    0.0
                };
                let drift = p[DRIFT] * DRIFT_CENTS / 1_200.0;
                for (i, v) in self.vcos.iter_mut().enumerate() {
                    let keyed = i < 2 || osc3_keys;
                    let base = if keyed { self.pitch } else { 0.0 };
                    let modded = if i < 2 { wobble } else { 0.0 };
                    let bent = if keyed { bend * bend_range / 12.0 } else { 0.0 };
                    let octaves = base + tunes[i] + modded + v.drift * drift + bent;
                    v.set_frequency(math::pitch_to_hz(octaves) * ranges[i], sr);
                }
                let swept = contour * vel_contour * CONTOUR_SPAN * filter_env
                    + vel_cutoff
                    + tracking * self.pitch
                    + if mod_filter {
                        self.modulation * MOD_FILTER_OCTAVES
                    } else {
                        0.0
                    };
                self.cutoff_hz = (cutoff * math::exp2(swept)).clamp(20.0, 20_000.0);
                self.ladder.set(self.cutoff_hz, emphasis, 2.0 * sr);
            }
            self.control = (self.control + 1) % CONTROL_RATE;
            let x1 = self.vcos[0].tick();
            let x2 = self.vcos[1].tick();
            let fed = self.loop_hp.highpass(self.last) * feedback * LOOP_GAIN;
            let mixed = MIX_GAIN * (l1 * x1 + l2 * x2 + l3 * x3) + noise_level * noise + fed;
            let (mixer, ladder) = (&mut self.mixer, &mut self.ladder);
            let y = self
                .oversampler
                .process(mixed, |s| ladder.tick(mixer.tick(s)));
            let makeup = 1.0 + 0.5 * emphasis * TransistorLadder::MAX_FEEDBACK;
            let voiced = y * makeup * amp * vel_loudness;
            self.last = voiced;
            *sample = self.dc.tick(OUTPUT * level * voiced);
        }
    }
}

/// Gain in dB at `freq_hz` of the filter with its contour at `env` (`0`
/// resting, `1` at the peak), makeup included, for a note at C4: what the
/// screen draws. `params` are the module's values.
pub fn filter_response_db(params: &[f32], env: f32, freq_hz: f32, sample_rate: f32) -> f32 {
    let emphasis = params[EMPHASIS];
    let cutoff =
        (params[CUTOFF] * math::exp2(params[CONTOUR] * CONTOUR_SPAN * env)).clamp(20.0, 20_000.0);
    let makeup = 1.0 + 0.5 * emphasis * Ladder::MAX_FEEDBACK;
    TransistorLadder::response_db(cutoff, emphasis, freq_hz, sample_rate) + math::gain_to_db(makeup)
}

/// The loudness contour of a key held for `hold_ms`, then released, sampled
/// evenly over `seconds` into `out`. Runs the module's own [`Adsr`].
pub fn amp_curve(params: &[f32], hold_ms: f32, seconds: f32, out: &mut [f32]) {
    const RATE: f32 = 48_000.0;
    let release = if params[DECAY_RELEASE] >= 0.5 {
        params[A_DECAY]
    } else {
        QUICK_RELEASE_MS
    };
    let mut env = Adsr::default();
    env.set(
        params[A_ATTACK],
        params[A_DECAY],
        params[A_SUSTAIN],
        release,
        RATE,
    );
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

/// Values [`Mono`] writes from [`Module::telemetry`].
pub const TELEMETRY: usize = 2;

impl Module for Mono {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn latency_frames(&self) -> usize {
        osc::LATENCY + oversample::LATENCY_2X
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        self.dc.set(10.0, ctx.sample_rate);
        self.smoothers =
            SMOOTHED.map(|i| Smoother::new(PARAMS[i].smoothing, self.params[i], ctx.sample_rate));
        self.output_level =
            Smoother::new(PARAMS[LEVEL].smoothing, self.params[LEVEL], ctx.sample_rate);
        self.apply_params();
    }

    fn reset(&mut self, params: &[f32]) {
        self.params.copy_from_slice(params);
        for (s, &i) in self.smoothers.iter_mut().zip(&SMOOTHED) {
            s.reset(params[i]);
        }
        self.output_level.reset(params[LEVEL]);
        for (v, seed) in self.vcos.iter_mut().zip(SEEDS) {
            v.reset(seed);
        }
        self.white = WhiteNoise::new(0x6e6f_6973);
        self.pink = PinkNoise::new(0x7069_6e6b);
        self.mixer.reset();
        self.ladder.reset();
        self.oversampler.reset();
        self.loop_hp.reset();
        self.dc.reset();
        self.filter_env.reset();
        self.amp_env.reset();
        self.held_len = 0;
        self.target = 0.0;
        self.pitch = 0.0;
        self.sounded = false;
        self.drift_clock = 0;
        self.last = 0.0;
        self.modulation = 0.0;
        self.control = 0;
        self.lfo_phase = 0.0;
        self.held_noise = 0.0;
        self.velocity = 1.0;
        self.apply_params();
    }

    fn display_pitch(&self) -> f32 {
        if self.amp_env.is_idle() {
            0.0
        } else {
            math::pitch_to_hz(self.pitch)
                * RANGES[libm::roundf(self.params[OSC1_RANGE]).clamp(0.0, 5.0) as usize]
        }
    }

    /// [`TELEMETRY`] values: the cutoff in Hz (contour, tracking and
    /// modulation included) and the loudness contour. Nothing while silent.
    fn telemetry(&self, out: &mut [f32]) -> usize {
        if self.amp_env.is_idle() {
            return 0;
        }
        let values = [self.cutoff_hz, self.amp_env.value()];
        let n = values.len().min(out.len());
        out[..n].copy_from_slice(&values[..n]);
        n
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        if self.params[..] != ctx.params[..] {
            self.params.copy_from_slice(ctx.params);
            self.apply_params();
        }
        for (s, &i) in self.smoothers.iter_mut().zip(&SMOOTHED) {
            s.set_target(ctx.params[i]);
        }
        self.output_level.set_target(ctx.params[LEVEL]);
        let transport = *ctx.transport;
        if transport.restarted {
            self.lfo_phase = 0.0;
        }
        self.frame = transport.frame;
        let events = ctx.events;
        let out = &mut *ctx.outputs[0];
        segments(ctx.frames, events, |seg| match seg {
            Segment::Render { start, end } => {
                self.frame = transport.frame + start as u64;
                self.render(&mut out[start..end], &transport);
            }
            Segment::Event(e) => self.event(e),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec;
    use std::vec::Vec;

    const SR: f32 = 48_000.0;

    fn synth() -> Mono {
        let mut m = Mono::new();
        m.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: 128,
        });
        m
    }

    fn run(m: &mut Mono, ms: f32) -> Vec<f32> {
        let mut buf = vec![0.0; (ms * 0.001 * SR) as usize];
        m.render(&mut buf, &Transport::default());
        buf
    }

    #[test]
    fn low_note_priority_keeps_the_lower_key_and_single_triggers() {
        let mut m = synth();
        m.note_on(0.0, 1.0);
        run(&mut m, 200.0);
        let level = m.amp_env.value();
        m.note_on(1.0, 1.0); // higher key while the low one is held
        assert_eq!(m.target, 0.0, "low note wins");
        m.note_off(0.0);
        assert_eq!(m.target, 1.0, "the remaining key sounds");
        run(&mut m, 5.0);
        assert!(
            m.amp_env.value() <= level + 1.0e-3,
            "no restart: single trigger"
        );
        m.params[PRIORITY] = 1.0;
        m.note_on(-1.0, 1.0);
        assert_eq!(m.target, -1.0, "last note wins");
    }

    #[test]
    fn glide_covers_95_percent_in_its_time_on_every_note() {
        let mut m = synth();
        m.params[GLIDE] = 300.0;
        m.note_on(0.0, 1.0);
        run(&mut m, 50.0);
        m.note_off(0.0);
        run(&mut m, 50.0);
        // A detached note still glides from where the pitch was.
        m.note_on(1.0, 1.0);
        run(&mut m, 300.0);
        assert!((m.pitch - 0.95).abs() < 0.01, "{}", m.pitch);
    }

    #[test]
    fn osc3_off_the_keys_holds_its_pitch() {
        let mut m = synth();
        m.params[OSC3_KEYS] = 0.0;
        m.params[OSC3_RANGE] = 0.0; // Lo
        m.params[DRIFT] = 0.0;
        m.note_on(1.0, 1.0);
        run(&mut m, 10.0);
        let first = m.vcos[2].hz;
        m.note_off(1.0);
        m.note_on(-1.0, 1.0);
        run(&mut m, 10.0);
        assert_eq!(m.vcos[2].hz, first, "two octaves apart, same LFO rate");
        // Lo at C4 with the default −0.06 semitone tune: about 2 Hz.
        assert!((first - 2.037).abs() < 0.005, "{first}");
        let c3 = math::pitch_to_hz(-1.0);
        assert!((m.vcos[0].hz - c3).abs() < 0.5, "osc 1 follows the key");
    }

    /// Fundamental amplitude at 110 Hz with both oscillators (saws) at
    /// mixer level `mix`, through an open filter.
    fn fundamental(mix: f32) -> f64 {
        let mut m = synth();
        m.params[OSC1_LEVEL] = mix;
        m.params[OSC2_LEVEL] = mix;
        m.params[OSC2_TUNE] = 0.0;
        m.params[CUTOFF] = 18_000.0;
        m.params[EMPHASIS] = 0.0;
        m.params[CONTOUR] = 0.0;
        m.params[KEY_TRACK] = 0.0;
        m.params[DRIFT] = 0.0;
        m.params[A_SUSTAIN] = 1.0;
        m.reset(&m.params.clone());
        m.note_on(-1.25, 1.0); // A2 = 110 Hz
        run(&mut m, 500.0);
        let x = run(&mut m, 1_000.0); // 110 whole periods
        let w = core::f64::consts::TAU * 110.0 / f64::from(SR);
        let (mut a, mut b) = (0.0f64, 0.0f64);
        for (i, s) in x.iter().enumerate() {
            a += f64::from(*s) * (w * i as f64).sin();
            b += f64::from(*s) * (w * i as f64).cos();
        }
        (a * a + b * b).sqrt()
    }

    #[test]
    fn mixer_levels_overload_into_compression() {
        let db = |a: f32, b: f32| 20.0 * (fundamental(b) / fundamental(a)).log10();
        // Quiet levels are nearly linear: doubling is close to +6 dB.
        let quiet = db(0.05, 0.1);
        assert!((quiet - 6.02).abs() < 0.3, "{quiet}");
        // Two oscillators at full overload the mixer: doubling gains less.
        let loud = db(0.5, 1.0);
        assert!(loud < 4.5, "{loud}");
    }

    #[test]
    fn full_loop_stays_bounded_and_release_reaches_silence() {
        let mut m = synth();
        m.params[LOOP] = 1.0;
        m.params[EMPHASIS] = 1.0;
        m.reset(&m.params.clone());
        m.note_on(-2.0, 1.0);
        let held = run(&mut m, 2_000.0);
        assert!(held.iter().all(|s| s.is_finite() && s.abs() < 2.0));
        m.note_off(-2.0);
        run(&mut m, 200.0);
        let tail = run(&mut m, 100.0);
        assert!(tail.iter().all(|s| s.abs() < 1.0e-6));
    }

    /// Plays `frames` through `process` in blocks of `block` with the
    /// transport running at 120 BPM: one note held throughout.
    fn play(m: &mut Mono, frames: usize, block: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames];
        let params = m.params;
        let on = [Event::new(
            0,
            EventKind::NoteOn {
                id: confu_sdk::NoteId(0),
                pitch: -1.0,
                velocity: 1.0,
            },
        )];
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
            let mut buf = [&mut out[frame..frame + n]];
            let mut q = confu_sdk::EventQueue::new();
            m.process(&mut ProcessContext {
                connected_inputs: 0,
                frames: n,
                params: &params,
                events: if frame == 0 { &on } else { &[] },
                events_out: &mut q,
                transport: &transport,
                inputs: &[],
                outputs: &mut buf,
            });
            frame += n;
        }
        out
    }

    fn base() -> Mono {
        let mut m = synth();
        m.params[DRIFT] = 0.0;
        m.reset(&m.params.clone());
        m
    }

    #[test]
    fn velocity_off_ignores_velocity_and_on_takes_from_soft_notes() {
        let render = |vel_loudness: f32, velocity: f32| {
            let mut m = base();
            m.params[VEL_LOUDNESS] = vel_loudness;
            m.reset(&m.params.clone());
            m.note_on(-1.0, velocity);
            run(&mut m, 300.0)
        };
        assert_eq!(
            render(0.0, 0.3),
            render(0.0, 1.0),
            "v1 behaviour: velocity-blind"
        );
        let peak = |x: &[f32]| x.iter().fold(0.0f32, |a, s| a.max(s.abs()));
        let ratio = peak(&render(1.0, 0.5)) / peak(&render(1.0, 1.0));
        assert!((ratio - 0.5).abs() < 0.05, "{ratio}");
    }

    #[test]
    fn retrig_restarts_the_contours_on_a_new_key_and_legato_does_not() {
        for (retrigger, restarts) in [(0.0, false), (1.0, true)] {
            let mut m = base();
            m.params[RETRIGGER] = retrigger;
            m.params[F_SUSTAIN] = 0.0;
            m.params[F_DECAY] = 50.0;
            m.reset(&m.params.clone());
            m.note_on(-1.0, 1.0);
            run(&mut m, 400.0);
            assert!(m.filter_env.value() < 0.01);
            m.note_on(-0.5, 1.0);
            run(&mut m, 10.0);
            assert_eq!(
                m.filter_env.value() > 0.5,
                restarts,
                "retrigger {retrigger}"
            );
        }
    }

    #[test]
    fn bend_moves_the_keyed_oscillators_by_its_range() {
        let mut m = base();
        m.params[BEND] = 1.0;
        m.params[BEND_RANGE] = 1.0; // 2 semitones
        m.reset(&m.params.clone());
        m.note_on(0.0, 1.0);
        run(&mut m, 50.0);
        let up = math::pitch_to_hz(2.0 / 12.0);
        assert!((m.vcos[0].hz - up).abs() < 0.05, "{} vs {up}", m.vcos[0].hz);
    }

    #[test]
    fn the_filter_contour_as_source_a_opens_the_filter_with_the_contour() {
        let cutoff_at_peak = |amount: f32| {
            let mut m = base();
            m.params[MOD_A] = 1.0;
            m.params[MOD_FILTER] = 1.0;
            m.params[MOD_AMOUNT] = amount;
            m.params[CONTOUR] = 0.0;
            m.params[F_ATTACK] = 1.0;
            m.reset(&m.params.clone());
            m.note_on(-1.0, 1.0);
            run(&mut m, 3.0);
            m.cutoff_hz
        };
        let ratio = cutoff_at_peak(1.0) / cutoff_at_peak(0.0);
        // Contour at its peak (~1) times three octaves of filter modulation.
        assert!(ratio > 6.0 && ratio < 8.5, "{ratio}");
    }

    #[test]
    fn sample_and_hold_steps_once_per_lfo_cycle() {
        let mut m = base();
        m.params[MOD_B] = 2.0;
        m.params[MOD_MIX] = 1.0;
        m.params[MOD_AMOUNT] = 1.0;
        m.params[LFO_RATE] = 10.0;
        m.reset(&m.params.clone());
        m.note_on(-1.0, 1.0);
        let mut seen = Vec::new();
        for _ in 0..1_000 {
            run(&mut m, 1.0);
            seen.push(m.modulation);
        }
        let steps = seen.windows(2).filter(|w| w[0] != w[1]).count();
        // One second at 10 Hz: ten holds (the first may start mid-cycle).
        assert!((9..=11).contains(&steps), "{steps}");
    }

    #[test]
    fn a_synced_lfo_is_identical_at_any_block_size() {
        let make = || {
            let mut m = base();
            m.params[MOD_B] = 1.0;
            m.params[MOD_MIX] = 1.0;
            m.params[MOD_AMOUNT] = 0.7;
            m.params[MOD_FILTER] = 1.0;
            m.params[LFO_SYNC] = 4.0; // 1/8
            m.reset(&m.params.clone());
            m
        };
        let a = play(&mut make(), 48_000, 128);
        let b = play(&mut make(), 48_000, 37);
        assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
        assert!(a.iter().any(|s| s.abs() > 0.01));
    }
}
