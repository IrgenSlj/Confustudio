//! `confu.piano`: stiff strings struck by a velocity-dependent felt pulse.
//! Each note's waveguides send energy to a shared resonant soundboard.

mod string;

use confu_dsp::{
    filter::{OnePole, Svf, SvfMode},
    math,
    smooth::Smoother,
    voice::{Start, Voices},
};
use confu_sdk::{
    Block, Curve, Event, EventKind, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page,
    ParamDescriptor, PortDescriptor, PortKind, PrepareContext, ProcessContext, Segment, Smoothing,
    Unit, segments,
};
use string::{StringLoop, dispersion};

const VOICES: usize = 8;
// An eight-voice, sustained cluster sweep at maximum level leaves headroom
// here, before any track processing or the master limiter.
const OUTPUT_GAIN: f32 = 0.21;
const HARDNESS: usize = 0;
const BODY: usize = 1;
const WIDTH: usize = 2;
const SUSTAIN: usize = 3;
const LEVEL: usize = 4;
const BRIDGE_COUPLING: usize = 5;
const SMOOTHED: [usize; 4] = [BODY, WIDTH, LEVEL, BRIDGE_COUPLING];
// Provisional, measured in seconds to -60 dB from bridge loss alone.
const COMMON_BRIDGE_DECAY: f32 = 1.3;

const fn amount(
    id: &'static str,
    name: &'static str,
    default: f32,
    smoothing: Smoothing,
) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default,
        curve: Curve::Linear,
        smoothing,
        labels: &[],
    }
}

const PARAMS: [ParamDescriptor; 6] = [
    amount("hardness", "Felt Hardness", 0.48, Smoothing::None),
    amount("body", "Soundboard", 0.38, Smoothing::Linear { ms: 18.0 }),
    amount(
        "width",
        "Stereo Width",
        0.65,
        Smoothing::Linear { ms: 18.0 },
    ),
    ParamDescriptor {
        id: "sustain",
        name: "Sustain Pedal",
        unit: Unit::None,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Stepped(2),
        smoothing: Smoothing::None,
        labels: &["Up", "Down"],
    },
    amount("level", "Level", 0.75, Smoothing::Linear { ms: 12.0 }),
    amount(
        "bridge_coupling",
        "Bridge Coupling",
        0.0,
        Smoothing::Linear { ms: 18.0 },
    ),
];

/// The modelled piano. Sustain holds the dampers open and can be locked or automated.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.piano",
    name: "Piano",
    version: 2,
    kind: ModuleKind::Instrument,
    params: &PARAMS,
    inputs: &[],
    outputs: &[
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
    ],
    block: Block {
        family: Family::Sound,
        input: Some(Notch::Events),
        output: Some(Notch::Sound),
        controls: &[
            "hardness",
            "body",
            "width",
            "sustain",
            "level",
            "bridge_coupling",
        ],
        pages: &[
            Page {
                name: "Tone",
                params: &["hardness", "body", "width", "level", "bridge_coupling"],
            },
            Page {
                name: "Pedal",
                params: &["sustain"],
            },
        ],
    },
};

#[derive(Debug, Default)]
struct Voice {
    strings: [StringLoop; 3],
    count: usize,
    hz: f32,
    bridge_loss: f32,
    pan: f32,
    sampled: u32,
    lifetime: u32,
    damp: f32,
    damper_position: f32,
    strength: f32,
    hammer_at: f32,
    hammer_step: f32,
    hammer_force: f32,
    forced_damp: bool,
    envelope: f32,
}

impl Voice {
    fn note(&mut self, pitch: f32, velocity: f32, hardness: f32, rate: f32, fresh: bool) {
        let note = pitch * 12.0 + 60.0;
        let register = ((note - 21.0) / 87.0).clamp(0.0, 1.0);
        if fresh {
            self.hz = math::pitch_to_hz(pitch);
            self.bridge_loss = 1.0 - math::pow(0.001, 1.0 / (self.hz * COMMON_BRIDGE_DECAY));
            self.pan = (register - 0.5) * 1.6;
            self.count = if note < 35.0 {
                1
            } else if note < 50.0 {
                2
            } else {
                3
            };
            let stiffness = 0.000075
                + 0.0022 * math::pow(register, 5.0)
                + 0.00020 * math::pow(1.0 - register, 6.0);
            let loss = 0.13 - 0.09 * register;
            let coefficient = dispersion(self.hz, rate, stiffness, loss);
            let decay = 8.0 - 6.0 * register;
            let detune: &[f32] = match self.count {
                1 => &[0.0],
                2 => &[-0.8, 0.8],
                _ => &[0.0, -1.45, 1.25],
            };
            for (index, &cents) in detune.iter().enumerate() {
                let hz = self.hz * math::exp2(cents / 1200.0);
                let string_decay = decay * if index == 0 { 1.0 } else { 0.61 };
                self.strings[index].tune(hz, rate, coefficient, loss, string_decay);
            }
            self.lifetime = (rate * decay * 1.75) as u32;
            self.envelope = 0.0;
            self.damp = 1.0;
            self.damper_position = 0.0;
        }
        self.sampled = 0;
        self.forced_damp = false;
        self.hammer_force = 0.0;
        self.hammer_at = 0.0;
        let milliseconds = (2.6 - 1.08 * velocity - 0.92 * hardness - 0.48 * register).max(0.35);
        self.hammer_step = 1000.0 / (rate * milliseconds);
        self.strength = 0.32 * velocity * velocity * (1.0 + 0.42 * register);
    }

