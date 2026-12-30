//! Delay compensation (B5).
//!
//! Modules report how far their output trails their input
//! ([`confu_sdk::Module::latency_frames`]). When a graph is staged, each
//! slot's audio arrives at the latest of its sources' arrivals: every
//! earlier cable into it gets a [`Ring`] that delays it by the difference,
//! so parallel paths meet in time at every summing input, across all of a
//! slot's ports (a mixer's channels line up). A cable that closes a cycle
//! reads the previous block and is left as it is. A bypassed effect delays
//! its dry signal by its latency, so switching it never moves its path.

use std::vec::Vec;

/// A fixed delay line, allocated off the audio thread.
#[derive(Debug, Default)]
pub(crate) struct Ring {
    buf: Vec<f32>,
    at: usize,
    /// Zero samples fed since the last nonzero block, saturating.
    quiet: usize,
}

impl Ring {
    /// A delay of `len` frames. Allocates unless `len` is 0.
    pub fn new(len: usize) -> Self {
        Self {
            buf: std::vec![0.0; len],
            at: 0,
            quiet: len,
        }
    }

    /// Forgets what it holds: silence from here on.
    pub fn clear(&mut self) {
        self.buf.fill(0.0);
        self.at = 0;
        self.quiet = self.buf.len();
    }

    /// The delay, in frames.
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// Goes on from `old`, a ring of another length on the same cable: what
    /// `old` still held comes out of it in time, its newest last. Returns the
    /// frames before that, for which it has nothing.
    pub fn take_over(&mut self, old: &Self) -> usize {
        let (len, was) = (self.buf.len(), old.buf.len());
        let kept = len.min(was);
        self.clear();
        for (k, x) in self.buf[len - kept..].iter_mut().enumerate() {
            *x = old.buf[(old.at + was - kept + k) % was];
        }
        if !old.holds_silence() {
            self.quiet = old.quiet.min(len);
        }
        len - kept
    }

    /// Whether every sample this ring will put out before its next nonzero
    /// input is zero: what it holds is silence.
    pub fn holds_silence(&self) -> bool {
        self.quiet >= self.buf.len()
    }

    /// Feeds `input` and writes it `len` frames late through `put`, one
    /// sample at a time. `silent`: the caller knows `input` is all zeros.
    #[inline]
    fn feed(&mut self, input: &[f32], silent: bool, mut put: impl FnMut(usize, f32)) {
        let len = self.buf.len();
        if len == 0 {
            for (k, &x) in input.iter().enumerate() {
                put(k, x);
            }
            return;
        }
        for (k, &x) in input.iter().enumerate() {
            put(k, core::mem::replace(&mut self.buf[self.at], x));
            self.at = if self.at + 1 == len { 0 } else { self.at + 1 };
        }
        self.quiet = if silent {
            self.quiet.saturating_add(input.len())
        } else {
            0
        };
    }

    /// Adds `input`, delayed, into `sum`.
    pub fn add(&mut self, input: &[f32], silent: bool, sum: &mut [f32]) {
        self.feed(input, silent, |k, y| sum[k] += y);
    }

    /// Writes `input`, delayed, into `out`.
    pub fn run(&mut self, input: &[f32], out: &mut [f32]) {
        self.feed(input, false, |k, y| out[k] = y);
    }
}

/// One audio cable into an input port: its source and the delay that
/// lines it up with the slot's latest arrival.
#[derive(Debug, Default)]
pub(crate) struct Source {
    pub slot: usize,
    pub port: usize,
    pub delay: Ring,
    /// Frames from the edit that made it to its first sound.
    pub empty: usize,
    /// It carries sound to a running module that did not hear its source.
    pub new: bool,
}

impl Source {
    pub fn new((slot, port): (usize, usize)) -> Self {
        Self {
            slot,
            port,
            delay: Ring::default(),
            empty: 0,
            new: false,
        }
    }
}

