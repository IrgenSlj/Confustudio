//! `confu.acid`: a monophonic bass voice with a diode ladder, accent and
//! slide.
//!
//! One band-limited oscillator (saw, or a square that shares its AC
//! coupling and therefore its droop) → a coupling high-pass → the
//! [`DiodeLadder`] at 2× → a gate-driven amplifier. What makes the
//! instrument is how notes interact:
//!
//! - **Slide.** A note that arrives while another is held (an overlapping
//!   gate, as from a step whose length reaches the next one) glides there
//!   along a one-pole on pitch and retriggers nothing. Slide is the time
//!   to cover 95% of the interval (three time constants). The default
//!   60 ms is the classic circuit's ≈22 ms RC.
//! - **Accent.** A step locks `accented` to On (the document turns a
//!   step's accent flag into that lock). An accented note forces the
//!   filter envelope to its shortest decay, lifts the amplifier with the
//!   envelope, and charges a "sweep" capacitor that adds cutoff. The
//!   capacitor charges only during accents and drains slowly, so
//!   consecutive accents stack and the cutoff climbs. Resonance slows
//!   both the charge and the drain, which makes the climb longer and more
//!   audible, as in the original circuit.
//! - **Env Mod** sweeps up to four octaves above the cutoff, and also pulls
//!   the resting cutoff down by up to one octave. Players of the original
//!   expect that interaction.
//!
//! Velocity is ignored on purpose: accent is the dynamic.

use confu_dsp::{
    diode::DiodeLadder,
    filter::OnePole,
    math,
    osc::{self, Oscillator, Waveform},
    oversample::{self, Oversampler2x},
    saturate::DcBlocker,
    smooth::Smoother,
};
use confu_sdk::{
    Block, Curve, Event, EventKind, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page,
    ParamDescriptor, PortDescriptor, PortKind, PrepareContext, ProcessContext, Segment, Smoothing,
    Unit, segments,
};

/// Samples between pitch and filter updates.
pub const CONTROL_RATE: u32 = 8;

const WAVEFORM: usize = 0;
const TUNING: usize = 1;
const CUTOFF: usize = 2;
const RESONANCE: usize = 3;
const ENV_MOD: usize = 4;
const DECAY: usize = 5;
const ACCENT: usize = 6;
const SLIDE: usize = 7;
const LEVEL: usize = 8;
const ACCENTED: usize = 9;
const VOICING: usize = 10;

/// Nominal filter branch time constants from the sweep resistor and capacitor.
const ACCENT_CHARGE_MIN_S: f32 = 0.047;
const ACCENT_CHARGE_TRAVEL_S: f32 = 0.10;
const ACCENT_DRAIN_S: f32 = 0.10;
/// 47 kΩ into 33 nF in the amplifier accent branch.
const ACCENT_AMP_S: f32 = 0.001551;
/// Provisional normalized minimum envelope depth in the circuit voicing.
const ENV_MOD_FLOOR: f32 = 0.075;

/// Octaves Env Mod sweeps above the cutoff at full envelope.
pub const ENV_SPAN: f32 = 4.0;
/// Octaves Env Mod pulls the resting cutoff down at full Env Mod.
pub const ENV_DROP: f32 = 1.0;
/// Filter decay of an accented note, in ms (the shortest Decay).
pub const ACCENT_DECAY_MS: f32 = 200.0;
/// Octaves of cutoff a fully charged sweep capacitor adds.
pub const SWEEP_SPAN: f32 = 2.5;
/// Amplifier lift of an accented note at full Accent (×, at the envelope peak).
pub const ACCENT_LIFT: f32 = 1.0;
/// The amplifier's fixed decay time constant, in seconds, and its release.
const AMP_DECAY_S: f32 = 1.2;
const AMP_RELEASE_S: f32 = 0.004;
const AMP_ATTACK_S: f32 = 0.0015;
/// Coupling high-pass before the filter, in Hz.
const COUPLING_HZ: f32 = 44.0;
/// Most notes held at once (last-note priority).
const HELD: usize = 8;
/// Output gain: matches `confu.synth`'s single-note level.
const OUTPUT: f32 = 0.55;
/// Resonance makeup per unit of loop gain. Measured loudness falls as
/// 1 / (1 + 0.27·k) on a bass line; 0.22 restores it to within 2 dB, so full
/// resonance still dips slightly, as players expect.
const MAKEUP: f32 = 0.22;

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

