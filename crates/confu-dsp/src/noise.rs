//! Seeded randomness and noise generators.
//!
//! Everything random in the platform is seeded, so renders are repeatable.

/// xorshift32 pseudo-random generator. Small, fast, and identical on every
/// platform. Not for cryptography.
#[derive(Clone, Copy, Debug)]
pub struct Rng {
    state: u32,
}

impl Rng {
    /// A generator from `seed`. Seed 0 (a fixed point of xorshift) is remapped.
    pub const fn new(seed: u32) -> Self {
        Self {
            state: if seed == 0 { 0x9E37_79B9 } else { seed },
        }
    }

    /// Next raw 32-bit value.
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        x
    }

    /// Uniform in `[0, 1)` with 24 bits of resolution.
    #[inline]
    pub fn next_unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16_777_216.0)
    }

    /// Uniform in `[-1, 1)`.
    #[inline]
    pub fn next_bipolar(&mut self) -> f32 {
        2.0 * self.next_unit() - 1.0
    }
}

/// White noise, uniform in `[-1, 1)`.
#[derive(Clone, Copy, Debug)]
pub struct WhiteNoise {
    rng: Rng,
}

impl WhiteNoise {
    /// Noise from `seed`.
    pub const fn new(seed: u32) -> Self {
        Self {
            rng: Rng::new(seed),
        }
    }

    /// One sample.
    #[inline]
    pub fn tick(&mut self) -> f32 {
        self.rng.next_bipolar()
    }
}

/// Pink (−3 dB/octave) noise using Paul Kellet's refined filter bank: white
/// noise through seven first-order sections. Accurate to about ±0.5 dB from
/// 9 Hz to Nyquist at 44.1–48 kHz. Peak output is around ±1.
#[derive(Clone, Copy, Debug)]
pub struct PinkNoise {
    white: WhiteNoise,
    b: [f32; 7],
}

impl PinkNoise {
    /// Scales the filter bank's output to roughly ±1.
    const GAIN: f32 = 0.11;

    /// Noise from `seed`.
    pub const fn new(seed: u32) -> Self {
        Self {
            white: WhiteNoise::new(seed),
            b: [0.0; 7],
        }
    }

    /// One sample.
    #[inline]
    pub fn tick(&mut self) -> f32 {
        let w = self.white.tick();
        let b = &mut self.b;
        b[0] = 0.998_86 * b[0] + w * 0.055_517_9;
        b[1] = 0.993_32 * b[1] + w * 0.075_075_9;
        b[2] = 0.969_00 * b[2] + w * 0.153_852;
        b[3] = 0.866_50 * b[3] + w * 0.310_485_6;
        b[4] = 0.550_00 * b[4] + w * 0.532_952_2;
        b[5] = -0.761_6 * b[5] - w * 0.016_898_0;
        let out = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + w * 0.536_2;
        b[6] = w * 0.115_926;
        out * Self::GAIN
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rng_is_deterministic_and_seed_dependent() {
        let a: std::vec::Vec<u32> = {
            let mut r = Rng::new(42);
            (0..8).map(|_| r.next_u32()).collect()
        };
        let mut again = Rng::new(42);
        assert!(a.iter().all(|&x| x == again.next_u32()));
        let mut other = Rng::new(43);
        assert_ne!(a[0], other.next_u32());
    }

    #[test]
    fn zero_seed_does_not_stick() {
        let mut r = Rng::new(0);
        assert_ne!(r.next_u32(), 0);
    }

    #[test]
    fn white_noise_is_uniform_and_centred() {
        let mut n = WhiteNoise::new(7);
        let samples: std::vec::Vec<f32> = (0..200_000).map(|_| n.tick()).collect();
        let mean = samples.iter().sum::<f32>() / samples.len() as f32;
        let var = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
        assert!(mean.abs() < 0.01, "mean {mean}");
        // Uniform on [-1, 1) has variance 1/3.
        assert!((var - 1.0 / 3.0).abs() < 0.01, "variance {var}");
        assert!(samples.iter().all(|s| (-1.0..1.0).contains(s)));
    }

    #[test]
    fn pink_noise_stays_bounded() {
        let mut n = PinkNoise::new(11);
        let peak = (0..480_000).map(|_| n.tick().abs()).fold(0.0_f32, f32::max);
        assert!(peak < 1.5, "peak {peak}");
    }
}
