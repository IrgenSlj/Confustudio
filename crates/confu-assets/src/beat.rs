//! The beat of a recording that brings no bar lines, found in its wave: one
//! steady tempo from the first bar to the last, or none when it is unsure. A
//! wrong beat is worse than none, for SYNC would trust it.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;

use crate::grid::{Grid, Line};
use crate::wave::{BANDS, Wave};

/// The tempos looked for, and the one most tracks are near: a slow track may
/// count double, which bends its pitch least under SYNC.
const SLOWEST: f64 = 70.0;
const FASTEST: f64 = 180.0;
const USUAL: f64 = 122.0;
/// Beats of a bar, and the ticks of a beat.
const BAR: usize = 4;
const TICKS: u32 = 960;
/// The fewest beats that tell a tempo.
const FEWEST: f64 = 32.0;
/// How alike the hits a beat apart are, and how well the parts of the
/// recording agree on where the beat is, at the least.
const ALIKE: f64 = 0.2;
const STEADY: f64 = 0.9;
/// The turns of a beat the hits are held against.
const TURNS: [f64; 3] = [1.0, 2.0, 4.0];
/// How far the first guess may be off, as a part of it.
const OFF: f64 = 0.016;
/// Seconds of a piece, and the pieces of a part.
const PIECE: f64 = 2.0;
const PART: usize = 10;
/// Places in a beat, for where its hits are.
const PLACES: usize = 192;
/// How late a hit shows in the wave, in columns.
const LATE: f64 = 0.3;

/// A number in a plane: how much, and where in the turn.
type Turn = [f64; 2];

fn times([a, b]: Turn, [c, d]: Turn) -> Turn {
    [a * c - b * d, a * d + b * c]
}

/// A turn of `part` of a whole one.
fn turned(part: f64) -> Turn {
    [libm::cos(TAU * part), libm::sin(TAU * part)]
}

fn size([a, b]: Turn) -> f64 {
    libm::hypot(a, b)
}

fn within_one(x: f64) -> f64 {
    x - libm::floor(x)
}

/// How much each column rises over the three before it: the low band, and
/// all of them.
fn hits(wave: &Wave) -> [Vec<f64>; 2] {
    let loud = |p: &[u8; BANDS]| p.map(|x| libm::log1p(f64::from(x) / 4.0));
    let loud: Vec<_> = wave.peaks.iter().map(loud).collect();
    let rise = |i: usize, b: usize| {
        let before = loud[i.saturating_sub(3)..i].iter().map(|p| p[b]);
        let before = before.reduce(f64::max).unwrap_or(f64::MAX);
        (loud[i][b] - before).max(0.0)
    };
    let all = |i| (0..BANDS).map(|b| rise(i, b)).sum();
    [
        (0..loud.len()).map(|i| rise(i, 0)).collect(),
        (0..loud.len()).map(all).collect(),
    ]
}

/// The tempo whose beats the `hits` repeat at, in beats a column, to about
/// one part in a hundred; none when they repeat at none. `rate` columns a
/// second.
fn guess(hits: &[f64], rate: f64) -> Option<f64> {
    let mean = hits.iter().sum::<f64>() / hits.len() as f64;
    let flat: Vec<f64> = hits.iter().map(|x| x - mean).collect();
    let most = (rate * 60.0 / SLOWEST * BAR as f64) as usize + 3;
    let alike = |lag: usize| {
        let later = flat.get(lag..).unwrap_or_default();
        flat.iter().zip(later).map(|(a, b)| a * b).sum::<f64>()
    };
    let alike: Vec<f64> = (0..=most).map(alike).collect();
    let near = |lag: f64| {
        let i = libm::round(lag) as usize;
        alike[i - 1].max(alike[i]).max(alike[i + 1])
    };
    let mut best = (0.0, 0.0);
    let mut bpm = SLOWEST;
    while bpm < FASTEST {
        let beat = rate * 60.0 / bpm;
        let whole = near(beat) + near(2.0 * beat) + near(4.0 * beat);
        let score = whole + 0.5 * (near(beat / 2.0) - near(beat * 1.5));
        let far = libm::log2(bpm / USUAL) / 0.55;
        let score = score * libm::exp(-0.5 * far * far);
        if score > best.0 {
            best = (score, 1.0 / beat);
        }
        bpm *= 1.002;
    }
    (best.0 > ALIKE * 3.0 * alike[0]).then_some(best.1)
}