/// Sets every cable's delay for a graph run in `order`. `latency[s]` is
/// slot `s`'s module latency; `wiring[s]` its input ports' cables. Returns
/// each slot's arrival, how late its output is against the sequencers'
/// clock, and whether a latency is ambiguous: a back edge brings audio
/// later than the slot it feeds expects, so a cycle runs through a latent
/// module and no delay can line it up. Allocates.
pub(crate) fn compensate(
    order: &[usize],
    latency: &[usize],
    wiring: &mut [Option<&mut Vec<Vec<Source>>>],
) -> (Vec<usize>, bool) {
    let mut arrival = std::vec![0; latency.len()];
    let mut target_of = std::vec![0; latency.len()];
    let mut done = std::vec![false; latency.len()];
    // Back edges as (source, slot), judged once every arrival is known.
    let mut back = Vec::new();
    for &s in order {
        let Some(ports) = wiring.get_mut(s).and_then(Option::as_mut) else {
            continue;
        };
        // Only sources that ran earlier this block count: a back edge
        // reads the previous block and gets no delay.
        let known = |c: &Source| done.get(c.slot).copied().unwrap_or(false);
        let target = ports
            .iter()
            .flatten()
            .filter(|c| known(c))
            .map(|c| arrival[c.slot])
            .max()
            .unwrap_or(0);
        for c in ports.iter_mut().flatten() {
            let len = if known(c) {
                target - arrival[c.slot]
            } else {
                back.push((c.slot, s));
                0
            };
            if c.delay.len() != len {
                c.delay = Ring::new(len);
            }
            c.empty = len;
        }
        target_of[s] = target;
        arrival[s] = target + latency.get(s).copied().unwrap_or(0);
        done[s] = true;
    }
    let ambiguous = back
        .iter()
        .any(|&(from, to)| done.get(from) == Some(&true) && arrival[from] > target_of[to]);
    (arrival, ambiguous)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_delays_by_its_length_across_blocks() {
        let mut r = Ring::new(3);
        let mut out = [0.0; 4];
        r.run(&[1.0, 2.0, 3.0, 4.0], &mut out);
        assert_eq!(out, [0.0, 0.0, 0.0, 1.0]);
        r.run(&[5.0, 6.0], &mut out[..2]);
        assert_eq!(out[..2], [2.0, 3.0]);
        let mut sum = [10.0; 2];
        r.add(&[0.0, 0.0], true, &mut sum);
        assert_eq!(sum, [14.0, 15.0]);
        assert!(!r.holds_silence(), "6 is still inside");
        r.add(&[0.0], true, &mut sum[..1]);
        assert!(r.holds_silence());
        // Silence need not be fed to it now: a click after it is as late.
        let mut out = [0.0; 5];
        r.run(&[1.0, 0.0, 0.0, 0.0, 0.0], &mut out);
        assert_eq!(out, [0.0, 0.0, 0.0, 1.0, 0.0]);
    }

    #[test]
    fn a_ring_of_another_length_goes_on_from_the_old() {
        let mut old = Ring::new(3);
        old.run(&[1.0, 2.0, 3.0, 4.0], &mut [0.0; 4]);
        let mut out = [0.0; 5];
        let mut longer = Ring::new(4);
        assert_eq!(longer.take_over(&old), 1);
        longer.run(&[5.0; 5], &mut out);
        assert_eq!(out, [0.0, 2.0, 3.0, 4.0, 5.0]);
        let mut shorter = Ring::new(1);
        assert_eq!(shorter.take_over(&old), 0);
        assert!(!shorter.holds_silence());
        shorter.run(&[5.0; 5], &mut out);
        assert_eq!(out, [4.0, 5.0, 5.0, 5.0, 5.0]);
        let mut first = Ring::new(2);
        assert_eq!(first.take_over(&Ring::new(0)), 2);
        assert!(first.holds_silence());
    }

    #[test]
    fn a_zero_ring_passes_and_never_allocates() {
        let mut r = Ring::new(0);
        assert_eq!(r.buf.capacity(), 0);
        let mut out = [0.0; 2];
        r.run(&[1.0, 2.0], &mut out);
        assert_eq!(out, [1.0, 2.0]);
        assert!(r.holds_silence());
    }

    #[test]
    fn parallel_paths_meet_at_the_latest_arrival() {
        // 0 → 1 (latency 59) → 3; 0 → 2 (latency 0) → 3; 3 also hears 4,
        // a source that runs after it (a back edge), and 1 on a second port.
        let latency = [0, 59, 0, 0, 7];
        let mut wiring: Vec<Vec<Vec<Source>>> = std::vec![
            Vec::new(),
            std::vec![std::vec![Source::new((0, 0))]],
            std::vec![std::vec![Source::new((0, 0))]],
            std::vec![
                std::vec![Source::new((2, 0)), Source::new((4, 0))],
                std::vec![Source::new((1, 0))],
            ],
            std::vec![std::vec![Source::new((3, 0))]],
        ];
        let order = [0, 1, 2, 3, 4];
        let mut refs: Vec<Option<&mut Vec<Vec<Source>>>> = wiring.iter_mut().map(Some).collect();
        let (arrival, ambiguous) = compensate(&order, &latency, &mut refs);
        assert_eq!(arrival, [0, 59, 0, 59, 66]);
        assert!(
            ambiguous,
            "the cycle through slot 4 is late by its 7 frames"
        );
        let lens: Vec<Vec<usize>> = wiring[3]
            .iter()
            .map(|p| p.iter().map(|c| c.delay.len()).collect())
            .collect();
        assert_eq!(lens, [std::vec![59, 0], std::vec![0]]);
    }
}
