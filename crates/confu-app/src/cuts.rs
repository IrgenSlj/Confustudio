//! The cuts of a sampler's recording: what the panel's keys and a finger on
//! the wave make of them. How it was cut is read off the cuts, so nothing
//! but the pieces is saved.

use confu_assets::study::Study;
use confu_modules::sampler;
use confu_song::{
    BlockId, Command, PADS, PatternId, Place, Project, REGION_GAIN, Region, STEPS, SampleRef,
    SongId, Track, TrackKind,
};

use crate::play::Modes;
use crate::studies::Studies;

/// Pieces it is first cut into at most: a group of pads.
const GROUP: usize = 16;
/// Equal parts it is first cut into, as the place in [`Study::equal`].
const SIXTEEN: usize = 3;
/// The note a recording over the keys plays as it is, in Hz.
const MIDDLE_C: f64 = 261.625_565;
/// Steps in a beat, as the tempo counts them.
const BEAT: f64 = 4.0;
/// A piece lasts this part of a second at least.
pub const SHORTEST: u32 = 100;

/// The peak [`Cuts::even`] brings a piece to: 1 dB under full scale.
const PEAK: f64 = 0.891;

/// How a recording is cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Not at all.
    Whole,
    /// At its strongest hits.
    Hits,
    /// Into equal parts.
    Equal,
    /// As someone moved the cuts.
    Hand,
}

/// What a key fits to a recording by its study.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// The note it holds, to a key.
    Tune,
    /// Each piece's peak, to the same.
    Even,
    /// The end of a held note, to where it goes on best.
    Loop,
}

/// The params a loop that is found sets.
const LOOPS: [&str; 5] = ["start", "length", "reverse", "loop", "loop_from"];

/// A sampler's pieces and settings before a fit, which its key gives back.
#[derive(Clone, Debug, PartialEq)]
pub struct Before {
    of: (Fit, BlockId, String),
    pieces: Vec<Region>,
    params: [Option<f64>; LOOPS.len()],
}

impl Before {
    /// Whether it is from before the same fit of the same recording.
    pub fn same(&self, other: &Self) -> bool {
        self.of == other.of
    }
}

/// The recording in hand on a sampler's track, and its pieces.
pub struct Cuts<'a> {
    project: &'a Project,
    track: &'a Track,
    recording: u32,
    /// The recording.
    pub file: &'a SampleRef,
    /// Its pieces, in order.
    pub pieces: Vec<&'a Region>,
    /// The one in hand.
    pub hand: usize,
}

impl<'a> Cuts<'a> {
    /// Those of what `track` plays; none when it plays no sound.
    pub fn of(project: &'a Project, track: &'a Track, modes: &Modes) -> Option<Self> {
        let sound = &project.sounds()[&project.sound_of(track.target)?];
        let pad = modes.in_hand(track);
        let pad = pad.and_then(|pad| u32::try_from(pad).ok());
        let struck = sound.regions.iter().find(|r| r.pad == pad);
        let struck = struck.or(sound.regions.first())?;
        let recording = struck.recording;
        let all = sound.regions.iter();
        let mut pieces: Vec<&Region> = Vec::new();
        for piece in all.filter(|r| r.recording == recording) {
            let at = pieces.partition_point(|r| r.start <= piece.start);
            pieces.insert(at, piece);
        }
        Some(Self {
            project,
            track,
            recording,
            file: &project.recordings()[&recording],
            hand: pieces.iter().position(|r| *r == struck)?,
            pieces,
        })
    }

    /// The pitch that plays the whole recording, as the piece in hand sounds.
    pub fn whole(&self) -> Option<f32> {
        let sound = self.project.sound_of(self.track.target)?;
        let mut regions = self.project.sounds()[&sound].regions.iter();
        let hand = self.pieces[self.hand];
        let at = regions.position(|r| core::ptr::eq(r, hand))?;
        Some(sampler::WHOLE + at as f32)
    }

    /// Where the pieces start.
    pub fn starts(&self) -> Vec<u32> {
        self.pieces.iter().map(|r| r.start).collect()
    }

    /// How they were cut, going by where.
    pub fn way(&self, study: &Study) -> Way {
        let starts = self.starts();
        if starts == [0] {
            Way::Whole
        } else if study.equal.contains(&starts) {
            Way::Equal
        } else if study.strongest(starts.len()) == starts {
            Way::Hits
        } else {
            Way::Hand
        }
    }

    /// Pads there are for this recording's pieces.
    pub fn room(&self) -> usize {
        let sound = self.project.sound_of(self.track.target);
        let regions = sound.map_or(&[][..], |id| &self.project.sounds()[&id].regions);
        let others = regions.iter().filter(|r| r.recording != self.recording);
        PADS - others.count().min(PADS)
    }

