//! `confu.drums`: five synthesized drum voices, triggered by note.
//!
//! Notes select the voice by semitone above C4: 0 kick, 1 snare, 2 closed
//! hat, 3 open hat, 4 clap ([`KICK`]..[`CLAP`]). Velocity scales level. A
//! closed hat chokes the open hat. The mix passes through a gentle
//! oversampled saturator (`drive`).

use confu_dsp::{
    filter::{Svf, SvfMode},
    math,
    noise::WhiteNoise,
    saturate::Saturator,
    smooth::Smoother,
};
use confu_sdk::{
    Block, Curve, Event, EventKind, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page,
    ParamDescriptor, PortDescriptor, PortKind, PrepareContext, ProcessContext, Segment, Smoothing,
    Unit, segments,
};

/// Semitone above C4 that triggers each voice.
pub const KICK: i32 = 0;
/// Snare.
pub const SNARE: i32 = 1;
/// Closed hi-hat.
pub const CLOSED_HAT: i32 = 2;
/// Open hi-hat.
pub const OPEN_HAT: i32 = 3;
/// Clap.
pub const CLAP: i32 = 4;

const KICK_TUNE: usize = 0;
const KICK_DECAY: usize = 1;
const KICK_PUNCH: usize = 2;
const SNARE_TUNE: usize = 3;
const SNARE_DECAY: usize = 4;
const SNARE_SNAP: usize = 5;
const HAT_TONE: usize = 6;
const HAT_DECAY: usize = 7;
const OPEN_DECAY: usize = 8;
const CLAP_DECAY: usize = 9;
const DRIVE: usize = 10;
const LEVEL: usize = 11;

const fn p(
    id: &'static str,
    name: &'static str,
    unit: Unit,
    min: f32,
    max: f32,
    default: f32,
    curve: Curve,
) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit,
        min,
        max,
        default,
        curve,
        smoothing: Smoothing::None,
        labels: &[],
    }
}

const EXP: Curve = Curve::Exponential;
const LIN: Curve = Curve::Linear;

const PARAMS: [ParamDescriptor; 12] = [
    p("kick_tune", "Kick Tune", Unit::Hz, 30.0, 120.0, 48.0, EXP),
    p(
        "kick_decay",
        "Kick Decay",
        Unit::Ms,
        50.0,
        2_000.0,
        450.0,
        EXP,
    ),
    p(
        "kick_punch",
        "Kick Punch",
        Unit::Percent,
        0.0,
        1.0,
        0.5,
        LIN,
    ),
    p(
        "snare_tune",
        "Snare Tune",
        Unit::Hz,
        100.0,
        400.0,
        185.0,
        EXP,
    ),
    p(
        "snare_decay",
        "Snare Decay",
        Unit::Ms,
        40.0,
        1_000.0,
        180.0,
        EXP,
    ),
    p(
        "snare_snap",
        "Snare Snap",
        Unit::Percent,
        0.0,
        1.0,
        0.6,
        LIN,
    ),
    p(
        "hat_tone",
        "Hat Tone",
        Unit::Hz,
        3_000.0,
        14_000.0,
        8_000.0,
        EXP,
    ),
    p("hat_decay", "Hat Decay", Unit::Ms, 10.0, 400.0, 45.0, EXP),
    p(
        "open_decay",
        "Open Hat Decay",
        Unit::Ms,
        80.0,
        2_000.0,
        380.0,
        EXP,
    ),
    p(
        "clap_decay",
        "Clap Decay",
        Unit::Ms,
        40.0,
        1_000.0,
        220.0,
        EXP,
    ),
    p("drive", "Drive", Unit::Percent, 0.0, 1.0, 0.25, LIN),
    ParamDescriptor {
        smoothing: Smoothing::Linear { ms: 10.0 },
        ..p("level", "Level", Unit::Percent, 0.0, 1.0, 0.8, LIN)
    },
];

const OUTPUTS: [PortDescriptor; 1] = [PortDescriptor {
    id: "out",
    name: "Out",
    kind: PortKind::Audio,
    channels: 1,
}];

/// Descriptor for `confu.drums`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.drums",
    name: "Drums",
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
            "kick_tune",
            "kick_decay",
            "snare_tune",
            "snare_snap",
            "hat_tone",
            "hat_decay",
            "drive",
            "level",
        ],
        pages: &[
            Page {
                name: "Kick",
                params: &["kick_tune", "kick_decay", "kick_punch"],
            },
            Page {
                name: "Snare and clap",
                params: &["snare_tune", "snare_decay", "snare_snap", "clap_decay"],
            },
            Page {
                name: "Hats",
                params: &["hat_tone", "hat_decay", "open_decay"],
            },
            Page {
                name: "Output",
                params: &["drive", "level"],
            },
        ],
    },
};

