//! AUTO CUE: where a take's hot cues go by themselves, from its bar lines and
//! what its wave shows. Asked for at a press, never while a frame is drawn.

use alloc::vec::Vec;

use confu_json::few::sort_few;

use crate::wave::{BANDS, Wave};

/// What the cues stand on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Way {
    /// The bar lines where the sound changes most: a take's parts.
    #[default]
    Parts,
    /// Every so many bars from the first sound.
    Bars,
    /// The strongest hits.
    Hits,
}

/// Every way, in the order the screen shows them.
pub const WAYS: [Way; 3] = [Way::Parts, Way::Bars, Way::Hits];

/// How far apart cues stand: bars, or beats between hits.
pub const APART: [usize; 3] = [4, 8, 16];

/// How AUTO CUE lays cues.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Auto {
    /// What they stand on.
    pub way: Way,
    /// Which of [`APART`].
    pub apart: usize,
}

impl Auto {
    /// `up` choices on in what the cues stand on, `along` in how far apart.
    pub fn turned(self, up: i32, along: i32) -> Self {
        let on = |at: usize, by: i32| (at as i32 + by).clamp(0, 2) as usize;
        Self {
            way: WAYS[on(self.way as usize, up)],
            apart: on(self.apart, along),
        }
    }

    /// As one number, for the studio's text.
    pub fn code(self) -> f32 {
        (self.way as usize * APART.len() + self.apart) as f32
    }

    /// The one [`Auto::code`] wrote.
    pub fn of(code: f32) -> Self {
        let code = code as usize;
        Self {
            way: WAYS[(code / APART.len()).min(2)],
            apart: code % APART.len(),
        }
    }
}

impl Default for Auto {
    fn default() -> Self {
        Self {
            way: Way::Parts,
            apart: 1,
        }
    }
}

/// Bars heard either side of a line for how much changes there.
const HEARD: usize = 4;
/// Beats of a bar for a take that does not know its own.
const BAR: f64 = 4.0;
/// The first column this high, of 255, is the first sound.
const SOUND: u8 = 8;
/// A hit is at least this part of the strongest.
const LEAST: f32 = 0.02;

impl Wave {
    /// Where up to `n` cues go, as frames in order, clear of those `kept`, in
    /// seconds. `beat` is the song's, for a take that does not know its own.
    pub fn parts(&self, auto: Auto, beat: f64, kept: &[f64], n: usize) -> Vec<u32> {
        let (step, rate) = (f64::from(self.step), f64::from(self.rate));
        let mut apart = APART[auto.apart];
        // Where a cue may stand, and how strong each place is.
        let lines;
        let strength: Vec<f32>;
        let mut least = 0.0;
        if auto.way == Way::Hits {
            lines = (0..self.peaks.len()).map(|i| i as f64 * step).collect();
            strength = rises(&self.peaks);
            for &rise in strength.iter().skip(1) {
                least = rise.max(least);
            }
            least *= LEAST;
            apart = (apart as f64
                * self
                    .grid
                    .as_ref()
                    .map_or(beat * rate, |grid| grid.beat(0.0))
                / step) as usize;
        } else {
            lines = self.lines(beat);
            if auto.way == Way::Parts {
                strength = changes(&self.peaks, &lines, step);
                least = -1.0;
            } else {
                let counts = |i| f32::from(u8::from(i % apart == 0));
                strength = (0..lines.len()).map(counts).collect();
                apart = 1;
            }
        }
        let mut taken = Vec::new();
        for at in kept {
            let far = |i: usize| (lines[i] - at * rate).abs();
            let near = (0..lines.len()).reduce(|a, b| if far(b) < far(a) { b } else { a });
            taken.extend(near);
        }
        let from = taken.len();
        strongest(&strength, least, apart, &mut taken, from + n);
        // A short take has its parts closer together, and one that never
        // changes has them evenly.
        while auto.way == Way::Parts && apart > 1 && taken.len() < from + n {
            apart /= 2;
            strongest(&strength, least, apart, &mut taken, from + n);
        }
        // The song's beat is only near that of a take without its own: a cue
        // goes to the strongest hit by its line. The first sound stays.
        let hits = match &self.grid {
            None if auto.way != Way::Hits => rises(&self.peaks),
            _ => Vec::new(),
        };
        let near = (beat * rate / step / 2.0) as usize;
        let cue = |&i: &usize| {
            let line = lines[i];
            let column = (line / step) as usize;
            let to = (column + near + 1).min(hits.len());
            let from = column.saturating_sub(near).min(to);
            let mut best = (0.0, line);
            for (at, &rise) in (from..to).zip(&hits[from..to]) {
                if i > 0 && rise > best.0 {
                    best = (rise, at as f64 * step);
                }
            }
            best.1 as u32
        };
        let mut cues: Vec<u32> = taken[from..].iter().map(cue).collect();
        sort_few(&mut cues);
        cues
    }