    /// Where `way` first cuts it.
    pub fn first(&self, study: &Study, way: Way) -> Option<Vec<u32>> {
        let starts = match way {
            Way::Whole => vec![0],
            Way::Hits => study.strongest((study.usual as usize).min(GROUP).min(self.room())),
            Way::Equal => {
                let fits = |parts: &&Vec<u32>| parts.len() <= self.room();
                (study.equal[..=SIXTEEN].iter().rev().find(fits))?.clone()
            }
            Way::Hand => return None,
        };
        (!starts.is_empty()).then_some(starts)
    }

    /// One hit more or fewer, or twice or half the equal parts.
    pub fn other(&self, study: &Study, more: bool) -> Option<Vec<u32>> {
        let now = self.pieces.len();
        let starts = match self.way(study) {
            Way::Hits if more => study.strongest(now + 1),
            Way::Hits => study.strongest(now - 1),
            Way::Equal => {
                let at = study.equal.iter().position(|e| e.len() == now)?;
                let to = if more { at + 1 } else { at.checked_sub(1)? };
                study.equal.get(to)?.clone()
            }
            Way::Whole | Way::Hand => return None,
        };
        let changed = starts.len() != now && !starts.is_empty();
        (changed && starts.len() <= self.room()).then_some(starts)
    }

    /// Steps the recording takes in a song of `tempo` with bars of `bar`
    /// steps: the bars, halves or quarters of one that come nearest to how
    /// long it is, so that a loop of another tempo fits too. A pattern holds
    /// [`STEPS`] at most.
    pub fn steps(study: &Study, tempo: f64, bar: usize) -> u32 {
        let seconds = f64::from(study.frames) / f64::from(study.rate.max(1));
        let natural = seconds * tempo / 60.0 * BEAT;
        let parts = [bar / 4, bar / 2];
        let bars = (1..=STEPS / bar).map(|n| n * bar);
        let fits = parts.into_iter().filter(|&n| n > 0).chain(bars);
        let far = |steps: usize| (steps as f64 / natural.max(f64::MIN_POSITIVE)).ln().abs();
        let best = fits.min_by(|&a, &b| far(a).total_cmp(&far(b)));
        best.unwrap_or(STEPS) as u32
    }

    /// The edit that writes the pieces on `length` steps of `pattern`, as
    /// `song` plays them.
    pub fn lay(
        &self,
        study: &Study,
        (song, pattern): (SongId, PatternId),
        length: u32,
    ) -> Option<Command> {
        let on = (self.track.seq, pattern);
        let of = (self.recording, study.frames);
        self.project.lay(song, on, of, length).ok()
    }

    /// Where the piece in hand ends.
    fn end(&self, study: &Study) -> u32 {
        self.pieces[self.hand].end.unwrap_or(study.frames)
    }

    /// The piece in hand cut in two, at the strongest hit inside it or else
    /// in the middle.
    pub fn split(&self, study: &Study) -> Option<Vec<u32>> {
        let least = study.rate / SHORTEST;
        let (from, to) = (self.pieces[self.hand].start, self.end(study));
        if self.pieces.len() >= self.room() || to.saturating_sub(from) < 2 * least {
            return None;
        }
        let inside = from + least..=to - least;
        // The strongest comes first.
        let hit = study.hits.iter().find(|h| inside.contains(&h.0));
        let at = hit.map_or(u32::midpoint(from, to), |h| h.0);
        let mut starts = self.starts();
        starts.insert(self.hand + 1, at);
        Some(starts)
    }

    /// The piece in hand joined with the next one, the last with the one
    /// before it.
    pub fn join(&self) -> Option<Vec<u32>> {
        let mut starts = self.starts();
        let next = (self.hand + 1).min(starts.len() - 1);
        if next == 0 {
            return None;
        }
        starts.remove(next);
        Some(starts)
    }

    /// The edit that has `change` made to its pieces, by their place.
    fn changed(&self, change: impl Fn(usize, &mut Region)) -> Option<Command> {
        let sound = self.project.sound_of(self.track.target)?;
        let mut value = self.project.sounds()[&sound].clone();
        for region in &mut value.regions {
            let at = self.pieces.iter().position(|piece| *piece == region);
            if let Some(at) = at {
                change(at, region);
            }
        }
        let value = Some(value);
        Some(Command::SetSound { sound, value })
    }

    /// The edit that tunes the note a recording over the keys holds to the
    /// nearest C, or back, and whether it is in tune now.
    fn tune(&self, study: &Study, before: Option<&Before>) -> Option<(Command, bool)> {
        let ([piece], true) = (&self.pieces[..], study.pitch > 0.0) else {
            return None;
        };
        if piece.pad.is_some() {
            return None;
        }
        let up = 12.0 * (f64::from(study.pitch) / MIDDLE_C).log2();
        let cents = 100.0 * (12.0 * (up / 12.0).round() - up);
        let want = cents.round() / 100.0;
        let tuned = (piece.tune - want).abs() < 0.005;
        let was = before.map_or(0.0, |b| b.pieces[0].tune);
        let to = if tuned { was } else { want };
        Some((self.changed(|_, r| r.tune = to)?, tuned && want != 0.0))
    }

