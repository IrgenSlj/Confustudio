//! Envelope generators.

use crate::math;

/// Attack aims past 1.0 at this level, like an analog envelope charging a
/// capacitor towards a higher rail, and stops when it reaches 1.0. This gives
/// the familiar convex attack curve and a precisely timed peak.
const ATTACK_TARGET: f32 = 1.2;

/// Decay and release times are defined as the time to cover 99% of the
/// distance (a 40 dB fall).
const TIME_DISTANCE: f32 = 0.01;

/// Below this the release snaps to silence (−100 dB), avoiding denormal tails.
const SILENCE: f32 = 1.0e-5;

/// Envelope stage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    /// Silent, waiting for a gate.
    #[default]
    Idle,
    /// Rising towards 1.
    Attack,
    /// Falling towards (and then holding) the sustain level.
    Decay,
    /// Falling towards silence after the gate closed.
    Release,
}

/// ADSR envelope with exponential segments.
///
/// - Attack takes exactly `attack_ms` from 0 to 1.
/// - Decay and release times are the time to fall 40 dB of the remaining
///   distance; the release snaps to exact zero below −100 dB.
/// - A new gate during any stage restarts the attack *from the current
///   level*, so retriggering never clicks.
/// - Changing the sustain level while held glides at the decay rate.
///
/// For a percussive AR envelope set sustain to 0 and decay equal to release.
#[derive(Clone, Copy, Debug)]
pub struct Adsr {
    stage: Stage,
    value: f32,
    sustain: f32,
    attack_coef: f32,
    decay_coef: f32,
    release_coef: f32,
}

impl Default for Adsr {
    fn default() -> Self {
        let mut env = Self {
            stage: Stage::Idle,
            value: 0.0,
            sustain: 1.0,
            attack_coef: 0.0,
            decay_coef: 0.0,
            release_coef: 0.0,
        };
        env.set(5.0, 100.0, 0.7, 200.0, 48_000.0);
        env
    }
}

/// Per-sample multiplier that covers `1 - remaining` of the distance to the
/// target in `ms`. At least one sample, so zero times are as fast as possible
/// without dividing by zero.
fn coefficient(ms: f32, sample_rate: f32, remaining: f32) -> f32 {
    let samples = (ms * 0.001 * sample_rate).max(1.0);
    math::pow(remaining, 1.0 / samples)
}

impl Adsr {
    /// Sets the segment times, the sustain level (`0..=1`) and the sample rate.
    pub fn set(
        &mut self,
        attack_ms: f32,
        decay_ms: f32,
        sustain: f32,
        release_ms: f32,
        sample_rate: f32,
    ) {
        // value(n) = T·(1 − c^n) reaches 1 when c^n = (T − 1) / T.
        let attack_remaining = (ATTACK_TARGET - 1.0) / ATTACK_TARGET;
        self.attack_coef = coefficient(attack_ms, sample_rate, attack_remaining);
        self.decay_coef = coefficient(decay_ms, sample_rate, TIME_DISTANCE);
        self.release_coef = coefficient(release_ms, sample_rate, TIME_DISTANCE);
        self.sustain = sustain.clamp(0.0, 1.0);
    }

    /// Opens the gate: starts (or restarts) the attack from the current level.
    pub fn gate_on(&mut self) {
        self.stage = Stage::Attack;
    }

    /// Closes the gate: starts the release from the current level.
    pub fn gate_off(&mut self) {
        if self.stage != Stage::Idle {
            self.stage = Stage::Release;
        }
    }

    /// Jumps to silence immediately.
    pub fn reset(&mut self) {
        self.stage = Stage::Idle;
        self.value = 0.0;
    }

    /// Current stage.
    pub fn stage(&self) -> Stage {
        self.stage
    }

    /// Current level without advancing.
    pub fn value(&self) -> f32 {
        self.value
    }

    /// `true` once the release has finished.
    pub fn is_idle(&self) -> bool {
        self.stage == Stage::Idle
    }

