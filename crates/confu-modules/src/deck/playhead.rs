//! Where a deck plays: its head, the head it fades out after a jump, its
//! cues, its loop and the place slip returns to. A position is in frames of
//! the source, 32.32. The host's presses are data writes, so a press takes
//! the place the deck is at, not the one a screen was last told.

use confu_dsp::math;
use confu_dsp::smooth::LinearRamp;
use confu_sdk::track::{CUES, Point, Track};

use super::beats::Beats;

/// Plays on from `[frame]`; a frame past 2^24 comes in two [`parts`].
pub const SEEK: usize = 1;
/// Puts back a cue a session kept: `[cue, frame, loop length]`, the length 0
/// for none, the frame -1 to empty it. Past 2^24 the second [`parts`] of the
/// frame and of the length follow.
pub const RESTORE: usize = 2;
/// Sets the cue `[cue]` here, with the loop that plays.
pub const MARK: usize = 3;
/// Jumps to the cue `[cue, held]`; `held` until [`RELEASE`].
pub const GO: usize = 4;
/// Lets go of a held cue: under slip, back to where the track would be.
pub const RELEASE: usize = 5;
/// Loops `[seconds]` from here; `[seconds, times]` makes a loop that plays
/// so many times as long instead.
pub const LOOP: usize = 6;
/// Marks a loop's start here, while none plays.
pub const LOOP_IN: usize = 7;
/// Loops from the marked start to here; with none marked, plays the last
/// loop again.
pub const LOOP_OUT: usize = 8;
/// Leaves the loop, or plays the last one again.
pub const LOOP_EXIT: usize = 9;
/// Jumps `[seconds]` on, or back, with the loop that plays; `[seconds, beats]`
/// so many beats of a take that knows its own.
pub const JUMP: usize = 10;
/// Moves an end of the loop that plays by `[seconds, end]`, its start for 0
/// and its end for 1. Neither passes the other.
pub const TRIM: usize = 11;

/// The shortest loop, in frames: longer than the fade at its seam.
const SHORTEST: u32 = 1024;

/// The longest source, in frames.
const MOST: u32 = confu_assets::pages::MAX_FRAMES as u32;

/// Where a jump goes: slip's place moves until the jump is made.
#[derive(Clone, Copy)]
enum To {
    Place(u64),
    /// A cue: its loop plays from there on, or none does.
    Cue(Point),
    Shadow,
}

/// The head a jump left, for as long as it is still heard.
pub(super) struct Fade {
    pub head: u64,
    pub remaining: u32,
    /// Its own, as it was when the head was left: a page may be missing ahead.
    pub gate: LinearRamp,
}

#[derive(Default)]
pub(super) struct Playhead {
    pub head: u64,
    pub fade: Option<Fade>,
    pending: Option<To>,
    /// Where the head is when that jump is made, under quantize.
    due: u64,
    /// It plays backwards.
    pub back: bool,
    /// Cues, loops and jumps keep to the take's beats.
    pub quantize: bool,
    pub beats: Beats,
    points: [Option<Point>; CUES],
    /// The last loop, and whether it plays.
    round: Option<Point>,
    looping: bool,
    /// Where the next loop starts.
    start: Option<u32>,
    slip: bool,
    held: bool,
    /// Where the track would be, while slip keeps it.
    shadow: Option<u64>,
}

pub(super) fn whole(at: u64) -> u32 {
    (at >> 32) as u32
}

pub(super) fn fixed(frame: u32) -> u64 {
    u64::from(frame) << 32
}

/// `head` a step on, or back below 0, within a source `end` long.
pub(super) fn along(head: u64, step: i64, end: u64) -> u64 {
    head.saturating_add_signed(step).min(end)
}

const HALF: u64 = 1 << 31;

pub(super) fn nearest(beat: f64) -> f64 {
    math::floor(beat + 0.5)
}

/// `at`, so many frames on or back; no further back than the start.
fn moved(at: u64, frames: f64) -> u64 {
    at.saturating_add_signed((frames * fixed(1) as f64) as i64)
}

