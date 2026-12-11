//! Note repeat: live held notes retriggered on the engine clock.
//!
//! A slot with a repeat interval keeps the live notes the host holds on it
//! (pads, keys, MIDI). The press itself sounds at once, as any live note
//! does. From then on every grid line of the interval retriggers each held
//! note sample-accurately: the release and the restart share one offset,
//! and releases sort first, so the note retriggers. While the transport is
//! stopped the grid runs on its own clock from the press, at the tempo.
//!
//! A grid line that falls within [`GUARD`] of an interval after a press is
//! skipped, so a press just before a line does not flam. The guard moves
//! with the clock when the transport jumps (a restart, a locate, play after
//! stop), so notes held across the jump keep repeating.
//!
//! In an arpeggio [`Pattern`] each grid line plays one held note in turn
//! instead of all of them: it releases the held notes and the last arpeggio
//! note, then starts the next, so a held chord becomes a stroke.
//!
//! Realtime-safe: fixed storage, no allocation.

use confu_sdk::{Event, EventKind, EventQueue, Flags, NoteId, Transport};

/// A retrigger of a live note: it is recorded like the press it repeats.
fn live(offset: u32, kind: EventKind) -> Event {
    Event {
        offset,
        kind,
        flags: Flags::LIVE,
    }
}

/// Most notes one slot repeats at once (a chord on the pads).
pub const MAX_HELD: usize = 16;
/// Fraction of an interval after a press in which no grid line retriggers.
pub const GUARD: f64 = 0.3;

/// What a grid line plays: every held note again, or one of them in turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pattern {
    /// Every held note retriggers (note repeat).
    #[default]
    Repeat,
    /// Lowest to highest.
    Up,
    /// Highest to lowest.
    Down,
    /// Up then down, the ends played once.
    UpDown,
    /// A random held note, never the same one twice in a row.
    Random,
    /// In the order the notes were pressed.
    Played,
}

impl Pattern {
    /// The protocol code's pattern (0 repeat, 1 up, 2 down, 3 up-down,
    /// 4 random, 5 as played); an unknown code from a newer host repeats.
    pub fn from_code(code: u16) -> Self {
        match code {
            1 => Self::Up,
            2 => Self::Down,
            3 => Self::UpDown,
            4 => Self::Random,
            5 => Self::Played,
            _ => Self::Repeat,
        }
    }
}

/// One slot's note repeat.
#[derive(Clone, Copy, Debug)]
pub struct NoteRepeat {
    /// Grid in ticks; 0 is off.
    interval: f64,
    /// Held notes: `(pitch, velocity)`.
    held: [(f32, f32); MAX_HELD],
    count: usize,
    /// The repeat clock, in ticks: the transport's while it plays, its own
    /// while it is stopped.
    clock: f64,
    /// No retrigger before this tick.
    quiet_until: f64,
    pattern: Pattern,
    /// Arpeggio lines played since the chord began.
    step: usize,
    /// The sounding arpeggio note, released at the next line.
    last: Option<f32>,
    /// Xorshift state for [`Pattern::Random`]; never zero.
    seed: u32,
}

impl Default for NoteRepeat {
    fn default() -> Self {
        Self {
            interval: 0.0,
            held: [(0.0, 0.0); MAX_HELD],
            count: 0,
            clock: 0.0,
            quiet_until: 0.0,
            pattern: Pattern::Repeat,
            step: 0,
            last: None,
            seed: 0x9E37_79B9,
        }
    }
}

impl NoteRepeat {
    /// Sets the grid in ticks (`<= 0` or not finite turns repeat off and
    /// forgets the held notes; the host still releases them).
    pub fn set_interval(&mut self, interval: f32) {
        let interval = f64::from(interval);
        if interval.is_finite() && interval > 0.0 {
            self.interval = interval;
        } else {
            *self = Self::default();
        }
    }

    /// Forgets the held notes and the sounding arpeggio note, keeping the
    /// grid and the pattern (a panic: the voices are cleared with them).
    pub fn forget(&mut self) {
        self.count = 0;
        self.step = 0;
        self.last = None;
    }

    /// Sets what each grid line plays.
    pub fn set_pattern(&mut self, pattern: Pattern) {
        self.pattern = pattern;
    }

    /// The grid in ticks, 0 when off.
    pub fn interval(&self) -> f64 {
        self.interval
    }

    /// Notes currently repeating.
    pub fn held(&self) -> &[(f32, f32)] {
        &self.held[..self.count]
    }

    /// Follows a live note at musical position `now` (the transport's tick
    /// while playing, ignored while stopped).
    pub fn note(&mut self, on: bool, pitch: f32, velocity: f32, now: f64, playing: bool) {
        if self.interval <= 0.0 {
            return;
        }
        let found = self.held().iter().position(|&(p, _)| p == pitch);
        if on {
            if self.count == 0 {
                self.step = 0;
                if !playing {
                    // A free-running grid starts at the first press.
                    self.clock = 0.0;
                }
            }
            if playing {
                // The next block starts at `now`: no jump to carry the guard over.
                self.clock = now;
            }
            let at = self.clock;
            self.quiet_until = at + GUARD * self.interval;
            match found {
                Some(i) => self.held[i].1 = velocity,
                None if self.count < MAX_HELD => {
                    self.held[self.count] = (pitch, velocity);
                    self.count += 1;
                }
                None => {}
            }
        } else if let Some(i) = found {
            self.held.copy_within(i + 1..self.count, i);
            self.count -= 1;
        }
    }