const PARAMS: [ParamDescriptor; 11] = [
    ParamDescriptor {
        labels: &["Saw", "Square"],
        ..param(
            "waveform",
            "Waveform",
            Unit::None,
            (0.0, 1.0, 0.0),
            Curve::Stepped(2),
            Smoothing::None,
        )
    },
    param(
        "tuning",
        "Tuning",
        Unit::Semitones,
        (-12.0, 12.0, 0.0),
        Curve::Linear,
        Smoothing::None,
    ),
    param(
        "cutoff",
        "Cutoff",
        Unit::Hz,
        (60.0, 6_000.0, 500.0),
        Curve::Exponential,
        Smoothing::Exponential { ms: 8.0 },
    ),
    param(
        "resonance",
        "Resonance",
        Unit::Percent,
        (0.0, 1.0, 0.6),
        Curve::Linear,
        Smoothing::Exponential { ms: 8.0 },
    ),
    param(
        "env_mod",
        "Env Mod",
        Unit::Percent,
        (0.0, 1.0, 0.5),
        Curve::Linear,
        Smoothing::Exponential { ms: 8.0 },
    ),
    param(
        "decay",
        "Decay",
        Unit::Ms,
        (ACCENT_DECAY_MS, 2_500.0, 600.0),
        Curve::Exponential,
        Smoothing::None,
    ),
    param(
        "accent",
        "Accent",
        Unit::Percent,
        (0.0, 1.0, 0.6),
        Curve::Linear,
        Smoothing::None,
    ),
    param(
        "slide",
        "Slide",
        Unit::Ms,
        (20.0, 300.0, 60.0),
        Curve::Exponential,
        Smoothing::None,
    ),
    param(
        "level",
        "Level",
        Unit::Percent,
        (0.0, 1.0, 0.7),
        Curve::Fader,
        Smoothing::Linear { ms: 10.0 },
    ),
    ParamDescriptor {
        labels: &["Off", "On"],
        ..param(
            "accented",
            "Accent Note",
            Unit::None,
            (0.0, 1.0, 0.0),
            Curve::Stepped(2),
            Smoothing::None,
        )
    },
    ParamDescriptor {
        labels: &["Original", "Circuit"],
        ..param(
            "voicing",
            "Voicing",
            Unit::None,
            (0.0, 1.0, 0.0),
            Curve::Stepped(2),
            Smoothing::None,
        )
    },
];

const OUTPUTS: [PortDescriptor; 1] = [PortDescriptor {
    id: "out",
    name: "Out",
    kind: PortKind::Audio,
    channels: 1,
}];

/// Descriptor for `confu.acid`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.acid",
    name: "AcidLove",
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
            "waveform",
            "tuning",
            "cutoff",
            "resonance",
            "env_mod",
            "decay",
            "accent",
            "level",
        ],
        pages: &[
            Page {
                name: "Voice",
                params: &["tuning", "slide", "waveform", "voicing"],
            },
            Page {
                name: "Filter",
                params: &["cutoff", "resonance", "env_mod", "decay"],
            },
            Page {
                name: "Accent",
                params: &["accent", "accented"],
            },
            Page {
                name: "Output",
                params: &["level"],
            },
        ],
    },
};

/// One-pole coefficient for time constant `tau` seconds at `rate` Hz.
fn coefficient(tau: f32, rate: f32) -> f32 {
    1.0 - math::exp(-1.0 / (tau.max(1.0e-5) * rate))
}

/// The capacitor can only charge through the diode. Its discharge path is
/// independent of the VCA and continues when the instrument goes quiet.
#[derive(Debug, Default)]
struct AccentCircuit {
    cap: f32,
    amp: f32,
    sweep: f32,
}

