//! What a player's screen draws of a recording: how high its low, middle
//! and high band reach, column by column.

use alloc::vec::Vec;

use crate::chroma::Chroma;
use crate::grid::Grid;
use crate::tonality::Tonality;
use crate::{HEADER_BYTES, Header};

/// Low, middle and high.
pub const BANDS: usize = 3;
/// Columns a second: about one a point where a wave scrolls.
const COLUMNS: u32 = 100;
/// Where the low band ends and where the high one begins, in Hz.
const SPLITS: [f32; 2] = [180.0, 2_500.0];
/// Bits of the grid's length as kept; over them stands the key, or [`NO_KEY`]
/// where the recording tells none. A wave kept before keys has 0 there.
const GRID_BITS: u32 = 24;
const NO_KEY: u8 = 255;

/// A recording's three bands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wave {
    /// Frames a second.
    pub rate: u32,
    /// Its length in frames.
    pub frames: u32,
    /// The frames of a column.
    pub step: u32,
    /// How high each band reaches in each column, the highest of all 255.
    pub peaks: Vec<[u8; BANDS]>,
    /// Its bar lines, if it knows them.
    pub grid: Option<Grid>,
    /// The key it is in, if its sound tells one.
    pub key: Option<Tonality>,
}

impl Wave {
    /// Listens to all of a `canonical` sound where it lies: a long one is
    /// never in memory twice.
    pub fn of(canonical: &[u8]) -> Result<Self, &'static str> {
        let header = Header::parse(canonical)?;
        let mut drawing = Drawing::new(header);
        drawing.push(canonical)?;
        drawing
            .done()
            .ok_or("Sample length disagrees with its header.")
    }

    /// As [`Wave::parse`] reads it.
    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        let grid = self.grid.as_ref().map(Grid::bytes).unwrap_or_default();
        let key = self.key.map_or(NO_KEY, Tonality::byte);
        let long = grid.len() as u32 | u32::from(key) << GRID_BITS;
        let head = [self.rate, self.frames, self.step, long];
        let mut bytes: Vec<u8> = head.into_iter().flat_map(u32::to_le_bytes).collect();
        bytes.extend(grid);
        bytes.extend(self.peaks.iter().flatten());
        bytes
    }

    /// The same in `columns` of them at most, for a list.
    #[must_use]
    pub fn small(&self, columns: u32) -> Self {
        let step = self.frames.div_ceil(columns).max(self.step);
        let across = |n: u32| (f64::from(n) * f64::from(step) / f64::from(self.step)) as usize;
        let peaks = (0..self.frames.div_ceil(step))
            .map(|n| {
                let from = across(n);
                let to = across(n + 1).max(from + 1).min(self.peaks.len());
                let of = &self.peaks[from.min(to)..to];
                core::array::from_fn(|b| of.iter().map(|p| p[b]).max().unwrap_or(0))
            })
            .collect();
        Self {
            step,
            peaks,
            grid: self.grid.clone(),
            ..*self
        }
    }

    /// The wave in `bytes`; none when they are not whole.
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let (head, peaks) = bytes.split_first_chunk::<16>()?;
        let (head, _) = head.as_chunks();
        let [rate, frames, step, long] = [0, 1, 2, 3].map(|i| u32::from_le_bytes(head[i]));
        let key = Tonality::of_byte((long >> GRID_BITS) as u8);
        let long = long & ((1 << GRID_BITS) - 1);
        let (grid, peaks) = peaks.split_at_checked(long as usize)?;
        let (peaks, rest) = peaks.as_chunks();
        let whole = rate > 0 && step > 0 && rest.is_empty();
        (whole && peaks.len() == frames.div_ceil(step) as usize).then(|| Self {
            rate,
            frames,
            step,
            peaks: peaks.to_vec(),
            grid: Grid::parse(grid),
            key,
        })
    }
}