    /// Advances one sample and returns the level in `0..=1`.
    #[inline]
    pub fn tick(&mut self) -> f32 {
        match self.stage {
            Stage::Idle => {}
            Stage::Attack => {
                self.value = ATTACK_TARGET + (self.value - ATTACK_TARGET) * self.attack_coef;
                if self.value >= 1.0 {
                    self.value = 1.0;
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                self.value = self.sustain + (self.value - self.sustain) * self.decay_coef;
                if math::abs(self.value - self.sustain) < SILENCE {
                    self.value = self.sustain;
                }
            }
            Stage::Release => {
                self.value *= self.release_coef;
                if self.value < SILENCE {
                    self.value = 0.0;
                    self.stage = Stage::Idle;
                }
            }
        }
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    const SR: f32 = 48_000.0;

    fn env(a: f32, d: f32, s: f32, r: f32) -> Adsr {
        let mut e = Adsr::default();
        e.set(a, d, s, r, SR);
        e
    }

    #[test]
    fn attack_peaks_exactly_on_time() {
        let mut e = env(10.0, 100.0, 0.5, 100.0);
        e.gate_on();
        let samples: Vec<f32> = (0..1_000).map(|_| e.tick()).collect();
        let peak_at = samples.iter().position(|v| *v == 1.0).unwrap() + 1;
        assert!(
            (479..=481).contains(&peak_at),
            "peak after {peak_at} samples"
        );
        assert!(samples.windows(2).take(peak_at - 1).all(|w| w[1] > w[0]));
    }

    #[test]
    fn decay_covers_99_percent_on_time() {
        let mut e = env(0.0, 50.0, 0.25, 100.0);
        e.gate_on();
        e.tick(); // instant attack
        for _ in 0..2_400 {
            e.tick();
        }
        let distance = (e.tick() - 0.25) / 0.75;
        assert!((distance - 0.01).abs() < 0.001, "{distance}");
    }

    #[test]
    fn release_falls_40_db_on_time_then_reaches_true_silence() {
        let mut e = env(0.0, 0.0, 1.0, 100.0);
        e.gate_on();
        for _ in 0..10 {
            e.tick();
        }
        e.gate_off();
        for _ in 0..4_800 {
            e.tick();
        }
        assert!((e.tick() - 0.01).abs() < 0.001);
        for _ in 0..48_000 {
            e.tick();
        }
        assert!(e.is_idle());
        assert_eq!(e.tick(), 0.0);
    }

    #[test]
    fn retrigger_continues_from_the_current_level() {
        let mut e = env(20.0, 50.0, 0.6, 300.0);
        e.gate_on();
        for _ in 0..5_000 {
            e.tick();
        }
        e.gate_off();
        for _ in 0..2_000 {
            e.tick();
        }
        let before = e.tick();
        e.gate_on();
        let after = e.tick();
        assert!(
            after >= before && after - before < 0.01,
            "{before} -> {after}"
        );
    }

    #[test]
    fn gate_off_during_attack_releases_smoothly() {
        let mut e = env(50.0, 50.0, 0.6, 50.0);
        e.gate_on();
        let mut last = 0.0;
        for _ in 0..600 {
            last = e.tick();
        }
        e.gate_off();
        let next = e.tick();
        assert!(next < last && last - next < 0.01, "{last} -> {next}");
    }

    #[test]
    fn sustain_changes_glide() {
        let mut e = env(0.0, 10.0, 0.8, 100.0);
        e.gate_on();
        for _ in 0..10_000 {
            e.tick();
        }
        e.set(0.0, 10.0, 0.2, 100.0, SR);
        let first = e.tick();
        assert!(first > 0.79, "no jump: {first}");
        for _ in 0..10_000 {
            e.tick();
        }
        assert_eq!(e.tick(), 0.2);
    }

    #[test]
    fn stays_within_unit_range_for_any_settings() {
        let mut rng = crate::noise::Rng::new(1);
        let mut e = Adsr::default();
        for _ in 0..2_000 {
            e.set(
                rng.next_unit() * 100.0,
                rng.next_unit() * 100.0,
                rng.next_unit(),
                rng.next_unit() * 100.0,
                SR,
            );
            if rng.next_unit() < 0.5 {
                e.gate_on();
            } else {
                e.gate_off();
            }
            for _ in 0..(rng.next_u32() % 200) {
                let v = e.tick();
                assert!((0.0..=1.0).contains(&v), "{v}");
            }
        }
    }
}
