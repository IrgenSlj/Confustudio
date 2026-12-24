//! `confu.synth`: an eight-voice subtractive synthesizer.
//!
//! Per voice: two detuned band-limited oscillators → ladder low-pass with its
//! own decay envelope → ADSR amplifier. Notes start on their exact sample.
//! Filter modulation runs at control rate (every [`CONTROL_RATE`] samples).
//! `bend` and `vibrato` are expression (the joystick): pitch bend in
//! semitones, and a 5.5 Hz vibrato up to half a semitone deep. At zero they
//! leave the pitch exactly as it was.

use confu_dsp::{
    env::Adsr,
    filter::Ladder,
    math,
    osc::{self, Oscillator, Waveform},
    saturate::DcBlocker,
    smooth::Smoother,
    voice::{Fade, Start, Voices},
};
use confu_sdk::{
    Block, Curve, Event, EventKind, Expr, Family, Module, ModuleDescriptor, ModuleKind, Notch,
    NoteId, Page, ParamDescriptor, PortDescriptor, PortKind, PrepareContext, ProcessContext,
    Segment, Smoothing, Transport, Unit, segments,
};

/// Voices.
pub const VOICES: usize = 8;
/// Samples between filter updates.
pub const CONTROL_RATE: u32 = 16;
/// How fast a note's own bend and level follow their expression: quick
/// enough for a finger's vibrato, slow enough that touch steps never zip.
const EXPRESSION_MS: f32 = 12.0;

const WAVEFORM: usize = 0;
const PULSE_WIDTH: usize = 1;
const DETUNE: usize = 2;
const CUTOFF: usize = 3;
const RESONANCE: usize = 4;
const ENV_AMOUNT: usize = 5;
const FILTER_DECAY: usize = 6;
const ATTACK: usize = 7;
const DECAY: usize = 8;
const SUSTAIN: usize = 9;
const RELEASE: usize = 10;
const LEVEL: usize = 11;
const BEND: usize = 12;
const VIBRATO: usize = 13;
const GLIDE: usize = 14;
/// Vibrato rate in Hz.
const VIBRATO_HZ: f32 = 5.5;
/// Vibrato depth at full modulation, in semitones.
const VIBRATO_DEPTH: f32 = 0.5;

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

const fn time(id: &'static str, name: &'static str, min: f32, default: f32) -> ParamDescriptor {
    param(
        id,
        name,
        Unit::Ms,
        (min, 5_000.0, default),
        Curve::Exponential,
        Smoothing::None,
    )
}

const PARAMS: [ParamDescriptor; 15] = [
    ParamDescriptor {
        labels: &crate::osc::WAVEFORMS,
        ..param(
            "waveform",
            "Waveform",
            Unit::None,
            (0.0, 3.0, 0.0),
            Curve::Stepped(4),
            Smoothing::None,
        )
    },
    param(
        "pulse_width",
        "Pulse Width",
        Unit::Percent,
        (0.05, 0.95, 0.5),
        Curve::Linear,
        Smoothing::Exponential { ms: 5.0 },
    ),
    param(
        "detune",
        "Detune",
        Unit::Semitones,
        (0.0, 1.0, 0.12),
        Curve::Cubic,
        Smoothing::None,
    ),
    param(
        "cutoff",
        "Cutoff",
        Unit::Hz,
        (20.0, 20_000.0, 900.0),
        Curve::Exponential,
        Smoothing::Exponential { ms: 10.0 },
    ),
    param(
        "resonance",
        "Resonance",
        Unit::Percent,
        (0.0, 1.0, 0.25),
        Curve::Linear,
        Smoothing::Exponential { ms: 10.0 },
    ),
    param(
        "env_amount",
        "Filter Env",
        Unit::None,
        (0.0, 8.0, 3.0),
        Curve::Linear,
        Smoothing::Exponential { ms: 10.0 },
    ),
    time("filter_decay", "Filter Decay", 5.0, 250.0),
    time("attack", "Attack", 0.5, 2.0),
    time("decay", "Decay", 5.0, 300.0),
    param(
        "sustain",
        "Sustain",
        Unit::Percent,
        (0.0, 1.0, 0.6),
        Curve::Linear,
        Smoothing::None,
    ),
    time("release", "Release", 5.0, 200.0),
    param(
        "level",
        "Level",
        Unit::Percent,
        (0.0, 1.0, 0.7),
        Curve::Fader,
        Smoothing::Linear { ms: 10.0 },
    ),
    param(
        "bend",
        "Pitch Bend",
        Unit::Semitones,
        (-2.0, 2.0, 0.0),
        Curve::Linear,
        Smoothing::Exponential { ms: 15.0 },
    ),
    param(
        "vibrato",
        "Vibrato",
        Unit::Percent,
        (0.0, 1.0, 0.0),
        Curve::Cubic,
        Smoothing::Exponential { ms: 30.0 },
    ),
    param(
        "glide",
        "Glide",
        Unit::Ms,
        (0.0, 1_000.0, 0.0),
        Curve::Cubic,
        Smoothing::None,
    ),
];