    /// The frames bars begin at, from the one the first sound is in.
    fn lines(&self, beat: f64) -> Vec<f64> {
        let mut lines = Vec::new();
        let sounds = |p: &[u8; BANDS]| p.iter().any(|&b| b >= SOUND);
        let begins = self.peaks.iter().position(sounds).unwrap_or(0);
        let mut from = begins as f64 * f64::from(self.step);
        if let Some(grid) = &self.grid {
            // A sound just before a line leads into it.
            let late = from + grid.beat(from);
            for at in grid.bars().map(f64::from) {
                if at <= late {
                    lines.clear();
                }
                lines.push(at);
            }
        } else {
            let bar = (BAR * beat * f64::from(self.rate)).max(1.0);
            while from < f64::from(self.frames) {
                lines.push(from);
                from += bar;
            }
            // Less than a bar before the end is no place to begin.
            if lines.len() > 1 && from > f64::from(self.frames) {
                lines.pop();
            }
        }
        lines
    }
}

/// Fills `taken` up to `full` with the places where `strength` is highest and
/// over `least`, each `apart` or more from all others there: the earlier of
/// two alike.
fn strongest(strength: &[f32], least: f32, apart: usize, taken: &mut Vec<usize>, full: usize) {
    while taken.len() < full {
        let mut best = None;
        let mut most = least;
        for (i, &s) in strength.iter().enumerate() {
            if s > most && taken.iter().all(|t| t.abs_diff(i) >= apart) {
                (best, most) = (Some(i), s);
            }
        }
        let Some(best) = best else {
            return;
        };
        taken.push(best);
    }
}

/// How different the bars after each of `lines` sound from those before it,
/// every band against its own usual height. The first is a part by itself.
fn changes(peaks: &[[u8; BANDS]], lines: &[f64], step: f64) -> Vec<f32> {
    let column = |line: usize| {
        let at = lines
            .get(line)
            .map_or(peaks.len(), |at| (at / step) as usize);
        at.min(peaks.len())
    };
    let mean = |from: usize, to: usize| -> [f32; BANDS] {
        let of = &peaks[column(from)..column(to).max(column(from))];
        let n = of.len().max(1) as f32;
        core::array::from_fn(|b| of.iter().map(|p| f32::from(p[b])).sum::<f32>() / n)
    };
    let usual = mean(0, lines.len());
    (0..lines.len())
        .map(|i| {
            if i == 0 {
                return f32::INFINITY;
            }
            let (before, after) = (
                mean(i.saturating_sub(HEARD), i),
                mean(i, (i + HEARD).min(lines.len())),
            );
            let far = |b: usize| (after[b] - before[b]).abs() / usual[b].max(1.0);
            (0..BANDS).map(far).sum()
        })
        .collect()
}

