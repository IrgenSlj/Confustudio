//! Where to cut a recording: at its hits, in equal parts, off its silence,
//! or into a loop, and the pitch of the note it holds. Runs outside realtime. Each takes planar PCM.

use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use confu_json::few::sort_by;

use crate::Sample;

/// The amount [`hits`] rests on.
pub const AMOUNT: f32 = 0.5;

/// Frames in the pieces [`floor`] compares.
const PIECE: usize = 1024;
/// Frames in the steps [`trim`] moves by.
const STEP: usize = 64;
/// A recording whose quietest piece is above this part of its peak has no
/// silence: -30 dB.
const NO_SILENCE: f32 = 0.031_6;
/// Sound is this much above the noise: 12 dB.
const ABOVE: f32 = 4.0;
/// And above this part of the peak, however clean the recording: -80 dB.
const INAUDIBLE: f32 = 1e-4;

/// Ways to cut a whole recording into pieces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    /// At its [`hits`], with their amount.
    Hits(f32),
    /// Into this many [`equal`] parts, each cut where it is [`quiet`].
    Equal(usize),
}

/// Seconds a cut between equal parts moves at most, to where it is quiet.
const NUDGE: f32 = 0.002;

/// The frames `sample` is cut at, ascending: every way to slice asks here,
/// so all cut alike. Both channels are heard as one.
pub fn starts(sample: &Sample, how: How) -> Vec<u32> {
    let rate = sample.header().rate;
    let pcm = one(sample);
    let mut starts = match how {
        How::Hits(amount) => hits(&pcm, rate, amount),
        How::Equal(n) => parts(&pcm, rate, n),
    };
    if let Some(first) = starts.first_mut() {
        *first = begins(*first, rate);
    }
    starts.dedup();
    starts.into_iter().map(|at| at as u32).collect()
}

/// Both channels of `sample` as one.
pub(crate) fn one(sample: &Sample) -> Vec<f32> {
    let (left, right) = (sample.channel(0), sample.channel(1));
    left.iter().zip(right).map(|(l, r)| (l + r) * 0.5).collect()
}

/// `n` parts of `pcm`, each from where it is quiet.
pub(crate) fn parts(pcm: &[f32], rate: u32, n: usize) -> Vec<usize> {
    let reach = ((rate as f32 * NUDGE) as usize).min(pcm.len() / n.max(1) / 2);
    let nudge = |at| if at == 0 { 0 } else { quiet(pcm, at, reach) };
    let mut starts: Vec<usize> = equal(pcm.len(), n).into_iter().map(nudge).collect();
    starts.dedup();
    starts
}

/// Where a piece that starts at `at` is cut: what is struck as the recording
/// begins loses nothing of its start.
pub(crate) fn begins(at: usize, rate: u32) -> usize {
    if at < rate as usize / 100 { 0 } else { at }
}

pub(crate) fn rms(pcm: &[f32]) -> f32 {
    libm::sqrtf(pcm.iter().map(|x| x * x).sum::<f32>() / pcm.len().max(1) as f32)
}

pub(crate) fn peak(pcm: &[f32]) -> f32 {
    pcm.iter().fold(0.0, |peak, x| peak.max(x.abs()))
}

/// The noise in a recording: the level (RMS) of its quietest piece,
/// wherever that is.
pub fn floor(pcm: &[f32]) -> f32 {
    let whole = pcm.chunks_exact(PIECE);
    if whole.len() == 0 {
        return rms(pcm);
    }
    whole.map(rms).fold(f32::INFINITY, f32::min)
}

/// The recording without the silence before and after it, given its
/// [`floor`]. One that is never silent stays whole, and so does one that is
/// nothing but silence.
pub fn trim(pcm: &[f32], floor: f32) -> Range<usize> {
    let peak = peak(pcm);
    let level = (floor * ABOVE).max(peak * INAUDIBLE);
    let sounds = |step: &[f32]| rms(step) > level;
    if floor > peak * NO_SILENCE {
        return 0..pcm.len();
    }
    let steps = || pcm.chunks(STEP);
    match (steps().position(sounds), steps().rposition(sounds)) {
        (Some(first), Some(last)) => first * STEP..((last + 1) * STEP).min(pcm.len()),
        _ => 0..pcm.len(),
    }
}

