//! The pitch of one held note, as a tuner reads it: how far the sound moves
//! until it is like itself again (after de Cheveigné and Kawahara, 2002),
//! first over one wave, then over as many as fit, which divides the error by
//! their number. In between it smooths the overtones away: a stiff string's
//! run sharp, so that no wave of a low piano note is quite like the next.
//!
//! It works a little with every block, so that no block pays for a reading:
//! it listens for a sixth of a second, works that out while the sound goes
//! on, and listens again.

use crate::math::sqrt;

/// What it listens to at once, in frames, and how many of them it compares.
const HELD: usize = 8192;
const PAIRS: usize = 2048;
/// The lowest note it reads, in hertz; the highest is above a piano's.
const LOWEST_HZ: f32 = 25.0;
/// The fastest it takes frames in: above, it takes the mean of several.
const RATE: f32 = 48_000.0;
/// Looking for the first wave, it compares every fourth frame, and from a
/// lag of this many frames on tries every second lag.
const PAIR_STEP: usize = 4;
const LONG: usize = 64;
/// Pairs it compares for each frame it is given.
const WORK: usize = 64;
/// Lags tried around where a wave should end.
const NEAR: usize = 3;
/// How unlike the sound may be a wave later, against the mean of the lags
/// before it, and by its shape.
const ALIKE: f32 = 0.15;
const SAME: f32 = 0.1;
/// Where the sound changes on the way, it reads the waves before only if
/// they fill this many frames: fewer say little.
const LEAST: f32 = 1024.0;
/// It smooths over a half and a third of a wave, twice, which takes out every
/// overtone that either divides, this many frames at a time.
const PARTS: [usize; 4] = [2, 3, 2, 3];
const SMOOTHED: usize = 256;
/// Below this mean square it is silence: -80 dBFS.
const SILENT: f32 = 1.0e-8;

/// What it does now.
#[derive(Clone, Copy, Debug)]
enum Doing {
    /// Takes frames in; this many so far.
    Listening(usize),
    /// Looks for the first wave.
    Seeking(Seek),
    /// Smooths away what lies above a wave of `period` frames.
    Smoothing(Smooth),
    /// Measures `waves` waves of about `period` frames each.
    Measuring { period: f32, waves: usize },
}

/// The search for the first wave, by growing lag.
#[derive(Clone, Copy, Debug)]
struct Seek {
    lag: usize,
    /// The lags tried, and how unlike the sound was over all of them.
    tried: u16,
    sum: f32,
    /// The lag where it was most like itself, and how unlike it was there
    /// against the mean until then. A bright sound wavers on the way to its
    /// wave's end, so the first dip is not it.
    best: (usize, f32),
}

/// A running mean over one of the [`PARTS`] of a wave.
#[derive(Clone, Copy, Debug)]
struct Smooth {
    period: usize,
    part: usize,
    /// The next frame, and the sum of those its mean takes in.
    at: usize,
    sum: f64,
}

/// Reads the pitch of what it is given.
pub struct Tuner {
    held: [f32; HELD],
    /// How many of them count: smoothing takes some off the end.
    full: usize,
    doing: Doing,
    /// Frames taken as one, those of the next one so far, and their sum.
    by: usize,
    part: usize,
    sum: f32,
    /// Frames it keeps a second.
    rate: f32,
    hz: Option<f32>,
}

impl Tuner {
    /// One that has heard nothing, for sound at `sample_rate`.
    pub fn new(sample_rate: f32) -> Self {
        let by = ((sample_rate / RATE) as usize).max(1);
        Self {
            held: [0.0; HELD],
            full: HELD,
            doing: Doing::Listening(0),
            by,
            part: 0,
            sum: 0.0,
            rate: sample_rate / by as f32,
            hz: None,
        }
    }

    /// Forgets what it heard.
    pub fn clear(&mut self) {
        self.doing = Doing::Listening(0);
        (self.part, self.sum) = (0, 0.0);
        self.hz = None;
    }

    /// The pitch it read last, in hertz; `None` where it heard silence or
    /// noise. Several notes read as the low one whose overtones they are, or
    /// as none: a low piano string is no more like itself than a chord is.
    pub fn hz(&self) -> Option<f32> {
        self.hz
    }

    /// Hears the next `samples`. Does not allocate, and works in proportion
    /// to their number.
    pub fn push(&mut self, samples: &[f32]) {
        if let Doing::Listening(from) = self.doing {
            return self.listen(from, samples);
        }
        let mut work = samples.len() * WORK;
        while work > 0 {
            let cost = match self.doing {
                Doing::Listening(_) => return,
                Doing::Seeking(seek) => self.seek(seek),
                Doing::Smoothing(smooth) => self.smooth(smooth),
                Doing::Measuring { period, waves } => self.measure(period, waves),
            };
            work = work.saturating_sub(cost);
        }
    }