impl AccentCircuit {
    fn tick(&mut self, input: f32, resonance: f32, charge: f32, drain: f32, amp: f32) {
        self.cap += if input > self.cap {
            (input - self.cap) * charge
        } else {
            -self.cap * drain
        };
        self.amp += (input - self.amp) * amp;
        if input == 0.0 {
            if self.cap < 1e-8 {
                self.cap = 0.0;
            }
            if self.amp < 1e-8 {
                self.amp = 0.0;
            }
        }
        // The dry end follows the shared envelope. The other end reads
        // mostly from the capacitor. These are normalized CV weights.
        self.sweep = (1.0 - resonance) * 0.66 * input + resonance * 2.8 * self.cap;
    }
}

fn envelope_octaves(env_mod: f32, envelope: f32, circuit: bool) -> f32 {
    let depth = if circuit {
        ENV_MOD_FLOOR + (1.0 - ENV_MOD_FLOOR) * env_mod
    } else {
        env_mod
    };
    depth * (ENV_SPAN * envelope - ENV_DROP)
}

/// The acid bass voice.
#[derive(Debug)]
pub struct Acid {
    params: [f32; PARAMS.len()],
    smoothers: [Smoother; 4], // cutoff, resonance, env mod, level
    sample_rate: f32,
    control: u32,
    osc: Oscillator,
    coupling: OnePole,
    ladder: DiodeLadder,
    oversampler: Oversampler2x,
    dc: DcBlocker,
    /// Held pitches, oldest first; the last one sounds.
    held: [f32; HELD],
    held_len: usize,
    /// Pitch in octaves: where it is heading and where it sounds.
    target: f32,
    pitch: f32,
    /// The note in force is accented.
    accented: bool,
    /// Filter envelope, 1 at a note's start, and its per-sample decay factor.
    filter_env: f32,
    filter_decay: f32,
    /// Accent sweep capacitor, `0..=1`.
    sweep: f32,
    accent_circuit: AccentCircuit,
    /// Amplifier: level, gate, and the per-sample coefficients.
    amp: f32,
    gate: bool,
    attacking: bool,
    /// The cutoff in force, for displays.
    cutoff_hz: f32,
}

impl Default for Acid {
    fn default() -> Self {
        Self::new()
    }
}

const SMOOTHED: [usize; 4] = [CUTOFF, RESONANCE, ENV_MOD, LEVEL];

impl Acid {
    /// A silent voice at default params.
    pub fn new() -> Self {
        let mut s = Self {
            params: PARAMS.map(|p| p.default),
            smoothers: SMOOTHED
                .map(|i| Smoother::new(PARAMS[i].smoothing, PARAMS[i].default, 48_000.0)),
            sample_rate: 48_000.0,
            control: 0,
            osc: Oscillator::new(Waveform::Saw),
            coupling: OnePole::default(),
            ladder: DiodeLadder::default(),
            oversampler: Oversampler2x::new(),
            dc: DcBlocker::default(),
            held: [0.0; HELD],
            held_len: 0,
            target: 0.0,
            pitch: 0.0,
            accented: false,
            filter_env: 0.0,
            filter_decay: 0.0,
            sweep: 0.0,
            accent_circuit: AccentCircuit::default(),
            amp: 0.0,
            gate: false,
            attacking: false,
            cutoff_hz: 0.0,
        };
        s.apply_params();
        s
    }

    fn apply_params(&mut self) {
        self.osc.set_waveform(if self.params[WAVEFORM] >= 0.5 {
            Waveform::Pulse
        } else {
            Waveform::Saw
        });
        self.osc.set_pulse_width(0.5);
        self.coupling.set(COUPLING_HZ, self.sample_rate);
    }

    /// Per-sample factor for a decay reaching 1% after `ms`.
    fn decay_factor(&self, ms: f32) -> f32 {
        // ln(100) = 4.6052: the decay reaches 1% after `ms`.
        math::exp(-4.605_170_2 / (ms.max(1.0) * 0.001 * self.sample_rate))
    }

