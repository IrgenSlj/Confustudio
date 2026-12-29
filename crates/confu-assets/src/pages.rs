//! A recording too long to be resident: some of its pages, in slots that the
//! ones who need them reuse.
//!
//! What a deck calls as it plays is `#[inline]`, to be built with the deck: the
//! browser's build of this crate is for size, and took five times as long.

use alloc::vec;
use alloc::vec::Vec;

use crate::{HEADER_BYTES, Header, Key};

/// Frames a page has of its own.
pub const PAGE: usize = 32_768;
/// Frames of its neighbours it holds on either side, so that no read looks at
/// two pages: the reach of the widest one.
pub const GUARD: usize = 128;
/// Frames a page comes with.
pub const PAGED: usize = GUARD + PAGE + GUARD;
/// Pages that are there at once: 8 MiB in stereo.
pub const SLOTS: usize = 32;

/// A page that a module needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Want {
    /// The recording.
    pub key: Key,
    /// Its page.
    pub page: u32,
    /// How many others the module needs more.
    pub rank: usize,
}

/// What a header starts with when no PCM follows it, but comes in pages.
pub const MAGIC: &[u8; 4] = b"CFPP";

/// The header of a recording that comes in pages; none for one that follows
/// whole.
#[must_use]
pub fn parse(header: &[u8]) -> Option<Header> {
    let header = header
        .get(..HEADER_BYTES)
        .filter(|h| h.starts_with(MAGIC))?;
    let [rate, channels, frames] = Header::words(header);
    Header::paged(rate, channels, frames as usize).ok()
}

/// The longest recording that comes in pages, in each channel: 23 minutes at
/// 192 kHz. How many minutes a device takes is the host's to say.
pub const MAX_FRAMES: usize = 1 << 28;

/// Bytes a page of a recording comes as.
#[must_use]
pub fn page_bytes(header: Header) -> usize {
    header.channels as usize * PAGED * 4
}

/// A page as [`Pages::put`] takes it, of the `canonical` frames the recording
/// has for it, its neighbours' with them: after `lead` silent ones, which are
/// [`GUARD`] on the first page and none on the others.
pub fn cut(canonical: &[u8], lead: usize) -> Result<Vec<u8>, &'static str> {
    let header = Header::parse(canonical)?;
    let pcm = &canonical[HEADER_BYTES..];
    let side = 4 * header.frames as usize;
    if pcm.len() != header.pcm_bytes() || 4 * lead + side > 4 * PAGED {
        return Err("Not a page.");
    }
    let mut page = vec![0; page_bytes(header)];
    for (to, from) in page.chunks_exact_mut(4 * PAGED).zip(pcm.chunks_exact(side)) {
        to[4 * lead..][..side].copy_from_slice(from);
    }
    Ok(page)
}

/// No slot has the page.
const NONE: u8 = u8::MAX;

/// Whether every sample of `pcm` is one an asset may have: four at a time, as this runs on
/// the audio thread.
#[inline]
fn sound(pcm: &[u8]) -> bool {
    const MINUS: u32 = 1 << 31;
    let bad = pcm.chunks_exact(4).fold(0, |bad, b| {
        let bits = u32::from_le_bytes(b.try_into().unwrap());
        let size = bits & !MINUS;
        // Above 8; below the smallest normal number and not 0; or minus 0.
        let loud = u32::from(size > 8.0_f32.to_bits());
        let faint = u32::from(size.wrapping_sub(1) < f32::MIN_POSITIVE.to_bits() - 1);
        bad | loud | faint | u32::from(bits == MINUS)
    });
    bad == 0
}

/// The slots, and where each page of the recording is.
#[derive(Debug)]
pub struct Pages {
    header: Header,
    /// The page in each slot that has one.
    held: Vec<u32>,
    /// The slot of each page.
    slots: Vec<u8>,
    pcm: Vec<f32>,
}

