//! Waveform analysis for the screens: three peak bands a column.
//!
//! A column is 1/441 s of the track at any sample rate. The mono mix
//! splits at 600 Hz and 4 kHz through Linkwitz-Riley crossovers (two
//! Butterworth sections an edge, so neighbouring bands meet at −6 dB), and
//! each column keeps each band's absolute peak, and the unsplit one, as a
//! byte linear in amplitude. Coarser levels halve the columns, keeping the
//! larger of each pair, until one fits a screen tile. Only level 0 is
//! stored; the rest rebuild in one pass.

use alloc::vec::Vec;
use confu_dsp::filter::Svf;
use core::f32::consts::FRAC_1_SQRT_2;

use crate::wav::Error;

/// Columns a second at level 0.
pub const COLUMNS_PER_SECOND: u32 = 441;
/// Top of the low band.
pub const LOW_HZ: f32 = 600.0;
/// Bottom of the high band.
pub const HIGH_HZ: f32 = 4_000.0;
/// The coarsest level has at most this many columns: one screen tile.
pub const TILE: usize = 2048;
/// Frames one [`Analyser::slice`] takes: a part of a frame on the slowest
/// device, however long the track.
pub const SLICE: usize = 8_192;

const MAGIC: &[u8; 4] = b"CFWV";
const VERSION: u8 = 1;
const HEADER: usize = 9;

/// One column's peaks, 0 for silence to 255 for full scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Column {
    /// Under 600 Hz.
    pub low: u8,
    /// 600 Hz to 4 kHz.
    pub mid: u8,
    /// Over 4 kHz.
    pub high: u8,
    /// The whole signal.
    pub all: u8,
}

impl Column {
    /// Each peak the larger of the two.
    pub fn max(self, o: Self) -> Self {
        Self {
            low: self.low.max(o.low),
            mid: self.mid.max(o.mid),
            high: self.high.max(o.high),
            all: self.all.max(o.all),
        }
    }
}

/// Builds a [`Wave`] from interleaved frames fed in pieces of any size.
pub struct Analyser {
    rate: u64,
    channels: usize,
    frame: u64,
    end: u64,
    peak: [f32; 4],
    split: [Svf; 6],
    wave: Wave,
}

impl Analyser {
    /// An analyser for `channels` interleaved channels at `rate` Hz.
    pub fn new(rate: u32, channels: usize) -> Self {
        let rate = rate.max(1);
        let edge = |hz| {
            let mut f = Svf::default();
            f.set(hz, FRAC_1_SQRT_2, rate as f32);
            f
        };
        let (low, high) = (edge(LOW_HZ), edge(HIGH_HZ));
        let rate = u64::from(rate);
        Self {
            rate,
            channels: channels.max(1),
            frame: 0,
            end: rate.div_ceil(u64::from(COLUMNS_PER_SECOND)),
            peak: [0.0; 4],
            split: [low, low, low, high, high, high],
            wave: Wave::new(Vec::new()),
        }
    }

    /// Adds whole frames; a trailing part frame is ignored.
    pub fn push(&mut self, interleaved: &[f32]) {
        let scale = 1.0 / self.channels as f32;
        for frame in interleaved.chunks_exact(self.channels) {
            if self.frame == self.end {
                self.close();
            }
            let x = frame.iter().sum::<f32>() * scale;
            let x = if x.is_finite() { x } else { 0.0 };
            let [a, b, c, d, e, f] = &mut self.split;
            let lows = a.process(x);
            let low = b.process(lows.low).low;
            let highs = d.process(c.process(lows.high).high);
            let bands = [low, e.process(highs.low).low, f.process(highs.high).high, x];
            for (p, v) in self.peak.iter_mut().zip(bands) {
                *p = p.max(v.abs());
            }
            self.frame += 1;
        }
    }

    /// Adds the next [`SLICE`] frames of `track`, the whole of it each time.
    /// Returns whether any are left, so that a long track never holds a
    /// frame; [`Analyser::wave`] shows it growing.
    pub fn slice(&mut self, track: &[f32]) -> bool {
        let from = (self.frame as usize * self.channels).min(track.len());
        let to = (from + SLICE * self.channels).min(track.len());
        self.push(&track[from..to]);
        track.len() - to >= self.channels
    }

