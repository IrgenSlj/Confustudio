//! How much each note of the octave rings in a recording, and the key that
//! tells: the one whose usual notes ring most, or none when two are as good.
//! A wrong key is worse than none, for decks light by it.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::{PI, TAU};

use crate::tonality::Tonality;

/// Seconds of a window at the least, which tell a low semitone from the next.
const WINDOW: f32 = 0.3;
/// The notes listened to, in Hz: from a bass's to where the overtones of
/// others begin to outnumber them.
const LOW: f32 = 55.0;
const HIGH: f32 = 2_000.0;
/// A window softer than this is silence.
const SILENT: f32 = 1e-2;
/// The fewest windows with notes that tell a key.
const FEWEST: u32 = 24;
/// Places in an octave, ten to a semitone: a whole recording may be tuned
/// off.
const NOTES: usize = 12;
const FINE: usize = 10;
const PLACES: usize = NOTES * FINE;
/// How well the notes fit their key, and how much better than the next that
/// does not go with it, at the least.
const FITS: f64 = 0.5;
const LEADS: f64 = 0.03;
/// How much each note belongs to a major key and to a minor one, from its
/// first note up: what listeners said (Krumhansl and Kessler, 1982).
const BELONGS: [[f64; NOTES]; 2] = [
    [
        6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
    ],
    [
        6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
    ],
];

/// Listens to a recording, a sample at a time.
#[derive(Debug)]
pub(crate) struct Chroma {
    /// Hz from one bin of a window to the next.
    bin: f32,
    /// The window as it fills.
    held: Vec<f32>,
    /// A whole turn in as many parts as a window has samples: cosines.
    turn: Vec<f32>,
    /// How much each place of the octave rang, a window counting as one.
    rings: [f64; PLACES],
    windows: u32,
}

impl Chroma {
    pub(crate) fn new(rate: u32) -> Self {
        let long = ((WINDOW * rate as f32) as usize).next_power_of_two();
        let part = |i: usize| libm::cos(TAU * i as f64 / long as f64) as f32;
        Self {
            bin: rate as f32 / long as f32,
            held: Vec::with_capacity(long),
            turn: (0..long).map(part).collect(),
            rings: [0.0; PLACES],
            windows: 0,
        }
    }

    pub(crate) fn hear(&mut self, x: f32) {
        self.held.push(x);
        if self.held.len() == self.turn.len() {
            self.window();
            self.held.clear();
        }
    }

    /// Counts in how much each note rings in the window held: the peaks of
    /// its spectrum, as a drum has none that stands out for long.
    fn window(&mut self) {
        let loud = self.spectrum();
        if loud.iter().fold(0.0_f32, |most, &x| most.max(x)) < SILENT {
            return;
        }
        let mut rings = [0.0; PLACES];
        let bins = (LOW / self.bin) as usize..(HIGH / self.bin) as usize;
        for (i, near) in (bins.start - 1..).zip(loud[bins.start - 1..=bins.end].windows(3)) {
            let &[before, peak, after] = near else {
                continue;
            };
            if peak <= before || peak < after {
                continue;
            }
            // Between two bins, as a bell through the three has its top.
            let [a, b, c] = [before, peak, after].map(|x| libm::log2f(x.max(1e-9)));
            let between = 0.5 * (a - c) / (a - 2.0 * b + c);
            let hz = (i as f32 + 1.0 + between) * self.bin;
            let above_c = NOTES as f32 * libm::log2f(hz / 440.0) + 9.0;
            let place = libm::roundf(above_c * FINE as f32) as i32;
            rings[place.rem_euclid(PLACES as i32) as usize] += f64::from(libm::sqrtf(peak));
        }
        let all: f64 = rings.iter().sum();
        if all > 0.0 {
            self.windows += 1;
            (self.rings.iter_mut().zip(rings)).for_each(|(sum, x)| *sum += x / all);
        }
    }

    /// How loud each bin of the window held is, its ends faded: the discrete
    /// Fourier transform, by halves.
    fn spectrum(&self) -> Vec<f32> {
        let (n, turn) = (self.turn.len(), &self.turn);
        let bits = usize::BITS - n.trailing_zeros();
        let faded = |i: usize| self.held[i] * (0.5 - 0.5 * turn[i]);
        let mut re: Vec<f32> = (0..n).map(|i| faded(i.reverse_bits() >> bits)).collect();
        let mut im = vec![0.0_f32; n];
        let mut half = 1;
        while half < n {
            let step = n / 2 / half;
            let pairs = (re.chunks_exact_mut(2 * half)).zip(im.chunks_exact_mut(2 * half));
            for (re, im) in pairs {
                let ((re, far_re), (im, far_im)) = (re.split_at_mut(half), im.split_at_mut(half));
                for k in 0..half {
                    // A quarter turn on, a cosine is a sine backwards.
                    let (c, s) = (turn[k * step], turn[k * step + n / 4]);
                    let x = far_re[k] * c - far_im[k] * s;
                    let y = far_re[k] * s + far_im[k] * c;
                    (far_re[k], far_im[k]) = (re[k] - x, im[k] - y);
                    (re[k], im[k]) = (re[k] + x, im[k] + y);
                }
            }
            half *= 2;
        }
        re.truncate(n / 2);
        (re.iter().zip(&im))
            .map(|(re, im)| libm::sqrtf(re * re + im * im))
            .collect()
    }