/// The tempo near `about` that all `hits` agree on, in beats a column; none
/// when the parts of the recording disagree. The hits are turned back piece
/// by piece once, so the work grows with their number and not its square.
fn exact(hits: &[f64], about: f64, rate: f64) -> Option<f64> {
    let piece = (rate * PIECE) as usize;
    let of = |turns: f64| {
        let step = turned(-about * turns);
        let pieces = hits.chunks(piece).enumerate().map(move |(n, chunk)| {
            let mut at = turned(-within_one(about * turns * (n * piece) as f64));
            let mut sum = [0.0; 2];
            for hit in chunk {
                sum = [sum[0] + hit * at[0], sum[1] + hit * at[1]];
                at = times(at, step);
            }
            sum
        });
        pieces.collect::<Vec<Turn>>()
    };
    let pieces = TURNS.map(of);
    // The sum of `pieces` when the beat is `by` faster than `about`.
    let sum = |pieces: &[Turn], turns: f64, by: f64| {
        let step = turned(-by * turns * piece as f64);
        let mut at = [1.0, 0.0];
        let mut sum = [0.0; 2];
        for &one in pieces {
            let one = times(one, at);
            sum = [sum[0] + one[0], sum[1] + one[1]];
            at = times(at, step);
        }
        sum
    };
    let power = |by: f64| -> f64 {
        let all = TURNS.iter().zip(&pieces);
        all.map(|(&t, pieces)| size(sum(pieces, t, by))).sum()
    };
    let mut step = 0.12 / hits.len() as f64;
    let wide = libm::ceil(about * OFF / step) as i32;
    let mut best = (0.0, 0.0);
    let see = |by: f64, best: &mut (f64, f64)| {
        let power = power(by);
        if power > best.0 {
            *best = (power, by);
        }
    };
    for n in -wide..=wide {
        see(f64::from(n) * step, &mut best);
    }
    for _ in 0..4 {
        step /= 2.0;
        let by = best.1;
        see(by - step, &mut best);
        see(by + step, &mut best);
    }
    let by = best.1;
    let mut whole = [0.0; 2];
    let mut parts = 0.0;
    let slip = TURNS[1] * by * (PART * piece) as f64;
    for (n, part) in pieces[1].chunks(PART).enumerate() {
        let one = times(
            sum(part, TURNS[1], by),
            turned(-within_one(slip * n as f64)),
        );
        whole = [whole[0] + one[0], whole[1] + one[1]];
        parts += size(one);
    }
    (size(whole) > STEADY * parts).then_some(about + by)
}

/// Where in a beat the hits are: 0 to 1, by the low ones as much as by all.
fn place([low, all]: &[Vec<f64>; 2], tempo: f64) -> f64 {
    let mut fold = [0.0; PLACES];
    for hits in [low, all] {
        let whole = hits.iter().sum::<f64>().max(1e-9);
        for (i, hit) in hits.iter().enumerate() {
            let at = within_one((i as f64 + 0.5) * tempo) * PLACES as f64;
            fold[(at as usize).min(PLACES - 1)] += hit / whole;
        }
    }
    let wide = (1.6 * tempo * PLACES as f64).max(1.0) as i32;
    let near = |at: i32| {
        (-wide..=wide).map(move |by| (by, fold[(at + by).rem_euclid(PLACES as i32) as usize]))
    };
    let weigh = |at: i32| -> f64 {
        let slope = |by: i32| f64::from(wide + 1 - by.abs());
        near(at).map(|(by, hit)| hit * slope(by)).sum()
    };
    let (mut best, mut most) = (0, 0.0);
    for at in 0..PLACES as i32 {
        let weight = weigh(at);
        if weight > most {
            (best, most) = (at, weight);
        }
    }
    let whole: f64 = near(best).map(|(_, hit)| hit).sum();
    let off: f64 = near(best).map(|(by, hit)| hit * f64::from(by)).sum();
    (f64::from(best) + 0.5 + off / whole.max(1e-9)) / PLACES as f64
}

/// Which of the first four beats begins a bar: the one where a run of beats
/// unlike those a bar before most often starts. `at` tells the column of a
/// beat.
fn downbeat(wave: &Wave, hits: &[Vec<f64>; 2], beats: usize, at: impl Fn(f64) -> usize) -> usize {
    // Each beat: the hits at its sixteenths, and how loud its bands are.
    let shape = |n: usize| {
        let mut shape = [0.0; 8 + BANDS];
        for (k, two) in shape[..8].chunks_mut(2).enumerate() {
            let from = at(n as f64 + k as f64 / 4.0);
            for (out, hits) in two.iter_mut().zip(hits) {
                *out = hits[from..(from + 3).min(hits.len())].iter().sum();
            }
        }
        let (from, to) = (at(n as f64), at(n as f64 + 1.0));
        let columns = &wave.peaks[from..to.max(from + 1)];
        for (b, out) in shape[8..].iter_mut().enumerate() {
            let sum: f64 = columns.iter().map(|p| f64::from(p[b])).sum();
            *out = 2.0 * libm::log1p(sum / columns.len() as f64);
        }
        shape
    };
    let shapes: Vec<_> = (0..beats).map(shape).collect();
    let unlike = |n: usize| -> f64 {
        let pairs = shapes[n].iter().zip(&shapes[n - BAR]);
        pairs.map(|(a, b)| (a - b).abs()).sum()
    };
    let mut change = vec![0.0; BAR];
    change.extend((BAR..beats).map(unlike));
    let mut votes = [0.0; BAR];
    for (n, around) in change.windows(2 * BAR).enumerate().skip(BAR) {
        let (before, after) = around.split_at(BAR);
        let more = after.iter().sum::<f64>() - before.iter().sum::<f64>();
        votes[n % BAR] += more.max(0.0) * more.max(0.0);
    }
    let best = (0..BAR)
        .rev()
        .max_by(|&a, &b| votes[a].total_cmp(&votes[b]));
    best.unwrap_or(0)
}