/// Exponential decay: multiplier per sample to fall 60 dB in `ms`.
fn decay_coef(ms: f32, sr: f32) -> f32 {
    math::pow(0.001, 1.0 / (ms * 0.001 * sr).max(1.0))
}

/// Below this an envelope snaps to zero (no denormal tails).
const SILENT: f32 = 1.0e-5;

#[derive(Clone, Copy, Debug, Default)]
struct Decay {
    value: f32,
    coef: f32,
}

impl Decay {
    fn trigger(&mut self, level: f32) {
        self.value = level;
    }
    #[inline]
    fn tick(&mut self) -> f32 {
        let v = self.value;
        self.value *= self.coef;
        if self.value < SILENT {
            self.value = 0.0;
        }
        v
    }
    fn active(&self) -> bool {
        self.value > 0.0
    }
}

/// The drum machine.
#[derive(Debug)]
pub struct Drums {
    params: [f32; PARAMS.len()],
    sample_rate: f32,
    noise: WhiteNoise,
    level: Smoother,
    saturator: Saturator,
    // Kick: sine with a falling pitch, plus a click.
    kick_phase: f32,
    kick_amp: Decay,
    kick_pitch: Decay,
    kick_click: Decay,
    // Snare: two sine modes plus filtered noise.
    snare_phase: [f32; 2],
    snare_tone: Decay,
    snare_noise: Decay,
    snare_filter: Svf,
    // Hats share a band-passed noise source.
    closed: Decay,
    open: Decay,
    hat_band: Svf,
    hat_high: Svf,
    // Clap: three quick bursts, then a tail.
    clap: Decay,
    clap_burst: Decay,
    clap_bursts_left: u32,
    clap_timer: u32,
    clap_peak: f32,
    clap_filter: Svf,
    /// Partial loudness makeup for the saturator, which keeps small signals
    /// at unity and so pulls peaks down as drive rises.
    makeup: f32,
}

impl Default for Drums {
    fn default() -> Self {
        Self::new()
    }
}

impl Drums {
    /// Silent drums at default params.
    pub fn new() -> Self {
        let mut d = Self {
            params: PARAMS.map(|p| p.default),
            sample_rate: 48_000.0,
            noise: WhiteNoise::new(0xD5_0001),
            level: Smoother::new(PARAMS[LEVEL].smoothing, PARAMS[LEVEL].default, 48_000.0),
            saturator: Saturator::default(),
            kick_phase: 0.0,
            kick_amp: Decay::default(),
            kick_pitch: Decay::default(),
            kick_click: Decay::default(),
            snare_phase: [0.0; 2],
            snare_tone: Decay::default(),
            snare_noise: Decay::default(),
            snare_filter: Svf::default(),
            closed: Decay::default(),
            open: Decay::default(),
            hat_band: Svf::default(),
            hat_high: Svf::default(),
            clap: Decay::default(),
            clap_burst: Decay::default(),
            clap_bursts_left: 0,
            clap_timer: 0,
            clap_peak: 0.0,
            clap_filter: Svf::default(),
            makeup: 1.0,
        };
        d.apply_params();
        d
    }

    fn apply_params(&mut self) {
        let (p, sr) = (self.params, self.sample_rate);
        self.kick_amp.coef = decay_coef(p[KICK_DECAY], sr);
        self.kick_pitch.coef = decay_coef(40.0, sr);
        self.kick_click.coef = decay_coef(4.0, sr);
        self.snare_tone.coef = decay_coef(p[SNARE_DECAY] * 0.6, sr);
        self.snare_noise.coef = decay_coef(p[SNARE_DECAY], sr);
        self.snare_filter.set(p[SNARE_TUNE] * 9.0, 0.9, sr);
        self.closed.coef = decay_coef(p[HAT_DECAY], sr);
        self.open.coef = decay_coef(p[OPEN_DECAY], sr);
        self.hat_band.set(p[HAT_TONE], 1.2, sr);
        self.hat_high.set(p[HAT_TONE] * 0.7, 0.7, sr);
        self.clap.coef = decay_coef(p[CLAP_DECAY], sr);
        self.clap_burst.coef = decay_coef(9.0, sr);
        self.clap_filter.set(1_100.0, 1.8, sr);
        let drive = 1.0 + 7.0 * p[DRIVE];
        self.saturator.set(drive, 0.15, sr);
        self.makeup = math::sqrt(drive);
    }

