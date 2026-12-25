//! What a screen needs to show a recording and cut it, without its samples:
//! an outline, its hits by strength, equal parts, its pitch and its best loop.
//! Made once, outside realtime; about 3 KB.

use alloc::vec::Vec;
use core::array;

use crate::Sample;
use crate::cuts;

/// Columns the outline has.
pub const COLUMNS: usize = 1024;
/// Ways to cut into equal parts: 2, 4, 8, 16, 32 and 64.
pub const HALVINGS: usize = 6;
/// Hits it keeps, the strongest.
const HITS: usize = 512;
/// Seconds of a recording that may be one note, and those that are searched
/// for its loop. A longer one is a phrase.
const NOTE: usize = 30;
const HELD: usize = 6;
/// How alike a loop's ends are at least, of 1.
const LOOPS: f32 = 0.8;

/// A recording as [`Study::of`] sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Study {
    /// Frames a second.
    pub rate: u32,
    /// How long it is.
    pub frames: u32,
    /// How many hits [`cuts::AMOUNT`] finds.
    pub usual: u32,
    /// Where something is struck and how hard, a part of the strongest,
    /// which comes first; of two as strong, the earlier does.
    pub hits: Vec<(u32, f32)>,
    /// The note it holds, in Hz; 0 for none.
    pub pitch: f32,
    /// Its best loop, from where to where; as good as none if both are 0.
    pub turn: [u32; 2],
    /// The starts of 2, 4, 8 and so on equal parts.
    pub equal: [Vec<u32>; HALVINGS],
    /// The lowest and the highest sample of each column, a full one 127.
    pub columns: Vec<[i8; 2]>,
}

impl Study {
    /// Listens to all of `sample`.
    pub fn of(sample: &Sample) -> Self {
        let rate = sample.header().rate;
        let pcm = cuts::one(sample);
        let mut hits: Vec<(u32, f32)> = Vec::new();
        for (at, strength) in cuts::struck(&pcm, rate) {
            let at = cuts::begins(at, rate) as u32;
            match hits.last_mut() {
                Some(last) if last.0 == at => last.1 = last.1.max(strength),
                _ => hits.push((at, strength)),
            }
        }
        hits.sort_by(|a, b| b.1.total_cmp(&a.1));
        hits.truncate(HITS);
        let least = cuts::needs(cuts::AMOUNT);
        let second = rate as usize;
        let note = pcm.len() <= NOTE * second;
        let turn = || {
            let mut held = cuts::trim(&pcm, cuts::floor(&pcm));
            held.end = held.end.min(held.start + HELD * second);
            let sides = [sample.channel(0), sample.channel(1)];
            let (turn, alike) = cuts::turn(&sides, rate, held)?;
            (alike >= LOOPS).then_some([turn.start as u32, turn.end as u32])
        };
        Self {
            rate,
            frames: pcm.len() as u32,
            usual: hits.iter().filter(|h| h.1 >= least).count() as u32,
            equal: array::from_fn(|i| {
                let starts = cuts::parts(&pcm, rate, 2 << i);
                starts.into_iter().map(|at| at as u32).collect()
            }),
            hits,
            pitch: (note.then(|| cuts::pitch(&pcm, rate)).flatten()).unwrap_or(0.0),
            turn: note.then(turn).flatten().unwrap_or_default(),
            columns: outline(sample),
        }
    }

    /// The starts of the `n` strongest hits, in order.
    pub fn strongest(&self, n: usize) -> Vec<u32> {
        let mut starts: Vec<u32> = self.hits.iter().take(n).map(|h| h.0).collect();
        confu_json::few::sort(&mut starts);
        starts
    }

    /// As [`Study::parse`] reads it.
    pub fn bytes(&self) -> Vec<u8> {
        let mut words = Vec::from([self.rate, self.frames, self.usual]);
        words.push(self.hits.len() as u32);
        words.extend((self.hits.iter()).flat_map(|h| [h.0, h.1.to_bits()]));
        words.extend([self.pitch.to_bits(), self.turn[0], self.turn[1]]);
        for starts in &self.equal {
            words.push(starts.len() as u32);
            words.extend(starts);
        }
        let mut bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
        bytes.extend((self.columns.iter().flatten()).map(|&x| x.cast_unsigned()));
        bytes
    }