    fn note_on(&mut self, pitch: f32) {
        let legato = self.held_len > 0;
        if self.held_len == HELD {
            self.held.copy_within(1.., 0);
            self.held_len -= 1;
        }
        self.held[self.held_len] = pitch;
        self.held_len += 1;
        self.target = pitch;
        // The accent lock lands before the note (locks sort first).
        self.accented = self.params[ACCENTED] >= 0.5;
        if legato {
            // Slide: no retrigger, the pitch glides.
            return;
        }
        self.pitch = pitch;
        let ms = if self.accented {
            ACCENT_DECAY_MS
        } else {
            self.params[DECAY]
        };
        self.filter_decay = self.decay_factor(ms);
        self.filter_env = 1.0;
        self.gate = true;
        self.attacking = true;
        self.control = 0;
    }

    fn note_off(&mut self, pitch: f32) {
        let Some(i) = self.held[..self.held_len].iter().rposition(|&p| p == pitch) else {
            return;
        };
        self.held.copy_within(i + 1..self.held_len, i);
        self.held_len -= 1;
        match self.held[..self.held_len].last() {
            // Back to a note still held: slide there.
            Some(&p) => self.target = p,
            None => self.gate = false,
        }
    }

    fn tick_amp(&mut self, attack: f32, amp_decay: f32, release: f32) {
        if self.gate {
            if self.attacking {
                self.amp += (1.0 - self.amp) * attack * 4.0;
                if self.amp >= 0.999 {
                    self.amp = 1.0;
                    self.attacking = false;
                }
            } else {
                self.amp -= self.amp * amp_decay;
            }
        } else {
            self.amp -= self.amp * release;
            if self.amp < 1.0e-6 {
                self.amp = 0.0;
            }
        }
    }

    fn tick_sweep(&mut self, accent: f32, charge: f32, drain: f32) {
        let accent_signal = if self.accented && self.gate {
            accent * self.filter_env
        } else {
            0.0
        };
        let rate = if accent_signal > self.sweep {
            charge
        } else {
            drain
        };
        self.sweep += (accent_signal - self.sweep) * rate;
    }

    fn accent_in(&self) -> f32 {
        if self.accented && self.gate {
            self.params[ACCENT] * self.filter_env
        } else {
            0.0
        }
    }

    fn envelope_gain(&self, circuit: bool, accent: f32) -> f32 {
        if circuit {
            self.amp + ACCENT_LIFT * self.accent_circuit.amp
        } else {
            self.amp * self.accent_lift(accent)
        }
    }

    fn accent_lift(&self, accent: f32) -> f32 {
        if self.accented {
            1.0 + ACCENT_LIFT * accent * self.filter_env
        } else {
            1.0
        }
    }

    fn event(&mut self, e: &Event) {
        match e.kind {
            EventKind::NoteOn {
                pitch, velocity, ..
            } if velocity > 0.0 => self.note_on(pitch),
            EventKind::NoteOn { pitch, .. } | EventKind::NoteOff { pitch, .. } => {
                self.note_off(pitch)
            }
            EventKind::AllNotesOff => {
                self.held_len = 0;
                self.gate = false;
            }
            // Params are applied by the host; per-note ids arrive with M6.
            _ => {}
        }
    }

