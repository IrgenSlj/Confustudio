//! Time signatures and where they put the bar lines.
//!
//! A [`Meter`] is the one place that turns a tick into a bar: the metronome,
//! the count-in, modulation and the interface all ask it. It is counted in
//! eighths, whole numbers, so a long song never drifts off its bar lines.

use crate::PPQ;

/// Ticks per eighth note, what bars are counted in.
const EIGHTH: f64 = PPQ / 2.0;

/// A time signature, 2/4 to 7/4 or 4/8 to 15/8: four to fifteen eighths, so
/// a bar holds whole steps at every sequencer rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Signature {
    beats: u8,
    unit: u8,
}

impl Default for Signature {
    fn default() -> Self {
        Self::COMMON
    }
}

impl Signature {
    /// 4/4.
    pub const COMMON: Self = Self { beats: 4, unit: 4 };

    /// Every signature, quarters first, shortest bar first.
    pub fn all() -> impl Iterator<Item = Self> {
        let of = |unit| move |beats| Self { beats, unit };
        (2..=7).map(of(4)).chain((4..=15).map(of(8)))
    }

    /// `beats` of the note `unit`, 4 or 8; `None` outside the range.
    pub fn new(beats: u8, unit: u8) -> Option<Self> {
        Self::all().find(|s| (s.beats, s.unit) == (beats, unit))
    }

    /// The beats in a bar, the signature's upper number.
    pub fn beats(self) -> u8 {
        self.beats
    }

    /// The note a beat is, the signature's lower number: 4 or 8.
    pub fn unit(self) -> u8 {
        self.unit
    }

    /// Eighths in a bar, 4 to 15.
    pub fn eighths(self) -> u8 {
        self.beats * (8 / self.unit)
    }

    /// Ticks per beat.
    pub fn beat_ticks(self) -> f64 {
        EIGHTH * f64::from(8 / self.unit)
    }

    /// Ticks per bar.
    pub fn bar_ticks(self) -> f64 {
        EIGHTH * f64::from(self.eighths())
    }
}

impl core::fmt::Display for Signature {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}/{}", self.beats, self.unit)
    }
}

/// Runs of bars a [`Meter`] holds: a song's rows.
pub const MAX_RUNS: usize = 64;

/// A bar as [`Meter::bar_at`] finds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    /// Its number, from 0 at tick 0.
    pub index: u64,
    /// The tick it starts on.
    pub start: f64,
    /// Its signature.
    pub signature: Signature,
}

impl Bar {
    /// The tick the next bar starts on.
    pub fn end(&self) -> f64 {
        self.start + self.signature.bar_ticks()
    }

    /// The beat `tick` falls in, from 0.
    pub fn beat_at(&self, tick: f64) -> u64 {
        libm::floor((tick - self.start) / self.signature.beat_ticks()).max(0.0) as u64
    }
}

/// The signatures a song plays through, in runs of bars from tick 0. The
/// runs repeat after the last one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meter {
    runs: [(u32, Signature); MAX_RUNS],
    len: usize,
}

impl Default for Meter {
    fn default() -> Self {
        Signature::COMMON.into()
    }
}

impl From<Signature> for Meter {
    fn from(signature: Signature) -> Self {
        Self {
            runs: [(1, signature); MAX_RUNS],
            len: 1,
        }
    }
}

impl Meter {
    /// The meter of `runs`, each a number of bars in one signature, up to
    /// [`MAX_RUNS`]. Runs of no bars are passed over; without any it is 4/4.
    /// One signature throughout is the same meter however it is cut.
    pub fn new(runs: impl IntoIterator<Item = (u32, Signature)>) -> Self {
        let mut meter = Self::default();
        let mut len = 0;
        for run in runs.into_iter().filter(|r| r.0 > 0).take(MAX_RUNS) {
            meter.runs[len] = run;
            len += 1;
        }
        let first = meter.runs[0].1;
        if meter.runs[..len].iter().all(|run| run.1 == first) {
            return first.into();
        }
        meter.len = len;
        meter
    }

    /// The runs, `(bars, signature)`.
    pub fn runs(&self) -> &[(u32, Signature)] {
        &self.runs[..self.len]
    }

