//! The take a deck has: its wave as the page heard it, and where the deck
//! is in it now.

use std::sync::Arc;

use confu_assets::parts::Auto;
use confu_assets::tonality::Tonality;
use confu_assets::wave::{BANDS, Wave};
use confu_sdk::track::{CUES, Point, Track};
use confu_song::SampleRef;

use crate::action::{Action, Ask};
use crate::faces::Cues;
use crate::set::DECKS;

/// Points of a whole track: about one a point of the screen.
const WHOLE: usize = 776;

/// A take loaded on the player.
pub(crate) struct Take {
    pub sample: SampleRef,
    /// Its name, shared with the player's face.
    pub name: Arc<str>,
    pub(super) wave: Option<Wave>,
    /// The wave whole, each part the highest of its columns.
    whole: Vec<[f32; BANDS]>,
}

impl Take {
    pub fn new(sample: SampleRef) -> Self {
        Self {
            name: sample.name.as_str().into(),
            sample,
            wave: None,
            whole: Vec::new(),
        }
    }

    /// Takes in what the page drew of it.
    pub fn draws(&mut self, wave: Wave) {
        let n = wave.peaks.len();
        let whole = WHOLE.min(n);
        self.whole = (0..whole)
            .map(|i| {
                let from = i * n / whole;
                let to = (i + 1) * n / whole;
                let most = |b: usize| wave.peaks[from..to].iter().map(|p| p[b]).max();
                core::array::from_fn(|b| part(most(b).unwrap_or(0)))
            })
            .collect();
        self.wave = Some(wave);
    }

    /// Its length in frames; 0 before the page has heard it.
    pub fn frames(&self) -> u32 {
        self.wave.as_ref().map_or(0, |wave| wave.frames)
    }

    /// Seconds it lasts; none before the page has heard it.
    pub fn seconds(&self) -> Option<f64> {
        let wave = self.wave.as_ref()?;
        Some(f64::from(wave.frames) / f64::from(wave.rate))
    }

    /// The same as a list writes it: `3:05`.
    pub fn clock(&self) -> Option<String> {
        let seconds = self.seconds()?.round() as u32;
        Some(format!("{}:{:02}", seconds / 60, seconds % 60))
    }

    /// Its bar lines, as its deck takes them.
    pub fn bars(&self) -> Option<Vec<f64>> {
        let grid = self.wave.as_ref()?.grid.as_ref()?;
        Some(grid.steps().map(f64::from).collect())
    }

    /// Seconds a beat of its own lasts `seconds` in, if it knows its bars.
    pub fn beat(&self, seconds: f64) -> Option<f64> {
        let wave = self.wave.as_ref()?;
        let rate = f64::from(wave.rate);
        Some(wave.grid.as_ref()?.beat(seconds * rate) / rate)
    }

    /// The key it was made in, if its sound tells one.
    pub fn key(&self) -> Option<Tonality> {
        self.wave.as_ref()?.key
    }

    /// Where AUTO CUE puts cues: [`Wave::parts`], once its wave is here.
    pub fn parts(&self, auto: Auto, beat: f64, kept: &[f64], n: usize) -> Vec<u32> {
        let parts = |wave: &Wave| wave.parts(auto, beat, kept, n);
        self.wave.as_ref().map_or_else(Vec::new, parts)
    }

    /// Its beats between two times, in seconds, and the number of the bar
    /// each begins.
    pub fn beats(&self, from: f64, to: f64) -> impl Iterator<Item = (f64, Option<usize>)> + '_ {
        (self.wave.iter())
            .filter_map(|wave| Some((wave.grid.as_ref()?, f64::from(wave.rate), wave.frames)))
            .flat_map(move |(grid, rate, frames)| {
                let to = (to * rate).min(f64::from(frames));
                (grid.beats(from * rate, to)).map(move |(at, bar)| (at / rate, bar))
            })
    }

    /// Its bands `seconds` in, the highest of `few` columns at a time;
    /// silence outside it.
    pub fn at(&self, seconds: f64, few: usize) -> [f32; BANDS] {
        let Some(wave) = &self.wave else {
            return [0.0; BANDS];
        };
        let column = seconds * f64::from(wave.rate) / (f64::from(wave.step) * few as f64);
        let peak = |n: f64| {
            let from = if n < 0.0 {
                usize::MAX
            } else {
                n as usize * few
            };
            let columns = wave.peaks.iter().skip(from).take(few);
            let most = |a: [u8; BANDS], b: &[u8; BANDS]| core::array::from_fn(|i| a[i].max(b[i]));
            columns.fold([0; BANDS], most).map(part)
        };
        let (from, to) = (peak(column.floor()), peak(column.floor() + 1.0));
        let along = (column - column.floor()) as f32;
        core::array::from_fn(|b| from[b] + along * (to[b] - from[b]))
    }

    /// Its bands `t` of the way through, from 0 to 1.
    pub fn along(&self, t: f32) -> [f32; BANDS] {
        let i = (t * self.whole.len() as f32) as usize;
        self.whole
            .get(i.min(self.whole.len().saturating_sub(1)))
            .copied()
            .unwrap_or_default()
    }
}