    /// The edit that brings every piece to one peak, or back, and whether
    /// they are now.
    fn even(&self, study: &Study, before: Option<&Before>) -> Option<(Command, bool)> {
        let columns = study.columns.len() as u64;
        let frames = u64::from(study.frames.max(1));
        let gain = |piece: &Region| {
            let end = piece.end.unwrap_or(study.frames);
            let at = |frame: u32| (u64::from(frame) * columns / frames) as usize;
            let last = (at(end.saturating_sub(1)) + 1).min(study.columns.len());
            let span = study.columns.get(at(piece.start)..last).unwrap_or(&[]);
            let peak = span.iter().flatten().map(|x| x.unsigned_abs()).max();
            let peak = f64::from(peak.unwrap_or(0)) / 127.0;
            if peak == 0.0 {
                return piece.gain;
            }
            let gain = (PEAK / peak).min(REGION_GAIN.1);
            (gain * 100.0).round() / 100.0
        };
        let want: Vec<f64> = self.pieces.iter().map(|piece| gain(piece)).collect();
        let now = self.pieces.iter().map(|piece| piece.gain);
        let even = now.zip(&want).all(|(a, b)| (a - b).abs() < 0.005);
        let was = |at: usize| before.map_or(1.0, |b| b.pieces[at].gain);
        let edit = self.changed(|at, r| r.gain = if even { was(at) } else { want[at] })?;
        Some((edit, even && want.iter().any(|&g| g != 1.0)))
    }

    /// The edit that loops the recording where it joins best, or no longer,
    /// and whether it does now. Only for one that is in one piece.
    fn turn(&self, study: &Study, before: Option<&Before>) -> Option<(Command, bool)> {
        let ([piece], [from, to]) = (&self.pieces[..], study.turn) else {
            return None;
        };
        let block = self.track.target;
        let sound = &self.project.sounds()[&self.project.sound_of(block)?];
        if sound.regions.len() > 1 || from < piece.start || to <= from {
            return None;
        }
        let set = |id: &str, value| Command::SetParam {
            block,
            id: id.to_owned(),
            value,
        };
        let loops = self.project.param(block, "loop").unwrap_or(0.0) >= 0.5;
        if loops && piece.end == Some(to) {
            let mut edits =
                vec![self.changed(|_, r| r.end = before.and_then(|b| b.pieces[0].end))?];
            match before {
                Some(b) => edits.extend(LOOPS.iter().zip(b.params).map(|(id, v)| set(id, v))),
                None => edits.push(set("loop", None)),
            }
            return Some((Command::Batch(edits), true));
        }
        let part = f64::from(from - piece.start) / f64::from(to - piece.start);
        let edits = vec![
            self.changed(|_, r| r.end = Some(to))?,
            set("start", None),
            set("length", None),
            set("reverse", None),
            set("loop", Some(1.0)),
            set("loop_from", Some(part)),
        ];
        Some((Command::Batch(edits), false))
    }

    /// The edit that makes `fit`, or takes it back to how it was in
    /// `studies`, and whether it holds now.
    pub fn fit(&self, fit: Fit, study: &Study, studies: &Studies) -> Option<(Command, bool)> {
        let now = self.before(fit);
        let before = studies.before(|b| b.same(&now) && b.pieces.len() == now.pieces.len());
        match fit {
            Fit::Tune => self.tune(study, before),
            Fit::Even => self.even(study, before),
            Fit::Loop => self.turn(study, before),
        }
    }

    /// How it is now, before `fit`.
    pub fn before(&self, fit: Fit) -> Before {
        let block = self.track.target;
        Before {
            of: (fit, block, self.file.hash.clone()),
            pieces: self.pieces.iter().map(|&r| r.clone()).collect(),
            params: LOOPS.map(|id| self.project.param(block, id)),
        }
    }

    /// The edit that cuts it at `starts`; the track becomes a kit.
    pub fn cut(&self, starts: &[u32]) -> Option<Command> {
        let done = if self.track.kind == TrackKind::Kit {
            (self.project).chop(self.track.target, self.recording, starts)
        } else {
            let place = Place::Cuts(starts);
            (self.project).sampled(self.track.seq, self.file.clone(), place)
        };
        done.ok()
    }
}

/// Moves the `n`th of the cuts `starts` to `frame`, its neighbours where
/// they are.
pub fn slide(starts: &mut [u32], study: &Study, n: usize, frame: u32) {
    let least = study.rate / SHORTEST;
    let from = n.checked_sub(1).map_or(0, |n| starts[n] + least);
    let to = starts.get(n + 1).copied().unwrap_or(study.frames);
    starts[n] = frame.min(to.saturating_sub(least)).max(from);
}
