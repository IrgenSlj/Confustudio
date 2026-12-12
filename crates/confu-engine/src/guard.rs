//! The output guard: bad audio never leaves a slot.
//!
//! After each slot runs, one pass over its outputs both meters them and
//! finds NaN, infinities and runaway levels (above [`RUNAWAY`]). A slot that
//! makes bad audio is silenced from the block's first sample and its state
//! is reset:
//!
//! - An insert switches itself off and passes its input (see
//!   [`crate::bypass::Bypass::trip`]). The host shows it tripped, and
//!   switching it on applies [`Guard::clean`].
//! - Any other slot takes [`Guard::clean`] at once and holds silent for
//!   [`HOLD_MS`], then plays from silence. There is no retry loop: a slot
//!   that keeps failing is heard as silence, not clicks.
//!
//! The clean params are the base params (host values and previews, before
//! locks and modulation) that last played [`CLEAN_MS`] without a fault. A
//! slot that trips again within [`AGAIN_MS`] of waking gets its defaults.
//! Holds end on a block edge, so only a faulting render depends on block
//! size.

use std::vec::Vec;

/// Output level treated as a runaway (+80 dBFS): far above any gain a patch
/// can reach, far below where state overflows.
pub const RUNAWAY: f32 = 1e4;
/// How long params must play without a fault to count as clean.
pub const CLEAN_MS: f32 = 2000.0;
/// How long a slot that is not an insert stays silent after a fault.
pub const HOLD_MS: f32 = 500.0;
/// A fault this soon after waking means the clean params are not.
pub const AGAIN_MS: f32 = 2000.0;

fn frames(sample_rate: f32, ms: f32) -> u64 {
    (sample_rate * ms / 1000.0).round() as u64
}

/// Guard state of one slot. Allocated with the slot; never allocates.
#[derive(Debug)]
pub struct Guard {
    /// Faulted since the host last asked.
    pub tripped: bool,
    defaults: Vec<f32>,
    clean: Vec<f32>,
    candidate: Vec<f32>,
    /// Frames `candidate` has played clean.
    age: u64,
    /// Frames left to hold silent.
    hold: u64,
    /// Frame the slot last woke from a trip, if it has.
    woke: Option<u64>,
    clean_frames: u64,
    hold_frames: u64,
    again_frames: u64,
}

impl Guard {
    /// A guard whose clean params start at the module's `defaults`: params
    /// that never played are not trusted.
    pub fn new(defaults: Vec<f32>, params: &[f32], sample_rate: f32) -> Self {
        Self {
            tripped: false,
            clean: defaults.clone(),
            defaults,
            candidate: params.to_vec(),
            age: 0,
            hold: 0,
            woke: None,
            clean_frames: frames(sample_rate, CLEAN_MS),
            hold_frames: frames(sample_rate, HOLD_MS),
            again_frames: frames(sample_rate, AGAIN_MS),
        }
    }

    /// The params a fault restores.
    pub fn clean(&self) -> &[f32] {
        &self.clean
    }

    /// Holding silent after a fault: the module does not run.
    pub fn holding(&self) -> bool {
        self.hold > 0
    }

    /// Counts down a hold over a block that ends at `end`.
    pub fn count_hold(&mut self, n: usize, end: u64) {
        if self.hold > 0 {
            self.hold = self.hold.saturating_sub(n as u64);
            if self.hold == 0 {
                self.woke = Some(end);
            }
        }
    }

    /// The slot woke at `frame` (an insert switched back on).
    pub fn wake(&mut self, frame: u64) {
        self.woke = Some(frame);
    }

    /// The module ran `n` frames with `params` and its output was clean.
    pub fn played(&mut self, params: &[f32], n: usize) {
        if params != self.candidate.as_slice() {
            self.candidate.copy_from_slice(params);
            self.age = 0;
        }
        let before = self.age;
        self.age = self.age.saturating_add(n as u64);
        if before < self.clean_frames && self.age >= self.clean_frames {
            self.clean.copy_from_slice(&self.candidate);
        }
    }