    fn render(&mut self, out: &mut [f32]) {
        let sr = self.sample_rate;
        let resonance_now = self.params[RESONANCE];
        let circuit = self.params[VOICING] >= 0.5;
        let slide = coefficient(self.params[SLIDE] * 0.001 / 3.0, sr);
        let attack = coefficient(AMP_ATTACK_S, sr);
        let amp_decay = coefficient(AMP_DECAY_S, sr);
        let release = coefficient(AMP_RELEASE_S, sr);
        // The sweep capacitor: resonance slows both its charge and its drain.
        let charge = coefficient(
            if circuit {
                ACCENT_CHARGE_MIN_S + ACCENT_CHARGE_TRAVEL_S * resonance_now
            } else {
                0.01 + 0.04 * resonance_now
            },
            sr,
        );
        let drain = coefficient(
            if circuit {
                ACCENT_DRAIN_S
            } else {
                0.25 + 0.75 * resonance_now
            },
            sr,
        );
        let accent_amp = if circuit {
            coefficient(ACCENT_AMP_S, sr)
        } else {
            0.0
        };
        let accent = self.params[ACCENT];
        let tuning = self.params[TUNING] / 12.0;
        for sample in out {
            let [cutoff, resonance, env_mod, level] = self.smoothers.each_mut().map(Smoother::tick);
            if !self.gate && self.amp == 0.0 && (!circuit || self.accent_circuit.amp == 0.0) {
                if circuit && self.accent_circuit.cap > 0.0 {
                    self.accent_circuit
                        .tick(0.0, resonance, charge, drain, accent_amp);
                }
                *sample = self.dc.tick(0.0);
                continue;
            }
            // Pitch: a one-pole glide, snapped to the note within 0.1 cent
            // (f32 cannot creep the last ulps of an octave value).
            let gap = self.target - self.pitch;
            self.pitch = if gap.abs() < 1.0e-4 {
                self.target
            } else {
                self.pitch + gap * slide
            };
            // Envelopes.
            self.filter_env *= self.filter_decay;
            if circuit {
                self.accent_circuit
                    .tick(self.accent_in(), resonance, charge, drain, accent_amp);
            } else {
                self.tick_sweep(accent, charge, drain);
            }
            self.tick_amp(attack, amp_decay, release);
            if self.control == 0 {
                let sweep = if circuit {
                    self.accent_circuit.sweep
                } else {
                    self.sweep
                };
                let octaves =
                    envelope_octaves(env_mod, self.filter_env, circuit) + SWEEP_SPAN * sweep;
                self.cutoff_hz = (cutoff * math::exp2(octaves)).clamp(20.0, 20_000.0);
                self.ladder.set(self.cutoff_hz, resonance, 2.0 * sr);
                self.osc
                    .set_frequency(math::pitch_to_hz(self.pitch + tuning), sr);
            }
            self.control = (self.control + 1) % CONTROL_RATE;
            let x = self.coupling.highpass(self.osc.tick());
            let ladder = &mut self.ladder;
            let y = self.oversampler.process(x, |s| ladder.tick(s));
            let makeup = 1.0 + MAKEUP * resonance * DiodeLadder::MAX_FEEDBACK;
            *sample = if circuit {
                self.dc
                    .tick(OUTPUT * level * makeup * self.envelope_gain(true, accent) * y)
            } else {
                let lift = self.accent_lift(accent);
                self.dc.tick(OUTPUT * level * makeup * self.amp * lift * y)
            };
        }
    }
}

/// Gain in dB at `freq_hz` of the filter with the envelope at `env` (`0`
/// resting, `1` at a note's start), resonance makeup included: what the
/// screen draws. `params` are the module's values.
pub fn filter_response_db(params: &[f32], env: f32, freq_hz: f32, sample_rate: f32) -> f32 {
    let octaves = envelope_octaves(params[ENV_MOD], env, params[VOICING] >= 0.5);
    let cutoff = (params[CUTOFF] * math::exp2(octaves)).clamp(20.0, 20_000.0);
    response_at_cutoff(params, cutoff, freq_hz, sample_rate)
}

/// Filter response at an already computed cutoff, including resonance makeup.
pub fn response_at_cutoff(params: &[f32], cutoff: f32, freq_hz: f32, sample_rate: f32) -> f32 {
    let resonance = params[RESONANCE];
    let makeup = 1.0 + MAKEUP * resonance * DiodeLadder::MAX_FEEDBACK;
    DiodeLadder::response_db(cutoff, resonance, freq_hz, sample_rate) + math::gain_to_db(makeup)
}