/// The starts of `n` parts of equal length; no more parts than frames.
pub fn equal(frames: usize, n: usize) -> Vec<usize> {
    let n = n.min(frames);
    (0..n)
        .map(|i| (i as u64 * frames as u64 / n as u64) as usize)
        .collect()
}

/// The quietest place to cut within `reach` frames of `at`, the nearest one
/// if several are, so a slice starts and ends without a click.
pub fn quiet(pcm: &[f32], at: usize, reach: usize) -> usize {
    let at = at.min(pcm.len());
    let loud = |i: usize| {
        let before = i.checked_sub(1).map_or(0.0, |i| pcm[i].abs());
        before + pcm.get(i).map_or(0.0, |x| x.abs())
    };
    (at.saturating_sub(reach)..=at.saturating_add(reach).min(pcm.len()))
        .min_by(|&a, &b| (loud(a).total_cmp(&loud(b))).then(a.abs_diff(at).cmp(&b.abs_diff(at))))
        .unwrap_or(at)
}

/// The pitch in Hz of a note `pcm` holds, from 25 Hz to 2 kHz: how far the
/// sound moves until it is like itself again, at places all along. None if
/// it has none, or not the same one nearly throughout.
pub fn pitch(pcm: &[f32], rate: u32) -> Option<f32> {
    let pcm = &pcm[trim(pcm, floor(pcm))];
    let longest = rate as usize / 25;
    let shortest = rate as usize / 2_000;
    let room = pcm.len().checked_sub(2 * longest + 2)?;
    // Every so many frames, 48 000 a second at most.
    let by = (rate as usize / 48_000).max(1);
    let mut apart = vec![0.0_f32; longest + 2];
    let mut heard: Vec<f32> = Vec::with_capacity(PLACES);
    for i in 0..PLACES {
        let at = &pcm[room * i / (PLACES - 1)..];
        // Against how unlike it was on average until then, so that a sound
        // that hardly moves is not taken for alike.
        let mut sum = 0.0;
        for (lag, apart) in apart.iter_mut().enumerate().skip(1) {
            let pairs = at[..longest].iter().zip(&at[lag..]).step_by(by);
            let unlike: f32 = pairs.map(|(x, y)| (x - y) * (x - y)).sum();
            sum += unlike;
            *apart = if sum > 0.0 {
                unlike * lag as f32 / sum
            } else {
                1.0
            };
        }
        let near = (shortest..=longest).find(|&lag| apart[lag] < ALIKE);
        let lag = near.map(|mut lag| {
            while lag < longest && apart[lag + 1] < apart[lag] {
                lag += 1;
            }
            // Between frames: the foot of a curve through three.
            let [a, b, c] = [apart[lag - 1], apart[lag], apart[lag + 1]];
            let bend = a - 2.0 * b + c;
            let off = if bend > 0.0 {
                0.5 * (a - c) / bend
            } else {
                0.0
            };
            lag as f32 + off.clamp(-0.5, 0.5)
        });
        heard.extend(lag.map(|lag| rate as f32 / lag));
    }
    sort_by(&mut heard, f32::total_cmp);
    let hz = *heard.get(heard.len() / 2)?;
    let same = |x: &&f32| (**x / hz - 1.0).abs() < SAME;
    let agree = heard.iter().filter(same).count();
    (agree * 3 >= PLACES * 2).then_some(hz)
}

/// The places [`pitch`] listens at, how unlike the sound may be there, and
/// how far two of them may differ: half a semitone.
const PLACES: usize = 9;
const ALIKE: f32 = 0.15;
const SAME: f32 = 0.03;