const OUTPUTS: [PortDescriptor; 1] = [PortDescriptor {
    id: "out",
    name: "Out",
    kind: PortKind::Audio,
    channels: 1,
}];

/// Descriptor for `confu.synth`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.synth",
    name: "Synth",
    version: 5,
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
            "cutoff",
            "resonance",
            "env_amount",
            "filter_decay",
            "decay",
            "release",
            "level",
        ],
        pages: &[
            Page {
                name: "Oscillator",
                params: &["waveform", "pulse_width", "detune", "level"],
            },
            Page {
                name: "Filter",
                params: &["cutoff", "resonance", "env_amount", "filter_decay"],
            },
            Page {
                name: "Envelope",
                params: &["attack", "decay", "sustain", "release"],
            },
            Page {
                name: "Expression",
                params: &["bend", "vibrato", "glide"],
            },
        ],
    },
};

#[derive(Clone, Copy, Debug)]
struct Voice {
    osc: [Oscillator; 2],
    ladder: Ladder,
    amp: Adsr,
    filter_env: Adsr,
    pitch: f32,
    display_hz: f32,
    /// The filter cutoff in force, envelope included (for displays).
    cutoff_hz: f32,
    velocity: f32,
    /// The pitch sounding, gliding to `pitch` by `glide_step` semitones a
    /// control tick; equal to `pitch` when nothing glides.
    sounding: f32,
    glide_step: f32,
    /// The note's own bend in octaves and the scale on its velocity, as
    /// its expression asks and as they follow it.
    bend: [f32; 2],
    gain: [f32; 2],
}

impl Voice {
    fn new() -> Self {
        Self {
            osc: [Oscillator::new(Waveform::Saw); 2],
            ladder: Ladder::default(),
            amp: Adsr::default(),
            filter_env: Adsr::default(),
            pitch: 0.0,
            display_hz: 0.0,
            cutoff_hz: 0.0,
            velocity: 0.0,
            sounding: 0.0,
            glide_step: 0.0,
            bend: [0.0; 2],
            gain: [1.0; 2],
        }
    }

    fn active(&self) -> bool {
        !self.amp.is_idle()
    }
}

/// The synth.
#[derive(Debug)]
pub struct Synth {
    voices: [Voice; VOICES],
    smoothers: [Smoother; 7], // pulse width, cutoff, resonance, level, bend, vibrato, env
    /// Vibrato phase in cycles, advanced every sample.
    vibrato_phase: f32,
    params: [f32; PARAMS.len()],
    sample_rate: f32,
    control: u32,
    /// Who plays what, and the steal fades.
    alloc: Voices<VOICES>,
    /// The last note played: where the next one glides from.
    last_pitch: Option<f32>,
    /// AC coupling: pulse waves away from 50% carry DC.
    dc: DcBlocker,
    /// The note each voice plays, for its expression.
    ids: [Option<NoteId>; VOICES],
    /// How far a control tick moves a note's bend and gain to their aim.
    follow: f32,
}