/// A [`Wave`] being drawn of a recording that comes in pieces.
#[derive(Debug)]
pub struct Drawing {
    header: Header,
    step: u32,
    cut: [f32; 2],
    /// Each split falls twice, 12 dB an octave.
    state: [[f32; 2]; 2],
    /// Frames heard.
    heard: u32,
    /// The highest of each band in each column begun.
    columns: Vec<[f32; BANDS]>,
    /// How much each note rings.
    chroma: Chroma,
}

impl Drawing {
    /// Of the recording `header` tells of, none of it heard yet.
    #[must_use]
    pub fn new(header: Header) -> Self {
        let step = (header.rate / COLUMNS).max(1);
        let cut = |hz| 1.0 - libm::expf(-core::f32::consts::TAU * hz / header.rate as f32);
        Self {
            header,
            step,
            cut: SPLITS.map(cut),
            state: [[0.0; 2]; 2],
            heard: 0,
            chroma: Chroma::new(header.rate),
            columns: Vec::with_capacity(header.frames.div_ceil(step) as usize),
        }
    }

    /// Listens to its next piece, a `canonical` sound of its own.
    pub fn push(&mut self, canonical: &[u8]) -> Result<(), &'static str> {
        let header = Header::parse(canonical)?;
        let pcm = &canonical[HEADER_BYTES..];
        let same = (header.rate, header.channels) == (self.header.rate, self.header.channels);
        if !same || pcm.len() != header.pcm_bytes() {
            return Err("Sample length disagrees with its header.");
        }
        let side = pcm.len() / header.channels as usize;
        let (mut left, mut right) = (&pcm[..side], &pcm[pcm.len() - side..]);
        while !left.is_empty() {
            let within = self.heard % self.step;
            if within == 0 {
                self.columns.push([0.0; BANDS]);
            }
            let long = left.len().min(4 * (self.step - within) as usize);
            let (l, r);
            ((l, left), (r, right)) = (left.split_at(long), right.split_at(long));
            self.column(l, r);
            self.heard += long as u32 / 4;
        }
        Ok(())
    }

    /// Hears `left` and `right`, all in the last column.
    fn column(&mut self, left: &[u8], right: &[u8]) {
        let Some(peaks) = self.columns.last_mut() else {
            return;
        };
        for (l, r) in left.as_chunks().0.iter().zip(right.as_chunks().0) {
            let x = 0.5 * (f32::from_le_bytes(*l) + f32::from_le_bytes(*r));
            self.chroma.hear(x);
            let mut under = [0.0; 2];
            for ((state, cut), under) in self.state.iter_mut().zip(self.cut).zip(&mut under) {
                state[0] += cut * (x - state[0]);
                state[1] += cut * (state[0] - state[1]);
                *under = state[1];
            }
            let bands = [under[0], under[1] - under[0], x - under[1]];
            for (peak, band) in peaks.iter_mut().zip(bands) {
                *peak = peak.max(libm::fabsf(band));
            }
        }
    }

    /// The wave, once all of the recording was heard and no more.
    #[must_use]
    pub fn done(&self) -> Option<Wave> {
        let most = self
            .columns
            .iter()
            .flatten()
            .fold(0.0_f32, |m, &p| m.max(p));
        let scale = 255.0 / most.max(1e-6);
        let small = |peak: f32| libm::roundf(peak * scale) as u8;
        (self.heard == self.header.frames).then(|| Wave {
            rate: self.header.rate,
            frames: self.header.frames,
            step: self.step,
            peaks: self.columns.iter().map(|c| c.map(small)).collect(),
            grid: None,
            key: self.chroma.key(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canonical;

    const RATE: u32 = 48_000;

    fn line(frame: u32, ticks: u32) -> crate::grid::Line {
        crate::grid::Line { frame, ticks }
    }

    /// A tenth of a second of `hz` at `level` each, one after the other.
    fn tones(tones: &[(f32, f32)]) -> Wave {
        let pcm: Vec<f32> = (tones.iter())
            .flat_map(|&(hz, level)| {
                (0..4_800).map(move |i| {
                    level * libm::sinf(core::f32::consts::TAU * hz * i as f32 / RATE as f32) + 0.0
                })
            })
            .collect();
        Wave::of(&canonical(RATE, &[&pcm, &pcm]).unwrap()).unwrap()
    }

    #[test]
    fn each_band_shows_its_own_sound_when_it_sounds() {
        let wave = tones(&[(50.0, 0.8), (700.0, 0.4), (9_000.0, 0.4), (50.0, 0.0)]);
        assert_eq!(
            (wave.frames, wave.step, wave.peaks.len()),
            (19_200, 480, 40)
        );
        // Past the first columns of each, where the one before still rings.
        for (band, columns) in wave.peaks.chunks(10).take(BANDS).enumerate() {
            for column in &columns[5..] {
                let most = (0..BANDS).max_by_key(|&b| column[b]);
                assert_eq!(most, Some(band), "{column:?}");
            }
        }
        assert_eq!(wave.peaks[39], [0; BANDS], "silent");
        assert_eq!(wave.peaks.iter().flatten().max(), Some(&255));
    }

    #[test]
    fn a_small_wave_keeps_the_length_the_bars_and_every_peak() {
        let mut wave = tones(&[(50.0, 0.8), (700.0, 0.4), (9_000.0, 0.4), (50.0, 0.0)]);
        wave.grid = Grid::new(960, [line(0, 3_840), line(4_000, 0)].into());
        let small = wave.small(8);
        assert_eq!((small.peaks.len(), small.frames), (8, wave.frames));
        assert_eq!(small.grid, wave.grid);
        for (n, peaks) in small.peaks.iter().enumerate() {
            let of = &wave.peaks[5 * n..5 * n + 5];
            let most = core::array::from_fn(|b| of.iter().map(|p| p[b]).max().unwrap());
            assert_eq!(*peaks, most, "column {n}");
        }
        assert_eq!(Wave::parse(&small.bytes()), Some(small));
        // One shorter than the list is wide stays as it is.
        assert_eq!(wave.small(400), wave);
        let odd = wave.small(7);
        assert_eq!(odd.peaks.len(), 7);
    }

    /// Pieces that end inside a column draw what the whole does.
    #[test]
    fn pl1_media_a_wave_drawn_in_pieces_is_the_whole_ones() {
        let pcm: Vec<f32> = (0..20_000_u32)
            .map(|i| (i.wrapping_mul(i) % 2_001) as f32 / 1_000.0 - 1.0)
            .collect();
        let of = |pcm: &[f32]| canonical(RATE, &[pcm, pcm]).unwrap();
        let whole = of(&pcm);
        let mut drawing = Drawing::new(Header::parse(&whole).unwrap());
        for piece in pcm.chunks(1_237) {
            assert_eq!(drawing.done(), None, "more to come");
            drawing.push(&of(piece)).unwrap();
        }
        assert_eq!(drawing.done(), Some(Wave::of(&whole).unwrap()));
        let mono = canonical(RATE, &[&pcm]).unwrap();
        assert!(drawing.push(&mono).is_err(), "of another recording");
    }

    #[test]
    fn a_wave_reads_back_and_a_cut_one_does_not() {
        let mut wave = tones(&[(440.0, 0.5)]);
        assert_eq!(Wave::parse(&wave.bytes()).as_ref(), Some(&wave));
        wave.grid = Grid::new(960, [line(0, 3_840), line(4_000, 0)].into());
        wave.key = Some(Tonality::new(9, true));
        let bytes = wave.bytes();
        assert_eq!(Wave::parse(&bytes), Some(wave));
        assert_eq!(Wave::parse(&bytes[..bytes.len() - 3]), None);
        assert_eq!(Wave::parse(&bytes[..15]), None);
    }
}