    /// The wave so far, at every level.
    pub fn wave(&self) -> &Wave {
        &self.wave
    }

    fn close(&mut self) {
        let [low, mid, high, all] = self.peak.map(|p| (p.min(1.0) * 255.0 + 0.5) as u8);
        self.wave.push(Column {
            low,
            mid,
            high,
            all,
        });
        self.peak = [0.0; 4];
        let next = self.wave.levels[0].len() as u64 + 1;
        self.end = (next * self.rate).div_ceil(u64::from(COLUMNS_PER_SECOND));
    }

    /// The finished wave, with a last part column if frames remain.
    pub fn finish(mut self) -> Wave {
        let columns = self.wave.levels[0].len() as u64;
        let start = (columns * self.rate).div_ceil(u64::from(COLUMNS_PER_SECOND));
        if self.frame > start {
            self.close();
        }
        self.wave
    }
}

/// A track's peaks at every level, level 0 finest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wave {
    levels: Vec<Vec<Column>>,
}

impl Wave {
    /// A wave from its level-0 columns, building the coarser levels.
    pub fn new(base: Vec<Column>) -> Self {
        let mut levels = alloc::vec![base];
        while let Some(last) = levels.last().filter(|l| l.len() > TILE) {
            let next = last
                .chunks(2)
                .map(|p| p.iter().fold(Column::default(), |m, &c| m.max(c)))
                .collect();
            levels.push(next);
        }
        Self { levels }
    }

    /// Adds a column at the end, touching one column a level.
    fn push(&mut self, column: Column) {
        let mut fine = 0;
        for (n, level) in self.levels.iter_mut().enumerate() {
            let at = if n == 0 { level.len() } else { (fine - 1) / 2 };
            match level.get_mut(at) {
                Some(c) => *c = c.max(column),
                None => level.push(column),
            }
            fine = level.len();
        }
        if fine > TILE {
            // One level more, of the tile and a column it no longer fits.
            let more = Self::new(self.levels.pop().unwrap_or_default());
            self.levels.extend(more.levels);
        }
    }

    /// Every level, finest first; the last fits one [`TILE`].
    pub fn levels(&self) -> &[Vec<Column>] {
        &self.levels
    }

    /// Level 0 as bytes for the cache, keyed by the source's digest.
    pub fn to_bytes(&self) -> Vec<u8> {
        let base = &self.levels[0];
        let mut out = Vec::with_capacity(HEADER + base.len() * 4);
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        out.extend_from_slice(&(base.len() as u32).to_le_bytes());
        for c in base {
            out.extend_from_slice(&[c.low, c.mid, c.high, c.all]);
        }
        out
    }

    /// Reads [`Wave::to_bytes`] back, rebuilding the coarser levels.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        let (head, body) = bytes.split_at_checked(HEADER).ok_or(Error("truncated"))?;
        if &head[..4] != MAGIC || head[4] != VERSION {
            return Err(Error("not a wave of this version"));
        }
        let len = u32::from_le_bytes([head[5], head[6], head[7], head[8]]) as usize;
        if body.len() != len * 4 {
            return Err(Error("the column count is not the size"));
        }
        let base = body
            .chunks_exact(4)
            .map(|c| Column {
                low: c[0],
                mid: c[1],
                high: c[2],
                all: c[3],
            })
            .collect();
        Ok(Self::new(base))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_dsp::math;
    use std::vec;

    fn tone(hz: f64, rate: u32, seconds: f64, channels: usize) -> Vec<f32> {
        let frames = (f64::from(rate) * seconds) as usize;
        let mut out = Vec::with_capacity(frames * channels);
        for i in 0..frames {
            let phase = (i as f64 * hz / f64::from(rate)).fract() * core::f64::consts::TAU;
            let x = 0.8 * math::sin(phase as f32);
            out.extend(core::iter::repeat_n(x, channels));
        }
        out
    }

    fn wave(samples: &[f32], rate: u32, channels: usize) -> Wave {
        let mut a = Analyser::new(rate, channels);
        a.push(samples);
        a.finish()
    }

