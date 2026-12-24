//! What has just played: the last seconds of the program, kept all the time
//! it plays, and the bars in them handed out as a take.

use std::collections::VecDeque;

/// Seconds kept: 8 bars at 90 BPM with the one under way.
const SECONDS: f32 = 24.0;
/// The most bars handed out.
const MOST: usize = 8;
/// Frames handed out for a block at most: 16 times as fast as they play at
/// 128 a block, so the reader stays ahead of what is written over.
const HAND: u64 = 2048;

/// Frames on their way out.
struct Out {
    at: u64,
    to: u64,
    /// The bar lines still to come.
    lines: VecDeque<u64>,
}

/// The last seconds that played. Frames count from the first ever kept.
pub(crate) struct Recall {
    /// Interleaved stereo, a frame at its count's remainder.
    ring: Vec<[f32; 2]>,
    written: u64,
    /// Where the last bars begin, all of one run of the transport.
    lines: VecDeque<u64>,
    /// The engine frame at which the next bar line is heard.
    line: Option<u64>,
    playing: bool,
    out: Option<Out>,
}

/// Some of a take.
pub(crate) struct Piece<'a> {
    pub frames: &'a [[f32; 2]],
    /// Whether a bar begins at its first frame.
    pub bar: bool,
    pub over: bool,
}

impl Recall {
    /// Allocates all it will hold.
    pub(crate) fn new(sample_rate: f32) -> Self {
        Self {
            ring: vec![[0.0; 2]; (SECONDS * sample_rate) as usize],
            written: 0,
            lines: VecDeque::with_capacity(MOST + 2),
            line: None,
            playing: false,
            out: None,
        }
    }

    /// Keeps the block just rendered while the transport plays; the rest is
    /// as for [`Capture::hear`](crate::capture::Capture::hear).
    pub(crate) fn hear(
        &mut self,
        [left, right]: [&[f32]; 2],
        (now, playing): (u64, bool),
        (line, late): (Option<usize>, usize),
    ) {
        if playing && !self.playing {
            self.lines.clear();
            self.line = None;
        }
        self.playing = playing;
        if !playing {
            return;
        }
        let start = now - left.len() as u64;
        if let Some(line) = line {
            self.line = Some(start + (line + late) as u64);
        }
        if let Some(line) = self.line.take_if(|line| *line < now) {
            if self.lines.len() > MOST {
                self.lines.pop_front();
            }
            self.lines
                .push_back(self.written + line.saturating_sub(start));
        }
        let size = self.ring.len();
        let mut at = (self.written % size as u64) as usize;
        for (l, r) in left.iter().zip(right) {
            self.ring[at] = [*l, *r];
            at += 1;
            if at == size {
                at = 0;
            }
        }
        self.written += left.len() as u64;
    }

    /// Hands out the last `bars` whole bars, or as many as there are.
    /// Allocates.
    pub(crate) fn ask(&mut self, bars: usize) {
        let kept = self.written.saturating_sub(self.ring.len() as u64);
        let (first, last) = (
            self.lines.partition_point(|&at| at < kept),
            self.lines.len(),
        );
        let from = first.max(last.saturating_sub(bars.min(MOST) + 1));
        let mut lines: VecDeque<u64> = self.lines.range(from..).copied().collect();
        let to = lines.pop_back().unwrap_or(self.written);
        let at = lines.front().copied().unwrap_or(to);
        self.out = Some(Out { at, to, lines });
    }

    /// Ends what is handed out; whether anything was.
    pub(crate) fn end(&mut self) -> bool {
        self.out.as_mut().map(|out| out.to = out.at).is_some()
    }

    /// The next of the frames asked for, if any were.
    pub(crate) fn next(&mut self) -> Option<Piece<'_>> {
        let out = self.out.as_mut()?;
        let size = self.ring.len() as u64;
        // Written over before the page took it: it ends there.
        if out.at + size < self.written {
            out.to = out.at;
        }
        let bar = out.lines.pop_front_if(|line| *line == out.at).is_some();
        let from = out.at % size;
        let line = out.lines.front().copied().unwrap_or(out.to);
        let n = HAND.min(out.to.min(line) - out.at).min(size - from);
        out.at += n;
        let over = out.at == out.to;
        if over {
            self.out = None;
        }
        Some(Piece {
            frames: &self.ring[from as usize..(from + n) as usize],
            bar: bar && n > 0,
            over,
        })
    }
}
