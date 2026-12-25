//! One long recording of an instrument that played a planned list of notes,
//! cut into those notes. The plan says when each was asked for; the
//! recording started some time before, by a clock of its own.

use alloc::vec::Vec;
use core::ops::Range;

use confu_json::few::{sort, sort_by};

use crate::{Sample, cuts};

/// Seconds of silence before the first note, to hear the noise by.
const LEAD: f64 = 1.0;
/// The first note's pause is this many times as long, so that a list in even
/// steps fits the recording in one place only.
const FIRST: f64 = 1.5;
/// Seconds a note may come early or late against the ones before it.
const LOOSE: f64 = 0.03;
/// Seconds between two hits that tell the same delay.
const NEAR: f64 = 0.025;
/// Frames in the steps a note's start is found by: a third of a millisecond.
const STEP: usize = 16;
/// A note starts this much above the noise, or above what still rings: 12 dB.
const ABOVE: f32 = 4.0;
/// Seconds after its start before a note's pitch is listened to.
const SETTLED: f64 = 0.1;
/// Seconds a pitch is measured over: a hundredth of a frame is then a
/// twentieth of a cent.
const LONG: f64 = 0.1;
/// How like itself a note is some periods later, at the least, to have a
/// steady pitch. A stiff string's loud low notes do not.
const ALIKE: f32 = 0.95;
/// Above this many Hz [`cuts::pitch`] hears nothing, so the key is believed.
const HIGH: f32 = 1_900.0;

/// A note to ask an instrument for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    /// The MIDI key, 60 for middle C.
    pub key: u8,
    /// How hard, 1 to 127.
    pub strength: u8,
    /// Which time it is asked for, from 0.
    pub turn: u8,
    /// Seconds from the plan's start to the note's.
    pub at: f64,
}

/// The notes to ask for, in the order they play.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// Ascending by their time.
    pub notes: Vec<Note>,
    /// Seconds each is held.
    pub hold: f64,
    /// Seconds each rings after that, before the next.
    pub tail: f64,
}

impl Plan {
    /// Every one of `keys` at every one of `strengths`, `turns` times each,
    /// the hardest first: they set the level the recording is made at.
    pub fn new(keys: &[u8], strengths: &[u8], turns: u8, hold: f64, tail: f64) -> Self {
        let mut hardest = strengths.to_vec();
        sort_by(&mut hardest, |a, b| b.cmp(a));
        let mut at = LEAD;
        let mut notes = Vec::with_capacity(keys.len() * strengths.len() * usize::from(turns));
        for &strength in &hardest {
            for &key in keys {
                for turn in 0..turns {
                    let pause = if notes.is_empty() { FIRST } else { 1.0 };
                    notes.push(Note {
                        key,
                        strength,
                        turn,
                        at,
                    });
                    at += (hold + tail) * pause;
                }
            }
        }
        Self { notes, hold, tail }
    }

    /// How long it takes to play.
    pub fn seconds(&self) -> f64 {
        let last = self.notes.last().map_or(0.0, |note| note.at);
        last + self.hold + self.tail
    }
}

/// A note as the recording holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    /// Its frames, without the silence around it.
    pub frames: Range<usize>,
    /// Its highest level; 1 or more is too loud to keep.
    pub peak: f32,
    /// Its pitch in Hz, if it is steady: a drum's is not, nor is that of a
    /// stiff string struck hard.
    pub hz: Option<f32>,
}

/// The notes of `plan` in the recording `sample`, in the plan's order: none
/// for one that is not there. None at all if the recording does not fit the
/// plan anywhere.
pub fn cut(sample: &Sample, plan: &Plan) -> Option<Vec<Option<Cut>>> {
    let rate = sample.header().rate;
    let frames = |seconds: f64| (seconds * f64::from(rate)) as usize;
    let pcm = cuts::one(sample);
    let planned: Vec<usize> = plan.notes.iter().map(|note| frames(note.at)).collect();
    let hits = cuts::hits(&pcm, rate, 1.0);
    let mut late = delay(&hits, &planned, frames(NEAR))?;
    let noise = cuts::floor(&pcm);
    let place = |at: usize, late: isize| at.saturating_add_signed(late).min(pcm.len());
    let found = plan.notes.iter().enumerate().map(|(i, note)| {
        let due = place(planned[i], late);
        let from = due.saturating_sub(frames(LOOSE));
        let to = (planned.get(i + 1)).map_or(pcm.len(), |&next| {
            place(next, late).saturating_sub(frames(LOOSE))
        });
        let start = begins(&pcm, from..to, noise)?;
        // The next is looked for where this one was: the clocks drift.
        if start.abs_diff(due) <= frames(LOOSE) {
            late = start as isize - planned[i] as isize;
        }
        let rings = |step: &[f32]| cuts::rms(step) > noise * ABOVE;
        let last = pcm[start..to].chunks(STEP).rposition(rings)?;
        let end = (start + (last + 1) * STEP).min(to);
        let settled = (start + frames(SETTLED)).min(end);
        let held = settled..(start + frames(plan.hold)).clamp(settled, end);
        Some(Cut {
            frames: start..end,
            peak: cuts::peak(&pcm[start..end]),
            hz: tuned(&pcm[held], rate, note.key),
        })
    });
    Some(found.collect())
}

/// How many frames later than `planned` the `hits` come, both ascending: the
/// delay that the most of them agree on, to within `near` frames. None if
/// not even half of the planned ones are there.
pub fn delay(hits: &[usize], planned: &[usize], near: usize) -> Option<isize> {
    let mut apart: Vec<isize> = (hits.iter())
        .flat_map(|&hit| planned.iter().map(move |&at| hit as isize - at as isize))
        .collect();
    sort(&mut apart);
    let (mut from, mut best) = (0, 0..0);
    for to in 0..apart.len() {
        while apart[to] - apart[from] > near as isize {
            from += 1;
        }
        if to + 1 - from > best.len() {
            best = from..to + 1;
        }
    }
    let agree = &apart[best];
    (!agree.is_empty() && agree.len() * 2 >= planned.len()).then(|| agree[agree.len() / 2])
}

