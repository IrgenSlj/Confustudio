//! Note repeat: live held notes retriggered on the engine clock.
//!
//! A slot with a repeat interval keeps the live notes the host holds on it
//! (pads, keys, MIDI), each under its own note id. The press itself sounds
//! on its frame, as any live note does. From then on every grid line of the
//! interval retriggers each held note sample-accurately: the release and
//! the restart share one offset and the note's id, and releases sort
//! first, so the note retriggers. While the transport is stopped the grid
//! runs on its own clock from the press frame, at the tempo.
//!
//! A block's live notes reach the repeat before its grid lines: a line
//! earlier in the block than a release does not retrigger the note it
//! releases, which would only sound until the release.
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

const fn restart(h: &Held) -> EventKind {
    EventKind::NoteOn {
        id: h.id,
        pitch: h.pitch,
        velocity: h.velocity,
    }
}

const fn release(h: &Held) -> EventKind {
    EventKind::NoteOff {
        id: h.id,
        pitch: h.pitch,
    }
}

/// Most notes one slot repeats at once (a chord on the pads).
pub const MAX_HELD: usize = 16;

/// A live note the repeat holds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Held {
    /// The id its press and release carry.
    pub id: NoteId,
    /// Pitch in octaves.
    pub pitch: f32,
    /// Velocity 0–1.
    pub velocity: f32,
}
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
    /// Held notes, in press order.
    held: [Held; MAX_HELD],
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
    last: Option<Held>,
    /// Xorshift state for [`Pattern::Random`]; never zero.
    seed: u32,
}