/// The best loop in a held sound: from where to where, all `within` it, and
/// how alike the sound is around both ends, up to 1. All channels count, so
/// a turn that only one side makes well is no good one. A longer loop wins
/// over a hardly better short one, as a short one is heard as a buzz.
///
/// None if it is silent, or too short for a loop of a tenth of a second.
pub fn turn(channels: &[&[f32]], rate: u32, within: Range<usize>) -> Option<(Range<usize>, f32)> {
    let frames = channels.iter().map(|c| c.len()).min()?;
    let (from, to) = (within.start, within.end.min(frames));
    // What is compared around each end, and the shortest loop.
    let reach = rate as usize / 100;
    let shortest = rate as usize / 10;
    if to < from + 2 * reach + shortest {
        return None;
    }
    let alike = |a: usize, b: usize, by: usize| {
        let (mut apart, mut both) = (0.0_f32, 0.0_f32);
        for c in channels {
            let (a, b) = (&c[a - reach..a + reach], &c[b - reach..b + reach]);
            for (x, y) in a.iter().zip(b).step_by(by) {
                apart += (x - y) * (x - y);
                both += x * x + y * y;
            }
        }
        (both > 0.0).then(|| 1.0 - apart / both)
    };
    let last = to - reach;
    let room = (last - from - reach - shortest) as f32;
    let mut best: Option<(f32, usize, usize)> = None;
    // Roughly first: a few starts, ends far enough apart to miss no wave.
    let coarse = (rate as usize / 12_000).max(1);
    for i in 0..STARTS {
        let a = from + reach + (room * 0.5) as usize * i / STARTS;
        for b in (a + shortest..=last).step_by(coarse) {
            let Some(score) = alike(a, b, 2 * coarse) else {
                continue;
            };
            let worth = score + LONGER * (b - a - shortest) as f32 / room.max(1.0);
            if best.is_none_or(|best| worth > best.0) {
                best = Some((worth, a, b));
            }
        }
    }
    let (_, a, near) = best?;
    let (score, b) = (near.saturating_sub(coarse).max(a + shortest)..=(near + coarse).min(last))
        .filter_map(|b| Some((alike(a, b, 1)?, b)))
        .max_by(|x, y| x.0.total_cmp(&y.0))?;
    Some((a..b, score))
}

/// The starts [`turn`] tries, and what a loop as long as can be is worth.
const STARTS: usize = 8;
const LONGER: f32 = 0.02;

/// Bands an octave, and the span they cover in Hz.
const BANDS: f32 = 6.0;
const LOW: f32 = 40.0;
const HIGH: f32 = 16_000.0;
/// Seconds between two looks at the sound.
const HOP: f32 = 0.004;
/// Looks back to what a band is compared with.
const BACK: usize = 3;
/// How far below its loudest a band still counts: power, 60 dB.
const DEPTH: f32 = 1e6;
/// Seconds two hits are apart at least.
const APART: f32 = 0.04;
/// Seconds the usual restlessness of the sound is taken over, each way.
const AROUND: f32 = 0.1;
/// The part of the strongest hit a hit needs, at amounts 0, 1/2 and 1.
const NEEDS: [f32; 3] = [0.8, 0.06, 0.01];

/// The frames where something is struck, in order: how much the sound grows
/// in each band of the ear, against how restless it is around there.
/// `amount` goes from 0, only the strongest, to 1, everything; more only
/// adds. [`AMOUNT`] suits a drum loop.
///
/// Made for drums, with or without a bass. A note that slides or swells into
/// the next has no such place and is missed; a filter that sweeps fast can
/// look like one that is not there.
pub fn hits(pcm: &[f32], rate: u32, amount: f32) -> Vec<usize> {
    let needs = needs(amount);
    let mut starts: Vec<usize> = (struck(pcm, rate).into_iter())
        .filter(|f| f.1 >= needs)
        .map(|f| f.0)
        .collect();
    starts.dedup();
    starts
}

/// The part of the strongest hit a hit needs at `amount`.
pub(crate) fn needs(amount: f32) -> f32 {
    let [few, middle, all] = NEEDS;
    let amount = amount.clamp(0.0, 1.0) * 2.0;
    if amount < 1.0 {
        few * libm::powf(middle / few, amount)
    } else {
        middle * libm::powf(all / middle, amount - 1.0)
    }
}