/// Maximum cutoff during the first 200 ms of a held accented note, with
/// the sweep capacitor discharged. Repeated accents can charge it further.
pub fn accent_peak_cutoff(params: &[f32], sample_rate: f32) -> f32 {
    let mut voice = Acid::new();
    voice.sample_rate = sample_rate;
    voice.params.copy_from_slice(params);
    voice.params[ACCENTED] = 1.0;
    voice.note_on(0.0);
    let circuit = params[VOICING] >= 0.5;
    let resonance = params[RESONANCE];
    let charge = coefficient(
        if circuit {
            ACCENT_CHARGE_MIN_S + ACCENT_CHARGE_TRAVEL_S * resonance
        } else {
            0.01 + 0.04 * resonance
        },
        sample_rate,
    );
    let drain = coefficient(
        if circuit {
            ACCENT_DRAIN_S
        } else {
            0.25 + 0.75 * resonance
        },
        sample_rate,
    );
    let amp = coefficient(ACCENT_AMP_S, sample_rate);
    let mut peak = f32::NEG_INFINITY;
    for sample in 0..(ACCENT_DECAY_MS * 0.001 * sample_rate) as usize {
        voice.filter_env *= voice.filter_decay;
        if circuit {
            voice
                .accent_circuit
                .tick(voice.accent_in(), resonance, charge, drain, amp);
        } else {
            voice.tick_sweep(params[ACCENT], charge, drain);
        }
        if sample % CONTROL_RATE as usize == 0 {
            let sweep = if circuit {
                voice.accent_circuit.sweep
            } else {
                voice.sweep
            };
            let octaves =
                envelope_octaves(params[ENV_MOD], voice.filter_env, circuit) + SWEEP_SPAN * sweep;
            peak = peak.max(octaves);
        }
    }
    (params[CUTOFF] * math::exp2(peak)).clamp(20.0, 20_000.0)
}

/// Peak amplifier envelope per bin for a single key held, then released.
/// Includes Accent Note's amplifier lift and excludes filter and output gain.
pub fn amp_curve(params: &[f32], hold_ms: f32, seconds: f32, out: &mut [f32]) {
    const RATE: f32 = 48_000.0;
    let mut voice = Acid::new();
    voice.params.copy_from_slice(params);
    voice.note_on(0.0);
    let attack = coefficient(AMP_ATTACK_S, RATE);
    let decay = coefficient(AMP_DECAY_S, RATE);
    let release = coefficient(AMP_RELEASE_S, RATE);
    let circuit = params[VOICING] >= 0.5;
    let accent_amp = coefficient(ACCENT_AMP_S, RATE);
    let total = (seconds * RATE) as usize;
    let release_at = (hold_ms * 0.001 * RATE) as usize;
    let columns = out.len().max(1);
    let mut sample = 0;
    for (column, level) in out.iter_mut().enumerate() {
        let end = (column + 1) * total / columns;
        let mut peak = 0.0_f32;
        while sample < end {
            if sample == release_at {
                voice.note_off(0.0);
            }
            voice.filter_env *= voice.filter_decay;
            voice.tick_amp(attack, decay, release);
            if circuit {
                voice.accent_circuit.amp +=
                    (voice.accent_in() - voice.accent_circuit.amp) * accent_amp;
            }
            peak = peak.max(voice.envelope_gain(circuit, params[ACCENT]));
            sample += 1;
        }
        *level = peak;
    }
}

/// Values [`Acid`] writes from [`Module::telemetry`].
pub const TELEMETRY: usize = 3;

impl Module for Acid {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn latency_frames(&self) -> usize {
        osc::LATENCY + oversample::LATENCY_2X
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        self.dc.set(20.0, ctx.sample_rate);
        self.smoothers =
            SMOOTHED.map(|i| Smoother::new(PARAMS[i].smoothing, self.params[i], ctx.sample_rate));
        self.apply_params();
    }

    fn reset(&mut self, params: &[f32]) {
        self.params.copy_from_slice(params);
        for (s, &i) in self.smoothers.iter_mut().zip(&SMOOTHED) {
            s.reset(params[i]);
        }
        self.osc.reset(0.0);
        self.coupling.reset();
        self.ladder.reset();
        self.oversampler.reset();
        self.dc.reset();
        self.held_len = 0;
        self.target = 0.0;
        self.pitch = 0.0;
        self.accented = false;
        self.filter_env = 0.0;
        self.sweep = 0.0;
        self.accent_circuit = AccentCircuit::default();
        self.amp = 0.0;
        self.gate = false;
        self.attacking = false;
        self.control = 0;
        self.apply_params();
    }