impl Pages {
    /// Room for the pages of the recording `header` tells of, none there yet.
    pub fn new(header: Header) -> Result<Self, &'static str> {
        let (mut held, mut slots, mut pcm) = (Vec::new(), Vec::new(), Vec::new());
        let count = (header.frames as usize).div_ceil(PAGE);
        let room = SLOTS.min(count);
        (slots.try_reserve_exact(count))
            .and_then(|()| held.try_reserve_exact(room))
            .and_then(|()| pcm.try_reserve_exact(room * page_bytes(header) / 4))
            .map_err(|_| "Could not reserve sample memory.")?;
        slots.resize(count, NONE);
        Ok(Self {
            header,
            held,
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
    #[inline]
    pub fn page(&self, frame: u32) -> u32 {
        (frame / PAGE as u32).min(self.slots.len() as u32 - 1)
    }

    /// The pages that are there.
    #[must_use]
    pub fn held(&self) -> &[u32] {
        &self.held
    }

    /// Whether `page` is there.
    #[must_use]
    #[inline]
    pub fn has(&self, page: u32) -> bool {
        self.slots.get(page as usize).is_some_and(|&s| s != NONE)
    }

    /// Whether a page finds a slot without taking another's.
    #[must_use]
    pub fn room(&self) -> bool {
        self.held.len() < SLOTS
    }

    /// Both channels around `frame`, as far as the page it is on goes, and the
    /// place of `frame` in them; none while that page is not there. Mono is on
    /// both sides.
    #[must_use]
    #[inline]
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

    /// Puts `page` into a free slot, or without one over the page `old`: `pcm`
    /// has [`PAGED`] frames of each channel, one channel after the other, in
    /// little-endian floats, silent outside the recording. Whether it was a
    /// page of it, sound and with a slot to go to. Never allocates.
    #[inline]
    pub fn put(&mut self, page: u32, pcm: &[u8], old: Option<u32>) -> bool {
        let long = page_bytes(self.header);
        let samples = || (pcm.chunks_exact(4)).map(|b| f32::from_le_bytes(b.try_into().unwrap()));
        let known = (page as usize) < self.slots.len() && !self.has(page);
        if !known || pcm.len() != long || !sound(pcm) {
            return false;
        }
        let slot = if self.room() {
            self.held.push(page);
            self.pcm.extend(samples());
            self.held.len() - 1
        } else if let Some(slot) = self.held.iter().position(|&held| Some(held) == old) {
            let to = &mut self.pcm[slot * long / 4..][..long / 4];
            to.iter_mut().zip(samples()).for_each(|(to, x)| *to = x);
            self.slots[self.held[slot] as usize] = NONE;
            self.held[slot] = page;
            slot
        } else {
            return false;
        };
        self.slots[page as usize] = slot as u8;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::valid;

    /// More pages than slots, the last of a few frames.
    const COUNT: u32 = SLOTS as u32 + 3;
    const FRAMES: u32 = (COUNT - 1) * PAGE as u32 + 100;

    fn at(channel: usize, frame: i64) -> f32 {
        if (0..i64::from(FRAMES)).contains(&frame) {
            (frame as f32 + 1.0) / 1e6 * [1.0, -1.0][channel]
        } else {
            0.0
        }
    }

    fn page(n: u32) -> Vec<u8> {
        let from = i64::from(n) * PAGE as i64 - GUARD as i64;
        (0..2)
            .flat_map(|c| (from..from + PAGED as i64).map(move |frame| at(c, frame)))
            .flat_map(f32::to_le_bytes)
            .collect()
    }

    fn pages() -> Pages {
        Pages::new(Header::new(48_000, 2, FRAMES as usize).unwrap()).unwrap()
    }

    /// Cut from the frames the recording has around it, each page is the one
    /// the slots take: the first with silence before it, the last after it.
    #[test]
    fn pl1_media_a_page_is_cut_with_its_neighbours_edges() {
        for n in [0, 1, COUNT - 1] {
            let from = (i64::from(n) * PAGE as i64 - GUARD as i64).max(0);
            let to = (i64::from(n + 1) * PAGE as i64 + GUARD as i64).min(i64::from(FRAMES));
            let sides = [0, 1].map(|c| (from..to).map(|frame| at(c, frame)).collect::<Vec<_>>());
            let piece = crate::canonical(48_000, &[&sides[0], &sides[1]]).unwrap();
            let lead = if n == 0 { GUARD } else { 0 };
            assert!(cut(&piece, lead).unwrap() == page(n), "page {n}");
        }
        let long = [0.5; PAGED + 1];
        let long = crate::canonical(48_000, &[&long]).unwrap();
        assert!(cut(&long, 0).is_err(), "more than a page");
    }

    #[test]
    fn a_page_reads_as_the_recording_does_around_it() {
        let mut pages = pages();
        assert!(
            [2, COUNT - 1, 0, 1]
                .into_iter()
                .all(|n| pages.put(n, &page(n), None))
        );
        let last = FRAMES - 100;
        for frame in [
            0,
            1,
            32_767,
            32_768,
            40_000,
            65_535,
            65_536,
            last,
            FRAMES - 1,
        ] {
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
        assert!(pages.around(3 * PAGE as u32).is_none());
    }

    #[test]
    fn a_sound_page_has_valid_samples_alone() {
        let tiny = f32::MIN_POSITIVE;
        for x in [
            0.0,
            tiny,
            tiny / 2.0,
            f32::from_bits(1),
            1.0,
            8.0,
            8.000001,
            f32::MAX,
            f32::INFINITY,
            f32::NAN,
        ] {
            for x in [x, -x] {
                let mut pcm = [0; 40];
                pcm[36..].copy_from_slice(&x.to_le_bytes());
                assert_eq!(sound(&pcm), valid(x), "{x}");
            }
        }
    }

    #[test]
    fn a_header_says_whether_its_recording_comes_in_pages() {
        let header = Header::new(48_000, 2, 1_000_000).unwrap();
        let mut bytes = b"CFP1".to_vec();
        for word in [48_000_u32, 2, 1_000_000] {
            bytes.extend(word.to_le_bytes());
        }
        assert_eq!(parse(&bytes), None, "whole");
        bytes[..4].copy_from_slice(MAGIC);
        assert_eq!(parse(&bytes), Some(header));
        assert!(
            Header::parse(&bytes).is_err(),
            "never taken for a whole one"
        );
        assert_eq!(parse(&bytes[..15]), None);
    }

    #[test]
    fn a_page_takes_a_free_slot_and_then_the_one_it_is_told() {
        let mut pages = pages();
        let room = pages.pcm.capacity();
        for n in 0..SLOTS as u32 {
            assert!(pages.room() && pages.put(n, &page(n), None), "{n}");
        }
        let next = SLOTS as u32;
        assert!(!pages.room() && !pages.put(next, &page(next), None), "full");
        assert!(!pages.put(next, &page(next), Some(COUNT - 1)), "not there");
        assert!(pages.put(next, &page(next), Some(7)));
        assert!(pages.has(next) && !pages.has(7) && pages.around(7 * PAGE as u32).is_none());
        let (pcm, here) = pages.around(next * PAGE as u32 + 5).unwrap();
        assert_eq!(
            pcm[1][here as usize],
            at(1, i64::from(next) * PAGE as i64 + 5)
        );
        assert_eq!((pages.held().len(), pages.pcm.capacity()), (SLOTS, room));
    }

    #[test]
    fn what_is_no_page_of_it_changes_nothing() {
        let mut pages = pages();
        assert!(pages.put(0, &page(0), None));
        let mut loud = page(1);
        loud[70 * 4..][..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(!pages.put(1, &loud, None));
        assert!(!pages.put(COUNT, &page(1), None), "past its end");
        assert!(!pages.put(1, &page(1)[4..], None));
        assert!(!pages.put(0, &page(0), None), "there already");
        assert_eq!(pages.held(), [0]);
    }
}