/// Every hit that counts at the highest amount: its frame, and its strength
/// as a part of the strongest.
pub(crate) fn struck(pcm: &[f32], rate: u32) -> Vec<(usize, f32)> {
    let rate = rate as f32;
    let hop = ((rate * HOP) as usize).max(1);
    let growth = growth(pcm, rate, hop);
    let around = (AROUND / HOP) as usize;
    let apart = (APART / HOP) as usize;
    let near = |i: usize, by: usize| i.saturating_sub(by)..(i + by + 1).min(growth.len());
    let mut found: Vec<(usize, f32)> = Vec::new();
    for (i, &g) in growth.iter().enumerate() {
        let highest = near(i, apart).all(|j| growth[j] < g || (growth[j] == g && j >= i));
        if !highest {
            continue;
        }
        let mut usual = growth[near(i, around)].to_vec();
        sort_by(&mut usual, f32::total_cmp);
        let strength = g - usual[usual.len() / 2];
        if strength > 0.0 {
            found.push((i, strength));
        }
    }
    let strongest = found.iter().fold(0.0_f32, |s, f| s.max(f.1));
    let least = NEEDS[2] * strongest;
    (found.into_iter().filter(|f| f.1 >= least))
        .map(|(i, strength)| (start(pcm, rate, i * hop), strength / strongest))
        .collect()
}

/// How much louder the sound gets at each hop, summed over the bands. A
/// band that only moves to its neighbour does not count.
fn growth(pcm: &[f32], rate: f32, hop: usize) -> Vec<f32> {
    let size = ((rate * 0.016) as usize).next_power_of_two();
    let fourier = Fourier::new(size);
    let edges = edges(rate, size);
    let bands = edges.len() - 1;
    let looks = pcm.len().div_ceil(hop);
    let mut power = vec![0.0_f32; looks * bands];
    let (mut re, mut im) = (vec![0.0; size], vec![0.0; size]);
    // Two looks to a transform: one real, one imaginary.
    for (pair, out) in power.chunks_mut(2 * bands).enumerate() {
        for (k, side) in [&mut re, &mut im].into_iter().enumerate() {
            let from = ((2 * pair + k) * hop) as isize - (size / 2) as isize;
            for (i, (x, w)) in side.iter_mut().zip(&fourier.window).enumerate() {
                let at = usize::try_from(from + i as isize).ok();
                *x = w * at.and_then(|at| pcm.get(at)).copied().unwrap_or(0.0);
            }
        }
        fourier.run(&mut re, &mut im);
        let (one, two) = out.split_at_mut(bands);
        for band in 0..bands {
            let (mut a, mut b) = (0.0, 0.0);
            for k in edges[band]..edges[band + 1] {
                let m = size - k;
                let (r, s) = (re[k] + re[m], im[k] - im[m]);
                let (u, v) = (im[k] + im[m], re[m] - re[k]);
                a += r * r + s * s;
                b += u * u + v * v;
            }
            one[band] = a;
            if let Some(two) = two.get_mut(band) {
                *two = b;
            }
        }
    }
    let loudest = power.iter().fold(0.0_f32, |a, &b| a.max(b));
    if loudest <= 0.0 {
        return vec![0.0; looks];
    }
    for p in &mut power {
        *p = libm::log2f(1.0 + *p / loudest * DEPTH);
    }
    let mut growth = vec![0.0; looks];
    for (i, g) in growth.iter_mut().enumerate() {
        let now = &power[i * bands..][..bands];
        // Before the first look there was silence.
        let before = i.checked_sub(BACK).map(|i| &power[i * bands..][..bands]);
        *g = (0..bands)
            .map(|b| {
                let was = before.map_or(0.0, |p| {
                    (p[b.saturating_sub(1)..(b + 2).min(bands)].iter())
                        .fold(0.0, |a: f32, &b| a.max(b))
                });
                (now[b] - was).max(0.0)
            })
            .sum();
    }
    growth
}