    fn listen(&mut self, mut at: usize, samples: &[f32]) {
        for &x in samples {
            self.sum += x;
            self.part += 1;
            if self.part == self.by {
                self.held[at] = self.sum / self.by as f32;
                (self.part, self.sum) = (0, 0.0);
                at += 1;
            }
            if at == HELD {
                self.full = HELD;
                let energy: f32 = self.held.iter().map(|x| x * x).sum();
                if energy < SILENT * HELD as f32 {
                    return self.read(None);
                }
                self.doing = Doing::Seeking(Seek {
                    lag: 1,
                    tried: 0,
                    sum: 0.0,
                    best: (0, ALIKE),
                });
                return;
            }
        }
        self.doing = Doing::Listening(at);
    }

    /// Ends a reading and listens anew.
    fn read(&mut self, hz: Option<f32>) {
        self.hz = hz;
        self.doing = Doing::Listening(0);
    }

    /// How far the sound is from itself `lag` frames later: as it is, and by
    /// its shape alone, so that a note that dies away is like itself.
    fn unlike(&self, lag: usize, step: usize) -> (f32, f32) {
        let pairs = self.held[..PAIRS].iter().zip(&self.held[lag..]);
        let (d, a, b) = pairs
            .step_by(step)
            .fold((0.0, 0.0, 0.0), |(d, a, b), (x, y)| {
                (d + (x - y) * (x - y), a + x * x, b + y * y)
            });
        let (a, b) = (sqrt(a), sqrt(b));
        let shape = (d - (a - b) * (a - b)).max(0.0);
        (d, shape / (2.0 * a * b).max(f32::MIN_POSITIVE))
    }

    /// Tries one more lag for the first wave.
    fn seek(&mut self, mut seek: Seek) -> usize {
        let (d, _) = self.unlike(seek.lag, PAIR_STEP);
        seek.sum += d;
        seek.tried += 1;
        let now = if seek.sum > 0.0 {
            d * f32::from(seek.tried) / seek.sum
        } else {
            1.0
        };
        if now < seek.best.1 {
            seek.best = (seek.lag, now);
        }
        let (best, _) = seek.best;
        let past = best > 0 && (now > 2.0 * ALIKE || seek.lag > best + best / 8);
        let last = seek.lag as f32 > self.rate / LOWEST_HZ;
        if past || (last && best > 0) {
            self.doing = Doing::Smoothing(Smooth {
                period: best,
                part: 0,
                at: 0,
                sum: 0.0,
            });
        } else if last {
            self.read(None);
        } else {
            seek.lag += if seek.lag < LONG { 1 } else { 2 };
            self.doing = Doing::Seeking(seek);
        }
        PAIRS / PAIR_STEP
    }

    /// Smooths the next few frames.
    fn smooth(&mut self, mut smooth: Smooth) -> usize {
        let period = smooth.period;
        let Some(part) = PARTS.get(smooth.part) else {
            self.doing = Doing::Measuring {
                period: period as f32,
                waves: 1,
            };
            return 1;
        };
        let wide = (period / part).max(1);
        if smooth.at == 0 {
            smooth.sum = self.held[..wide].iter().map(|&x| f64::from(x)).sum();
        }
        let end = self.full - wide;
        let to = (smooth.at + SMOOTHED).min(end);
        for i in smooth.at..to {
            let mean = (smooth.sum / wide as f64) as f32;
            smooth.sum += f64::from(self.held[i + wide]) - f64::from(self.held[i]);
            self.held[i] = mean;
        }
        smooth.at = to;
        if to == end {
            self.full = end;
            (smooth.part, smooth.at) = (smooth.part + 1, 0);
        }
        self.doing = Doing::Smoothing(smooth);
        PAIRS
    }

