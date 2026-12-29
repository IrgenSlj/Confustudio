//! A recording too long to be resident: some of its pages, in slots that who
//! supplies them fills and reuses.

use alloc::vec::Vec;

use crate::{Header, valid};

/// Frames a page has of its own.
pub const PAGE: usize = 32_768;
/// Frames of its neighbours it holds on either side, so that no read looks at
/// two pages: the reach of the widest one.
pub const GUARD: usize = 128;
/// Frames a page comes with.
pub const PAGED: usize = GUARD + PAGE + GUARD;
/// Pages that are there at once: 8 MiB in stereo.
pub const SLOTS: usize = 32;

/// No slot has the page.
const NONE: u8 = u8::MAX;

/// The slots, and where each page of the recording is.
#[derive(Debug)]
pub struct Pages {
    header: Header,
    /// The page in each slot.
    holds: [Option<u32>; SLOTS],
    /// The slot of each page.
    slots: Vec<u8>,
    pcm: Vec<f32>,
}

impl Pages {
    /// Room for the pages of the recording `header` tells of, none there yet.
    pub fn new(header: Header) -> Result<Self, &'static str> {
        let (mut slots, mut pcm) = (Vec::new(), Vec::new());
        let count = (header.frames as usize).div_ceil(PAGE);
        let samples = SLOTS * header.channels as usize * PAGED;
        (slots.try_reserve_exact(count))
            .and_then(|()| pcm.try_reserve_exact(samples))
            .map_err(|_| "Could not reserve sample memory.")?;
        slots.resize(count, NONE);
        pcm.resize(samples, 0.0);
        Ok(Self {
            header,
            holds: [None; SLOTS],
            slots,
            pcm,
        })
    }

    /// The recording's format.
    #[must_use]
    pub fn header(&self) -> Header {
        self.header
    }

    /// The page `frame` is on; the end is on the last.
    #[must_use]
    pub fn page(&self, frame: u32) -> u32 {
        (frame / PAGE as u32).min(self.slots.len() as u32 - 1)
    }

    /// Whether the page `frame` is on is there.
    #[must_use]
    pub fn has(&self, frame: u32) -> bool {
        self.slots[self.page(frame) as usize] != NONE
    }

    /// The page in `slot`.
    #[must_use]
    pub fn holds(&self, slot: usize) -> Option<u32> {
        *self.holds.get(slot)?
    }

    /// Both channels around `frame`, as far as the page it is on goes, and the
    /// place of `frame` in them; none while that page is not there. Mono is on
    /// both sides.
    #[must_use]
    pub fn around(&self, frame: u32) -> Option<([&[f32]; 2], u32)> {
        let page = self.page(frame);
        let slot = self.slots[page as usize];
        if slot == NONE {
            return None;
        }
        let first = page * PAGE as u32;
        // Its last page ends where the recording does.
        let long = GUARD + ((self.header.frames - first) as usize).min(PAGE + GUARD);
        let side = |channel: u32| {
            let channel = channel.min(self.header.channels - 1) as usize;
            let from = (usize::from(slot) * self.header.channels as usize + channel) * PAGED;
            &self.pcm[from..from + long]
        };
        Some(([side(0), side(1)], frame - first + GUARD as u32))
    }

    /// Puts `page` into `slot`, over the one there: `pcm` has [`PAGED`] frames
    /// of each channel, one channel after the other, silent outside the
    /// recording. Whether it was a page of it and sound.
    pub fn put(&mut self, slot: usize, page: u32, pcm: &[f32]) -> bool {
        let long = self.header.channels as usize * PAGED;
        let known = slot < SLOTS && (page as usize) < self.slots.len();
        if !known || pcm.len() != long || !pcm.iter().all(|&x| valid(x)) {
            return false;
        }
        self.pcm[slot * long..][..long].copy_from_slice(pcm);
        if let Some(old) = self.holds[slot].replace(page) {
            self.slots[old as usize] = NONE;
        }
        // It moved: the slot it was in is free.
        let was = core::mem::replace(&mut self.slots[page as usize], slot as u8);
        if was != NONE && usize::from(was) != slot {
            self.holds[usize::from(was)] = None;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two pages and a bit, in stereo.
    const FRAMES: u32 = 2 * PAGE as u32 + 100;

    fn at(channel: usize, frame: i64) -> f32 {
        if (0..i64::from(FRAMES)).contains(&frame) {
            (frame as f32 + 1.0) / 1e5 * [1.0, -1.0][channel]
        } else {
            0.0
        }
    }

    fn page(n: u32) -> Vec<f32> {
        let from = i64::from(n) * PAGE as i64 - GUARD as i64;
        (0..2)
            .flat_map(|c| (from..from + PAGED as i64).map(move |frame| at(c, frame)))
            .collect()
    }

    fn pages() -> Pages {
        Pages::new(Header::new(48_000, 2, FRAMES as usize).unwrap()).unwrap()
    }

    #[test]
    fn a_page_reads_as_the_recording_does_around_it() {
        let mut pages = pages();
        assert!((0..3).all(|n| pages.put(7 - n as usize, n, &page(n))));
        for frame in [0, 1, 32_767, 32_768, 40_000, 65_535, 65_536, FRAMES - 1] {
            let (pcm, here) = pages.around(frame).expect("it is there");
            for (c, side) in pcm.into_iter().enumerate() {
                for by in -128..=128 {
                    let there = usize::try_from(i64::from(here) + by).ok();
                    let read = there.and_then(|i| side.get(i)).copied().unwrap_or(0.0);
                    assert_eq!(read, at(c, i64::from(frame) + by), "{frame} {by}");
                }
            }
        }
        // The end is on the last page, just past what it reads.
        let (pcm, here) = pages.around(FRAMES).unwrap();
        assert_eq!(pcm[0].len(), here as usize);
    }

    #[test]
    fn a_slot_has_one_page_and_a_page_one_slot() {
        let mut pages = pages();
        assert!(!pages.has(0) && pages.around(0).is_none());
        assert!(pages.put(3, 0, &page(0)));
        assert!(pages.put(3, 1, &page(1)), "over it");
        assert!(!pages.has(0) && pages.has(32_768));
        assert!(pages.put(4, 1, &page(1)), "elsewhere");
        assert_eq!((pages.holds(3), pages.holds(4)), (None, Some(1)));
        assert!(pages.put(3, 2, &page(2)), "the slot it left is free");
        assert!(pages.has(32_768) && pages.has(FRAMES));
    }

    #[test]
    fn what_is_no_page_of_it_changes_nothing() {
        let mut pages = pages();
        assert!(pages.put(0, 0, &page(0)));
        let mut loud = page(1);
        loud[70] = f32::NAN;
        assert!(!pages.put(0, 1, &loud));
        assert!(!pages.put(0, 3, &page(1)), "past its end");
        assert!(!pages.put(SLOTS, 1, &page(1)));
        assert!(!pages.put(0, 1, &page(1)[1..]));
        assert_eq!(pages.holds(0), Some(0));
        assert_eq!(pages.around(5).unwrap().0[0][GUARD + 5], at(0, 5));
    }
}
