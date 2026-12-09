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
//! skipped, so a press just before a line does not flam.
//!
//! Realtime-safe: fixed storage, no allocation.

use confu_sdk::{Event, EventKind, EventQueue, Transport};

/// Most notes one slot repeats at once (a chord on the pads).
pub const MAX_HELD: usize = 8;
/// Fraction of an interval after a press in which no grid line retriggers.
pub const GUARD: f64 = 0.3;

/// One slot's note repeat.
#[derive(Clone, Copy, Debug, Default)]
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
            if !playing && self.count == 0 {
                // A free-running grid starts at the first press.
                self.clock = 0.0;
            }
            let at = if playing { now } else { self.clock };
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
        let step = transport.ticks_per_frame();
        let (start, end) = if transport.playing {
            (
                transport.tick_at(frame),
                transport.tick_at(frame + frames as u64),
            )
        } else {
            (self.clock, self.clock + frames as f64 * step)
        };
        self.clock = end;
        if self.interval <= 0.0
            || self.count == 0
            || step.partial_cmp(&0.0) != Some(core::cmp::Ordering::Greater)
        {
            return true;
        }
        let mut line = (start / self.interval).ceil() * self.interval;
        let mut fits = true;
        while line < end {
            if line >= self.quiet_until {
                let offset = if transport.playing {
                    transport.frame_of(line).saturating_sub(frame)
                } else {
                    ((line - start) / step).ceil() as u64
                }
                .min(frames as u64 - 1) as u32;
                for &(pitch, velocity) in self.held() {
                    fits &= out.push(Event {
                        offset,
                        kind: EventKind::NoteOff { pitch },
                    });
                    fits &= out.push(Event {
                        offset,
                        kind: EventKind::NoteOn { pitch, velocity },
                    });
                }
            }
            line += self.interval;
        }
        fits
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
}