    /// The study in `bytes`; none when they are not whole.
    pub fn parse(mut bytes: &[u8]) -> Option<Self> {
        let [rate, frames, usual, hits] = array::from_fn(|_| word(&mut bytes));
        let hits = (0..hits?)
            .map(|_| Some((word(&mut bytes)?, f32::from_bits(word(&mut bytes)?))))
            .collect::<Option<_>>()?;
        let [pitch, from, to] = array::from_fn(|_| word(&mut bytes));
        let mut equal = array::from_fn(|_| Vec::new());
        for starts in &mut equal {
            let count = word(&mut bytes)?;
            *starts = (0..count)
                .map(|_| word(&mut bytes))
                .collect::<Option<_>>()?;
        }
        let (columns, rest) = bytes.as_chunks();
        let columns = columns.iter().map(|c| c.map(u8::cast_signed)).collect();
        rest.is_empty().then_some(Self {
            rate: rate?,
            frames: frames?,
            usual: usual?,
            hits,
            pitch: f32::from_bits(pitch?),
            turn: [from?, to?],
            equal,
            columns,
        })
    }
}

/// Takes the next word of `bytes`.
fn word(bytes: &mut &[u8]) -> Option<u32> {
    let (word, rest) = bytes.split_first_chunk()?;
    *bytes = rest;
    Some(u32::from_le_bytes(*word))
}

/// The lowest and highest sample of either side, column by column.
fn outline(sample: &Sample) -> Vec<[i8; 2]> {
    let sides = [sample.channel(0), sample.channel(1)];
    let frames = sides[0].len();
    let small = |x: f32| libm::roundf(x.clamp(-1.0, 1.0) * 127.0) as i8;
    let edge = |i: usize| (i as u64 * frames as u64 / COLUMNS as u64) as usize;
    (0..COLUMNS.min(frames * COLUMNS))
        .map(|i| {
            // A short one shows a sample in several columns.
            let from = edge(i);
            let to = edge(i + 1).max(from + 1);
            let all = sides.iter().flat_map(|side| &side[from..to]);
            let (low, high) = all.fold((1.0_f32, -1.0_f32), |(l, h), &x| (l.min(x), h.max(x)));
            [small(low), small(high)]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canonical;
    use crate::cuts::{How, starts};

    const RATE: u32 = 48_000;

    /// Four strokes, each weaker than the one before, on the left only.
    fn strokes() -> Sample {
        let mut left = Vec::from([0.0_f32; 96_000]);
        for (n, level) in [0.9_f32, 0.4, 0.1, 0.03].into_iter().enumerate() {
            for i in 0..6_000 {
                let turn = if i / 20 % 2 == 0 { level } else { -level };
                left[n * 24_000 + i] = turn * libm::expf(-(i as f32) / 1_500.0);
            }
        }
        let right = Vec::from([0.0; 96_000]);
        Sample::from_canonical(&canonical(RATE, &[&left, &right]).unwrap()).unwrap()
    }

    #[test]
    fn a_study_cuts_as_the_recording_itself_is_cut() {
        let sample = strokes();
        let study = Study::of(&sample);
        assert_eq!(study.frames, 96_000);
        let usual = study.strongest(study.usual as usize);
        assert_eq!(usual, starts(&sample, How::Hits(cuts::AMOUNT)));
        for (i, parts) in study.equal.iter().enumerate() {
            assert_eq!(parts, &starts(&sample, How::Equal(2 << i)));
        }
    }

    #[test]
    fn one_hit_more_is_the_next_strongest() {
        let study = Study::of(&strokes());
        for n in 1..=4 {
            let found = study.strongest(n);
            assert_eq!(found.len(), n);
            let near = |(at, want): (&u32, u32)| at.abs_diff(want) <= 96;
            assert!(
                found.iter().zip((0..).step_by(24_000)).all(near),
                "{found:?}"
            );
        }
    }

    #[test]
    fn the_outline_has_both_sides_and_a_short_one_fills_it() {
        let study = Study::of(&strokes());
        assert_eq!(study.columns.len(), COLUMNS);
        let [low, high] = study.columns[0];
        assert!(
            (112..=115).contains(&high) && (-115..=-105).contains(&low),
            "{low} {high}"
        );
        assert_eq!(study.columns[200], [0, 0]);
        let two = canonical(RATE, &[&[1.0, -1.0]]).unwrap();
        let two = Study::of(&Sample::from_canonical(&two).unwrap());
        assert_eq!(
            (two.columns[0], two.columns[COLUMNS - 1]),
            ([127; 2], [-127; 2])
        );
    }

    #[test]
    fn a_study_survives_the_way_to_the_screen_and_half_of_one_is_none() {
        let study = Study::of(&strokes());
        let bytes = study.bytes();
        assert!(bytes.len() < 4_000, "{}", bytes.len());
        assert_eq!(Study::parse(&bytes), Some(study));
        for cut in [0, 5, 16, 40, 500] {
            assert_eq!(Study::parse(&bytes[..cut]), None, "{cut}");
        }
    }
}