    fn active(&self) -> bool {
        self.sampled < self.lifetime && self.damp > 1e-6
    }

    fn tick(&mut self, held: bool, sustain: bool, damping: f32, motion: f32, coupling: f32) -> f32 {
        self.sampled += 1;
        let open = !self.forced_damp && (held || sustain);
        let target = if open { 0.0 } else { 1.0 };
        let gap = target - self.damper_position;
        self.damper_position = if gap.abs() < 1e-6 {
            target
        } else {
            self.damper_position + gap * motion
        };
        if !open {
            self.damp *= damping;
        } else if held {
            // A re-strike lifts a partly closed damper without jumping the
            // old string's output level from its damped value to unity.
            self.damp += (1.0 - self.damp) * motion;
        }
        let force = if self.hammer_at < 1.0 {
            let compression = 4.0 * self.hammer_at * (1.0 - self.hammer_at);
            self.hammer_at += self.hammer_step;
            self.strength * compression * compression * compression
        } else {
            0.0
        };
        // The travelling-wave state represents bridge velocity. The
        // change in felt force excites it without a DC kick on every note.
        let strike = (force - self.hammer_force) * 0.38 / self.hammer_step;
        self.hammer_force = force;
        let strings = &mut self.strings[..self.count];
        let loss = coupling * self.bridge_loss;
        let sum = if loss > 0.0 && strings.len() > 1 {
            let mut returns = [0.0; 3];
            let returns = &mut returns[..strings.len()];
            for (wave, string) in returns.iter_mut().zip(strings.iter_mut()) {
                *wave = string.return_wave(self.damper_position);
            }
            scatter_bridge(returns, loss);
            let mut sum = 0.0;
            for (&wave, string) in returns.iter().zip(strings) {
                let next = strike + wave;
                string.write_wave(next);
                sum += next;
            }
            sum
        } else {
            strings
                .iter_mut()
                .map(|string| string.tick(strike, self.damper_position))
                .sum()
        };
        let value = sum * self.damp / self.count as f32;
        let envelope = self.envelope.max(value.abs()) * 0.9998;
        self.envelope = if envelope < 1e-20 { 0.0 } else { envelope };
        value
    }
}

/// Remove a fraction of the common mode. The in-phase eigenvalue is
/// 1 - loss and all differential eigenvalues are 1, so the junction
/// cannot amplify returning wave energy.
#[inline]
fn scatter_bridge(waves: &mut [f32], loss: f32) {
    let radiation = loss * waves.iter().sum::<f32>() / waves.len() as f32;
    for wave in waves {
        *wave -= radiation;
    }
}

const MODES: [(f32, f32, f32); 5] = [
    (124.0, 7.0, 0.11),
    (196.0, 9.0, 0.10),
    (326.0, 12.0, 0.08),
    (504.0, 9.0, 0.06),
    (962.0, 7.0, 0.05),
];

/// An eight-note piano with rate-sized, preallocated string delays.
#[derive(Debug)]
pub struct Piano {
    voices: [Voice; VOICES],
    allocation: Voices<VOICES>,
    board: [Svf; MODES.len()],
    rate: f32,
    damper: f32,
    damper_motion: f32,
    dc: [OnePole; 2],
    values: [f32; PARAMS.len()],
    smoothers: [Smoother; SMOOTHED.len()],
}

impl Default for Piano {
    fn default() -> Self {
        Self::new()
    }
}

impl Piano {
    /// An empty piano at the default sample rate.
    pub fn new() -> Self {
        let values = PARAMS.map(|parameter| parameter.default);
        Self {
            voices: core::array::from_fn(|_| Voice::default()),
            allocation: Voices::default(),
            board: [Svf::default(); MODES.len()],
            rate: 48_000.0,
            damper: 0.9988,
            damper_motion: 0.02,
            dc: [OnePole::default(); 2],
            values,
            smoothers: SMOOTHED.map(|i| Smoother::new(PARAMS[i].smoothing, values[i], 48_000.0)),
        }
    }

    fn strike(&mut self, voice: usize, pitch: f32, velocity: f32, fresh: bool) {
        self.voices[voice].note(pitch, velocity, self.values[HARDNESS], self.rate, fresh);
    }