impl Default for Synth {
    fn default() -> Self {
        Self::new()
    }
}

const SMOOTHED: [usize; 7] = [
    PULSE_WIDTH,
    CUTOFF,
    RESONANCE,
    LEVEL,
    BEND,
    VIBRATO,
    ENV_AMOUNT,
];

impl Synth {
    /// A silent synth at default params.
    pub fn new() -> Self {
        let mut s = Self {
            voices: [Voice::new(); VOICES],
            smoothers: SMOOTHED
                .map(|i| Smoother::new(PARAMS[i].smoothing, PARAMS[i].default, 48_000.0)),
            params: PARAMS.map(|p| p.default),
            sample_rate: 48_000.0,
            control: 0,
            alloc: Voices::new(48_000.0),
            last_pitch: None,
            dc: DcBlocker::default(),
            vibrato_phase: 0.0,
            ids: [None; VOICES],
            follow: follow(48_000.0),
        };
        s.apply_params();
        s
    }

    fn apply_params(&mut self) {
        let p = self.params;
        let sr = self.sample_rate;
        let waveform = Waveform::from_index(p[WAVEFORM]);
        for v in &mut self.voices {
            v.amp.set(p[ATTACK], p[DECAY], p[SUSTAIN], p[RELEASE], sr);
            v.filter_env
                .set(p[ATTACK], p[FILTER_DECAY], 0.0, p[FILTER_DECAY], sr);
            for o in &mut v.osc {
                o.set_waveform(waveform);
            }
        }
    }

    /// Plays a note; returns its voice.
    fn note_on(&mut self, pitch: f32, velocity: f32) -> usize {
        let voices = &self.voices;
        match self.alloc.note_on(
            pitch,
            velocity,
            |i| voices[i].active(),
            |i| voices[i].amp.value(),
        ) {
            Start::Fresh(i) | Start::Retrigger(i) => {
                self.start(i, pitch, velocity);
                i
            }
            // The note starts when the old one has faded (see `render`).
            Start::Stealing(i) => i,
        }
    }

    /// Shapes the note `id` as it sounds: its own bend or velocity scale.
    fn express(&mut self, id: NoteId, expr: Expr, value: f32) {
        for (v, _) in (self.voices.iter_mut().zip(&self.ids)).filter(|(_, n)| **n == Some(id)) {
            match expr {
                Expr::Pitch => v.bend[0] = value,
                Expr::Gain => v.gain[0] = value.clamp(0.0, 2.0),
                _ => {}
            }
        }
    }

    /// Starts a note on voice `i` (fresh, retriggered, or after a steal).
    fn start(&mut self, i: usize, pitch: f32, velocity: f32) {
        let v = &mut self.voices[i];
        // A new note starts unbent at its own velocity; a struck one eases
        // back from where it was.
        v.bend[0] = 0.0;
        v.gain[0] = 1.0;
        if !v.active() {
            v.bend[1] = 0.0;
            v.gain[1] = 1.0;
            // Both oscillators start in phase, so every note opens with the
            // same full-strength transient and detune then spreads them. Half
            // a cycle apart, two saws at zero detune sound an octave up and
            // two squares cancel.
            for o in &mut v.osc {
                o.reset(0.0);
            }
            v.ladder.reset();
        }
        // Glide, at constant time: from the last note played (or from where
        // this voice still sounds) to the new one over the Glide time.
        let glide_ms = self.params[GLIDE];
        let from = if glide_ms <= 0.0 {
            pitch
        } else if v.active() {
            v.sounding
        } else {
            self.last_pitch.unwrap_or(pitch)
        };
        let ticks = glide_ms * 0.001 * self.sample_rate / CONTROL_RATE as f32;
        v.sounding = from;
        v.glide_step = if ticks > 0.0 {
            (pitch - from).abs() / ticks
        } else {
            0.0
        };
        self.last_pitch = Some(pitch);
        v.pitch = pitch;
        v.velocity = velocity;
        v.amp.gate_on();
        v.filter_env.gate_on();
        self.control = 0; // update the filter on the note's first sample
    }