/// The transform's lines where each band starts, and where the last ends.
fn edges(rate: f32, size: usize) -> Vec<usize> {
    let line = rate / size as f32;
    let top = HIGH.min(rate * 0.45);
    let mut edges = vec![(LOW / line).max(1.0) as usize];
    let mut hz = LOW;
    while hz < top {
        hz *= libm::exp2f(1.0 / BANDS);
        let at = (hz.min(top) / line) as usize;
        if at > edges[edges.len() - 1] {
            edges.push(at);
        }
    }
    edges
}

/// Where the sound that grows the most around `about` begins: the first
/// millisecond well over what was there before. It listens to the change
/// from frame to frame, so a bass underneath hides little.
fn start(pcm: &[f32], rate: f32, about: usize) -> usize {
    let ms = ((rate * 0.001) as usize).max(1);
    let from = about.saturating_sub(16 * ms);
    let to = (about + 12 * ms).min(pcm.len());
    let change: Vec<f32> = (from..to)
        .step_by(ms)
        .map(|at| {
            (at..(at + ms).min(to))
                .map(|i| {
                    let d = pcm[i] - i.checked_sub(1).map_or(0.0, |i| pcm[i]);
                    d * d
                })
                .sum()
        })
        .collect();
    let Some(top) = (0..change.len()).max_by(|&a, &b| change[a].total_cmp(&change[b])) else {
        return about.min(pcm.len());
    };
    let before = &change[..top];
    let was = before.iter().fold(f32::INFINITY, |a, &b| a.min(b));
    let was = if was.is_finite() { was } else { 0.0 };
    let over = was * 4.0 + change[top] * 0.02;
    // Back from the top, to where it had not begun.
    match before.iter().rposition(|&c| c <= over) {
        Some(still) => from + (still + 1) * ms,
        None if from == 0 => 0,
        // It swells out of a sound as loud: no better place than this.
        None => about,
    }
}

/// A radix-2 Fourier transform of one size, with its window.
struct Fourier {
    window: Vec<f32>,
    turns: Vec<(f32, f32)>,
}

impl Fourier {
    fn new(size: usize) -> Self {
        let turn = |i: usize| core::f64::consts::TAU * i as f64 / size as f64;
        Self {
            window: (0..size)
                .map(|i| (0.5 - 0.5 * libm::cos(turn(i))) as f32)
                .collect(),
            turns: (0..size / 2)
                .map(|i| (libm::cos(turn(i)) as f32, -libm::sin(turn(i)) as f32))
                .collect(),
        }
    }

    fn run(&self, re: &mut [f32], im: &mut [f32]) {
        let n = re.len();
        let shift = usize::BITS - n.trailing_zeros();
        for i in 0..n {
            let j = i.reverse_bits() >> shift;
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut half = 1;
        while half < n {
            let stride = n / (2 * half);
            for (re, im) in re
                .chunks_exact_mut(2 * half)
                .zip(im.chunks_exact_mut(2 * half))
            {
                let (ra, rb) = re.split_at_mut(half);
                let (ia, ib) = im.split_at_mut(half);
                for k in 0..half {
                    let (cos, sin) = self.turns[k * stride];
                    let r = rb[k] * cos - ib[k] * sin;
                    let i = rb[k] * sin + ib[k] * cos;
                    (rb[k], ib[k]) = (ra[k] - r, ia[k] - i);
                    ra[k] += r;
                    ia[k] += i;
                }
            }
            half *= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn tone(hz: f32, level: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|i| {
                level * libm::sinf(core::f32::consts::TAU * (hz * i as f32 / RATE as f32 % 1.0))
            })
            .collect()
    }

    /// Repeatable noise.
    fn noise(level: f32, frames: usize) -> Vec<f32> {
        let mut x = 0x2545_f491_u32;
        (0..frames)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                level * (x as f32 / 2_147_483_648.0 - 1.0)
            })
            .collect()
    }

    fn sample(channels: &[&[f32]], rate: u32) -> Sample {
        let header = [rate, channels.len() as u32, channels[0].len() as u32];
        let mut pcm = b"CFP1".to_vec();
        pcm.extend(header.iter().flat_map(|x| x.to_le_bytes()));
        pcm.extend(
            channels
                .iter()
                .flat_map(|c| c.iter())
                .flat_map(|x| x.to_le_bytes()),
        );
        Sample::from_canonical(&pcm).unwrap()
    }