/// `x` as two floats that add up to it, as one is exact only up to 2^24: up to
/// there the second is 0.
#[must_use]
pub fn parts(x: u32) -> [f32; 2] {
    let low = if x > 1 << 24 { x % (1 << 12) } else { 0 };
    [(x - low) as f32, low as f32]
}

/// `x` as a frame of the longest source.
fn frame(x: f32) -> Option<u32> {
    ((0.0..=MOST as f32).contains(&x) && x == (x as u32) as f32).then_some(x as u32)
}

fn cue(x: f32) -> Option<usize> {
    frame(x).map(|i| i as usize).filter(|&i| i < CUES)
}

impl Playhead {
    pub fn new() -> Self {
        Self {
            beats: Beats::roomy(),
            ..Self::default()
        }
    }

    /// At the start of a source, nothing under way; its cues and its beats
    /// stay.
    pub fn rewind(&mut self) {
        let (points, pending) = (self.points, self.pending);
        *self = Self {
            points,
            pending,
            beats: core::mem::take(&mut self.beats),
            ..Self::default()
        };
    }

    /// As [`rewind`](Self::rewind), a jump that waits forgotten too.
    pub fn reset(&mut self) {
        self.pending = None;
        self.rewind();
    }

    /// The loop that plays.
    pub fn turning(&self) -> Option<Point> {
        self.round.filter(|_| self.looping)
    }

    /// Where the track would be, while slip keeps it.
    pub fn shadow(&self) -> Option<u64> {
        self.shadow
    }

    pub fn cues(&self) -> impl Iterator<Item = Point> {
        self.points.iter().copied().flatten()
    }

    /// Where it plays, or will after the jump that waits.
    pub fn here(&self) -> u64 {
        match self.pending {
            Some(To::Place(at)) => at,
            Some(To::Cue(point)) => fixed(point.at),
            Some(To::Shadow) => self.shadow.unwrap_or(self.head),
            None => self.head,
        }
    }

    /// The frame a mark goes to: under quantize the nearest beat's.
    fn mark(&self) -> u32 {
        let here = self.here();
        let beat = self.beats.at(here).filter(|_| self.quantize);
        whole(beat.map_or(here, |(beat, length)| {
            let to_beat = nearest(beat) - beat;
            moved(here, to_beat * length).saturating_add(HALF)
        }))
    }

    /// Plays on in the beat of what leads, from where the head is.
    pub fn fall_in(&mut self) {
        if !self.waits() {
            (self.pending, self.due) = (Some(To::Place(self.head)), 0);
        }
    }

    pub fn waits(&self) -> bool {
        self.pending.is_some()
    }

    pub fn loops(&self) -> bool {
        self.looping
    }

    /// A press or a restored cue, its lengths in frames: whether it was taken.
    pub fn write(&mut self, offset: usize, data: &[f32]) -> bool {
        self.press(offset, data).is_some()
    }

    fn press(&mut self, offset: usize, data: &[f32]) -> Option<()> {
        match (offset, data) {
            (SEEK, &[at]) => return self.press(SEEK, &[at, 0.0]),
            (SEEK, &[at, more]) => {
                self.shadow = None;
                self.go(Point {
                    at: frame(at)? + frame(more)?,
                    length: 0,
                });
            }
            (RESTORE, &[i, at, length]) => {
                return self.press(RESTORE, &[i, at, length, 0.0, 0.0]);
            }
            (RESTORE, &[i, at, length, more, longer]) => {
                let length = frame(length)? + frame(longer)?;
                self.points[cue(i)?] = match at {
                    -1.0 => None,
                    at => Some(Point {
                        at: frame(at)? + frame(more)?,
                        length,
                    }),
                };
            }
            (MARK, &[i]) => {
                let here = Point {
                    at: self.mark(),
                    length: 0,
                };
                self.points[cue(i)?] = self.turning().or(Some(here));
            }
            (GO, &[i, held]) => {
                let to = self.points[cue(i)?]?;
                self.held = held >= 0.5;
                if self.held {
                    self.hold();
                } else {
                    self.shadow = None;
                }
                self.go(to);
            }
            (RELEASE, &[_]) => {
                if core::mem::take(&mut self.held) && self.shadow.is_some() {
                    self.looping = false;
                    self.go_back();
                }
            }
            (LOOP..=LOOP_EXIT | TRIM, _) => return self.turns(offset, data),
            (JUMP, &[by]) => return self.press(JUMP, &[by, 0.0]),
            (JUMP, &[by, beats]) => {
                let by = if by < 0.0 {
                    -i64::from(frame(-by)?)
                } else {
                    i64::from(frame(by)?)
                } << 32;
                let shift = |at: u64| {
                    let own = (beats != 0.0).then(|| self.beats.frames(at, beats.into()));
                    at.saturating_add_signed(
                        own.flatten()
                            .map_or(by, |frames| (frames.round() as i64) << 32),
                    )
                };
                if self.looping
                    && let Some(round) = &mut self.round
                {
                    round.at = whole(shift(fixed(round.at)));
                }
                let to = shift(self.here());
                self.pending = Some(match self.pending {
                    Some(To::Cue(Point { length, .. })) => To::Cue(Point {
                        at: whole(to),
                        length,
                    }),
                    _ => To::Place(to),
                });
            }
            _ => return None,
        }
        Some(())
    }

