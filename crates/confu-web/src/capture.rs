//! SHARE's ear: a take of the program from one bar line to another, the
//! metronome and the headphones left out.

use crate::Web;

/// What a block gave the take, as the worklet reads it: five words.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Captured {
    /// Interleaved stereo.
    samples: *const f32,
    /// Frames of them; 0 while the take waits.
    frames: u32,
    /// The frame among them a bar begins at, or [`NO_BAR`].
    bar: u32,
    /// The ticks that bar lasts.
    ticks: u32,
    /// Whether the take is over: 1 when it ends on a bar line, 2 when it was
    /// cut short, 3 when it was ended inside a bar.
    over: u32,
}

/// No bar begins in the block.
pub const NO_BAR: u32 = u32::MAX;

/// A take asked for: it waits for a bar line, and for Play before that.
struct Asked {
    /// Bars still to begin.
    bars: u32,
    begun: bool,
    /// Whether a press ended it.
    ended: bool,
    /// The engine frame at which the next bar line is heard, and the ticks
    /// its bar lasts.
    line: Option<(u64, u32)>,
}

/// A bar line of the block just rendered: its frame there and its bar's
/// ticks.
pub(crate) type Line = Option<(usize, u32)>;

/// The take under way, if any.
#[derive(Default)]
pub(crate) struct Capture {
    asked: Option<Asked>,
    samples: Vec<f32>,
    frames: usize,
    bar: Line,
    over: u32,
}

impl Capture {
    fn ask(&mut self, bars: u32, block: usize) {
        self.samples.resize(2 * block, 0.0);
        self.asked = Some(Asked {
            bars,
            begun: false,
            ended: false,
            line: None,
        });
    }

    /// Takes what it wants of the block just rendered, which ends at engine
    /// frame `now`. A bar line found at `line` in it is heard `late` frames
    /// later: that is where the bar's first sound is.
    pub(crate) fn hear(
        &mut self,
        [left, right]: [&[f32]; 2],
        (now, playing): (u64, bool),
        (line, late): (Line, usize),
    ) {
        (self.frames, self.bar, self.over) = (0, None, 0);
        let Some(asked) = &mut self.asked else {
            return;
        };
        let n = left.len();
        let start = now - n as u64;
        if !playing {
            asked.line = None;
        } else if let Some((line, ticks)) = line {
            asked.line = Some((start + (line + late) as u64, ticks));
        }
        if asked.ended || (asked.begun && !playing) {
            self.over = 3;
            self.asked = None;
            return;
        }
        let line = asked.line.filter(|&(line, _)| line < now);
        let line = line.map(|(line, ticks)| (line.saturating_sub(start) as usize, ticks));
        let (mut from, mut to) = (if asked.begun { 0 } else { n }, n);
        if let Some((line, ticks)) = line {
            asked.line = None;
            if asked.bars == 0 {
                to = line;
                self.over = 1;
            } else {
                asked.bars -= 1;
                if !asked.begun {
                    asked.begun = true;
                    from = line;
                }
                self.bar = Some((line - from, ticks));
            }
        }
        for (pair, (l, r)) in
            (self.samples.chunks_exact_mut(2)).zip(left[from..to].iter().zip(&right[from..to]))
        {
            pair.copy_from_slice(&[*l, *r]);
        }
        self.frames = to - from;
        if self.over != 0 {
            self.asked = None;
        }
    }
}

/// Asks for a take of the next `bars` bars, from the next bar line on, or
/// with 0 ends the one under way and keeps what it has. A stopped transport
/// ends it too, but one that waits also waits for Play. Below 0 the take is
/// the last bars that played whole, handed out at once. Allocates.
///
/// # Safety
/// `web` comes from [`crate::confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_capture(web: *mut Web, bars: i32) {
    // SAFETY: the caller passes a live engine, used by one thread.
    let Some(web) = (unsafe { web.as_mut() }) else {
        return;
    };
    if bars < 0 {
        web.capture.asked = None;
        web.recall.ask(bars.unsigned_abs() as usize);
    } else if bars > 0 {
        web.recall.forget();
        web.capture.ask(bars as u32, web.outputs[0].len());
    } else if !web.recall.end()
        && let Some(asked) = &mut web.capture.asked
    {
        asked.ended = true;
    }
}

/// What the last block gave the take. Of bars that have played, every call
/// gives the next, so a page that is behind can leave them for later.
///
/// # Safety
/// `web` comes from [`crate::confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_captured(web: *mut Web) -> *const Captured {
    // SAFETY: the caller passes a live engine, used by one thread.
    let Some(web) = (unsafe { web.as_mut() }) else {
        return core::ptr::null();
    };
    if let Some(piece) = web.recall.next() {
        web.captured = Captured {
            samples: piece.frames.as_ptr().cast(),
            frames: piece.frames.len() as u32,
            bar: piece.bar.map_or(NO_BAR, |_| 0),
            ticks: piece.bar.unwrap_or(0),
            over: piece.over,
        };
        return &raw const web.captured;
    }
    let c = &web.capture;
    web.captured = Captured {
        samples: c.samples.as_ptr(),
        frames: c.frames as u32,
        bar: c.bar.map_or(NO_BAR, |(at, _)| at as u32),
        ticks: c.bar.map_or(0, |(_, ticks)| ticks),
        over: c.over,
    };
    &raw const web.captured
}

impl Default for Captured {
    fn default() -> Self {
        Self {
            samples: core::ptr::null(),
            frames: 0,
            bar: NO_BAR,
            ticks: 0,
            over: 0,
        }
    }
}

impl Captured {
    /// The samples taken.
    ///
    /// # Safety
    /// The engine they came from is live and has not rendered since.
    pub unsafe fn samples(&self) -> &[f32] {
        if self.samples.is_null() {
            return &[];
        }
        // SAFETY: the take's buffer holds these frames, and the caller
        // vouches for it.
        unsafe { core::slice::from_raw_parts(self.samples, 2 * self.frames as usize) }
    }

    /// The ticks of the bar that begins, and whether the take ends on a bar
    /// line.
    pub fn bar(&self) -> (u32, bool) {
        (self.ticks, self.over == 1)
    }

    /// The frames taken, the bar that begins among them, and whether the
    /// take is over.
    pub fn parts(&self) -> (u32, Option<u32>, bool) {
        (
            self.frames,
            (self.bar != NO_BAR).then_some(self.bar),
            self.over != 0,
        )
    }
}