    /// The bar `tick` falls in; the first one before tick 0.
    pub fn bar_at(&self, tick: f64) -> Bar {
        let at = libm::floor(tick.max(0.0) / EIGHTH) as u64;
        let eighths = |&(bars, s): &(u32, Signature)| u64::from(bars) * u64::from(s.eighths());
        let cycle: u64 = self.runs().iter().map(eighths).sum();
        let bars: u64 = self.runs().iter().map(|r| u64::from(r.0)).sum();
        let mut start = at - at % cycle;
        let mut index = at / cycle * bars;
        let mut signature = self.runs[0].1;
        for run in self.runs() {
            signature = run.1;
            let end = start + eighths(run);
            if at < end {
                break;
            }
            start = end;
            index += u64::from(run.0);
        }
        let bar = u64::from(signature.eighths());
        let into = (at - start) / bar;
        Bar {
            index: index + into,
            start: (start + into * bar) as f64 * EIGHTH,
            signature,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn s(beats: u8, unit: u8) -> Signature {
        Signature::new(beats, unit).expect("a signature")
    }

    #[test]
    fn time_signature_runs_from_two_quarters_to_fifteen_eighths() {
        assert_eq!(Signature::all().count(), 18);
        assert!(Signature::all().all(|s| (4..=15).contains(&s.eighths())));
        for (beats, unit) in [(1, 4), (8, 4), (3, 8), (16, 8), (4, 2), (0, 4), (4, 0)] {
            assert_eq!(Signature::new(beats, unit), None, "{beats}/{unit}");
        }
        assert_eq!(s(7, 8).bar_ticks(), 3.5 * PPQ);
        assert_eq!(s(7, 8).beat_ticks(), 0.5 * PPQ);
        assert_eq!(s(3, 4).bar_ticks(), 3.0 * PPQ);
    }

    #[test]
    fn time_signature_runs_find_the_bar_and_the_beat() {
        // 4/4 for two bars, 7/8 for one, then again.
        let meter = Meter::new([(2, s(4, 4)), (0, s(5, 4)), (1, s(7, 8))]);
        let at = |tick| {
            let bar = meter.bar_at(tick);
            (bar.index, bar.start, bar.signature, bar.beat_at(tick))
        };
        assert_eq!(at(-1.0), (0, 0.0, s(4, 4), 0));
        assert_eq!(at(5.0 * PPQ), (1, 4.0 * PPQ, s(4, 4), 1));
        assert_eq!(at(8.0 * PPQ - 0.5), (1, 4.0 * PPQ, s(4, 4), 3));
        assert_eq!(at(8.0 * PPQ), (2, 8.0 * PPQ, s(7, 8), 0));
        assert_eq!(at(11.0 * PPQ), (2, 8.0 * PPQ, s(7, 8), 6));
        assert_eq!(at(11.5 * PPQ), (3, 11.5 * PPQ, s(4, 4), 0));
        assert_eq!(at(19.5 * PPQ), (5, 19.5 * PPQ, s(7, 8), 0));
    }

    #[test]
    fn one_signature_throughout_is_one_meter() {
        assert_eq!(Meter::new([]), Meter::default());
        assert_eq!(
            Meter::new([(3, s(5, 8)), (4, s(5, 8))]),
            Meter::from(s(5, 8))
        );
    }

    proptest! {
        #[test]
        fn time_signature_bars_follow_one_another_without_a_gap(
            runs in prop::collection::vec((1..64u32, 0..18usize), 1..=MAX_RUNS),
            tick in 0.0..1e9f64,
        ) {
            let signature = |i| Signature::all().nth(i).expect("one of 18");
            let meter = Meter::new(runs.into_iter().map(|(bars, i)| (bars, signature(i))));
            let bar = meter.bar_at(tick);
            prop_assert!(bar.start <= tick && tick < bar.end(), "{bar:?} at {tick}");
            prop_assert_eq!(meter.bar_at(bar.start), bar);
            prop_assert_eq!(meter.bar_at(bar.end()).start, bar.end());
            prop_assert_eq!(meter.bar_at(bar.end()).index, bar.index + 1);
        }
    }
}
