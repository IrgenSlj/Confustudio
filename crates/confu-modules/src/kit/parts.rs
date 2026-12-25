//! What the drums of [`super::Kit`] are made of.

use confu_dsp::{
    hit::{Decay, decay_coef},
    math,
    noise::WhiteNoise,
    saturate::{Adaa, Tanh},
    smooth::OnePole,
};

/// A length in milliseconds times this is the time to fall 60 dB.
pub(super) const TO_60: f32 = 3.0;

/// The params of a drum in their order, with the sample rate.
pub(super) type Knobs<'a> = (&'a [f32], f32);

/// A drum's part of the module.
pub(super) trait Voice {
    /// Takes its knobs; a ringing drum follows them.
    fn set(&mut self, knobs: Knobs<'_>);
    /// A hit of `strength`, 0 to 1. A ringing drum goes on without a step.
    fn strike(&mut self, strength: f32);
    /// Whether it rings; at rest it gives zero.
    fn rings(&self) -> bool;
    /// One sample.
    fn tick(&mut self) -> f32;
}

/// Loudness by the square of the strength, as a stick's.
pub(super) fn loudness(strength: f32) -> f32 {
    strength * strength
}

/// A pitch sweeps less far under a soft hit.
pub(super) fn depth(strength: f32) -> f32 {
    math::sqrt(strength)
}

pub(super) fn length(env: &mut Decay, ms: f32, sr: f32) {
    env.coef = decay_coef(TO_60 * ms, sr);
}

/// What `semitones` make of a pitch.
pub(super) fn ratio(semitones: f32) -> f32 {
    math::pow(2.0, semitones / 12.0)
}

/// White noise as loud per hertz at every sample rate.
#[derive(Clone, Copy, Debug)]
pub(super) struct Hiss {
    noise: WhiteNoise,
    gain: f32,
}

impl Hiss {
    pub(super) const fn new(seed: u32) -> Self {
        let noise = WhiteNoise::new(seed);
        Self { noise, gain: 1.0 }
    }

    pub(super) fn set(&mut self, sr: f32) {
        self.gain = math::sqrt(sr / 48_000.0);
    }

    #[inline]
    pub(super) fn tick(&mut self) -> f32 {
        self.gain * self.noise.tick()
    }
}

/// The grain of a sound kept in an old memory chip: few samples a second in
/// coarse steps. Without grit it is the sound itself, to the bit.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Grit {
    /// Samples kept for each that goes by, below 1, and the size of a step;
    /// both 0 without grit.
    keeps: f32,
    step: f32,
    at: f32,
    held: f32,
}

impl Grit {
    /// Samples a second kept with a little grit, and full up.
    const RATES: [f32; 2] = [44_100.0, 15_000.0];

    /// Half way it keeps 6 bits at 26 kHz.
    pub(super) fn set(&mut self, grit: f32, sr: f32) {
        let [little, full] = Self::RATES;
        self.step = grit / 16.0;
        self.keeps = if grit > 0.0 {
            (little * math::pow(full / little, grit) / sr).min(1.0)
        } else {
            0.0
        };
    }

    /// `x`, whose full level is `level`.
    #[inline]
    pub(super) fn tick(&mut self, x: f32, level: f32) -> f32 {
        if self.keeps == 0.0 {
            return x;
        }
        self.at += self.keeps;
        let last = self.held;
        if self.at < 1.0 {
            return last;
        }
        self.at -= 1.0;
        let step = self.step * level;
        self.held = if step > 1.0e-6 {
            math::floor(f64::from(x / step) + 0.5) as f32 * step
        } else {
            x
        };
        // The edge falls between two samples: this one has its share of both.
        let late = (self.at / self.keeps).min(1.0);
        last + late * (self.held - last)
    }
}

/// A sine that starts at zero.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Sine(pub(super) f32);

impl Sine {
    /// One sample, then on by `turn` of a cycle.
    #[inline]
    pub(super) fn tick(&mut self, turn: f32) -> f32 {
        let y = math::sin(math::TAU * self.0);
        self.0 = (self.0 + turn).fract();
        y
    }
}

/// Clips at ±1; 1 stays 1.
#[derive(Clone, Copy, Debug)]
pub(super) struct Bite {
    clip: Adaa<Tanh>,
    /// The gain before it and after it, and how much of the clipped sound
    /// there is beside the clean one.
    ways: [OnePole; 3],
}

impl Default for Bite {
    fn default() -> Self {
        let clip = Adaa::default();
        let ways = [1.0, 1.0, 0.0].map(OnePole::new);
        Self { clip, ways }
    }
}

impl Bite {
    const GLIDE_MS: f32 = 10.0;

    /// Decibels that `amount` lifts the end of a sound by, beside its peak.
    pub(super) fn lift(amount: f32) -> f32 {
        let (gain, share) = (math::pow(10.0, amount), (4.0 * amount).min(1.0));
        20.0 * math::log10(1.0 + share * (gain / math::tanh(gain) - 1.0))
    }

    /// None at 0, then a gain of up to 10. At once while its drum is `silent`.
    pub(super) fn set(&mut self, amount: f32, silent: bool, sr: f32) {
        let gain = math::pow(10.0, amount);
        let to = [gain, 1.0 / math::tanh(gain), (4.0 * amount).min(1.0)];
        for (way, to) in self.ways.iter_mut().zip(to) {
            way.set_time(Self::GLIDE_MS, sr);
            if silent {
                way.reset(to);
            } else {
                way.set_target(to);
            }
        }
    }

    #[inline]
    pub(super) fn tick(&mut self, x: f32) -> f32 {
        let [gain, makeup, share] = self.ways.each_mut().map(OnePole::tick);
        let clipped = makeup * self.clip.tick(gain * x);
        x + share * (clipped - x)
    }
}
