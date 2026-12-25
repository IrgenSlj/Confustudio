//! What has just played: the last seconds of the program, kept all the time
//! it plays, and the bars in them handed out as a take.

use std::collections::VecDeque;

use crate::capture::Line;

/// Seconds kept: 8 bars at 90 BPM with the one under way.
const SECONDS: f32 = 24.0;
/// The most bars handed out.
const MOST: usize = 8;
/// Frames handed out for a block at most: 16 times as fast as they play at
/// 128 a block, so the reader stays ahead of what is written over.
const HAND: u64 = 2048;
/// Frames written before the page takes the first, at most: a bar that begins
/// among the oldest of so many is not handed out.
const SLACK: u64 = 8192;

/// Frames on their way out.
struct Out {
    at: u64,
    to: u64,
    /// The bar lines still to come, and the ticks each bar lasts.
    lines: VecDeque<(u64, u32)>,
    /// Whether it was ended before all of it was out.
    ended: bool,
}

/// The last seconds that played. Frames count from the first ever kept.
pub(crate) struct Recall {
    /// Interleaved stereo, a frame at its count's remainder.
    ring: Vec<[f32; 2]>,
    written: u64,
    /// Where the last bars begin, all of one run of the transport.
    lines: VecDeque<(u64, u32)>,
    /// The engine frame at which the next bar line is heard.
    line: Option<(u64, u32)>,
    playing: bool,
    out: Option<Out>,
}

/// Some of a take.
pub(crate) struct Piece<'a> {
    pub frames: &'a [[f32; 2]],
    /// The ticks of the bar that begins at its first frame.
    pub bar: Option<u32>,
    /// As [`Captured`](crate::Captured) says it.
    pub over: u32,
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
        (line, late): (Line, usize),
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
        if let Some((line, ticks)) = line {
            self.line = Some((start + (line + late) as u64, ticks));
        }
        if let Some((line, ticks)) = self.line.take_if(|line| line.0 < now) {
            if self.lines.len() > MOST {
                self.lines.pop_front();
            }
            self.lines
                .push_back((self.written + line.saturating_sub(start), ticks));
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
        let kept = (self.written + SLACK).saturating_sub(self.ring.len() as u64);
        let (first, last) = (
            self.lines.partition_point(|&(at, _)| at < kept),
            self.lines.len(),
        );
        let from = first.max(last.saturating_sub(bars.min(MOST) + 1));
        let mut lines: VecDeque<_> = self.lines.range(from..).copied().collect();
        let to = lines.pop_back().map_or(self.written, |line| line.0);
        let at = lines.front().map_or(to, |line| line.0);
        self.out = Some(Out {
            at,
            to,
            lines,
            ended: false,
        });
    }

    /// Forgets what is on its way out.
    pub(crate) fn forget(&mut self) {
        self.out = None;
    }

    /// Ends what is handed out; whether anything was.
    pub(crate) fn end(&mut self) -> bool {
        let out = self.out.as_mut();
        out.map(|out| (out.to, out.ended) = (out.at, true))
            .is_some()
    }

    /// The next of the frames asked for, if any were.
    pub(crate) fn next(&mut self) -> Option<Piece<'_>> {
        let out = self.out.as_mut()?;
        let size = self.ring.len() as u64;
        // Written over before the page took it: it ends there.
        let cut = out.at + size < self.written;
        if cut {
            out.to = out.at;
        }
        let bar = out.lines.pop_front_if(|line| line.0 == out.at);
        let from = out.at % size;
        let line = out.lines.front().map_or(out.to, |line| line.0);
        let n = HAND.min(out.to.min(line) - out.at).min(size - from);
        out.at += n;
        let over = match out.at == out.to {
            false => 0,
            true if cut => 2,
            true if out.ended => 3,
            true => 1,
        };
        if over != 0 {
            self.out = None;
        }
        Some(Piece {
            frames: &self.ring[from as usize..(from + n) as usize],
            bar: bar.filter(|_| n > 0).map(|(_, ticks)| ticks),
            over,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: usize = 128;

    /// Plays `blocks` more, a bar beginning with each of those in `lines`.
    fn play(recall: &mut Recall, blocks: usize, lines: &[usize]) {
        for _ in 0..blocks {
            let n = recall.written as usize / BLOCK;
            let sound = [n as f32; BLOCK];
            let line = lines.contains(&n).then_some((0, 3_840));
            let now = recall.written + BLOCK as u64;
            recall.hear([&sound; 2], (now, true), (line, 0));
        }
    }

    /// All that is handed out: its frames, and how it ended.
    fn take(recall: &mut Recall) -> (usize, u32) {
        let mut frames = 0;
        while let Some(piece) = recall.next() {
            frames += piece.frames.len();
            if piece.over != 0 {
                return (frames, piece.over);
            }
        }
        panic!("it ends");
    }

    /// 900 blocks are kept.
    const RATE: f32 = 4800.0;

    #[test]
    fn capture_last_bars_leave_out_one_about_to_be_written_over() {
        let mut recall = Recall::new(RATE);
        play(&mut recall, 900, &[0, 400, 800]);
        recall.ask(8);
        // A block goes by before the page takes any.
        play(&mut recall, 1, &[]);
        assert_eq!(take(&mut recall), (400 * BLOCK, 1));
    }

    #[test]
    fn capture_last_bars_written_over_on_their_way_say_so() {
        let mut recall = Recall::new(RATE);
        play(&mut recall, 900, &[400, 600, 800]);
        recall.ask(8);
        assert!(recall.next().is_some_and(|piece| piece.over == 0));
        play(&mut recall, 900, &[]);
        assert_eq!(take(&mut recall), (0, 2));
    }
}