/// The bar lines of the recording `wave` shows, in bars of four beats, from
/// its first whole bar to its last.
#[must_use]
pub fn find(wave: &Wave) -> Option<Grid> {
    let rate = f64::from(wave.rate) / f64::from(wave.step);
    let columns = wave.peaks.len();
    // Too short, at any tempo.
    if (columns as f64) < FEWEST * rate * 60.0 / FASTEST {
        return None;
    }
    let hits = hits(wave);
    let tempo = exact(&hits[1], guess(&hits[1], rate)?, rate)?;
    let first = place(&hits, tempo);
    let beats = columns as f64 * tempo - first;
    if beats < FEWEST {
        return None;
    }
    let at = |beat: f64| (((beat + first) / tempo) as usize).min(columns - 1);
    let bar = downbeat(wave, &hits, beats as usize, at);
    let frame = |bars: usize| {
        let beat = (bar + bars * BAR) as f64 + first;
        libm::round((beat / tempo - LATE).max(0.0) * f64::from(wave.step)) as u32
    };
    let mut lines: Vec<Line> = (0..)
        .map(frame)
        .take_while(|&frame| frame <= wave.frames)
        .map(|frame| Line {
            frame,
            ticks: TICKS * BAR as u32,
        })
        .collect();
    lines.last_mut()?.ticks = 0;
    Grid::new(TICKS, lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    const STEP: u32 = 480;

    /// A song of so many `seconds` whose beat `beat(n)` starts at that second:
    /// kick, clap and hats, a bass that turns each bar, and a new part every
    /// eight bars; the first beat begins a bar.
    fn song(seconds: usize, beat: impl Fn(f64) -> f64) -> Wave {
        let mut peaks = vec![[4, 4, 4]; seconds * 100];
        let mut hit = |at: f64, band: usize, loud: u8| {
            for (n, column) in peaks
                .iter_mut()
                .skip((at * 100.0) as usize)
                .take(9)
                .enumerate()
            {
                column[band] = column[band].max((loud >> (n / 2)).max(4));
            }
        };
        let mut n = 0;
        while beat(n as f64) < seconds as f64 {
            let (part, bar) = (n / 32, n / 4 % 4);
            hit(beat(n as f64), 0, 220);
            if n % 2 == 1 {
                hit(beat(n as f64), 1, 140);
            }
            hit(beat(n as f64 + 0.5), 2, 60 + 30 * (part % 3) as u8);
            hit(
                beat(n as f64 + 0.25 * bar as f64),
                1,
                60 + 40 * (part % 2) as u8,
            );
            n += 1;
        }
        wave(peaks)
    }

    fn wave(peaks: Vec<[u8; BANDS]>) -> Wave {
        Wave {
            rate: RATE,
            frames: peaks.len() as u32 * STEP,
            step: STEP,
            peaks,
            grid: None,
            key: None,
        }
    }

    /// Asserts that `wave` has its bars every four beats of `bpm` from second
    /// `first` on, to a hundredth of a second and to the end.
    fn finds(wave: &Wave, bpm: f64, first: f64) {
        let grid = find(wave).unwrap();
        let bars: Vec<u32> = grid.bars().collect();
        let long = f64::from(wave.frames) / f64::from(RATE);
        let whole = ((long - first) * bpm / 240.0) as usize;
        assert!(bars.len() + 1 >= whole, "{} bars of {whole}", bars.len());
        for (n, &bar) in bars.iter().enumerate() {
            let right = first + n as f64 * 240.0 / bpm;
            let off = f64::from(bar) / f64::from(RATE) - right;
            assert!(off.abs() < 0.01, "{bpm}: bar {n} is off by {off}");
        }
    }

    #[test]
    fn pl1_finds_beat_from_the_first_bar_to_the_last() {
        for (bpm, first) in [(96.4, 0.37), (121.0, 0.0), (127.98, 1.21), (138.7, 0.05)] {
            finds(&song(180, |n| first + n * 60.0 / bpm), bpm, first);
        }
        // Twenty minutes drift no more than three.
        finds(&song(1_200, |n| 0.5 + n * 60.0 / 124.37), 124.37, 0.5);
    }

    #[test]
    fn pl1_finds_beat_stays_silent_when_unsure() {
        let mut seed = 1_u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        };
        let noise: Vec<_> = (0..18_000).map(|_| [noise(), noise(), noise()]).collect();
        assert_eq!(find(&wave(noise)), None, "noise");
        assert_eq!(find(&wave(vec![[0; BANDS]; 18_000])), None, "silence");
        assert_eq!(find(&wave(Vec::new())), None, "nothing");
        assert_eq!(find(&song(9, |n| n * 0.5)), None, "too short");
        // A band that plays without a click speeds up: 110 to 122 bpm.
        let faster = song(180, |n| 0.545 * n - 0.000_08 * n * n);
        assert_eq!(find(&faster), None, "a tempo that moves");
    }
}