    fn note_off(&mut self, pitch: f32) {
        let voices = &mut self.voices;
        self.alloc.note_off(pitch, |i| {
            voices[i].amp.gate_off();
            voices[i].filter_env.gate_off();
        });
    }

    fn event(&mut self, e: &Event) {
        match e.kind {
            EventKind::NoteOn {
                id,
                pitch,
                velocity,
            } if velocity > 0.0 => {
                let i = self.note_on(pitch, velocity);
                self.ids[i] = Some(id);
            }
            EventKind::NoteOn { pitch, .. } | EventKind::NoteOff { pitch, .. } => {
                self.note_off(pitch)
            }
            EventKind::AllNotesOff => {
                let voices = &mut self.voices;
                self.alloc.all_off(|i| {
                    voices[i].amp.gate_off();
                    voices[i].filter_env.gate_off();
                });
            }
            EventKind::NoteExpr { id, expr, value } => self.express(id, expr, value),
            // Params are applied by the host.
            _ => {}
        }
    }

    /// The vibrato phase advances every sample, so a note-on that forces an
    /// early control update never speeds the wobble up.
    #[inline]
    fn wobble(&mut self, vibrato: f32) {
        if vibrato > 0.0 {
            self.vibrato_phase += VIBRATO_HZ / self.sample_rate;
            if self.vibrato_phase >= 1.0 {
                self.vibrato_phase -= 1.0;
            }
        } else {
            self.vibrato_phase = 0.0;
        }
    }

    fn render(&mut self, out: &mut [f32]) {
        let sr = self.sample_rate;
        let detune = self.params[DETUNE] * 0.5;
        for sample in out {
            let [pw, cutoff, resonance, level, bend, vibrato, env_amount] =
                self.smoothers.each_mut().map(Smoother::tick);
            let update = self.control == 0;
            self.control = (self.control + 1) % CONTROL_RATE;
            self.wobble(vibrato);
            // Expression, in octaves; exactly 0.0 at rest.
            let mut expression = 0.0;
            if update {
                if vibrato > 0.0 {
                    let wobble = math::sin(core::f32::consts::TAU * self.vibrato_phase);
                    expression += vibrato * VIBRATO_DEPTH * wobble / 12.0;
                }
                expression += bend / 12.0;
            }
            // The ladder's passband drops by 1/(1+k); restore about half.
            let makeup = 1.0 + 0.5 * resonance * Ladder::MAX_FEEDBACK;
            let mut sum = 0.0;
            for i in 0..VOICES {
                if !self.voices[i].active() && !self.alloc.stealing(i) {
                    continue;
                }
                let fade = match self.alloc.fade(i) {
                    Fade::Gain(gain) => gain,
                    end => {
                        // The faded voice starts the new note from scratch on
                        // the next sample, or falls silent.
                        let v = &mut self.voices[i];
                        v.amp.reset();
                        v.filter_env.reset();
                        if let Fade::Start(pitch, velocity) = end {
                            self.start(i, pitch, velocity);
                        }
                        continue;
                    }
                };
                let v = &mut self.voices[i];
                if !v.active() {
                    continue;
                }
                if update {
                    let f = v.filter_env.value() * env_amount * v.velocity;
                    v.cutoff_hz = (cutoff * math::exp2(f)).min(20_000.0);
                    v.ladder.set(v.cutoff_hz, resonance, sr);
                    if v.sounding != v.pitch {
                        let gap = v.pitch - v.sounding;
                        v.sounding = if gap.abs() <= v.glide_step {
                            v.pitch
                        } else {
                            v.sounding + v.glide_step.copysign(gap)
                        };
                    }
                    for aim in [&mut v.bend, &mut v.gain] {
                        let gap = aim[0] - aim[1];
                        // Snapped once close: the gap never turns subnormal.
                        aim[1] = if gap.abs() < 1e-6 {
                            aim[0]
                        } else {
                            aim[1] + gap * self.follow
                        };
                    }
                    let hz = math::pitch_to_hz(v.sounding + expression + v.bend[1]);
                    v.display_hz = hz;
                    v.osc[0].set_frequency(hz * math::exp2(-detune / 12.0), sr);
                    v.osc[1].set_frequency(hz * math::exp2(detune / 12.0), sr);
                    for o in &mut v.osc {
                        o.set_pulse_width(pw);
                    }
                }
                v.filter_env.tick();
                let x = 0.5 * (v.osc[0].tick() + v.osc[1].tick());
                let velocity = (v.velocity * v.gain[1]).min(1.0);
                let gain = v.amp.tick() * (0.3 + 0.7 * velocity) * fade;
                sum += v.ladder.tick(x) * makeup * gain;
            }
            *sample = self.dc.tick(0.6 * level * sum);
        }
    }
}