    /// A press of a loop's keys: whether it was taken.
    fn turns(&mut self, offset: usize, data: &[f32]) -> Option<()> {
        match (offset, data) {
            (LOOP, &[length]) => return self.turns(offset, &[length, 1.0]),
            (LOOP, &[length, times]) => match self.turning() {
                Some(Point { at, length }) => {
                    let length = nearest(f64::from(length) * f64::from(times));
                    self.turn(at, (length as u32).min(MOST))?;
                }
                None => self.turn(self.mark(), frame(length)?)?,
            },
            // Those of a loop that plays trim it.
            (LOOP_IN | LOOP_OUT, &[_]) if self.looping => return None,
            (LOOP_IN, &[_]) => self.start = Some(self.mark()),
            (LOOP_OUT, &[_]) => match self.start {
                Some(at) => self.turn(at, self.mark().checked_sub(at)?)?,
                None => return self.turns(LOOP_EXIT, data),
            },
            (TRIM, &[by, end]) => {
                let Point { at, length } = self.turning()?;
                let (by, out) = (by as i64, at + length);
                let moved = |from: u32, low, high| (i64::from(from) + by).clamp(low, high) as u32;
                let (at, out) = if end < 0.5 {
                    (moved(at, 0, i64::from(out - SHORTEST)), out)
                } else {
                    (at, moved(out, i64::from(at + SHORTEST), MOST.into()))
                };
                self.turn(at, out - at)?;
            }
            (LOOP_EXIT, &[_]) if self.looping => self.leave(),
            (LOOP_EXIT, &[_]) => {
                let round = self.round?;
                self.hold();
                self.go(round);
            }
            _ => return None,
        }
        Some(())
    }

    /// Jumps to `cue`: at once, or on the next beat under quantize.
    fn go(&mut self, cue: Point) {
        self.pending = Some(To::Cue(cue));
        let beat = self.beats.at(self.head).filter(|_| self.quantize);
        self.due = beat.map_or(0, |(beat, length)| {
            moved(self.head, (math::ceil(beat) - beat) * length)
        });
    }

    /// Loops `length` frames from `at`.
    fn turn(&mut self, at: u32, length: u32) -> Option<()> {
        (length >= SHORTEST).then(|| {
            self.hold();
            // A loop over a jump that waits: there now, and this loop.
            if let Some(To::Cue(cue)) = self.pending {
                (self.pending, self.due) = (Some(To::Place(fixed(cue.at))), 0);
            }
            self.round = Some(Point { at, length });
            (self.looping, self.start) = (true, None);
        })
    }

    fn leave(&mut self) {
        self.looping = false;
        if !self.held {
            self.go_back();
        }
    }

    /// Something keeps the head from its track: slip remembers the place.
    fn hold(&mut self) {
        if self.slip && self.shadow.is_none() {
            self.shadow = Some(self.here());
        }
    }

    /// A hand takes the track, or plays it backwards for a while.
    pub fn grab(&mut self) {
        self.held = true;
        self.hold();
    }