    /// Writes the retriggers of the block of `frames` frames starting at
    /// engine frame `frame` into `out`. Returns false if `out` filled up.
    pub fn render(
        &mut self,
        transport: &Transport,
        frame: u64,
        frames: usize,
        out: &mut EventQueue,
    ) -> bool {
        if frames == 0 {
            return true;
        }
        let step = transport.ticks_per_frame();
        // Playing, a line belongs to the first frame at or after it, so the
        // block owns the ticks after its frame before and up to its last
        // frame: consecutive blocks share an edge, even across a tempo
        // change. Stopped, the free grid owns `[start, end)`.
        let playing = transport.playing;
        let (start, end) = if playing {
            (
                transport.tick_at(frame.saturating_sub(1)),
                transport.tick_at(frame + frames as u64 - 1),
            )
        } else {
            (self.clock, self.clock + frames as f64 * step)
        };
        // A jump in the clock carries the guard with it.
        self.quiet_until += start - self.clock;
        self.clock = end;
        if self.interval <= 0.0
            || self.count == 0
            || step.partial_cmp(&0.0) != Some(core::cmp::Ordering::Greater)
        {
            return true;
        }
        let mut line = (start / self.interval).ceil() * self.interval;
        if line < start || (playing && line <= start && frame > 0) {
            // The last block played it (or rounding put it there).
            line += self.interval;
        }
        let mut fits = true;
        while line < end || (playing && line <= end) {
            if line >= self.quiet_until {
                let offset = if transport.playing {
                    transport.frame_of(line).saturating_sub(frame)
                } else {
                    ((line - start) / step).ceil() as u64
                }
                .min(frames as u64 - 1) as u32;
                if self.pattern == Pattern::Repeat {
                    for &(pitch, velocity) in self.held() {
                        fits &= out.push(live(
                            offset,
                            EventKind::NoteOff {
                                id: NoteId::live(pitch),
                                pitch,
                            },
                        ));
                        fits &= out.push(live(
                            offset,
                            EventKind::NoteOn {
                                id: NoteId::live(pitch),
                                pitch,
                                velocity,
                            },
                        ));
                    }
                } else {
                    let (pitch, velocity) = self.next_arp();
                    for p in self.held[..self.count]
                        .iter()
                        .map(|&(p, _)| p)
                        .chain(self.last)
                    {
                        fits &= out.push(live(
                            offset,
                            EventKind::NoteOff {
                                id: NoteId::live(p),
                                pitch: p,
                            },
                        ));
                    }
                    fits &= out.push(live(
                        offset,
                        EventKind::NoteOn {
                            id: NoteId::live(pitch),
                            pitch,
                            velocity,
                        },
                    ));
                    self.last = Some(pitch);
                }
            }
            line += self.interval;
        }
        fits
    }