/// The share of the gap a note's expression closes each control tick at
/// `sample_rate`, for [`EXPRESSION_MS`].
fn follow(sample_rate: f32) -> f32 {
    let ticks = EXPRESSION_MS * 0.001 * sample_rate / CONTROL_RATE as f32;
    1.0 - math::exp(-1.0 / ticks.max(1.0))
}

/// Gain in dB at `freq_hz` of a voice's filter with the filter envelope at
/// `env` (`0` resting, `1` at its peak), including the resonance makeup:
/// what the synth's filter display draws. `params` are the synth's values.
pub fn filter_response_db(params: &[f32], env: f32, freq_hz: f32, sample_rate: f32) -> f32 {
    let resonance = params[RESONANCE];
    let cutoff = (params[CUTOFF] * math::exp2(env * params[ENV_AMOUNT])).min(20_000.0);
    let makeup = 1.0 + 0.5 * resonance * Ladder::MAX_FEEDBACK;
    Ladder::response_db(cutoff, resonance, freq_hz, sample_rate) + math::gain_to_db(makeup)
}

/// The amplifier envelope of a note held for `hold_ms`, then released,
/// sampled evenly over `seconds` into `out` (levels `0..=1`). Runs the
/// synth's own [`Adsr`], so the drawn shape is the heard one.
pub fn amp_curve(params: &[f32], hold_ms: f32, seconds: f32, out: &mut [f32]) {
    const RATE: f32 = 48_000.0;
    let mut env = Adsr::default();
    env.set(
        params[ATTACK],
        params[DECAY],
        params[SUSTAIN],
        params[RELEASE],
        RATE,
    );
    env.gate_on();
    let total = (seconds * RATE) as usize;
    let release_at = (hold_ms * 0.001 * RATE) as usize;
    let columns = out.len().max(1);
    let mut sample = 0;
    for (column, level) in out.iter_mut().enumerate() {
        let end = (column + 1) * total / columns;
        let mut peak = 0.0_f32;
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

/// Values [`Synth`] writes from [`Module::telemetry`].
pub const TELEMETRY: usize = 2;

impl Synth {
    fn loudest(&self) -> Option<&Voice> {
        self.voices
            .iter()
            .filter(|v| v.active())
            .max_by(|a, b| a.amp.value().total_cmp(&b.amp.value()))
    }
}

impl Module for Synth {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn latency_frames(&self) -> usize {
        osc::LATENCY
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        self.follow = follow(ctx.sample_rate);
        self.alloc.set_sample_rate(ctx.sample_rate);
        self.dc.set(10.0, ctx.sample_rate);
        self.smoothers =
            SMOOTHED.map(|i| Smoother::new(PARAMS[i].smoothing, self.params[i], ctx.sample_rate));
        self.apply_params();
    }

    fn reset(&mut self, params: &[f32]) {
        self.params.copy_from_slice(params);
        for (s, &i) in self.smoothers.iter_mut().zip(&SMOOTHED) {
            s.reset(params[i]);
        }
        for v in &mut self.voices {
            *v = Voice::new();
        }
        self.alloc.reset();
        self.ids = [None; VOICES];
        self.control = 0;
        self.vibrato_phase = 0.0;
        self.last_pitch = None;
        self.dc.reset();
        self.apply_params();
    }

    fn display_pitch(&self) -> f32 {
        self.loudest().map_or(0.0, |v| v.display_hz)
    }

    fn voices(&self) -> (usize, usize) {
        (self.alloc.sounding(|i| self.voices[i].active()), VOICES)
    }

    fn limit_voices(&mut self, limit: usize) {
        let voices = &self.voices;
        self.alloc
            .set_limit(limit, |i| voices[i].active(), |i| voices[i].amp.value());
    }

    /// [`TELEMETRY`] values: the loudest voice's cutoff in Hz, envelope
    /// included, and its amplifier level (`0..=1`). Nothing while silent.
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let Some(v) = self.loudest() else { return 0 };
        let values = [v.cutoff_hz, v.amp.value()];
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
        let events = ctx.events;
        let out = &mut *ctx.outputs[0];
        segments(ctx.frames, events, |seg| match seg {
            Segment::Render { start, end } => self.render(&mut out[start..end]),
            Segment::Event(e) => self.event(e),
        });
    }

    fn at_rest(&self) -> bool {
        self.dc.is_silent()
            && (0..VOICES).all(|i| !self.voices[i].active() && !self.alloc.stealing(i))
            && self.smoothers.iter().all(Smoother::settled)
    }

    fn skip(&mut self, _: &Transport, frames: usize) {
        self.control = (self.control + frames as u32) % CONTROL_RATE;
        let vibrato = self.smoothers[5].value();
        for _ in 0..frames {
            self.wobble(vibrato);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telemetry_reports_the_swept_cutoff_while_a_note_sounds() {
        let mut synth = Synth::new();
        let mut out = [0.0; 4];
        assert_eq!(synth.telemetry(&mut out), 0, "silent");
        synth.params[CUTOFF] = 500.0;
        synth.params[ENV_AMOUNT] = 2.0;
        synth.smoothers[1].reset(500.0);
        synth.smoothers[6].reset(2.0);
        synth.apply_params();
        synth.note_on(0.0, 1.0);
        let mut buffer = [0.0; 64];
        synth.render(&mut buffer);
        assert_eq!(synth.telemetry(&mut out), TELEMETRY);
        assert!(
            out[0] > 1_000.0 && out[0] <= 2_000.0,
            "envelope opens it: {}",
            out[0]
        );
        assert!(out[1] > 0.0 && out[1] <= 1.0);
    }

    #[test]
    fn a_note_bends_and_swells_by_its_own_expression_alone() {
        let mut synth = Synth::new();
        let (a, b) = (NoteId::live(0.0), NoteId::live(0.5));
        let on = |id, pitch| Event {
            offset: 0,
            kind: EventKind::NoteOn {
                id,
                pitch,
                velocity: 0.5,
            },
            flags: confu_sdk::Flags::LIVE,
        };
        synth.event(&on(a, 0.0));
        synth.event(&on(b, 0.5));
        let mut buffer = [0.0; 4_800]; // 100 ms
        synth.render(&mut buffer);
        let hz = |s: &Synth| s.voices.map(|v| v.display_hz);
        let [c4, fs4, ..] = hz(&synth);
        let shape = |expr, value| Event {
            offset: 0,
            kind: EventKind::NoteExpr { id: a, expr, value },
            flags: confu_sdk::Flags::LIVE,
        };
        synth.event(&shape(Expr::Pitch, 2.0 / 12.0));
        synth.event(&shape(Expr::Gain, 2.0));
        synth.render(&mut buffer[..96]);
        let early = hz(&synth)[0];
        assert!(early > c4 && early < c4 * 1.1, "it eases there: {early}");
        synth.render(&mut buffer);
        let [bent, still, ..] = hz(&synth);
        let tone = c4 * math::exp2(2.0 / 12.0);
        assert!((bent - tone).abs() < 0.01, "a tone up: {bent} for {tone}");
        assert_eq!(still, fs4, "the other note stays");
        let gain = synth.voices[0].gain[1];
        assert!((gain - 2.0).abs() < 0.01, "twice the velocity: {gain}");
        // Struck again, it starts plain.
        synth.event(&on(a, 0.0));
        assert_eq!(
            (synth.voices[0].bend[0], synth.voices[0].gain[0]),
            (0.0, 1.0)
        );
    }

    #[test]
    fn glide_reaches_the_new_note_in_the_glide_time() {
        let mut synth = Synth::new();
        synth.params[GLIDE] = 100.0;
        let mut buffer = [0.0; 480]; // 10 ms
        synth.note_on(0.0, 1.0);
        synth.render(&mut buffer);
        let start = synth.display_pitch();
        synth.note_off(0.0);
        synth.note_on(1.0, 1.0); // pitch is in octaves
        let semitones = |s: &Synth| 12.0 * libm::log2f(s.display_pitch() / start);
        for _ in 0..5 {
            synth.render(&mut buffer);
        }
        assert!(
            (semitones(&synth) - 6.0).abs() < 0.3,
            "halfway: {}",
            semitones(&synth)
        );
        for _ in 0..6 {
            synth.render(&mut buffer);
        }
        assert!(
            (semitones(&synth) - 12.0).abs() < 1e-3,
            "{}",
            semitones(&synth)
        );
        // Glide 0: the new note sounds at once.
        synth.params[GLIDE] = 0.0;
        synth.note_on(0.0, 1.0);
        synth.render(&mut buffer[..32]);
        let zero = synth
            .voices
            .iter()
            .find(|v| v.pitch == 0.0 && v.active())
            .unwrap();
        assert_eq!(zero.sounding, 0.0);
    }

    #[test]
    fn a_ninth_note_steals_without_a_click() {
        let mut synth = Synth::new();
        synth.params[ATTACK] = 0.5;
        synth.apply_params();
        let mut buffer = [0.0; 4_800];
        for k in 0..VOICES {
            synth.note_on(k as f32 * 3.0 - 12.0, 1.0);
        }
        synth.render(&mut buffer);
        let step = |x: &[f32]| {
            x.windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0, f32::max)
        };
        let steady = step(&buffer[2_400..]);
        synth.note_on(30.0, 1.0);
        let mut after = [0.0; 4_800];
        synth.render(&mut after);
        // The oldest inner voice fades out over 3 ms, then the new note
        // starts; the bass, though older, is spared.
        assert!(step(&after) <= steady * 1.5, "{} vs {steady}", step(&after));
        assert!(synth.voices.iter().any(|v| v.pitch == 30.0 && v.active()));
        assert!(synth.voices.iter().any(|v| v.pitch == -12.0 && v.active()));
        assert!(!synth.voices.iter().any(|v| v.pitch == -9.0 && v.active()));
    }

    #[test]
    fn previews_follow_the_params() {
        let mut p = PARAMS.map(|p| p.default);
        p[CUTOFF] = 1_000.0;
        p[RESONANCE] = 0.0;
        p[ENV_AMOUNT] = 2.0;
        // Passband at unity, -24 dB per octave well above the cutoff, and the
        // envelope peak moves the corner up by `env_amount` octaves.
        assert!(filter_response_db(&p, 0.0, 30.0, 48_000.0).abs() < 0.1);
        let above = filter_response_db(&p, 0.0, 8_000.0, 48_000.0);
        assert!((-80.0..-60.0).contains(&above), "{above}");
        assert!(filter_response_db(&p, 0.0, 1_000.0, 48_000.0) < -2.0);
        assert!(filter_response_db(&p, 1.0, 1_000.0, 48_000.0) > -1.5);

        p[ATTACK] = 100.0;
        p[SUSTAIN] = 0.5;
        p[RELEASE] = 100.0;
        let mut curve = [0.0; 100];
        amp_curve(&p, 500.0, 1.0, &mut curve);
        assert!(curve[5] > 0.5 && curve[9] > 0.95, "attack reaches the peak");
        assert!((curve[40] - 0.5).abs() < 0.01, "holds the sustain");
        assert!(curve[70] < 0.001, "released");
    }
}