    fn event(&mut self, event: &Event) {
        match event.kind {
            EventKind::NoteOn {
                pitch, velocity, ..
            } if velocity > 0.0 => {
                if !(-3.25..=4.0).contains(&pitch) {
                    return;
                }
                let voices = &self.voices;
                match self.allocation.note_on(
                    pitch,
                    velocity,
                    |i| voices[i].active(),
                    |i| voices[i].envelope,
                ) {
                    Start::Fresh(i) => self.strike(i, pitch, velocity, true),
                    Start::Retrigger(i) => self.strike(i, pitch, velocity, false),
                    Start::Stealing(_) => {}
                }
            }
            EventKind::NoteOn { pitch, .. } | EventKind::NoteOff { pitch, .. } => {
                self.allocation.note_off(pitch, |_| {})
            }
            EventKind::AllNotesOff => {
                self.allocation.all_off(|_| {});
                for voice in &mut self.voices {
                    voice.forced_damp = true;
                }
            }
            // Params are applied by the host; per-note ids arrive with M6.
            _ => {}
        }
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let sustain = self.values[SUSTAIN] >= 0.5;
        for (left, right) in left.iter_mut().zip(right) {
            let [body, width, level, coupling] = self.smoothers.each_mut().map(Smoother::tick);
            let mut center = 0.0;
            let mut side = 0.0;
            for i in 0..VOICES {
                let voice = &mut self.voices[i];
                let (fade, pending) = self.allocation.fade(i);
                if voice.active() {
                    let signal = voice.tick(
                        self.allocation.held(i),
                        sustain,
                        self.damper,
                        self.damper_motion,
                        coupling,
                    ) * fade;
                    center += signal;
                    side += voice.pan * signal;
                }
                if let Some((pitch, velocity)) = pending {
                    self.strike(i, pitch, velocity, true);
                }
            }
            let mut board = 0.0;
            for (mode, &(_, _, gain)) in self.board.iter_mut().zip(&MODES) {
                board += gain * mode.tick(center, SvfMode::Bandpass);
            }
            let gain = OUTPUT_GAIN * level;
            let mid = gain * (center * 0.85 + board * body);
            let side = gain * 0.47 * width * side;
            *left = self.dc[0].highpass(mid - side);
            *right = self.dc[1].highpass(mid + side);
        }
    }
}

impl Module for Piano {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.rate = ctx.sample_rate;
        self.damper = math::pow(0.001, 1.0 / (self.rate * 0.19));
        self.damper_motion = 1.0 - math::exp(-1.0 / (self.rate * 0.002));
        self.allocation.set_sample_rate(self.rate);
        for voice in &mut self.voices {
            for string in &mut voice.strings {
                string.prepare(self.rate);
            }
        }
        for (mode, &(hz, q, _)) in self.board.iter_mut().zip(&MODES) {
            mode.set(hz, q, self.rate);
        }
        for channel in &mut self.dc {
            channel.set(12.0, self.rate);
        }
        self.smoothers =
            SMOOTHED.map(|i| Smoother::new(PARAMS[i].smoothing, self.values[i], self.rate));
    }

    fn reset(&mut self, params: &[f32]) {
        self.values.copy_from_slice(params);
        self.allocation.reset();
        self.dc.iter_mut().for_each(OnePole::reset);
        for voice in &mut self.voices {
            voice.lifetime = 0;
        }
        for mode in &mut self.board {
            mode.reset();
        }
        for (smoother, i) in self.smoothers.iter_mut().zip(SMOOTHED) {
            smoother.reset(params[i]);
        }
    }

    fn display_pitch(&self) -> f32 {
        self.voices
            .iter()
            .filter(|v| v.active())
            .max_by(|a, b| a.envelope.total_cmp(&b.envelope))
            .map_or(0.0, |v| v.hz)
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        self.values.copy_from_slice(ctx.params);
        for (smoother, i) in self.smoothers.iter_mut().zip(SMOOTHED) {
            smoother.set_target(self.values[i]);
        }
        let [left, right] = &mut ctx.outputs[..] else {
            return;
        };
        segments(ctx.frames, ctx.events, |segment| match segment {
            Segment::Render { start, end } => {
                self.render(&mut left[start..end], &mut right[start..end])
            }
            Segment::Event(event) => self.event(event),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::scatter_bridge;

    #[test]
    fn local_bridge_dissipates_only_common_mode_energy() {
        let mut common = [1.0, 1.0, 1.0];
        let mut differential = [1.0, -0.5, -0.5];
        scatter_bridge(&mut common, 0.25);
        scatter_bridge(&mut differential, 0.25);
        assert_eq!(common, [0.75; 3]);
        assert_eq!(differential, [1.0, -0.5, -0.5]);
        for loss in [0.0, 0.001, 0.65, 1.0] {
            for mut waves in [[0.56, -0.21, 0.49], [-0.71, -0.21, 0.13]] {
                let energy = |waves: [f32; 3]| waves.iter().map(|x| x * x).sum::<f32>();
                let before = energy(waves);
                scatter_bridge(&mut waves, loss);
                assert!(energy(waves) <= before);
            }
        }
    }
}
