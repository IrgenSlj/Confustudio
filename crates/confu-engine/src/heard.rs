//! What the player heard of their own notes ([`Engine::hear`], A3): each
//! press, and each note repeat or an arpeggio made of it, on the step it
//! belongs to, or by its time while the song stands. The sequencer's own notes never pass here, so an overdub
//! doubles nothing.
//!
//! A player plays to what they hear, so a press counts the program latency
//! earlier. A note the engine made is on its clock already and stays.
//!
//! Realtime-safe: fixed storage, no allocation.

use confu_sdk::{EventKind, NoteId, PPQ, Placed, Transport};

use crate::Engine;
use crate::status::{Heard, HeardNotes};

/// Notes kept until the host collects them: over a third of a second of
/// six notes repeated in 1/32 triplets at 300 BPM.
const KEPT: usize = 128;

/// Where a note starts or ends.
#[derive(Clone, Copy, Debug, Default)]
struct Moment {
    frame: u64,
    /// Its place in the song; none while the transport stands.
    tick: Option<f64>,
}

/// A note of the slot listened to.
#[derive(Clone, Copy, Debug, Default)]
struct Note {
    id: NoteId,
    pitch: f32,
    velocity: f32,
    made: bool,
    from: Moment,
    to: Option<Moment>,
    /// The step it belongs to, once playback rendered it.
    on: Option<Placed>,
    /// The newest step it was held over; first its own.
    over: Option<Placed>,
    /// Played while the song stood.
    free: bool,
}

impl Note {
    /// The next step it was held over, once `held`, in ticks, is half
    /// through it: a key let go a little late takes nothing away. None once
    /// it comes round to its own step.
    fn next(&self, held: f64, place: impl Fn(f64) -> Option<Placed>) -> Option<Placed> {
        let (on, last) = self.on.zip(self.over)?;
        let next = place(last.at + last.steps)?;
        let own = (next.pattern, next.step) == (on.pattern, on.step);
        (next.count > last.count && !own && held >= next.at + next.steps / 2.0).then_some(next)
    }

    /// What tells the host it passed over `step`.
    fn passing(&self, step: Placed) -> Heard {
        Heard {
            pattern: step.pattern,
            step: step.step,
            made: self.made,
            passed: true,
            count: step.count,
            pitch: self.pitch,
            ..Heard::default()
        }
    }
}

/// The notes of one instrument, heard against one sequencer.
#[derive(Debug)]
pub(crate) struct Ear {
    /// The instrument's slot and the sequencer's.
    slots: Option<(usize, usize)>,
    /// No more notes: it hands out what it has, then stops.
    closing: bool,
    /// How many times it was told to listen, never 0 once it was.
    count: u16,
    notes: [Note; KEPT],
    len: usize,
}

impl Default for Ear {
    fn default() -> Self {
        Self {
            slots: None,
            closing: false,
            count: 0,
            notes: [Note::default(); KEPT],
            len: 0,
        }
    }
}

impl Ear {
    /// Follows its slots to where `to` moves them; when one is gone, it
    /// stops.
    pub(crate) fn follow(&mut self, to: impl Fn(usize) -> Option<usize>) {
        let Some((instrument, seq)) = self.slots else {
            return;
        };
        self.slots = to(instrument).zip(to(seq));
        if self.slots.is_none() {
            self.clear();
        }
    }

    /// Whether it hears `slot`'s notes.
    pub(crate) fn hears(&self, slot: usize) -> bool {
        !self.closing && self.slots.is_some_and(|(s, _)| s == slot)
    }

    /// Forgets everything and listens to nothing.
    pub(crate) fn clear(&mut self) {
        (self.slots, self.closing, self.len) = (None, false, 0);
    }

    /// A note event of the slot it hears at `frame`: a press or release, or
    /// one note repeat made on a line of its `grid`, in ticks. `false` when
    /// a note found no room.
    pub(crate) fn event(
        &mut self,
        transport: &Transport,
        frame: u64,
        kind: &EventKind,
        grid: Option<f64>,
    ) -> bool {
        let tick = transport.playing.then(|| {
            // Between the frame before and its own, so the tick's first
            // frame is this one however the tick is rounded.
            let inside = transport.tick_at(frame) - transport.ticks_per_frame() / 2.0;
            // Repeat's own notes are on its lines; a release may be anywhere.
            (grid.map(|g| (inside / g).round() * g))
                .filter(|line| (line - inside).abs() <= transport.ticks_per_frame())
                .unwrap_or(inside)
        });
        let now = Moment { frame, tick };
        let (id, start) = match *kind {
            EventKind::NoteOn {
                id,
                pitch,
                velocity,
            } => (id, Some((pitch, velocity))),
            EventKind::NoteOff { id, .. } | EventKind::NoteChoke { id } => (id, None),
            _ => return true,
        };
        let open = |n: &&mut Note| n.id == id && n.to.is_none();
        if let Some(note) = self.notes[..self.len].iter_mut().find(open) {
            note.to = Some(now);
        }
        let Some((pitch, velocity)) = start else {
            return true;
        };
        let Some(free) = self.notes.get_mut(self.len) else {
            return false;
        };
        *free = Note {
            id,
            pitch,
            velocity,
            made: grid.is_some(),
            from: now,
            to: None,
            on: None,
            over: None,
            free: false,
        };
        self.len += 1;
        true
    }