    fn display_pitch(&self) -> f32 {
        if self.amp > 0.0 {
            math::pitch_to_hz(self.pitch + self.params[TUNING] / 12.0)
        } else {
            0.0
        }
    }

    /// [`TELEMETRY`] values: the cutoff in Hz (envelope and sweep included),
    /// the amplifier level and the sweep capacitor's charge. Nothing while
    /// silent.
    fn telemetry(&self, out: &mut [f32]) -> usize {
        if self.amp == 0.0 {
            return 0;
        }
        let sweep = if self.params[VOICING] >= 0.5 {
            self.accent_circuit.cap
        } else {
            self.sweep
        };
        let values = [self.cutoff_hz, self.amp, sweep];
        let n = values.len().min(out.len());
        out[..n].copy_from_slice(&values[..n]);
        n
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        if self.params[..] != ctx.params[..] {
            if self.params[VOICING] != ctx.params[VOICING] {
                self.accent_circuit = AccentCircuit::default();
                self.sweep = 0.0;
            }
            self.params.copy_from_slice(ctx.params);
            self.apply_params();
        }
        for (s, &i) in self.smoothers.iter_mut().zip(&SMOOTHED) {
            s.set_target(ctx.params[i]);
        }
        let events = ctx.events;
        let out = &mut *ctx.outputs[0];
        segments(ctx.frames, events, |seg| match seg {
            Segment::Render { start, end } => self.render(&mut out[start..end]),
            Segment::Event(e) => self.event(e),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec;

    const SR: f32 = 48_000.0;

    fn voice() -> Acid {
        let mut a = Acid::new();
        a.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: 128,
        });
        a
    }

    fn run(a: &mut Acid, ms: f32) -> f32 {
        let mut buf = vec![0.0; (ms * 0.001 * SR) as usize];
        a.render(&mut buf);
        buf.iter().fold(0.0f32, |m, s| m.max(s.abs()))
    }

    #[test]
    fn an_overlapping_note_slides_without_retriggering() {
        let mut a = voice();
        a.note_on(0.0);
        run(&mut a, 300.0);
        let env_before = a.filter_env;
        a.note_on(1.0); // an octave up, the first still held
        assert_eq!(a.filter_env, env_before, "no retrigger");
        // Slide (60 ms) covers 95% of the interval in its time.
        run(&mut a, 60.0);
        let covered = a.pitch;
        assert!((covered - 0.95).abs() < 0.01, "covered {covered}");
        run(&mut a, 200.0);
        assert_eq!(a.pitch, 1.0, "lands exactly");
        // Releasing the upper note slides back to the held one.
        a.note_off(1.0);
        assert_eq!(a.target, 0.0);
        assert!(a.gate);
    }

    #[test]
    fn a_detached_note_jumps_and_retriggers() {
        let mut a = voice();
        a.note_on(0.0);
        run(&mut a, 100.0);
        a.note_off(0.0);
        run(&mut a, 20.0);
        a.note_on(1.0);
        assert_eq!(a.pitch, 1.0);
        assert_eq!(a.filter_env, 1.0);
    }

    /// Peak cutoff over a note at 120 BPM sixteenths, accented or not.
    fn step(a: &mut Acid, accented: bool) -> f32 {
        a.params[ACCENTED] = if accented { 1.0 } else { 0.0 };
        a.note_on(0.0);
        let mut peak = 0.0f32;
        for _ in 0..10 {
            run(a, 6.25);
            peak = peak.max(a.cutoff_hz);
        }
        a.note_off(0.0);
        run(a, 62.5);
        peak
    }

    #[test]
    fn consecutive_accents_stack_the_sweep() {
        let mut a = voice();
        a.params[RESONANCE] = 0.8;
        a.params[ACCENT] = 1.0;
        let plain = step(&mut a, false);
        let peaks: std::vec::Vec<f32> = (0..4).map(|_| step(&mut a, true)).collect();
        assert!(peaks[0] > plain, "{peaks:?} vs {plain}");
        for w in peaks.windows(2) {
            assert!(w[1] > w[0], "the sweep climbs: {peaks:?}");
        }
        // A plain step adds no charge: the capacitor drains through it.
        let charged = a.sweep;
        step(&mut a, false);
        assert!(a.sweep < 0.9 * charged, "{} vs {charged}", a.sweep);
    }

    fn circuit_voice(resonance: f32) -> Acid {
        let mut a = voice();
        a.params[VOICING] = 1.0;
        a.params[RESONANCE] = resonance;
        a.params[ACCENT] = 1.0;
        a.params[ENV_MOD] = 0.0;
        a.smoothers[1].reset(resonance);
        a.smoothers[2].reset(0.0);
        a
    }

    #[test]
    fn circuit_resonance_moves_the_sweep_peak_later() {
        let peak_time = |resonance| {
            let mut a = circuit_voice(resonance);
            a.params[ACCENTED] = 1.0;
            a.note_on(0.0);
            let mut peak = (0, 0.0f32);
            for ms in 0..120 {
                run(&mut a, 1.0);
                if a.cutoff_hz > peak.1 {
                    peak = (ms, a.cutoff_hz);
                }
            }
            peak.0
        };
        let direct = peak_time(0.0);
        let delayed = peak_time(1.0);
        assert!(direct < 4, "{direct} ms");
        assert!((25..100).contains(&delayed), "{delayed} ms");
    }

    #[test]
    fn circuit_amplifier_releases_independently_of_the_capacitor() {
        let mut a = circuit_voice(1.0);
        let first = step(&mut a, true);
        let second = step(&mut a, true);
        assert!(second > first, "{second} vs {first}");
        run(&mut a, 160.0);
        assert_eq!(a.accent_circuit.amp, 0.0);
        let charge = a.accent_circuit.cap;
        assert!(charge > 0.0);
        run(&mut a, 100.0);
        assert!((a.accent_circuit.cap / charge - 0.368).abs() < 0.01);
    }

    #[test]
    fn an_accent_uses_the_shortest_decay_and_lifts_the_level() {
        let mut a = voice();
        a.params[DECAY] = 2_500.0;
        a.params[ACCENTED] = 1.0;
        a.note_on(0.0);
        run(&mut a, ACCENT_DECAY_MS);
        assert!((a.filter_env - 0.01).abs() < 0.002, "{}", a.filter_env);
        let mut plain = voice();
        plain.note_on(0.0);
        let mut accented = voice();
        accented.params[ACCENTED] = 1.0;
        accented.params[ACCENT] = 1.0;
        accented.note_on(0.0);
        assert!(run(&mut accented, 30.0) > 1.3 * run(&mut plain, 30.0));
    }

    /// RMS in dB of a one-second line of detached notes.
    fn line_rms_db(resonance: f32) -> f32 {
        let mut a = voice();
        a.params[RESONANCE] = resonance;
        a.smoothers[1].reset(resonance);
        let mut sum = 0.0f64;
        let mut n = 0usize;
        for k in 0..8 {
            a.note_on(-2.0 + (k % 4) as f32 / 12.0);
            let mut buf = vec![0.0; 3_000];
            a.render(&mut buf);
            a.note_off(-2.0 + (k % 4) as f32 / 12.0);
            let mut gap = vec![0.0; 3_000];
            a.render(&mut gap);
            for s in buf.iter().chain(&gap) {
                sum += f64::from(*s) * f64::from(*s);
                n += 1;
            }
        }
        (10.0 * (sum / n as f64).log10()) as f32
    }

    #[test]
    fn resonance_makeup_keeps_the_line_level() {
        let levels = [0.0, 0.3, 0.6, 0.9].map(line_rms_db);
        let (lo, hi) = levels
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
        assert!(hi - lo < 2.5, "{levels:?}");
    }

    #[test]
    fn silence_after_release_is_exact() {
        let mut a = voice();
        a.note_on(0.0);
        run(&mut a, 50.0);
        a.note_off(0.0);
        run(&mut a, 200.0);
        assert_eq!(a.amp, 0.0);
        let mut tail = vec![0.0; 4_800];
        a.render(&mut tail);
        assert!(tail.iter().all(|s| s.abs() < 1.0e-6));
    }
}
