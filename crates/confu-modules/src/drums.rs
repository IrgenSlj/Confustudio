//! `confu.drums`: five synthesized drum voices, triggered by note.
//!
//! Notes select the voice by semitone above C4: 0 kick, 1 snare, 2 closed
//! hat, 3 open hat, 4 clap ([`KICK`]..[`CLAP`]). Velocity scales level. A
//! closed hat chokes the open hat over a few milliseconds, and retriggered
//! tonal voices continue smoothly from where they were. The mix passes
//! through a gentle oversampled saturator (`drive`).

use confu_dsp::{
    filter::{Svf, SvfMode},
    math,
    noise::WhiteNoise,
    oversample,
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
    ParamDescriptor {
        smoothing: Smoothing::Multiplicative { ms: 10.0 },
        ..p("kick_tune", "Kick Tune", Unit::Hz, 30.0, 120.0, 48.0, EXP)
    },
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
    // Drive moves loudness by up to 9 dB, so it glides like a gain.
    ParamDescriptor {
        smoothing: Smoothing::Exponential { ms: 20.0 },
        ..p("drive", "Drive", Unit::Percent, 0.0, 1.0, 0.25, LIN)
    },
    ParamDescriptor {
        smoothing: Smoothing::Linear { ms: 10.0 },
        ..p("level", "Level", Unit::Percent, 0.0, 1.0, 0.8, Curve::Fader)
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

/// A closed hat silences a ringing open hat over this time (60 dB), fast
/// enough to read as a choke, slow enough not to click.
const CHOKE_MS: f32 = 8.0;

/// Time constant of the retrigger declick (see [`Declick`]).
const DECLICK_MS: f32 = 2.0;

/// Removes the step a retrigger would cause in a tonal voice.
///
/// A retriggered voice restarts its phase at zero, so its output would jump
/// from wherever the ringing note was. The declick holds that last value as
/// an offset and lets it decay over a few milliseconds, so the waveform
/// stays continuous and the new attack keeps its full transient.
#[derive(Clone, Copy, Debug, Default)]
struct Declick {
    offset: f32,
    coef: f32,
}

impl Declick {
    /// Takes over `last`, the voice's most recent output.
    fn retrigger(&mut self, last: f32) {
        self.offset += last;
    }

    #[inline]
    fn tick(&mut self) -> f32 {
        let v = self.offset;
        self.offset *= self.coef;
        if math::abs(self.offset) < SILENT {
            self.offset = 0.0;
        }
        v
    }
}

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
    /// The kick's tune glides, so a turn bends the pitch instead of
    /// kinking the waveform.
    kick_tune: Smoother,
    /// Drive glides; [`Self::applied_drive`] is the value the saturator holds.
    drive: Smoother,
    applied_drive: f32,
    saturator: Saturator,
    // Kick: sine with a falling pitch, plus a click.
    kick_phase: f32,
    kick_amp: Decay,
    kick_pitch: Decay,
    kick_click: Decay,
    /// The kick body's last output, and the declick that continues it.
    kick_last: f32,
    kick_declick: Declick,
    // Snare: two sine modes plus filtered noise.
    snare_phase: [f32; 2],
    snare_tone: Decay,
    snare_noise: Decay,
    snare_filter: Svf,
    snare_last: f32,
    snare_declick: Declick,
    // Hats share a band-passed noise source.
    closed: Decay,
    open: Decay,
    /// The open hat is fading out after a closed hat.
    choked: bool,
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
            kick_tune: Smoother::new(
                PARAMS[KICK_TUNE].smoothing,
                PARAMS[KICK_TUNE].default,
                48_000.0,
            ),
            drive: Smoother::new(PARAMS[DRIVE].smoothing, PARAMS[DRIVE].default, 48_000.0),
            applied_drive: PARAMS[DRIVE].default,
            saturator: Saturator::default(),
            kick_phase: 0.0,
            kick_amp: Decay::default(),
            kick_pitch: Decay::default(),
            kick_click: Decay::default(),
            kick_last: 0.0,
            kick_declick: Declick::default(),
            snare_phase: [0.0; 2],
            snare_tone: Decay::default(),
            snare_noise: Decay::default(),
            snare_filter: Svf::default(),
            snare_last: 0.0,
            snare_declick: Declick::default(),
            closed: Decay::default(),
            open: Decay::default(),
            choked: false,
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
        d.saturator.set(1.0, 0.15, d.sample_rate);
        d.set_drive(d.applied_drive);
        d
    }

    /// Builds the smoothers at the current params and sample rate.
    fn rest_smoothers(&mut self) {
        let (p, sr) = (self.params, self.sample_rate);
        self.level = Smoother::new(PARAMS[LEVEL].smoothing, p[LEVEL], sr);
        self.kick_tune = Smoother::new(PARAMS[KICK_TUNE].smoothing, p[KICK_TUNE], sr);
        self.drive = Smoother::new(PARAMS[DRIVE].smoothing, p[DRIVE], sr);
        self.saturator.set(1.0, 0.15, sr);
        self.set_drive(p[DRIVE]);
    }

    /// Applies a drive amount (`0..=1`) to the saturator and its makeup.
    fn set_drive(&mut self, amount: f32) {
        let drive = 1.0 + 7.0 * amount;
        self.saturator.set_drive(drive);
        self.makeup = math::sqrt(drive);
        self.applied_drive = amount;
    }

    fn apply_params(&mut self) {
        let (p, sr) = (self.params, self.sample_rate);
        self.kick_amp.coef = decay_coef(p[KICK_DECAY], sr);
        self.kick_pitch.coef = decay_coef(40.0, sr);
        self.kick_click.coef = decay_coef(4.0, sr);
        let declick = math::exp(-1.0 / (DECLICK_MS * 0.001 * sr));
        self.kick_declick.coef = declick;
        self.snare_declick.coef = declick;
        self.snare_tone.coef = decay_coef(p[SNARE_DECAY] * 0.6, sr);
        self.snare_noise.coef = decay_coef(p[SNARE_DECAY], sr);
        self.snare_filter.set(p[SNARE_TUNE] * 9.0, 0.9, sr);
        self.closed.coef = decay_coef(p[HAT_DECAY], sr);
        let open_ms = if self.choked { CHOKE_MS } else { p[OPEN_DECAY] };
        self.open.coef = decay_coef(open_ms, sr);
        self.hat_band.set(p[HAT_TONE], 1.2, sr);
        self.hat_high.set(p[HAT_TONE] * 0.7, 0.7, sr);
        self.clap.coef = decay_coef(p[CLAP_DECAY], sr);
        self.clap_burst.coef = decay_coef(9.0, sr);
        self.clap_filter.set(1_100.0, 1.8, sr);
    }

    fn trigger(&mut self, voice: i32, velocity: f32) {
        let v = velocity.clamp(0.0, 1.0);
        match voice {
            KICK => {
                self.kick_declick.retrigger(self.kick_last);
                self.kick_last = 0.0;
                self.kick_phase = 0.0;
                self.kick_amp.trigger(v);
                self.kick_pitch.trigger(1.0);
                self.kick_click.trigger(v * self.params[KICK_PUNCH]);
            }
            SNARE => {
                self.snare_declick.retrigger(self.snare_last);
                self.snare_last = 0.0;
                self.snare_phase = [0.0; 2];
                self.snare_tone.trigger(v);
                self.snare_noise.trigger(v);
            }
            CLOSED_HAT => {
                self.closed.trigger(v);
                self.choked = true;
                self.open.coef = decay_coef(CHOKE_MS, self.sample_rate);
            }
            OPEN_HAT => {
                self.choked = false;
                self.open.coef = decay_coef(self.params[OPEN_DECAY], self.sample_rate);
                self.open.trigger(v);
            }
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
            EventKind::NoteOn {
                pitch, velocity, ..
            } if velocity > 0.0 => {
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

            let tune = self.kick_tune.tick();
            if self.kick_amp.active() {
                let bend = self.kick_pitch.tick();
                let punch = p[KICK_PUNCH];
                let hz = tune * (1.0 + (2.0 + 6.0 * punch) * bend * bend);
                self.kick_phase = (self.kick_phase + hz * inv_sr).fract();
                let body = math::sin(math::TAU * self.kick_phase) * self.kick_amp.tick();
                self.kick_last = body;
                mix += body + 0.4 * noise * self.kick_click.tick();
            } else {
                self.kick_last = 0.0;
            }
            mix += self.kick_declick.tick();

            if self.snare_tone.active() || self.snare_noise.active() {
                let f = p[SNARE_TUNE];
                self.snare_phase[0] = (self.snare_phase[0] + f * inv_sr).fract();
                self.snare_phase[1] = (self.snare_phase[1] + 1.63 * f * inv_sr).fract();
                let tone = 0.6 * math::sin(math::TAU * self.snare_phase[0])
                    + 0.4 * math::sin(math::TAU * self.snare_phase[1]);
                let rattle = self.snare_filter.tick(noise, SvfMode::Highpass);
                let body = (1.0 - 0.5 * snap) * 0.8 * tone * self.snare_tone.tick();
                self.snare_last = body;
                mix += body + snap * 0.9 * rattle * self.snare_noise.tick();
            } else {
                self.snare_last = 0.0;
            }
            mix += self.snare_declick.tick();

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

            let drive = self.drive.tick();
            if drive != self.applied_drive {
                self.set_drive(drive);
            }
            *sample = self.saturator.tick(mix) * self.makeup * self.level.tick();
        }
    }
}

/// How long `voice` rings (its 60 dB decay time) in seconds, plus a little
/// room: the time span a voice display should show.
pub fn voice_seconds(params: &[f32], voice: i32) -> f32 {
    let ms = match voice {
        KICK => params[KICK_DECAY],
        SNARE => params[SNARE_DECAY],
        CLOSED_HAT => params[HAT_DECAY],
        OPEN_HAT => params[OPEN_DECAY],
        _ => params[CLAP_DECAY] + 33.0,
    };
    (ms * 0.0012).max(0.05)
}

/// The peak level of one drum `voice` (a note's semitone above C4) hit at
/// full velocity, per column of `out`, over `seconds`: what the voice
/// display draws. Renders the real voice with `params`.
pub fn voice_curve(params: &[f32], voice: i32, seconds: f32, out: &mut [f32]) {
    const RATE: f32 = 48_000.0;
    let mut drums = Drums::new();
    drums.reset(params);
    drums.trigger(voice, 1.0);
    let total = (seconds * RATE) as usize;
    let columns = out.len().max(1);
    let mut buffer = [0.0_f32; 256];
    let mut done = 0;
    for (column, level) in out.iter_mut().enumerate() {
        let end = (column + 1) * total / columns;
        let mut peak = 0.0_f32;
        while done < end {
            let n = (end - done).min(buffer.len());
            drums.render(&mut buffer[..n]);
            peak = buffer[..n].iter().fold(peak, |p, x| p.max(math::abs(*x)));
            done += n;
        }
        *level = peak;
    }
}

impl Module for Drums {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn latency_frames(&self) -> usize {
        oversample::LATENCY_4X
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        self.rest_smoothers();
        self.apply_params();
    }

    fn reset(&mut self, params: &[f32]) {
        let sr = self.sample_rate;
        *self = Self::new();
        self.sample_rate = sr;
        self.params.copy_from_slice(params);
        self.rest_smoothers();
        self.apply_params();
    }

    fn display_pitch(&self) -> f32 {
        if self.kick_amp.active() {
            let bend = self.kick_pitch.value;
            self.kick_tune.value() * (1.0 + (2.0 + 6.0 * self.params[KICK_PUNCH]) * bend * bend)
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
        self.kick_tune.set_target(ctx.params[KICK_TUNE]);
        self.drive.set_target(ctx.params[DRIVE]);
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

    fn drums(changes: &[(usize, f32)]) -> Drums {
        let mut d = Drums::new();
        let mut params = PARAMS.map(|p| p.default);
        for &(i, v) in changes {
            params[i] = v;
        }
        d.reset(&params);
        d
    }

    /// Largest jump between neighbouring samples.
    fn largest_step(x: &[f32]) -> f32 {
        x.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn retriggering_a_ringing_kick_does_not_click() {
        // No click layer, so every jump comes from the body.
        let mut d = drums(&[(KICK_PUNCH, 0.0), (DRIVE, 0.0)]);
        let mut first = vec![0.0; 4_000];
        d.trigger(KICK, 1.0);
        d.render(&mut first);
        let smooth = largest_step(&first);
        // Retrigger at every phase of the ringing body.
        for at in (0..240).step_by(7) {
            let mut d = drums(&[(KICK_PUNCH, 0.0), (DRIVE, 0.0)]);
            let mut out = vec![0.0; 6_000 + at];
            d.trigger(KICK, 1.0);
            d.render(&mut out[..3_000 + at]);
            d.trigger(KICK, 1.0);
            d.render(&mut out[3_000 + at..]);
            let step = largest_step(&out);
            assert!(
                step < 1.5 * smooth,
                "retrigger at {at}: step {step} vs {smooth}"
            );
        }
    }

    #[test]
    fn voice_curve_follows_the_decay_param() {
        let mut short = PARAMS.map(|p| p.default);
        short[KICK_DECAY] = 100.0;
        let mut long = short;
        long[KICK_DECAY] = 1_000.0;
        let (mut a, mut b) = ([0.0; 32], [0.0; 32]);
        voice_curve(&short, KICK, 1.0, &mut a);
        voice_curve(&long, KICK, 1.0, &mut b);
        assert!(a[0] > 0.3 && b[0] > 0.3, "both hit: {} {}", a[0], b[0]);
        assert!(a[16] < 0.001 && b[16] > 0.01, "{} vs {}", a[16], b[16]);
    }

    #[test]
    fn a_closed_hat_chokes_the_open_hat_without_a_click() {
        let mut d = drums(&[(DRIVE, 0.0)]);
        let mut out = vec![0.0; 4_000];
        d.trigger(OPEN_HAT, 1.0);
        d.render(&mut out[..2_000]);
        let before = d.open.value;
        d.trigger(CLOSED_HAT, 0.0);
        d.render(&mut out[2_000..2_001]);
        assert!(d.open.value > 0.5 * before, "choke fades, not cuts");
        d.render(&mut out[2_001..]);
        assert!(!d.open.active(), "choked within 2000 samples");
    }
}