    /// A fault at `frame`. Returns the params to restore; `hold` also
    /// silences the slot for [`HOLD_MS`] (slots that are not inserts).
    pub fn trip(&mut self, frame: u64, hold: bool) -> &[f32] {
        if self
            .woke
            .is_some_and(|w| frame.saturating_sub(w) < self.again_frames)
        {
            self.clean.copy_from_slice(&self.defaults);
        }
        self.tripped = true;
        self.age = 0;
        self.woke = None;
        if hold {
            self.hold = self.hold_frames;
        }
        &self.clean
    }
}

/// One pass over a slot's outputs: the peak of the first two, and whether
/// any sample is NaN, infinite or above [`RUNAWAY`].
pub fn scan(outputs: &[Vec<f32>], n: usize) -> ([f32; 2], bool, u64) {
    // `x * 0.0` is NaN exactly when `x` is NaN or infinite, so one sum finds
    // both; `max` ignores NaN, so the probe is needed beside it.
    let mut probe = 0.0f32;
    let mut loudest = 0.0f32;
    let mut level = [0.0f32; 2];
    let mut silent = 0u64;
    for (k, out) in outputs.iter().enumerate() {
        let mut m = 0.0f32;
        for &s in &out[..n] {
            probe += s * 0.0;
            m = m.max(s.abs());
        }
        loudest = loudest.max(m);
        if let Some(l) = level.get_mut(k) {
            *l = m;
        }
        silent |= u64::from(m == 0.0) << k;
    }
    (level, probe.is_nan() || loudest > RUNAWAY, silent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_finds_nan_infinity_and_runaways() {
        let clean = vec![vec![0.5, -0.25], vec![0.1, 0.0], vec![-2.0, 0.0]];
        assert_eq!(scan(&clean, 2), ([0.5, 0.1], false, 0));
        assert_eq!(scan(&[vec![0.0, 1.0], vec![-0.0, 0.0]], 1).2, 0b11);
        assert!(!scan(&[vec![-RUNAWAY]], 1).1, "only above it is a runaway");
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, RUNAWAY * 2.0] {
            let mut outputs = clean.clone();
            outputs[2][1] = bad;
            assert!(scan(&outputs, 2).1, "{bad}");
            assert!(!scan(&outputs, 1).1, "only the block is read");
        }
    }

    #[test]
    fn params_count_as_clean_after_playing_two_seconds() {
        let mut g = Guard::new(vec![0.0, 1.0], &[0.5, 0.5], 1000.0);
        g.played(&[0.5, 0.5], 1999);
        assert_eq!(g.clean(), [0.0, 1.0]);
        g.played(&[0.5, 0.5], 1);
        assert_eq!(g.clean(), [0.5, 0.5]);
        // A change restarts the clock; the old clean values stand meanwhile.
        g.played(&[0.9, 0.5], 1500);
        assert_eq!(g.trip(10_000, true), [0.5, 0.5]);
        assert!(g.holding() && core::mem::take(&mut g.tripped));
        g.count_hold(499, 10_499);
        assert!(g.holding());
        g.count_hold(64, 10_563);
        assert!(!g.holding());
        // Failing again within two seconds of waking falls back to defaults.
        assert_eq!(g.trip(12_562, false), [0.0, 1.0]);
        assert!(!g.holding());
        g.wake(20_000);
        assert_eq!(
            g.trip(22_000, false),
            [0.0, 1.0],
            "two seconds later keeps them"
        );
    }

    #[test]
    fn only_a_fault_within_two_seconds_of_waking_drops_the_clean_params() {
        let mut g = Guard::new(vec![0.0, 1.0], &[0.5, 0.5], 1000.0);
        g.played(&[0.5, 0.5], 2000);
        // Never held, so never woke: a fault keeps the clean params.
        g.count_hold(64, 3000);
        assert_eq!(g.trip(3001, false), [0.5, 0.5]);
        g.wake(5000);
        assert_eq!(g.trip(7000, false), [0.5, 0.5], "exactly two seconds");
        g.wake(10_000);
        assert_eq!(g.trip(11_999, false), [0.0, 1.0], "a frame sooner");
    }
}