    /// The next arpeggio note of the held ones (at least one is held).
    fn next_arp(&mut self) -> (f32, f32) {
        let n = self.count;
        let mut sorted = self.held;
        sorted[..n].sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let s = self.step;
        self.step = self.step.wrapping_add(1);
        let index = match self.pattern {
            Pattern::Up | Pattern::Repeat => s % n,
            Pattern::Down => n - 1 - s % n,
            Pattern::UpDown if n > 1 => {
                let i = s % (2 * n - 2);
                if i < n { i } else { 2 * n - 2 - i }
            }
            Pattern::UpDown => 0,
            Pattern::Played => return self.held[s % n],
            Pattern::Random => {
                let mut x = self.seed;
                let mut pick;
                loop {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    pick = x as usize % n;
                    if n == 1 || Some(sorted[pick].0) != self.last {
                        break;
                    }
                }
                self.seed = x;
                pick
            }
        };
        sorted[index]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_sdk::PPQ;

    fn transport(playing: bool) -> Transport {
        Transport {
            playing,
            tempo: 120.0,
            sample_rate: 48_000.0,
            ..Transport::default()
        }
    }

    /// Note-on offsets (absolute frames) over `blocks` blocks of 128.
    fn hits(repeat: &mut NoteRepeat, t: &Transport, from: u64, blocks: u64) -> Vec<u64> {
        let mut found = Vec::new();
        for b in 0..blocks {
            let frame = from + b * 128;
            let mut q = EventQueue::new();
            assert!(repeat.render(t, frame, 128, &mut q));
            for e in q.as_slice() {
                if matches!(e.kind, EventKind::NoteOn { .. }) {
                    found.push(frame + u64::from(e.offset));
                }
            }
        }
        found
    }

    #[test]
    fn held_notes_retrigger_on_the_transport_grid() {
        // 120 BPM: a 1/16 is 240 ticks, 6000 frames.
        let t = transport(true);
        let mut r = NoteRepeat::default();
        r.set_interval((PPQ / 4.0) as f32);
        // Pressed at tick 100 (frame 2500): the line at 240 is beyond the
        // guard (100 + 72), so it retriggers.
        r.note(true, 0.0, 0.8, 100.0, true);
        let found = hits(&mut r, &t, 2560, 150);
        assert_eq!(&found[..3], &[6000, 12_000, 18_000]);
        r.note(false, 0.0, 0.0, 0.0, true);
        assert!(hits(&mut r, &t, 2560 + 150 * 128, 100).is_empty());
    }

    #[test]
    fn held_notes_keep_repeating_across_a_restart() {
        let mut t = transport(true);
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        // Held at tick 9600 (frame 240 000), then the song restarts at 0.
        r.note(true, 0.0, 0.8, 9600.0, true);
        assert_eq!(hits(&mut r, &t, 240_000, 47)[0], 246_000);
        t.anchor_frame = 300_000;
        t.anchor_tick = 0.0;
        assert_eq!(&hits(&mut r, &t, 300_032, 100)[..2], &[306_000, 312_000]);
    }

    #[test]
    fn every_held_note_of_a_full_chord_retriggers() {
        let t = transport(true);
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        for n in 0..MAX_HELD {
            r.note(true, n as f32, 0.8, 0.0, true);
        }
        assert_eq!(hits(&mut r, &t, 0, 47).len(), MAX_HELD);
    }

    #[test]
    fn a_press_just_before_a_line_skips_it() {
        let t = transport(true);
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        r.note(true, 0.0, 0.8, 200.0, true);
        let found = hits(&mut r, &t, 5120, 100);
        assert_eq!(found[0], 12_000);
    }

    #[test]
    fn stopped_the_grid_starts_at_the_press() {
        let t = transport(false);
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        r.note(true, 0.25, 0.5, 0.0, false);
        let found = hits(&mut r, &t, 0, 100);
        assert_eq!(&found[..2], &[6000, 12_000]);
    }

    #[test]
    fn off_forgets_held_notes() {
        let t = transport(true);
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        r.note(true, 0.0, 0.8, 0.0, true);
        r.set_interval(0.0);
        assert!(r.held().is_empty());
        assert!(hits(&mut r, &t, 0, 100).is_empty());
    }

    /// Pitches of the note-ons over `blocks` blocks.
    fn arp(repeat: &mut NoteRepeat, blocks: u64) -> Vec<f32> {
        let t = transport(true);
        let mut found = Vec::new();
        for b in 0..blocks {
            let mut q = EventQueue::new();
            assert!(repeat.render(&t, b * 128, 128, &mut q));
            for e in q.as_slice() {
                if let EventKind::NoteOn { pitch, .. } = e.kind {
                    found.push(pitch);
                }
            }
        }
        found
    }

    fn chord(pattern: Pattern) -> NoteRepeat {
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        r.set_pattern(pattern);
        // Pressed out of order: the middle, the top, then the root.
        for pitch in [0.25, 0.5, 0.0] {
            r.note(true, pitch, 0.8, 0.0, true);
        }
        r
    }

    #[test]
    fn arpeggios_play_one_held_note_per_line() {
        assert_eq!(
            arp(&mut chord(Pattern::Up), 300)[..4],
            [0.0, 0.25, 0.5, 0.0]
        );
        assert_eq!(
            arp(&mut chord(Pattern::Down), 300)[..4],
            [0.5, 0.25, 0.0, 0.5]
        );
        assert_eq!(
            arp(&mut chord(Pattern::UpDown), 300)[..5],
            [0.0, 0.25, 0.5, 0.25, 0.0]
        );
        assert_eq!(
            arp(&mut chord(Pattern::Played), 300)[..4],
            [0.25, 0.5, 0.0, 0.25]
        );
        let random = arp(&mut chord(Pattern::Random), 300);
        assert!(random.len() >= 6);
        assert!(random.windows(2).all(|w| w[0] != w[1]));
    }

    #[test]
    fn an_arpeggio_line_releases_the_chord_and_the_last_note() {
        let t = transport(true);
        let mut r = chord(Pattern::Up);
        let mut offs = 0;
        let mut ons = 0;
        for b in 0..100 {
            let mut q = EventQueue::new();
            r.render(&t, b * 128, 128, &mut q);
            for e in q.as_slice() {
                match e.kind {
                    EventKind::NoteOff { .. } => offs += 1,
                    EventKind::NoteOn { .. } => ons += 1,
                    _ => {}
                }
            }
        }
        // Two lines (6000 and 12000 frames): 3 then 3 + the last.
        assert_eq!((ons, offs), (2, 7));
    }

    #[test]
    fn unknown_pattern_codes_repeat() {
        assert_eq!(Pattern::from_code(9), Pattern::Repeat);
        assert_eq!(Pattern::from_code(3), Pattern::UpDown);
    }
}