    /// It lets go: whether it goes back to where slip kept the track.
    pub fn let_go(&mut self) -> bool {
        let back = core::mem::take(&mut self.held) && !self.looping && self.shadow.is_some();
        if back {
            self.go_back();
        }
        back
    }

    fn go_back(&mut self) {
        if self.shadow.is_some() {
            (self.pending, self.due) = (Some(To::Shadow), 0);
        }
    }

    pub fn set_slip(&mut self, slip: bool) {
        if slip == self.slip {
            return;
        }
        self.slip = slip;
        if slip && (self.looping || self.held) {
            self.hold();
        } else if !slip && !matches!(self.pending, Some(To::Shadow)) {
            self.shadow = None;
        }
    }

    /// Makes the jump that waits, or the loop's, once the last one has faded:
    /// before each frame of a source `end` long; whether it did. `heard`: with
    /// a fade of `frames`, and only to where `there` says it can be heard at
    /// once: until then the deck plays on where it is. A cue so near the start
    /// that the beat is before it waits for that beat, and is heard whole; so
    /// does a deck that stands. `lead` tells the beat
    /// to fall in with, if one leads a deck whose beat lasts so many frames.
    pub fn turn_over(
        &mut self,
        end: u64,
        (heard, frames): (bool, u32),
        there: impl Fn(u64) -> bool,
        lead: impl Fn(f64) -> Option<f64>,
    ) -> bool {
        if self.fade.is_some() {
            return false;
        }
        let due = !self.quantize || self.back || !heard || self.head >= self.due;
        let jump = self.pending.filter(|_| due).and_then(|to| {
            let at = match to {
                To::Shadow => self.shadow.unwrap_or(self.head),
                To::Place(at) => self.in_beat(at, !heard, lead)?,
                To::Cue(point) => self.in_beat(fixed(point.at), true, lead)?,
            };
            let at = at.min(end);
            (!heard || there(at)).then_some((to, at))
        });
        let at = if let Some((to, at)) = jump {
            self.pending = None;
            match to {
                To::Shadow => self.shadow = None,
                To::Place(_) => {}
                To::Cue(point) => {
                    self.looping = point.length > 0;
                    if self.looping {
                        self.round = Some(point);
                    }
                }
            }
            at
        } else if let Some(at) = self.turned(self.head, end) {
            at
        } else {
            return false;
        };
        if heard && self.head != at {
            self.fade = Some(Fade {
                head: self.head,
                remaining: frames,
                gate: LinearRamp::new(1.0),
            });
        }
        self.head = at;
        true
    }

    /// Where a head at `at` goes on, if the loop that plays turns there.
    fn turned(&self, at: u64, end: u64) -> Option<u64> {
        let round = self.turning()?;
        let (start, length) = (fixed(round.at), fixed(round.length));
        let out = (start + length).min(end);
        let long = out.saturating_sub(start);
        match self.back {
            _ if long == 0 => None,
            false if at >= out => Some(start + (at - out) % long),
            true if at < start => Some(out - (start - at) % long),
            _ => None,
        }
    }

    /// The place nearest `at` in the beat that leads; none yet if that is
    /// before the start and the deck `may_wait` for it.
    fn in_beat(&self, at: u64, may_wait: bool, lead: impl Fn(f64) -> Option<f64>) -> Option<u64> {
        let own = self.beats.at(at);
        let led = own.and_then(|(beat, length)| Some(lead(length)? - beat));
        let by = |beats| self.beats.frames(at, beats).unwrap_or(0.0);
        let Some(miss) = led.map(|miss| miss - nearest(miss)) else {
            return Some(at);
        };
        let early = miss < 0.0 && moved(at, by(miss)) == 0;
        (!early || !may_wait).then(|| moved(at, by(if early { miss + 1.0 } else { miss })))
    }

    /// The track moves on under a hold.
    pub fn slide(&mut self, increment: u64, end: u64) {
        if let Some(shadow) = &mut self.shadow {
            *shadow = (*shadow + increment).min(end);
        }
    }

    pub fn track(&self) -> Track {
        Track {
            head: whole(self.head),
            round: self.round,
            looping: self.looping,
            cues: self.points,
            ..Track::default()
        }
    }
}