/// How much each column stands over the three before it.
fn rises(peaks: &[[u8; BANDS]]) -> Vec<f32> {
    let at = |i: usize, b: usize| {
        let before = peaks[i.saturating_sub(3)..i].iter().map(|p| p[b]).max();
        f32::from(peaks[i][b].saturating_sub(before.unwrap_or(0)))
    };
    let rise = |i| (0..BANDS).map(|b| at(i, b)).sum();
    (0..peaks.len()).map(rise).collect()
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::grid::{Grid, Line};

    const RATE: u32 = 48_000;

    /// A take at 120 beats a minute, two seconds a bar, its bars as high as
    /// `bars` say, with a kick on every beat.
    fn take(bars: &[[u8; BANDS]], knows: bool) -> Wave {
        let peaks = (bars.iter()).flat_map(|&bar| {
            (0..200).map(move |i| {
                if i % 50 == 0 {
                    bar.map(|b| b + b / 4)
                } else {
                    bar
                }
            })
        });
        let line = |i: usize| Line {
            frame: i as u32 * 2 * RATE,
            ticks: if i < bars.len() { 3_840 } else { 0 },
        };
        Wave {
            rate: RATE,
            frames: bars.len() as u32 * 2 * RATE,
            step: 480,
            peaks: peaks.collect(),
            grid: Grid::new(960, (0..=bars.len()).map(line).collect()).filter(|_| knows),
            key: None,
        }
    }

    /// Intro 8, verse 16, break 8, drop 16, outro 8: 56 bars.
    fn song() -> Vec<[u8; BANDS]> {
        let part = |n, bar| core::iter::repeat_n(bar, n);
        (part(8, [20, 60, 60]))
            .chain(part(16, [160, 90, 60]))
            .chain(part(8, [5, 120, 30]))
            .chain(part(16, [200, 120, 120]))
            .chain(part(8, [150, 10, 60]))
            .collect()
    }

    fn bars(frames: &[u32]) -> Vec<f64> {
        let bar = f64::from(2 * RATE);
        frames.iter().map(|&at| f64::from(at) / bar).collect()
    }

    const PARTS: Auto = Auto {
        way: Way::Parts,
        apart: 1,
    };

    #[test]
    fn pl1_auto_cue_finds_the_parts_and_leaves_what_is_there() {
        let take = take(&song(), true);
        let parts = |auto, kept: &[f64], n| bars(&take.parts(auto, 9.0, kept, n));
        assert_eq!(parts(PARTS, &[], 5), [0.0, 8.0, 24.0, 32.0, 48.0]);
        let all = parts(PARTS, &[], 8);
        assert_eq!(all.len(), 8, "a pad each");
        for part in [0.0, 8.0, 24.0, 32.0, 48.0] {
            assert!(all.contains(&part), "{all:?}");
        }
        // The owner's own at 24 bars, a little late: no second one there.
        let rest = parts(PARTS, &[48.1], 4);
        assert_eq!(rest, [0.0, 8.0, 32.0, 48.0]);
        assert!(take.parts(PARTS, 9.0, &[], 0).is_empty());
    }

    #[test]
    fn pl1_auto_cue_counts_bars_from_the_first_sound() {
        let mut quiet = vec![[0; BANDS]; 2];
        quiet.extend(song());
        let take = take(&quiet, true);
        let every = |apart| Auto {
            way: Way::Bars,
            apart,
        };
        let bars_of = |auto, kept: &[f64], n| bars(&take.parts(auto, 9.0, kept, n));
        assert_eq!(bars_of(every(0), &[], 4), [2.0, 6.0, 10.0, 14.0]);
        assert_eq!(bars_of(every(2), &[], 8), [2.0, 18.0, 34.0, 50.0]);
        assert_eq!(bars_of(every(0), &[12.0], 3), [2.0, 10.0, 14.0]);
        assert_eq!(bars_of(PARTS, &[], 1), [2.0], "the first part");
    }

    #[test]
    fn pl1_auto_cue_without_bar_lines_goes_by_the_songs_beat() {
        let take = take(&song(), false);
        assert_eq!(
            bars(&take.parts(PARTS, 0.5, &[], 5)),
            [0.0, 8.0, 24.0, 32.0, 48.0]
        );
        let hits = Auto {
            way: Way::Hits,
            apart: 2,
        };
        let found = bars(&take.parts(hits, 0.5, &[], 8));
        assert!(found.contains(&8.0) && found.contains(&32.0), "{found:?}");
        assert!(
            found.windows(2).all(|two| two[1] - two[0] >= 4.0),
            "{found:?}"
        );
        let silent = self::take(&[[0; BANDS]; 8], false);
        assert!(silent.parts(hits, 0.5, &[], 8).is_empty());
    }

    /// The song at 118, the take at 120: every cue is on a kick all the same.
    #[test]
    fn pl1_auto_cue_lands_on_a_hit_when_the_songs_beat_is_not_the_takes() {
        let take = take(&song(), false);
        for way in [Way::Parts, Way::Bars] {
            let cues = take.parts(Auto { way, apart: 1 }, 60.0 / 118.0, &[], 7);
            assert_eq!((cues.len(), cues[0]), (7, 0), "{way:?}");
            for at in cues {
                assert_eq!(at % (RATE / 2), 0, "{way:?}, a kick at {at}");
            }
        }
    }

    #[test]
    fn pl1_auto_cue_a_way_reads_back_and_stops_at_its_ends() {
        for code in 0..9 {
            assert_eq!(Auto::of(code as f32).code(), code as f32);
        }
        let last = PARTS.turned(9, 9);
        assert_eq!((last.way, last.apart), (Way::Hits, 2));
        assert_eq!(last.turned(-9, -1), PARTS);
    }
}