    /// Ends what still sounds at `frame` and takes no more.
    fn close(&mut self, transport: &Transport, frame: u64) {
        let tick = transport.playing.then(|| transport.tick_at(frame));
        for note in &mut self.notes[..self.len] {
            note.to.get_or_insert(Moment { frame, tick });
        }
        self.closing = true;
    }

    /// Keeps the notes `keep` says to, in order.
    fn retain(&mut self, mut keep: impl FnMut(&mut Note) -> bool) {
        let mut kept = 0;
        for i in 0..self.len {
            if keep(&mut self.notes[i]) {
                self.notes[kept] = self.notes[i];
                kept += 1;
            }
        }
        self.len = kept;
    }
}

impl Engine {
    /// Hears the live notes of the instrument in the first slot against the
    /// steps of the sequencer in the second, for [`Engine::heard`]; `None`
    /// ends what sounds, hands out the rest and stops.
    pub fn hear(&mut self, slots: Option<(usize, usize)>) {
        if slots.is_some() {
            self.ear.clear();
            self.ear.slots = slots;
            self.ear.count = self.ear.count.checked_add(1).unwrap_or(1);
        } else {
            self.ear.close(&self.transport, self.frame);
        }
    }

    /// Places the block's notes on their steps, once the sequencers have
    /// rendered it.
    pub(crate) fn place_heard(&mut self) {
        let Some((_, seq)) = self.ear.slots else {
            return;
        };
        let transport = self.transport;
        let counting = self.counting_in();
        // Players lean into the first note: up to an eighth before the
        // count-in's downbeat is the downbeat.
        let start = self.metronome.last_start();
        let eighth = (30.0 / transport.tempo * f64::from(self.sample_rate)) as u64;
        let latency = self.latency as u64;
        let module = self.slots.get(seq).and_then(Option::as_ref);
        let frame = self.frame;
        self.ear.retain(|note| {
            if !transport.playing && !counting && !note.free {
                if note.from.tick.is_none() && note.on.is_none() {
                    note.free = true;
                } else {
                    // A stop ends every note, whatever the fingers do.
                    note.to.get_or_insert(Moment { frame, tick: None });
                }
            }
            if note.free {
                return true;
            }
            if note.on.is_some() || (counting && note.from.tick.is_none()) {
                return true;
            }
            let tick = if note.made {
                note.from.tick
            } else {
                let frame = note.from.frame.saturating_sub(latency);
                match start {
                    Some(start) if frame < start => {
                        (start - frame <= eighth).then(|| transport.tick_at(start))
                    }
                    _ => (note.from.tick)
                        // What sounds before the song's start is on it.
                        .map(|t| (t - latency as f64 * transport.ticks_per_frame()).max(0.0)),
                }
            };
            note.on = tick
                .filter(|_| transport.playing)
                .and_then(|tick| module?.module.record_target(tick));
            note.over = note.on;
            note.on.is_some()
        });
    }

    /// Hands out the notes heard to their end since the last call, as many
    /// as fit. A press ahead of its step waits until the step has begun: a
    /// note written there sooner would sound twice. Before a note come the
    /// steps it passed over, each as soon as it was held through half of it.
    pub fn heard(&mut self, out: &mut HeardNotes) {
        *out = HeardNotes::default();
        let Some((slot, seq)) = self.ear.slots else {
            return;
        };
        out.slot = slot as u16;
        out.ear = self.ear.count;
        let transport = self.transport;
        let now = transport.position(self.frame);
        let closing = self.ear.closing;
        let late = self.latency as f64 * transport.ticks_per_frame();
        let module = self.slots.get(seq).and_then(Option::as_ref);
        self.ear.retain(|note| {
            if note.free {
                let Some(to) = note.to else {
                    return true;
                };
                let steps = |frames: u64| frames as f64 * transport.ticks_per_frame() * 4.0 / PPQ;
                let from = steps(note.from.frame);
                return !out.notes.push(Heard {
                    free: true,
                    made: note.made,
                    count: from as u32,
                    time: (from - f64::from(from as u32)) as f32,
                    pitch: note.pitch,
                    velocity: note.velocity,
                    length: steps(to.frame - note.from.frame) as f32,
                    ..Heard::default()
                });
            }
            let held = note.to.map_or(now, |to| to.tick.unwrap_or(now)) - late;
            while let Some(step) = note.next(held, |tick| module?.module.record_target(tick)) {
                if !out.notes.push(note.passing(step)) {
                    return true;
                }
                note.over = Some(step);
            }
            let (Some(on), Some(to)) = (note.on, note.to) else {
                // The transport stopped before its step was known.
                return !closing;
            };
            let ahead = transport.playing && now <= on.at && now >= on.at - on.steps;
            if ahead && !closing {
                return true;
            }
            let ticks = match (note.from.tick, to.tick) {
                (Some(from), Some(to)) if to > from => to - from,
                // Across a stop or a jump, or from the count-in.
                _ => (to.frame - note.from.frame) as f64 * transport.ticks_per_frame(),
            };
            !out.notes.push(Heard {
                pattern: on.pattern,
                step: on.step,
                count: on.count,
                made: note.made,
                passed: false,
                free: false,
                time: on.time as f32,
                pitch: note.pitch,
                velocity: note.velocity,
                length: (ticks / on.steps) as f32,
            })
        });
        if closing && self.ear.len == 0 {
            self.ear.clear();
        }
    }
}