    #[test]
    fn wave_tones_land_in_their_band() {
        for rate in [44_100, 48_000] {
            for (hz, band) in [(80.0, 0), (1_500.0, 1), (11_000.0, 2)] {
                let w = wave(&tone(hz, rate, 0.5, 2), rate, 2);
                // Skip the filters' settling; eight columns hold a period of the lowest tone.
                for span in w.levels()[0][20..200].chunks(8) {
                    let c = span.iter().fold(Column::default(), |m, &c| m.max(c));
                    let peaks = [c.low, c.mid, c.high];
                    assert!((200..=205).contains(&c.all), "{hz} Hz all {c:?}");
                    for (i, p) in peaks.into_iter().enumerate() {
                        if i == band {
                            assert!(p >= 190, "{hz} Hz at {rate}: {c:?}");
                        } else {
                            assert!(p <= 10, "{hz} Hz at {rate}: {c:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn wave_columns_are_441_a_second_at_any_rate_and_any_piece_size() {
        for rate in [22_050, 44_100, 48_000, 96_000] {
            let samples = tone(440.0, rate, 1.0, 1);
            let whole = wave(&samples, rate, 1);
            assert_eq!(whole.levels()[0].len(), 441, "{rate}");
            let mut a = Analyser::new(rate, 1);
            for piece in samples.chunks(37) {
                a.push(piece);
            }
            assert_eq!(a.finish(), whole);
        }
        // A part column still counts; no frames, no columns.
        assert_eq!(wave(&[0.5; 101], 44_100, 1).levels()[0].len(), 2);
        assert_eq!(wave(&[], 44_100, 1).levels(), &[vec![]]);
    }

    #[test]
    fn perf_wave_analysis_sliced_grows_level_by_level_to_the_whole() {
        let samples = tone(300.0, 44_100, 21.0, 2);
        let mut a = Analyser::new(44_100, 2);
        let (mut slices, mut before) = (0, 0);
        loop {
            let more = a.slice(&samples);
            slices += 1;
            let base = a.wave().levels()[0].clone();
            assert!(base.len() > before, "the wave fills in with each slice");
            before = base.len();
            assert_eq!(*a.wave(), Wave::new(base), "every level so far");
            if !more {
                break;
            }
        }
        assert_eq!(slices, (44_100 * 21_usize).div_ceil(SLICE));
        assert_eq!(a.finish(), wave(&samples, 44_100, 2));
    }

    #[test]
    fn wave_levels_keep_the_larger_of_each_pair_down_to_one_tile() {
        let mut samples = vec![0.0; 44_100 * 12];
        samples[44_100 * 7 + 3] = 1.0;
        samples[100] = f32::NAN;
        let w = wave(&samples, 44_100, 1);
        let levels = w.levels();
        assert_eq!(levels.len(), 3);
        assert_eq!(
            levels.iter().map(Vec::len).collect::<Vec<_>>(),
            [5_292, 2_646, 1_323]
        );
        for pair in levels.windows(2) {
            for (i, c) in pair[1].iter().enumerate() {
                let fine = &pair[0][i * 2..(i * 2 + 2).min(pair[0].len())];
                assert_eq!(*c, fine.iter().fold(Column::default(), |m, &f| m.max(f)));
            }
        }
        // The click shows at every level; the non-finite sample reads as silence.
        assert_eq!(levels[2][3087 / 4].all, 255);
        assert_eq!(levels[0][0].all, 0);
    }

    #[test]
    fn wave_bytes_round_trip_and_reject_damage() {
        let w = wave(&tone(150.0, 44_100, 7.0, 2), 44_100, 2);
        let bytes = w.to_bytes();
        assert_eq!(bytes.len(), HEADER + 3087 * 4);
        assert_eq!(Wave::from_bytes(&bytes), Ok(w));
        assert!(Wave::from_bytes(&bytes[..bytes.len() - 1]).is_err());
        assert!(Wave::from_bytes(&bytes[..5]).is_err());
        let mut other = bytes.clone();
        other[4] = VERSION + 1;
        assert!(Wave::from_bytes(&other).is_err());
    }
}
