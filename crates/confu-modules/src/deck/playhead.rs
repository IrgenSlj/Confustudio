//! Where a deck plays: its head, the head it fades out after a jump, its
//! cues, its loop and the place slip returns to. A position is in frames of
//! the source, 32.32. The host's presses are data writes, so a press takes
//! the place the deck is at, not the one a screen was last told.

/// Plays on from `[frame]`.
pub const SEEK: usize = 1;
/// Puts back a cue a session kept: `[cue, frame, loop length]`, the length 0
/// for none, the frame -1 to empty it.
pub const RESTORE: usize = 2;
/// Sets the cue `[cue]` here, with the loop that plays.
pub const MARK: usize = 3;
/// Jumps to the cue `[cue, held]`; `held` until [`RELEASE`].
pub const GO: usize = 4;
/// Lets go of a held cue: under slip, back to where the track would be.
pub const RELEASE: usize = 5;
/// Loops `[seconds]` from here, or from the start of the loop that plays;
/// leaves that one if it is as long.
pub const LOOP: usize = 6;
/// Marks a loop's start here.
pub const LOOP_IN: usize = 7;
/// Loops from the marked start to here.
pub const LOOP_OUT: usize = 8;
/// Leaves the loop, or plays the last one again.
pub const LOOP_EXIT: usize = 9;
/// Jumps `[seconds]` on, or back, with the loop that plays.
pub const JUMP: usize = 10;

/// The cue and the hot cues A to H.
pub const CUES: usize = 9;
/// The values a deck reports: its frame, whether it loops, the loop's start
/// and length, then each cue's frame, -1 for none, and loop length.
pub const TELEMETRY: usize = 4 + 2 * CUES;
/// The shortest loop, in frames: longer than the fade at its seam.
const SHORTEST: u32 = 1024;

/// A cue, and the loop it starts, 0 for none: whole frames.
#[derive(Clone, Copy)]
struct Point {
    at: u32,
    length: u32,
}

/// Where a jump goes: slip's place moves until the jump is made.
#[derive(Clone, Copy)]
enum To {
    Place(u64),
    Shadow,
}

/// The head a jump left, for as long as it is still heard.
pub(super) struct Fade {
    pub head: u64,
    pub remaining: u32,
}

#[derive(Default)]
pub(super) struct Playhead {
    pub head: u64,
    pub fade: Option<Fade>,
    pending: Option<To>,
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

fn whole(at: u64) -> u32 {
    (at >> 32) as u32
}

fn fixed(frame: u32) -> u64 {
    u64::from(frame) << 32
}

/// `x` as a frame of the longest source.
fn frame(x: f32) -> Option<u32> {
    let most = confu_assets::MAX_FRAMES as f32;
    ((0.0..=most).contains(&x) && x == (x as u32) as f32).then_some(x as u32)
}

fn cue(x: f32) -> Option<usize> {
    frame(x).map(|i| i as usize).filter(|&i| i < CUES)
}

impl Playhead {
    /// At the start of a source, nothing under way; its cues stay.
    pub fn rewind(&mut self) {
        let (points, pending) = (self.points, self.pending);
        *self = Self {
            points,
            pending,
            ..Self::default()
        };
    }

    /// As [`rewind`](Self::rewind), a jump that waits forgotten too.
    pub fn reset(&mut self) {
        self.pending = None;
        self.rewind();
    }