    /// How much each note rang, from C, the octave turned to how the
    /// recording is tuned.
    fn notes(&self) -> [f64; NOTES] {
        let turn = |i: usize| TAU * i as f64 / FINE as f64;
        let sum = |f: fn(f64) -> f64| {
            let places = self.rings.iter().enumerate();
            places.map(|(i, x)| x * f(turn(i))).sum::<f64>() as f32
        };
        let off = f64::from(libm::atan2f(sum(libm::sin), sum(libm::cos))) / turn(1);
        let mut notes = [0.0; NOTES];
        for (i, x) in self.rings.iter().enumerate() {
            let at = (i as f64 - off) / FINE as f64;
            let note = libm::round(at);
            // Less the farther from the note's middle, nothing between two.
            let near = libm::cos(PI * (at - note));
            notes[(note as i32).rem_euclid(NOTES as i32) as usize] += x * near;
        }
        notes
    }

    /// The key it all was in, if it is sure.
    pub(crate) fn key(&self) -> Option<Tonality> {
        if self.windows < FEWEST {
            return None;
        }
        let notes = self.notes();
        let keys = (0..2 * NOTES).map(|i| {
            let minor = i >= NOTES;
            let usual = &BELONGS[usize::from(minor)];
            let from = core::array::from_fn(|k| notes[(k + i) % NOTES]);
            (alike(&from, usual), Tonality::new(i as i32, minor))
        });
        let keys: Vec<_> = keys.collect();
        let best = keys
            .iter()
            .copied()
            .reduce(|a, b| if b.0 > a.0 { b } else { a })?;
        let others = keys.iter().filter(|(_, key)| !best.1.suits(*key));
        let next = others.fold(-1.0, |most: f64, (fits, _)| most.max(*fits));
        (best.0 >= FITS && best.0 - next >= LEADS).then_some(best.1)
    }
}

/// How alike two rows of notes go up and down, 1 at the most.
fn alike(a: &[f64; NOTES], b: &[f64; NOTES]) -> f64 {
    let flat = |x: &[f64; NOTES]| {
        let mean = x.iter().sum::<f64>() / NOTES as f64;
        x.map(|x| x - mean)
    };
    let (a, b) = (flat(a), flat(b));
    let times = |a: &[f64; NOTES], b: &[f64; NOTES]| a.iter().zip(b).map(|(a, b)| a * b).sum();
    let (both, own, other): (f64, f64, f64) = (times(&a, &b), times(&a, &a), times(&b, &b));
    both / libm::sqrt(own * other).max(1e-12)
}

#[cfg(test)]
mod tests {
    use core::f32::consts::TAU;

    use super::*;

    /// The key of `seconds` of `sound`, told by the time, at `rate`.
    fn key(rate: u32, seconds: u32, sound: impl Fn(f32) -> f32) -> Option<Tonality> {
        let mut chroma = Chroma::new(rate);
        for i in 0..rate * seconds {
            chroma.hear(sound(i as f32 / rate as f32));
        }
        chroma.key()
    }

    /// The chords `of`, two seconds each, `cents` off: four overtones a note,
    /// and the first an octave lower too.
    fn chords(of: &[[i32; 3]], cents: f32) -> impl Fn(f32) -> f32 {
        move |t| {
            let chord = of[(t / 2.0) as usize % of.len()];
            let bass = chord[0] - 12;
            let note = |midi: i32| {
                let hz = 440.0 * libm::exp2f((midi as f32 - 69.0 + cents / 100.0) / 12.0);
                let tone = |n: u8| libm::sinf(TAU * (hz * f32::from(n) * t % 1.0)) / f32::from(n);
                (1..=4).map(tone).sum::<f32>()
            };
            0.1 * (chord.into_iter().map(note).sum::<f32>() + 2.0 * note(bass))
        }
    }

    /// In A minor, Am Dm Em Am; in C major, C F G C.
    const MINOR: &[[i32; 3]] = &[[57, 60, 64], [50, 53, 57], [52, 55, 59], [57, 60, 64]];
    const MAJOR: &[[i32; 3]] = &[[60, 64, 67], [53, 57, 60], [55, 59, 62], [60, 64, 67]];

    #[test]
    fn pl1_key_display_the_chords_of_a_key_tell_it() {
        let (am, c) = (Tonality::new(9, true), Tonality::new(0, false));
        assert_eq!(key(48_000, 24, chords(MINOR, 0.0)), Some(am));
        assert_eq!(key(48_000, 24, chords(MAJOR, 0.0)), Some(c));
        // A tape a third of a semitone fast, or slow, and another rate.
        assert_eq!(key(44_100, 24, chords(MINOR, 33.0)), Some(am));
        assert_eq!(key(44_100, 24, chords(MAJOR, -33.0)), Some(c));
    }

    #[test]
    fn pl1_key_display_what_has_no_key_is_told_none() {
        let mut state = 1_u32;
        let noise: Vec<f32> = (0..48_000)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 8) as f32 / (1 << 23) as f32 - 1.0
            })
            .collect();
        let at = |t: f32| noise[(t * 48_000.0) as usize % noise.len()];
        assert_eq!(key(48_000, 24, |_| 0.0), None, "silence");
        assert_eq!(key(48_000, 24, |t| 0.3 * at(t)), None, "noise");
        let drum = |t: f32| at(t) * libm::expf(-30.0 * (t % 0.5));
        assert_eq!(key(48_000, 24, drum), None, "a drum");
        assert_eq!(key(48_000, 4, chords(MINOR, 0.0)), None, "too short");
        // Twelve chords a semitone apart: every note as much, above and below.
        let all = core::array::from_fn::<_, 12, _>(|i| [57, 61, 65].map(|n| n + i as i32));
        assert_eq!(key(48_000, 24, chords(&all, 0.0)), None, "no home");
        let tone = |t: f32| libm::sinf(TAU * (440.0 * t % 1.0));
        assert_eq!(key(48_000, 24, tone), None, "one note");
    }
}