fn part(peak: u8) -> f32 {
    f32::from(peak) / 255.0
}

/// Where the deck is in its take, in seconds of it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Place {
    pub at: f64,
    pub playing: bool,
    /// The mixer lets it through.
    pub air: bool,
    /// Its speed, 1 the take's own.
    pub speed: f32,
    /// How far its tempo fader reaches, in words.
    pub range: &'static str,
    /// Seconds a beat of the take lasts here, if it knows.
    pub beat: Option<f64>,
    /// The loop that plays: its start and length.
    pub round: Option<[f64; 2]>,
    /// The cue and the hot cues that are set.
    pub cues: [Option<f64>; CUES],
    /// The cues whose sound is still to come, and whether that of where it is
    /// or is to go is too.
    pub away: [bool; CUES],
    pub waits: bool,
    /// How AUTO CUE lays more.
    pub auto: Auto,
}

impl Place {
    /// Semitones its speed raises the take's sound.
    pub fn higher(&self) -> f64 {
        12.0 * f64::from(self.speed).log2()
    }

    /// The deck before the engine has said anything: at its cue, with the
    /// `cues` it is to have.
    pub fn waiting(take: &Take, cues: &Cues, hands: (bool, f32)) -> Self {
        let rate = take.wave.as_ref().map_or(1.0, |wave| f64::from(wave.rate));
        let cues = cues.at.map(|cue| cue.map(|p| f64::from(p.at) / rate));
        Self {
            at: cues[0].unwrap_or(0.0),
            cues,
            ..Self::of(take, None, 0.0, hands)
        }
    }

    /// The deck as the engine said `late` seconds ago; at the start before
    /// it has said anything.
    pub fn of(
        take: &Take,
        track: Option<&Track>,
        late: f64,
        (playing, speed): (bool, f32),
    ) -> Self {
        let place = Self {
            playing,
            speed,
            beat: take.beat(0.0),
            ..Self::default()
        };
        let (Some(wave), Some(track)) = (&take.wave, track) else {
            return place;
        };
        let seconds = |frame: u32| f64::from(frame) / f64::from(wave.rate);
        let round = (track.round.filter(|_| track.looping))
            .map(|Point { at, length }| [seconds(at), seconds(length)]);
        let on = if playing {
            late * f64::from(speed)
        } else {
            0.0
        };
        let at = seconds(track.head) + on;
        let at = match round {
            Some([from, length]) if at >= from + length => from + (at - from) % length,
            _ => at.clamp(0.0, seconds(wave.frames)),
        };
        Self {
            at,
            beat: take.beat(at),
            round,
            cues: track.cues.map(|cue| cue.map(|p| seconds(p.at))),
            away: track.away,
            waits: track.waits,
            ..place
        }
    }
}

/// What the player's screen shows.
pub(crate) struct Seen<'a> {
    /// The players' takes and where their decks are, by the players' ids;
    /// none before one is in.
    pub takes: [Option<(&'a Take, Place)>; DECKS as usize],
    /// The takes there are to load, once the page has `listed` them.
    pub library: &'a [Take],
    pub listed: bool,
    /// The players' ids in the mixer's order: the first is player 1.
    pub order: [Option<usize>; DECKS as usize],
    /// Seconds a beat of the song, which counts for a take that does not
    /// know its own.
    pub beat: f64,
}

impl Seen<'_> {
    /// Whether `key`, so many semitones higher, goes with what another
    /// player than `id` has on its deck.
    pub fn blends(&self, id: usize, key: Tonality, higher: f64) -> bool {
        (self.takes.iter().enumerate())
            .filter(|&(other, _)| other != id)
            .filter_map(|(_, own)| own.as_ref())
            .filter_map(|(take, place)| Some((take.key()?, place.higher())))
            .any(|other| key.blends(higher, other))
    }

    /// TRACK forward on the player `id`: the take after its own in the
    /// library, the first for one that has none.
    pub fn next(&self, id: usize) -> Option<Action> {
        let at = match &self.takes[id] {
            Some((own, _)) => {
                let same = |take: &Take| take.sample.hash == own.sample.hash;
                self.library.iter().position(same)? + 1
            }
            None => 0,
        };
        let ask = Ask::take(&self.library.get(at)?.sample.hash)?;
        Some(Action::LoadTake(id, ask))
    }
}

