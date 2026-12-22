//! How a sequence's steps fall into pages of pads.

use core::ops::Range;

use alloc::format;
use alloc::string::{String, ToString};
use confu_sdk::Signature;

use crate::project::STEPS;

/// The most steps a page shows, a pad each.
pub const PAGE_STEPS: usize = 16;

/// The pages of a sequence written in one time signature: a bar each, or a
/// bar of more than [`PAGE_STEPS`] over two, cut on the beat nearest its
/// middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pages {
    /// Steps in a bar, a beat and a bar's first page.
    bar: usize,
    beat: usize,
    first: usize,
}

impl Default for Pages {
    fn default() -> Self {
        Self::of(Signature::COMMON)
    }
}

impl Pages {
    /// The pages of `signature`.
    pub fn of(signature: Signature) -> Self {
        // A step is a sixteenth, two to an eighth.
        let bar = 2 * usize::from(signature.eighths());
        let beat = bar / usize::from(signature.beats());
        let first = if bar > PAGE_STEPS {
            (bar / 2).next_multiple_of(beat)
        } else {
            bar
        };
        Self { bar, beat, first }
    }

    /// Steps in a bar.
    pub fn bar(self) -> usize {
        self.bar
    }

    /// Whether a bar takes two pages.
    fn split(self) -> bool {
        self.first < self.bar
    }

    /// The pages a sequence of `length` steps shows: at least one.
    pub fn count(self, length: usize) -> usize {
        self.page(length.saturating_sub(1)) + 1
    }

    /// The page `step` is on.
    pub fn page(self, step: usize) -> usize {
        let (bar, into) = (step / self.bar, step % self.bar);
        if self.split() {
            2 * bar + usize::from(into >= self.first)
        } else {
            bar
        }
    }

    /// The steps of `page`, within [`STEPS`]: none past the last.
    pub fn steps(self, page: usize) -> Range<usize> {
        let (from, to) = if self.split() {
            let bar = page / 2 * self.bar;
            if page.is_multiple_of(2) {
                (bar, bar + self.first)
            } else {
                (bar + self.first, bar + self.bar)
            }
        } else {
            (page * self.bar, (page + 1) * self.bar)
        };
        from.min(STEPS)..to.min(STEPS)
    }

    /// The bar and the beat, from 1, that start on `step`.
    pub fn beat(self, step: usize) -> Option<(usize, usize)> {
        let (bar, into) = (step / self.bar, step % self.bar);
        (into.is_multiple_of(self.beat)).then_some((bar + 1, into / self.beat + 1))
    }

    /// What `page` is called: its bar from 1, and which part of a split one.
    pub fn name(self, page: usize) -> String {
        if self.split() {
            let part = if page.is_multiple_of(2) { 'a' } else { 'b' };
            format!("{}{part}", page / 2 + 1)
        } else {
            (page + 1).to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_signature_pages_hold_every_step_once() {
        for signature in Signature::all() {
            let pages = Pages::of(signature);
            let mut next = 0;
            for page in 0..pages.count(STEPS) {
                let steps = pages.steps(page);
                assert_eq!(steps.start, next, "{signature}");
                assert!((1..=PAGE_STEPS).contains(&steps.len()), "{signature}");
                assert!(steps.clone().all(|step| pages.page(step) == page));
                assert!(pages.beat(steps.start).is_some(), "{signature}: on a beat");
                next = steps.end;
            }
            assert_eq!(next, STEPS, "{signature}");
            assert!(pages.count(STEPS) <= 8 && pages.count(0) == 1);
            assert!(pages.steps(pages.count(STEPS)).is_empty());
        }
    }

    #[test]
    fn time_signature_pages_are_bars_or_halves_of_long_ones() {
        let of = |beats, unit| Pages::of(Signature::new(beats, unit).expect("a signature"));
        let two = |p: Pages| (p.steps(0), p.steps(1), p.name(0), p.name(1), p.name(2));
        let named = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        let want = |x, y, (a, b, c)| (x, y, a, b, c);
        assert_eq!(two(of(4, 4)), want(0..16, 16..32, named("1", "2", "3")));
        assert_eq!(two(of(7, 8)), want(0..14, 14..28, named("1", "2", "3")));
        assert_eq!(two(of(5, 4)), want(0..12, 12..20, named("1a", "1b", "2a")));
        assert_eq!(two(of(12, 8)), want(0..12, 12..24, named("1a", "1b", "2a")));
        assert_eq!(of(3, 4).beat(16), Some((2, 2)));
        assert_eq!(of(3, 4).beat(17), None);
        assert_eq!(of(7, 8).beat(26), Some((2, 7)));
    }
}