    /// Where it plays, or will after the jump that waits.
    fn here(&self) -> u64 {
        match self.pending {
            Some(To::Place(at)) => at,
            Some(To::Shadow) => self.shadow.unwrap_or(self.head),
            None => self.head,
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
            (SEEK, &[at]) => {
                self.go(frame(at)?);
                (self.looping, self.shadow) = (false, None);
            }
            (RESTORE, &[i, at, length]) => {
                let length = frame(length)?;
                self.points[cue(i)?] = match at {
                    -1.0 => None,
                    at => Some(Point {
                        at: frame(at)?,
                        length,
                    }),
                };
            }
            (MARK, &[i]) => {
                let here = Point {
                    at: whole(self.here()),
                    length: 0,
                };
                self.points[cue(i)?] = self.round.filter(|_| self.looping).or(Some(here));
            }
            (GO, &[i, held]) => {
                let to = self.points[cue(i)?]?;
                self.held = held >= 0.5;
                if self.held {
                    self.hold();
                } else {
                    self.shadow = None;
                }
                self.go(to.at);
                self.looping = to.length > 0;
                if self.looping {
                    self.round = Some(to);
                }
            }
            (RELEASE, &[_]) => {
                if core::mem::take(&mut self.held) && self.shadow.is_some() {
                    self.looping = false;
                    self.go_back();
                }
            }
            (LOOP, &[length]) => {
                let length = frame(length)?;
                match self.round.filter(|_| self.looping) {
                    Some(round) if round.length == length => self.leave(),
                    Some(round) => self.turn(round.at, length)?,
                    None => self.turn(whole(self.here()), length)?,
                }
            }
            (LOOP_IN, &[_]) => self.start = Some(whole(self.here())),
            (LOOP_OUT, &[_]) => {
                let at = self.start?;
                self.turn(at, whole(self.here()).checked_sub(at)?)?;
            }
            (LOOP_EXIT, &[_]) if self.looping => self.leave(),
            (LOOP_EXIT, &[_]) => {
                let round = self.round?;
                self.turn(round.at, round.length)?;
                self.go(round.at);
            }
            (JUMP, &[by]) => {
                let by = if by < 0.0 {
                    -i64::from(frame(-by)?)
                } else {
                    i64::from(frame(by)?)
                } << 32;
                let shift = |at: u64| at.saturating_add_signed(by);
                if self.looping
                    && let Some(round) = &mut self.round
                {
                    round.at = whole(shift(fixed(round.at)));
                }
                self.pending = Some(To::Place(shift(self.here())));
            }
            _ => return None,
        }
        Some(())
    }

    fn go(&mut self, at: u32) {
        self.pending = Some(To::Place(fixed(at)));
    }

    /// Loops `length` frames from `at`.
    fn turn(&mut self, at: u32, length: u32) -> Option<()> {
        (length >= SHORTEST).then(|| {
            self.hold();
            self.round = Some(Point { at, length });
            self.looping = true;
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

    fn go_back(&mut self) {
        if self.shadow.is_some() {
            self.pending = Some(To::Shadow);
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
    /// before each frame of a source `end` long. `heard`: with a fade of
    /// `frames`.
    pub fn turn_over(&mut self, end: u64, heard: bool, frames: u32) {
        if self.fade.is_some() {
            return;
        }
        let to = if self.pending.is_some() {
            let to = self.here().min(end);
            if let Some(To::Shadow) = self.pending.take() {
                self.shadow = None;
            }
            to
        } else if self.looping
            && let Some(round) = self.round
        {
            let (start, length) = (fixed(round.at), fixed(round.length));
            let out = (start + length).min(end);
            if self.head < out || start >= out {
                return;
            }
            start + (self.head - out) % (out - start)
        } else {
            return;
        };
        if heard && self.head != to {
            self.fade = Some(Fade {
                head: self.head,
                remaining: frames,
            });
        }
        self.head = to;
    }

    /// The track moves on under a hold.
    pub fn slide(&mut self, increment: u64, end: u64) {
        if let Some(shadow) = &mut self.shadow {
            *shadow = (*shadow + increment).min(end);
        }
    }

    pub fn report(&self, out: &mut [f32]) -> usize {
        let round = self.round.unwrap_or(Point { at: 0, length: 0 });
        let on = f32::from(u8::from(self.looping));
        let head = [
            whole(self.head) as f32,
            on,
            round.at as f32,
            round.length as f32,
        ];
        let cues = self
            .points
            .iter()
            .flat_map(|p| p.map_or([-1.0, 0.0], |p| [p.at as f32, p.length as f32]));
        let mut n = 0;
        for (slot, value) in out.iter_mut().zip(head.into_iter().chain(cues)) {
            *slot = value;
            n += 1;
        }
        n
    }
}