    fn mix(a: &mut [f32], b: &[f32]) {
        a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
    }

    #[test]
    fn silence_is_cut_off_by_the_noise_it_measures_not_by_the_start() {
        // Loud from the first frame, so the start says nothing of the noise.
        let mut pcm = noise(0.002, 48_000);
        mix(&mut pcm[..9_600], &tone(220.0, 0.5, 9_600));
        mix(&mut pcm[24_000..33_600], &tone(220.0, 0.1, 9_600));
        let quiet = floor(&pcm);
        assert!((0.001..0.0013).contains(&quiet), "{quiet}");
        let kept = trim(&pcm, quiet);
        assert_eq!(kept.start, 0);
        assert!(
            (33_600 - 2 * STEP..=33_600 + STEP).contains(&kept.end),
            "{kept:?}"
        );

        let mut late = noise(0.002, 48_000);
        mix(&mut late[20_000..], &tone(220.0, 0.5, 28_000));
        let kept = trim(&late, floor(&late));
        assert!((20_000 - STEP..=20_000).contains(&kept.start), "{kept:?}");
        assert_eq!(kept.end, 48_000);
    }

    #[test]
    fn what_never_falls_silent_stays_whole_and_so_does_silence() {
        let mut full = tone(110.0, 0.05, 48_000);
        mix(&mut full[12_000..24_000], &tone(330.0, 0.5, 12_000));
        for pcm in [full, vec![0.0; 5_000], vec![0.3; 10], Vec::new()] {
            assert_eq!(trim(&pcm, floor(&pcm)), 0..pcm.len());
        }
    }

    #[test]
    fn equal_parts_cover_the_recording_and_never_outnumber_its_frames() {
        assert_eq!(equal(100, 3), [0, 33, 66]);
        assert_eq!(equal(2, 16), [0, 1]);
        assert!(equal(0, 4).is_empty() && equal(9, 0).is_empty());
        assert_eq!(equal(usize::MAX >> 8, 2)[1], usize::MAX >> 9);
    }

    #[test]
    fn a_cut_moves_to_the_quietest_place_near_it() {
        let pcm = tone(100.0, 0.5, 4_800);
        // Through zero every 240 frames.
        assert_eq!(quiet(&pcm, 700, 100), 720);
        assert_eq!(quiet(&pcm, 700, 0), 700);
        assert_eq!(quiet(&[0.0; 50], 20, 10), 20, "all alike: it stays");
        assert_eq!(quiet(&[], 5, 5), 0);
        assert_eq!(quiet(&pcm, 9_000, 1), 4_800, "past the end is the end");
    }