#[cfg(test)]
mod tests {
    use confu_assets::grid::{Grid, Line};

    use super::*;

    /// Two seconds: a loud low half, then a softer high one.
    fn take() -> Take {
        let mut take = Take::new(SampleRef {
            hash: "b0".repeat(32),
            name: "Take".to_owned(),
            bytes: 48,
        });
        assert_eq!(take.seconds(), None);
        let half = |peak| core::iter::repeat_n(peak, 100);
        take.draws(Wave {
            rate: 48_000,
            frames: 96_000,
            step: 480,
            peaks: half([255, 0, 0]).chain(half([0, 0, 51])).collect(),
            grid: None,
            key: None,
        });
        take
    }

    #[test]
    fn pl1_screen_a_wave_reads_at_a_time_and_whole() {
        let take = take();
        assert_eq!(take.seconds(), Some(2.0));
        assert_eq!(take.at(0.5, 1), [1.0, 0.0, 0.0]);
        assert_eq!(take.at(1.5, 1), [0.0, 0.0, 0.2]);
        assert_eq!(take.at(0.995, 1), [0.5, 0.0, 0.1], "between two columns");
        assert_eq!([take.at(-0.5, 1), take.at(2.5, 1)], [[0.0; BANDS]; 2]);
        // Further away a point has four columns, and shows the highest.
        assert_eq!(take.at(0.98, 4), [0.5, 0.0, 0.1]);
        assert_eq!(take.along(0.2), [1.0, 0.0, 0.0]);
        assert_eq!(take.along(1.0), [0.0, 0.0, 0.2]);
    }

    #[test]
    fn studio_take_tempo_the_place_tells_the_beat_there() {
        let mut take = take();
        assert_eq!((take.beat(0.0), take.beats(0.0, 2.0).count()), (None, 0));
        // A bar at 240 a minute, then one at 120 that the take cuts.
        let line = |frame, ticks| Line { frame, ticks };
        let lines = vec![line(0, 3_840), line(48_000, 3_840), line(144_000, 0)];
        take.wave.as_mut().unwrap().grid = Grid::new(960, lines);
        let place = |head| {
            let track = Track {
                head,
                ..Track::default()
            };
            Place::of(&take, Some(&track), 0.0, (false, 1.0)).beat
        };
        assert_eq!([place(0), place(60_000)], [Some(0.25), Some(0.5)]);
        assert_eq!(Place::of(&take, None, 0.0, (false, 1.0)).beat, Some(0.25));
        let beats: Vec<_> = take.beats(0.7, 9.0).collect();
        assert_eq!(beats, [(0.75, None), (1.0, Some(2)), (1.5, None)]);
    }

    #[test]
    fn pl1_screen_the_place_runs_on_between_reports_and_turns_with_the_loop() {
        let take = take();
        let mut track = Track {
            head: 24_000,
            ..Track::default()
        };
        track.cues[2] = Some(Point {
            at: 48_000,
            length: 0,
        });
        let at = |track: &Track, late, hands| Place::of(&take, Some(track), late, hands);
        let paused = at(&track, 0.1, (false, 1.0));
        assert_eq!((paused.at, paused.cues[2]), (0.5, Some(1.0)));
        assert_eq!(at(&track, 0.1, (true, 0.5)).at, 0.55);
        assert_eq!(at(&track, 9.0, (true, 1.0)).at, 2.0, "it ends there");
        track.round = Some(Point {
            at: 12_000,
            length: 24_000,
        });
        assert_eq!(at(&track, 0.1, (true, 1.0)).round, None, "it does not play");
        track.looping = true;
        let looped = at(&track, 0.5, (true, 1.0));
        assert_eq!((looped.at, looped.round), (0.5, Some([0.25, 0.5])));
    }
}