    fn trigger(&mut self, voice: i32, velocity: f32) {
        let v = velocity.clamp(0.0, 1.0);
        match voice {
            KICK => {
                self.kick_phase = 0.0;
                self.kick_amp.trigger(v);
                self.kick_pitch.trigger(1.0);
                self.kick_click.trigger(v * self.params[KICK_PUNCH]);
            }
            SNARE => {
                self.snare_phase = [0.0; 2];
                self.snare_tone.trigger(v);
                self.snare_noise.trigger(v);
            }
            CLOSED_HAT => {
                self.closed.trigger(v);
                self.open.value = 0.0; // choke
            }
            OPEN_HAT => self.open.trigger(v),
            CLAP => {
                self.clap_burst.trigger(v);
                self.clap.value = 0.0;
                self.clap_bursts_left = 3;
                self.clap_timer = (0.011 * self.sample_rate) as u32;
                self.clap_peak = v;
            }
            _ => {}
        }
    }

    fn event(&mut self, e: &Event) {
        match e.kind {
            EventKind::NoteOn { pitch, velocity } if velocity > 0.0 => {
                self.trigger(libm::roundf(pitch * 12.0) as i32, velocity);
            }
            // One-shots ignore releases; locks are applied by the host.
            _ => {}
        }
    }

    fn render(&mut self, out: &mut [f32]) {
        let (p, sr) = (self.params, self.sample_rate);
        let inv_sr = 1.0 / sr;
        let snap = p[SNARE_SNAP];
        for sample in out {
            let noise = self.noise.tick();
            let mut mix = 0.0;

            if self.kick_amp.active() {
                let bend = self.kick_pitch.tick();
                let punch = p[KICK_PUNCH];
                let hz = p[KICK_TUNE] * (1.0 + (2.0 + 6.0 * punch) * bend * bend);
                self.kick_phase = (self.kick_phase + hz * inv_sr).fract();
                let body = math::sin(math::TAU * self.kick_phase) * self.kick_amp.tick();
                mix += body + 0.4 * noise * self.kick_click.tick();
            }

            if self.snare_tone.active() || self.snare_noise.active() {
                let f = p[SNARE_TUNE];
                self.snare_phase[0] = (self.snare_phase[0] + f * inv_sr).fract();
                self.snare_phase[1] = (self.snare_phase[1] + 1.63 * f * inv_sr).fract();
                let tone = 0.6 * math::sin(math::TAU * self.snare_phase[0])
                    + 0.4 * math::sin(math::TAU * self.snare_phase[1]);
                let rattle = self.snare_filter.tick(noise, SvfMode::Highpass);
                mix += (1.0 - 0.5 * snap) * 0.8 * tone * self.snare_tone.tick()
                    + snap * 0.9 * rattle * self.snare_noise.tick();
            }

            if self.closed.active() || self.open.active() {
                let band = self.hat_band.tick(noise, SvfMode::Bandpass);
                let metal = self.hat_high.tick(band, SvfMode::Highpass);
                mix += 0.7 * metal * (self.closed.tick() + 0.8 * self.open.tick());
            }

            if self.clap_bursts_left > 0 || self.clap_burst.active() || self.clap.active() {
                if self.clap_bursts_left > 0 {
                    self.clap_timer = self.clap_timer.saturating_sub(1);
                    if self.clap_timer == 0 {
                        self.clap_bursts_left -= 1;
                        if self.clap_bursts_left == 0 {
                            self.clap.trigger(self.clap_peak);
                        } else {
                            self.clap_burst.trigger(self.clap_peak);
                            self.clap_timer = (0.011 * sr) as u32;
                        }
                    }
                }
                let env = self.clap_burst.tick() + 0.7 * self.clap.tick();
                mix += 1.4 * self.clap_filter.tick(noise, SvfMode::Bandpass) * env;
            }

            *sample = self.saturator.tick(mix) * self.makeup * self.level.tick();
        }
    }
}

impl Module for Drums {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        self.level = Smoother::new(PARAMS[LEVEL].smoothing, self.params[LEVEL], ctx.sample_rate);
        self.apply_params();
    }

    fn reset(&mut self, params: &[f32]) {
        let sr = self.sample_rate;
        *self = Self::new();
        self.sample_rate = sr;
        self.params.copy_from_slice(params);
        self.level = Smoother::new(PARAMS[LEVEL].smoothing, params[LEVEL], sr);
        self.apply_params();
    }

    fn display_pitch(&self) -> f32 {
        if self.kick_amp.active() {
            let bend = self.kick_pitch.value;
            self.params[KICK_TUNE] * (1.0 + (2.0 + 6.0 * self.params[KICK_PUNCH]) * bend * bend)
        } else if self.snare_tone.active() {
            self.params[SNARE_TUNE]
        } else {
            0.0
        }
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        if self.params[..] != ctx.params[..] {
            self.params.copy_from_slice(ctx.params);
            self.apply_params();
        }
        self.level.set_target(ctx.params[LEVEL]);
        let events = ctx.events;
        let out = &mut *ctx.outputs[0];
        segments(ctx.frames, events, |seg| match seg {
            Segment::Render { start, end } => self.render(&mut out[start..end]),
            Segment::Event(e) => self.event(e),
        });
    }
}