    #[test]
    fn hits_come_where_a_sound_starts_and_a_higher_amount_only_adds() {
        let mut pcm = noise(0.001, 96_000);
        let struck = [0, 24_000, 48_000, 72_000];
        for (at, level) in struck.into_iter().zip([0.8, 0.05, 0.5, 0.01]) {
            let mut hit = noise(level, 12_000);
            for (i, x) in hit.iter_mut().enumerate() {
                *x *= libm::expf(-(i as f32) / 2_000.0);
            }
            mix(&mut pcm[at..], &hit);
        }
        let mut before: Vec<usize> = Vec::new();
        for amount in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let found = hits(&pcm, RATE, amount);
            assert!(before.iter().all(|b| found.contains(b)), "at {amount}");
            assert!(found.is_sorted());
            before = found;
        }
        let found = hits(&pcm, RATE, AMOUNT);
        assert_eq!(found.len(), struck.len(), "{found:?}");
        assert!(
            found.iter().zip(struck).all(|(f, s)| f.abs_diff(s) <= 48),
            "{found:?}"
        );
        assert_eq!(hits(&pcm, RATE, 0.0).first(), Some(&0));
        for pcm in [&[][..], &[0.0; 9_000], &[0.5]] {
            assert!(hits(pcm, RATE, 1.0).len() <= 1);
        }
    }

    /// Both channels count, and an equal part starts where it is quiet.
    #[test]
    fn a_whole_recording_is_cut_in_one_call() {
        let mut left = noise(0.001, 48_000);
        let mut right = left.clone();
        mix(&mut left[..], &noise(0.8, 6_000));
        mix(&mut right[24_000..], &noise(0.8, 6_000));
        let stereo = sample(&[&left, &right], RATE);
        let hits = starts(&stereo, How::Hits(AMOUNT));
        assert!(
            hits.len() == 2 && hits[0] == 0 && hits[1].abs_diff(24_000) <= 48,
            "{hits:?}"
        );
        // Through zero every 240 frames; a third is 1600.
        let mono = sample(&[&tone(100.0, 0.5, 4_800)], RATE);
        assert_eq!(starts(&mono, How::Equal(3)), [0, 1_680, 3_120]);
        assert_eq!(starts(&mono, How::Equal(1)), [0]);
        let tiny = sample(&[&[0.5, 0.5]], RATE);
        assert_eq!(starts(&tiny, How::Equal(64)), [0, 1]);
    }

    #[test]
    fn a_loop_turns_where_both_sides_repeat() {
        // Left repeats every 480 frames, right every 1,120: both, 3,360.
        let (left, right) = (
            tone(100.0, 0.4, 96_000),
            tone(48_000.0 / 1_120.0, 0.4, 96_000),
        );
        let (range, score) = turn(&[&left, &right], RATE, 10_000..90_000).unwrap();
        assert_eq!((range.end - range.start) % 3_360, 0, "{range:?}");
        assert!(score > 0.999 && range.start >= 10_000 && range.end <= 90_000);
        assert!(range.end - range.start > 40_000, "a long one: {range:?}");
        // Noise has no good turn, and says so.
        let (_, poor) = turn(&[&noise(0.3, 48_000)], RATE, 0..48_000).unwrap();
        assert!(poor < 0.5, "{poor}");
        assert!(turn(&[&left], RATE, 0..5_000).is_none(), "too short");
        assert!(turn(&[&[0.0; 48_000]], RATE, 0..48_000).is_none(), "silent");
        assert!(turn(&[], RATE, 0..10).is_none());
    }

    #[test]
    fn a_held_note_has_a_pitch_and_a_beat_has_none() {
        let cents = |found: f32, hz: f32| 1200.0 * libm::log2f(found / hz);
        for hz in [32.7_f32, 55.0, 220.7, 440.0, 1000.0, 1800.0] {
            // A note that dies away between silences, its octave louder.
            let mut pcm = noise(0.000_1, 72_000);
            for (n, level) in [(1.0, 0.2), (2.0, 0.4), (3.0, 0.1)] {
                let part = tone(hz * n, level, 48_000);
                for (i, x) in part.into_iter().enumerate() {
                    pcm[12_000 + i] += x * libm::expf(-(i as f32) / 24_000.0);
                }
            }
            let found = pitch(&pcm, RATE).unwrap_or(0.0);
            assert!(cents(found, hz).abs() < 5.0, "{hz} Hz is heard at {found}");
            // The same frames twice as fast are an octave higher.
            if hz < 900.0 {
                let fast = pitch(&pcm, 2 * RATE).unwrap_or(0.0);
                assert!(cents(fast, 2.0 * hz).abs() < 5.0, "{hz} Hz: {fast}");
            }
        }
        assert_eq!(pitch(&noise(0.3, 48_000), RATE), None, "noise");
        assert_eq!(pitch(&[0.0; 48_000], RATE), None, "silence");
        assert_eq!(pitch(&tone(200.0, 0.5, 2_000), RATE), None, "too short");
        let tune: Vec<f32> = [220.0, 262.0, 330.0, 440.0]
            .into_iter()
            .flat_map(|hz| tone(hz, 0.5, 12_000))
            .collect();
        assert_eq!(pitch(&tune, RATE), None, "a tune");
    }
}
