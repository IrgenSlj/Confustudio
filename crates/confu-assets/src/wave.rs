//! What a player's screen draws of a recording: how high its low, middle
//! and high band reach, column by column.

use alloc::vec::Vec;

use crate::grid::Grid;
use crate::{HEADER_BYTES, Header};

/// Low, middle and high.
pub const BANDS: usize = 3;
/// Columns a second: about one a point where a wave scrolls.
const COLUMNS: u32 = 100;
/// Where the low band ends and where the high one begins, in Hz.
const SPLITS: [f32; 2] = [180.0, 2_500.0];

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
}

impl Wave {
    /// Listens to all of a `canonical` sound where it lies: a long one is
    /// never in memory twice.
    pub fn of(canonical: &[u8]) -> Result<Self, &'static str> {
        let header = Header::parse(canonical)?;
        let pcm = &canonical[HEADER_BYTES..];
        if pcm.len() != header.pcm_bytes() {
            return Err("Sample length disagrees with its header.");
        }
        let (rate, side) = (header.rate, pcm.len() / header.channels as usize);
        let (left, right) = (&pcm[..side], &pcm[pcm.len() - side..]);
        let step = (rate / COLUMNS).max(1);
        let cut = SPLITS.map(|hz| 1.0 - libm::expf(-core::f32::consts::TAU * hz / rate as f32));
        // Each split falls twice, 12 dB an octave.
        let mut state = [[0.0_f32; 2]; 2];
        let mut most = 0.0_f32;
        let mut columns = Vec::with_capacity(header.frames.div_ceil(step) as usize);
        let column = 4 * step as usize;
        for (l, r) in left.chunks(column).zip(right.chunks(column)) {
            let mut peaks = [0.0_f32; BANDS];
            for (l, r) in l.as_chunks().0.iter().zip(r.as_chunks().0) {
                let x = 0.5 * (f32::from_le_bytes(*l) + f32::from_le_bytes(*r));
                let mut under = [0.0; 2];
                for ((state, cut), under) in state.iter_mut().zip(cut).zip(&mut under) {
                    state[0] += cut * (x - state[0]);
                    state[1] += cut * (state[0] - state[1]);
                    *under = state[1];
                }
                let bands = [under[0], under[1] - under[0], x - under[1]];
                for (peak, band) in peaks.iter_mut().zip(bands) {
                    *peak = peak.max(libm::fabsf(band));
                }
            }
            most = peaks.iter().fold(most, |m, &p| m.max(p));
            columns.push(peaks);
        }
        let scale = 255.0 / most.max(1e-6);
        let small = |peak: f32| libm::roundf(peak * scale) as u8;
        Ok(Self {
            rate,
            frames: header.frames,
            step,
            peaks: columns.into_iter().map(|c| c.map(small)).collect(),
            grid: None,
        })
    }

    /// As [`Wave::parse`] reads it.
    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        let grid = self.grid.as_ref().map(Grid::bytes).unwrap_or_default();
        let head = [self.rate, self.frames, self.step, grid.len() as u32];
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
        let [rate, frames, step, grid] = [0, 1, 2, 3].map(|i| u32::from_le_bytes(head[i]));
        let (grid, peaks) = peaks.split_at_checked(grid as usize)?;
        let (peaks, rest) = peaks.as_chunks();
        let whole = rate > 0 && step > 0 && rest.is_empty();
        (whole && peaks.len() == frames.div_ceil(step) as usize).then(|| Self {
            rate,
            frames,
            step,
            peaks: peaks.to_vec(),
            grid: Grid::parse(grid),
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

    #[test]
    fn a_wave_reads_back_and_a_cut_one_does_not() {
        let mut wave = tones(&[(440.0, 0.5)]);
        assert_eq!(Wave::parse(&wave.bytes()).as_ref(), Some(&wave));
        wave.grid = Grid::new(960, [line(0, 3_840), line(4_000, 0)].into());
        let bytes = wave.bytes();
        assert_eq!(Wave::parse(&bytes), Some(wave));
        assert_eq!(Wave::parse(&bytes[..bytes.len() - 3]), None);
        assert_eq!(Wave::parse(&bytes[..15]), None);
    }
}