impl Default for NoteRepeat {
    fn default() -> Self {
        Self {
            interval: 0.0,
            held: [Held::default(); MAX_HELD],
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

    /// The grid in ticks; 0 is off.
    pub fn interval(&self) -> f64 {
        self.interval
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

    /// Notes currently repeating.
    pub fn held(&self) -> &[Held] {
        &self.held[..self.count]
    }

    /// Follows a live note (a start, a release or a choke; anything else is
    /// ignored) on `offset` of the block about to render from engine frame
    /// `frame` under `transport`. Call it for the block's live notes in
    /// order, then [`NoteRepeat::render`].
    pub fn note(&mut self, transport: &Transport, frame: u64, offset: u32, kind: &EventKind) {
        let (id, press) = match *kind {
            EventKind::NoteOn {
                id,
                pitch,
                velocity,
            } => (id, Some((pitch, velocity))),
            EventKind::NoteOff { id, .. } | EventKind::NoteChoke { id } => (id, None),
            _ => return,
        };
        if self.interval <= 0.0 {
            return;
        }
        let found = self.held().iter().position(|h| h.id == id);
        let Some((pitch, velocity)) = press else {
            if let Some(i) = found {
                self.held.copy_within(i + 1..self.count, i);
                self.count -= 1;
            }
            return;
        };
        let at = if transport.playing {
            // The block's start, as render sees it: no jump to carry the
            // guard over.
            self.clock = transport.tick_at(frame.saturating_sub(1));
            transport.tick_at(frame + u64::from(offset))
        } else {
            let into = f64::from(offset) * transport.ticks_per_frame();
            if self.count == 0 {
                // A free-running grid starts on the first press's frame.
                self.clock = -into;
            }
            self.clock + into
        };
        if self.count == 0 {
            self.step = 0;
        }
        self.quiet_until = at + GUARD * self.interval;
        let held = Held {
            id,
            pitch,
            velocity,
        };
        match found {
            Some(i) => self.held[i] = held,
            None if self.count < MAX_HELD => {
                self.held[self.count] = held;
                self.count += 1;
            }
            None => {}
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
        // Off holds nothing (`set_interval` and `note` keep it so), so the
        // grid below always steps forward.
        if self.count == 0 || step.partial_cmp(&0.0) != Some(core::cmp::Ordering::Greater) {
            return true;
        }
        let mut line = (start / self.interval).ceil() * self.interval;
        if line < start || (playing && line <= start) {
            // The last block played it (or rounding put it there). At frame
            // 0 there was no last block, but a line there is inside the
            // guard of the press that started it.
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
                    for h in self.held() {
                        fits &= out.push(live(offset, release(h)));
                        fits &= out.push(live(offset, restart(h)));
                    }
                } else {
                    let next = self.next_arp();
                    for h in self.held[..self.count].iter().chain(&self.last) {
                        fits &= out.push(live(offset, release(h)));
                    }
                    fits &= out.push(live(offset, restart(&next)));
                    self.last = Some(next);
                }
            }
            line += self.interval;
        }
        fits
    }

    /// The next arpeggio note of the held ones (at least one is held).
    fn next_arp(&mut self) -> Held {
        let n = self.count;
        let mut sorted = self.held;
        sorted[..n].sort_unstable_by(|a, b| a.pitch.total_cmp(&b.pitch));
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
                    if n == 1 || Some(sorted[pick].pitch) != self.last.map(|h| h.pitch) {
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

    fn on(pitch: f32) -> EventKind {
        EventKind::NoteOn {
            id: NoteId::live(pitch),
            pitch,
            velocity: 0.8,
        }
    }

    /// Note-on offsets (absolute frames) over `blocks` blocks of 128.
    fn hits(repeat: &mut NoteRepeat, t: &Transport, from: u64, blocks: u64) -> Vec<u64> {
        hits_in(repeat, t, (0..blocks).map(|b| (from + b * 128, 128)))
    }

    /// Note-on offsets (absolute frames) over `(frame, frames)` blocks; every
    /// event lands inside its block.
    fn hits_in(
        repeat: &mut NoteRepeat,
        t: &Transport,
        blocks: impl Iterator<Item = (u64, usize)>,
    ) -> Vec<u64> {
        let mut found = Vec::new();
        for (frame, frames) in blocks {
            let mut q = EventQueue::new();
            assert!(repeat.render(t, frame, frames, &mut q));
            for e in q.as_slice() {
                assert!((e.offset as usize) < frames, "{e:?} past {frames}");
                if matches!(e.kind, EventKind::NoteOn { .. }) {
                    found.push(frame + u64::from(e.offset));
                }
            }
        }
        found
    }

    /// 187.5 BPM: a frame is exactly 1/16 tick, so a 1/16 line (240 ticks)
    /// falls on frame 3840 exactly.
    fn exact(playing: bool) -> Transport {
        Transport {
            tempo: 187.5,
            ..transport(playing)
        }
    }

    #[test]
    fn held_notes_retrigger_on_the_transport_grid() {
        // 120 BPM: a 1/16 is 240 ticks, 6000 frames.
        let t = transport(true);
        let mut r = NoteRepeat::default();
        r.set_interval((PPQ / 4.0) as f32);
        // Pressed at tick 100 (frame 2500): the line at 240 is beyond the
        // guard (100 + 72), so it retriggers.
        r.note(&t, 2432, 68, &on(0.0));
        let found = hits(&mut r, &t, 2432, 150);
        assert_eq!(&found[..3], &[6000, 12_000, 18_000]);
        let later = 2432 + 150 * 128;
        let off = EventKind::NoteOff {
            id: NoteId::live(0.0),
            pitch: 0.0,
        };
        r.note(&t, later, 0, &off);
        assert!(hits(&mut r, &t, later, 100).is_empty());
    }

    #[test]
    fn held_notes_keep_repeating_across_a_restart() {
        let mut t = transport(true);
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        // Held at tick 9600 (frame 240 000), then the song restarts at 0.
        r.note(&t, 240_000, 0, &on(0.0));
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
        for n in 0..=MAX_HELD {
            r.note(&t, 0, 0, &on(n as f32));
        }
        assert_eq!(r.held().len(), MAX_HELD, "one past the limit is not held");
        assert_eq!(hits(&mut r, &t, 0, 47).len(), MAX_HELD);
    }

    #[test]
    fn a_press_just_before_a_line_skips_it() {
        let t = transport(true);
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        // Tick 200 is frame 5000: the line at 240 falls in the guard.
        r.note(&t, 4992, 8, &on(0.0));
        let found = hits(&mut r, &t, 4992, 100);
        assert_eq!(found[0], 12_000);
        // Tick 170 is frame 4250, 26 frames into its block: the guard runs
        // to tick 242, just past the line.
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        r.note(&t, 4224, 26, &on(0.0));
        assert_eq!(hits(&mut r, &t, 4224, 100)[0], 12_000);
    }

    #[test]
    fn a_line_where_the_guard_ends_retriggers() {
        let t = exact(true);
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        // Tick 168: the guard (72 ticks) ends on the line at 240.
        r.note(&t, 2688, 0, &on(0.0));
        assert_eq!(hits(&mut r, &t, 2688, 100)[0], 3840);
    }

    #[test]
    fn a_line_on_a_block_edge_retriggers_once() {
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        // Playing: after a one-frame block, lines land on the last frame of
        // a block, which the next block shares as its start.
        let t = exact(true);
        r.note(&t, 0, 0, &on(0.0));
        let blocks = core::iter::once((0, 1)).chain((0..95).map(|b| (1 + b * 128, 128)));
        assert_eq!(hits_in(&mut r, &t, blocks), [3840, 7680, 11_520]);
        // Stopped: the free grid's lines land on a block's first frame.
        let t = exact(false);
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        r.note(&t, 0, 0, &on(0.0));
        assert_eq!(hits(&mut r, &t, 0, 95), [3840, 7680, 11_520]);
    }

    #[test]
    fn a_free_line_inside_the_last_frame_plays_in_its_block() {
        let t = exact(false);
        let mut r = NoteRepeat::default();
        // The line falls half way through frame 3839.
        r.set_interval(239.968_75);
        r.note(&t, 0, 0, &on(0.0));
        assert_eq!(hits(&mut r, &t, 0, 31), [3839]);
    }

    #[test]
    fn stopped_the_grid_starts_at_the_press() {
        let t = transport(false);
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        // Pressed 77 frames into the block at 128: lines every 6000 from 205.
        r.note(&t, 128, 77, &on(0.25));
        let found = hits(&mut r, &t, 128, 100);
        assert_eq!(&found[..2], &[6205, 12_205]);
        // A second press keeps the grid, guarded from its own frame.
        r.note(&t, 12_928, 30, &on(0.5));
        let found = hits(&mut r, &t, 12_928, 100);
        assert_eq!(&found[..4], &[18_205, 18_205, 24_205, 24_205]);
        // Pressed late in a block just before a line (tick 652 of the grid,
        // the line at 720): its guard skips that line for both notes.
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        r.note(&t, 128, 77, &on(0.25));
        hits(&mut r, &t, 128, 127);
        r.note(&t, 16_384, 127, &on(0.5));
        assert_eq!(&hits(&mut r, &t, 16_384, 100)[..2], &[24_205, 24_205]);
    }

    #[test]
    fn off_forgets_held_notes() {
        let t = transport(true);
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        r.note(&t, 0, 0, &on(0.0));
        r.set_interval(0.0);
        assert!(r.held().is_empty());
        assert!(hits(&mut r, &t, 0, 100).is_empty());
        // Off, a press is not held.
        r.note(&t, 12_800, 0, &on(0.5));
        assert!(r.held().is_empty());
    }

    #[test]
    fn a_release_keeps_the_others_in_press_order() {
        let t = transport(true);
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        for pitch in [0.5, 0.0, 0.25] {
            r.note(&t, 0, 0, &on(pitch));
        }
        let off = EventKind::NoteOff {
            id: NoteId::live(0.0),
            pitch: 0.0,
        };
        r.note(&t, 0, 0, &off);
        let pitches: Vec<f32> = r.held().iter().map(|h| h.pitch).collect();
        assert_eq!(pitches, [0.5, 0.25]);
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
            r.note(&transport(true), 0, 0, &on(pitch));
        }
        r
    }

    #[test]
    fn each_note_repeats_under_its_own_id() {
        let t = transport(true);
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        // Two keys on one pitch (two channels, say), and one ignored event.
        let ids = [NoteId(NoteId::LIVE.0 | 1), NoteId(NoteId::LIVE.0 | 2)];
        for (id, velocity) in ids.into_iter().zip([0.5, 0.9]) {
            let kind = EventKind::NoteOn {
                id,
                pitch: 0.5,
                velocity,
            };
            r.note(&t, 0, 0, &kind);
        }
        r.note(&t, 0, 0, &EventKind::AllNotesOff);
        // The first line from `from`: its frame and what it played.
        let line = |r: &mut NoteRepeat, from: u64| {
            (from..)
                .step_by(128)
                .find_map(|frame| {
                    let mut q = EventQueue::new();
                    assert!(r.render(&t, frame, 128, &mut q));
                    let kinds: Vec<EventKind> = q.as_slice().iter().map(|e| e.kind).collect();
                    let first = q.as_slice().first()?;
                    Some((frame + u64::from(first.offset), kinds))
                })
                .unwrap()
        };
        let both: Vec<EventKind> = ids
            .into_iter()
            .zip([0.5, 0.9])
            .flat_map(|(id, velocity)| {
                [
                    EventKind::NoteOff { id, pitch: 0.5 },
                    EventKind::NoteOn {
                        id,
                        pitch: 0.5,
                        velocity,
                    },
                ]
            })
            .collect();
        assert_eq!(line(&mut r, 0), (6000, both.clone()));
        // A choke releases its own id only.
        r.note(&t, 6016, 0, &EventKind::NoteChoke { id: ids[0] });
        assert_eq!(line(&mut r, 6016), (12_000, both[2..].to_vec()));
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
        // One held note: up-down has no turn, so it repeats.
        let mut one = NoteRepeat::default();
        one.set_interval(240.0);
        one.set_pattern(Pattern::UpDown);
        one.note(&transport(true), 0, 0, &on(0.5));
        assert_eq!(arp(&mut one, 150)[..3], [0.5; 3]);
        let random = arp(&mut chord(Pattern::Random), 300);
        assert!(random.len() >= 6);
        assert!(random.windows(2).all(|w| w[0] != w[1]));
    }

    #[test]
    fn a_note_joining_an_arpeggio_takes_its_place_without_restarting_it() {
        let t = transport(true);
        let mut r = NoteRepeat::default();
        r.set_interval(240.0);
        r.set_pattern(Pattern::Up);
        r.note(&t, 0, 0, &on(0.0));
        r.note(&t, 0, 0, &on(0.5));
        let mut played = arp(&mut r, 50); // the line at 6000
        r.note(&t, 6400, 0, &on(0.25));
        let mut q = EventQueue::new();
        for b in 50..100 {
            r.render(&t, b * 128, 128, &mut q);
        }
        played.extend(q.as_slice().iter().filter_map(|e| match e.kind {
            EventKind::NoteOn { pitch, .. } => Some(pitch),
            _ => None,
        }));
        assert_eq!(played, [0.0, 0.25]);
    }

    #[test]
    fn a_released_arpeggio_falls_silent() {
        let mut r = chord(Pattern::Up);
        for pitch in [0.0, 0.25, 0.5] {
            let off = EventKind::NoteOff {
                id: NoteId::live(pitch),
                pitch,
            };
            r.note(&transport(true), 0, 0, &off);
        }
        assert!(arp(&mut r, 100).is_empty());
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