/// The first of the frames `within` that is no longer `noise`, nor what rang
/// there before.
fn begins(pcm: &[f32], within: Range<usize>, noise: f32) -> Option<usize> {
    let from = within.start;
    let rang = cuts::rms(&pcm[from.saturating_sub(16 * STEP)..from]);
    let level = noise.max(rang) * ABOVE;
    let mut steps = pcm.get(within)?.chunks_exact(STEP);
    let step = steps.position(|step| cuts::rms(step) > level)?;
    Some(from + step * STEP)
}

/// The pitch in Hz of a held note asked for as `key`.
fn tuned(pcm: &[f32], rate: u32, key: u8) -> Option<f32> {
    let asked = 440.0 * libm::exp2f((f32::from(key) - 69.0) / 12.0);
    let about = cuts::pitch(pcm, rate).or((asked > HIGH).then_some(asked))?;
    let rate = rate as f32;
    let long = (rate * LONG as f32) as usize;
    let room = pcm.len().checked_sub(2 * long + 4)?;
    let pcm = &pcm[room / 2..];
    // A period, then twice as many each time: what is left of the error is
    // shared by more of them.
    let (mut periods, mut lag) = (1.0, rate / about);
    loop {
        lag = alike(&pcm[..long], pcm, lag)?;
        if lag * 2.0 > long as f32 {
            return Some(rate * periods / lag);
        }
        (periods, lag) = (periods * 2.0, lag * 2.0);
    }
}

/// How far on `pcm` is the most like `piece`, near `about`, between frames.
fn alike(piece: &[f32], pcm: &[f32], about: f32) -> Option<f32> {
    let like = |lag: usize| {
        let (mut both, mut a, mut b) = (0.0_f32, 0.0_f32, 0.0_f32);
        for (x, y) in piece.iter().zip(&pcm[lag..]) {
            both += x * y;
            a += x * x;
            b += y * y;
        }
        both / libm::sqrtf(a * b).max(f32::MIN_POSITIVE)
    };
    let near = (about as usize).saturating_sub(2).max(1)..=about as usize + 3;
    let (lag, most) = (near.map(|lag| (lag, like(lag)))).max_by(|a, b| a.1.total_cmp(&b.1))?;
    let (before, after) = (like(lag - 1), like(lag + 1));
    let bend = before - 2.0 * most + after;
    let off = if bend < 0.0 {
        0.5 * (before - after) / bend
    } else {
        0.0
    };
    (most >= ALIKE).then(|| lag as f32 + off.clamp(-0.5, 0.5))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_asks_the_hardest_first_and_pauses_longer_after_the_first() {
        let plan = Plan::new(&[48, 60], &[40, 120], 2, 1.0, 0.5);
        let order: Vec<_> = (plan.notes.iter())
            .map(|n| (n.strength, n.key, n.turn))
            .collect();
        assert_eq!(order[..3], [(120, 48, 0), (120, 48, 1), (120, 60, 0)]);
        assert_eq!(order[4], (40, 48, 0));
        let at: Vec<f64> = plan.notes.iter().map(|n| n.at).collect();
        assert_eq!(at[..3], [1.0, 3.25, 4.75]);
        assert_eq!(plan.seconds(), at[7] + 1.5);
    }

    #[test]
    fn the_delay_is_found_with_notes_missing_and_noises_between() {
        let plan = Plan::new(&[48, 50, 52, 53, 55, 57], &[100], 1, 1.0, 0.5);
        let planned: Vec<usize> = (plan.notes.iter())
            .map(|n| (n.at * 48_000.0) as usize)
            .collect();
        let played = |skip: usize| -> Vec<usize> {
            let mut hits: Vec<usize> = planned.iter().map(|at| at + 31_337).collect();
            hits.remove(skip);
            hits.extend([900, 100_000, 222_222]);
            hits.sort_unstable();
            hits
        };
        for skip in 0..planned.len() {
            assert_eq!(
                delay(&played(skip), &planned, 1_200),
                Some(31_337),
                "{skip}"
            );
        }
        assert_eq!(delay(&[900, 100_000], &planned, 1_200), None);
        assert_eq!(delay(&[], &[], 1_200), None);
    }

    /// A drum: too short to have a pitch, and still cut.
    #[test]
    fn a_note_held_shorter_than_a_pitch_takes_is_cut_without_one() {
        let plan = Plan::new(&[36, 38, 40], &[100], 1, 0.05, 0.45);
        let mut pcm = alloc::vec![0.0_f32; (plan.seconds() * 48_000.0) as usize + 9_000];
        for note in &plan.notes {
            let at = (note.at * 48_000.0) as usize + 9_000;
            for (i, x) in pcm[at..at + 9_600].iter_mut().enumerate() {
                *x = if i / 40 % 2 == 0 { 0.5 } else { -0.5 };
            }
        }
        let sample = Sample::from_canonical(&crate::canonical(48_000, &[&pcm]).unwrap()).unwrap();
        for (note, cut) in plan.notes.iter().zip(super::cut(&sample, &plan).unwrap()) {
            let cut = cut.expect("it was played");
            let at = (note.at * 48_000.0) as usize + 9_000;
            assert!(cut.frames.start.abs_diff(at) <= 48, "{cut:?} for {at}");
            assert_eq!((cut.peak, cut.hz), (0.5, None));
        }
    }
}