    /// Measures where `waves` waves end, then twice as many, until no more
    /// fit or the sound is no longer like itself.
    fn measure(&mut self, period: f32, waves: usize) -> usize {
        let room = self.full - PAIRS - NEAR - 1;
        let first = ((period * waves as f32 + 0.5) as usize).clamp(NEAR + 1, room) - NEAR;
        let mut unlike = [0.0; 2 * NEAR + 1];
        for (i, unlike) in unlike.iter_mut().enumerate() {
            *unlike = self.unlike(first + i, 1).1;
        }
        let least = (1..2 * NEAR).fold(NEAR, |a, b| if unlike[b] < unlike[a] { b } else { a });
        // Still more alike at the edge: the first guess was rough, and it
        // looks on from there.
        let (low, high) = (unlike[0] < unlike[least], unlike[2 * NEAR] < unlike[least]);
        let there = if low { first } else { first + 2 * NEAR };
        if waves <= 2 && ((low && first > 1 + NEAR) || (high && !low && there < room)) {
            let period = there as f32 / waves as f32;
            self.doing = Doing::Measuring { period, waves };
            return PAIRS * unlike.len();
        }
        // Between frames: the foot of a curve through three.
        let [a, b, c] = [unlike[least - 1], unlike[least], unlike[least + 1]];
        let bend = a - 2.0 * b + c;
        let off = if bend > 0.0 {
            (0.5 * (a - c) / bend).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        if b - 0.25 * (a - c) * off > SAME {
            // Several waves alike are a note that moves; two that are not
            // are several notes, which met once by chance.
            let before = period * (waves / 2) as f32;
            let hz = (waves > 2 && before >= LEAST).then(|| self.rate / period);
            self.read(hz);
            return PAIRS * unlike.len();
        }
        let period = ((first + least) as f32 + off) / waves as f32;
        let most = (room as f32 / period) as usize;
        if waves >= most {
            self.read(Some(self.rate / period));
        } else {
            let waves = (2 * waves).min(most);
            self.doing = Doing::Measuring { period, waves };
        }
        PAIRS * unlike.len()
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;

    const RATES: [f32; 4] = [32_000.0, 44_100.0, 48_000.0, 96_000.0];

    /// What it reads after each block of a second of `wave`, a function of
    /// time in seconds.
    fn readings(rate: f32, wave: impl Fn(f64) -> f64) -> Vec<Option<f32>> {
        let mut tuner = Tuner::new(rate);
        let sound: Vec<f32> = (0..rate as usize)
            .map(|i| wave(i as f64 / f64::from(rate)) as f32)
            .collect();
        let blocks = sound.chunks(128);
        blocks
            .map(|block| {
                tuner.push(block);
                tuner.hz()
            })
            .collect()
    }

    /// What it reads at the end of that second.
    fn read(rate: f32, wave: impl Fn(f64) -> f64) -> Option<f32> {
        readings(rate, wave).last().copied().flatten()
    }

    fn sine(hz: f64, t: f64) -> f64 {
        (core::f64::consts::TAU * hz * t).sin()
    }

    /// A bright wave: every harmonic below 12 kHz, as loud as a saw's.
    fn bright(hz: f64, t: f64) -> f64 {
        let most = ((12_000.0 / hz) as i32).max(1);
        // Each harmonic's sine from the two before it.
        let (first, twice) = (sine(hz, t), 2.0 * sine(hz, t + 0.25 / hz));
        let (mut before, mut now, mut sum) = (0.0, first, 0.0);
        for n in 1..=most {
            sum += now / f64::from(n);
            (before, now) = (now, twice * now - before);
        }
        sum
    }

    fn cents(hz: Option<f32>, of: f64) -> f64 {
        hz.map_or(f64::INFINITY, |hz| 1200.0 * (f64::from(hz) / of).log2())
    }

    #[test]
    fn studio_tuner_reads_every_key_of_a_piano() {
        let every_key = |rate| {
            for key in (21..=108).step_by(3) {
                for off in [0.0, 23.0, -41.0] {
                    let hz = 440.0 * ((f64::from(key) - 69.0 + off / 100.0) / 12.0).exp2();
                    let pure = cents(read(rate, |t| 0.3 * sine(hz, t)), hz);
                    let rich = cents(read(rate, |t| 0.3 * bright(hz, t)), hz);
                    // Under 47 Hz only one wave fits.
                    let most = if key < 30 { 1.2 } else { 0.5 };
                    assert!(
                        pure.abs() < most && rich.abs() < most,
                        "key {key} at {rate}: {pure} and {rich} cents off"
                    );
                }
            }
        };
        std::thread::scope(|scope| {
            for rate in RATES {
                scope.spawn(move || every_key(rate));
            }
        });
    }

    /// Two waves 14 cents apart, as an instrument's unison: between them.
    #[test]
    fn studio_tuner_reads_a_wide_sound_inside_its_width() {
        let wide = |t| 0.3 * bright(220.0 * 0.996, t) + 0.3 * bright(220.0 * 1.004, t);
        let read = readings(48_000.0, wide);
        let read: Vec<_> = read.into_iter().filter(Option::is_some).collect();
        assert!(read.len() > 150, "most of the time it reads one");
        for hz in read {
            assert!(cents(hz, 220.0).abs() < 7.5, "{hz:?}");
        }
    }

    #[test]
    fn studio_tuner_reads_nothing_where_there_is_no_one_note() {
        assert_eq!(read(48_000.0, |_| 0.0), None, "silence");
        let noise = |t: f64| ((t * 48_000.0).round() * 12.9898).sin() * 43_758.545_3 % 1.0;
        assert_eq!(read(48_000.0, noise), None, "noise");
        let two = |t| 0.3 * sine(220.0, t) + 0.3 * sine(233.08, t);
        assert_eq!(read(48_000.0, two), None, "two notes");
    }
}
