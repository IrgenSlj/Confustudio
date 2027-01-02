//! What the engine reports between blocks: outputs, meters, voices,
//! playheads, telemetry and counters. Every read-out is a plain read that
//! never allocates.

use crate::{Activity, Engine, Step, counters, status};
use confu_sdk::EventKind;

impl Engine {
    /// MIDI starts lost since the engine was created: more than
    /// [`MIDI_HELD`] held at once, or a full live store.
    pub fn midi_lost(&self) -> u64 {
        self.receive.lost()
    }

    /// The output port buffer of a slot. The most recent render's frames
    /// start at index zero. Callers must only read that many frames.
    pub fn output_buffer(&self, slot: usize, port: usize) -> Option<&[f32]> {
        self.slot(slot)?.outputs.get(port).map(Vec::as_slice)
    }

    /// Whether the slot emitted a note-on during the most recent block.
    /// This reflects the sequencer's actual output after timing, chance,
    /// conditions, and mute have been applied.
    pub fn emitted_note_on(&self, slot: usize) -> bool {
        self.slot(slot).is_some_and(|s| {
            s.events_out
                .as_slice()
                .iter()
                .any(|event| matches!(event.kind, EventKind::NoteOn { .. }))
        })
    }

    /// Fundamental frequency of the monitored module.
    pub fn display_pitch(&self, slot: usize) -> f32 {
        self.slot(slot).map_or(0.0, |s| s.module.display_pitch())
    }

    /// Display gain multiplier of the monitored module.
    pub fn display_gain(&self, slot: usize) -> f32 {
        self.slot(slot).map_or(1.0, |s| s.module.display_gain())
    }

    /// What turns the sound down as of the last block, in slot order. Those
    /// past `out`'s room go unreported.
    pub fn gains(&self, out: &mut status::Gains) {
        out.clear();
        for (slot, s) in self.slots.iter().enumerate() {
            let Some(s) = s else { continue };
            let gain = s.module.display_gain();
            if gain < 1.0 {
                out.push(status::Gain {
                    slot: slot as u16,
                    cuts: s.module.display_cuts().map(status::cut),
                    gain,
                });
            }
        }
    }

    /// A module channel's last-block level (see [`Module::channel_meter`]).
    pub fn channel_meter(&self, slot: usize, channel: usize) -> Option<[f32; 3]> {
        self.slot(slot)
            .and_then(|s| s.module.channel_meter(channel))
    }

    /// The overload step in force.
    pub fn step(&self) -> Step {
        self.step
    }

    /// What `slot` did in the last block; `None` for an empty slot.
    pub fn activity(&self, slot: usize) -> Option<Activity> {
        self.slot(slot).map(|s| s.activity)
    }

    /// Voices sounding and voices available in `slot`'s instrument;
    /// `(0, 0)` without one.
    pub fn voices(&self, slot: usize) -> (usize, usize) {
        self.slots
            .get(slot)
            .and_then(Option::as_ref)
            .map_or((0, 0), |s| s.module.voices())
    }

    /// Where each sequencer is in the last frame heard, the program latency
    /// behind the last one rendered (as [`Engine::playhead`]), or at the
    /// parked position while stopped, in slot order (see
    /// [`Module::loop_at`]). Those past `out`'s room go unreported.
    pub fn playheads(&self, out: &mut status::Playheads) {
        out.clear();
        let t = &self.transport;
        let heard = self.frame.saturating_sub(self.latency as u64);
        let tick = if t.playing && heard > t.anchor_frame {
            t.tick_at(heard - 1)
        } else {
            t.anchor_tick
        };
        for (slot, s) in self.slots.iter().enumerate() {
            let Some(s) = s else { continue };
            let Some((pattern, at)) = s.module.loop_at(tick) else {
                continue;
            };
            let Ok(slot) = u16::try_from(slot) else { break };
            let head = status::Playhead {
                slot,
                pattern,
                // The whole steps of a fraction never past the pattern.
                step: at as u8,
                hits: s.module.hits(),
            };
            if !out.push(head) {
                break;
            }
        }
    }

    /// The module's display readout (see [`Module::telemetry`]).
    pub fn telemetry(&self, slot: usize, out: &mut [f32]) -> usize {
        self.slot(slot).map_or(0, |s| s.module.telemetry(out))
    }

    /// The values the slot's modulated params last took, as `[param, value]`
    /// pairs (params not yet evaluated are skipped). Returns the pair count.
    pub fn modulated(&self, slot: usize, out: &mut [[f32; 2]]) -> usize {
        let Some(s) = self.slot(slot) else { return 0 };
        let mut n = 0;
        for live in s.modulation.iter().filter(|l| !l.shown.is_nan()) {
            let Some(o) = out.get_mut(n) else { break };
            *o = [live.spec.param as f32, live.shown];
            n += 1;
        }
        n
    }

    /// By how much of its range the player's hands move a slot's param
    /// ([`Engine::push_param`]).
    pub fn pushed(&self, slot: usize, param: usize) -> f32 {
        self.slot(slot).map_or(0.0, |s| s.pushes.of(param))
    }

    /// The engine's counts since it was made (G3). Does not allocate.
    pub fn counters(&self) -> counters::Counters {
        counters::Counters {
            frames: self.frame,
            late_events: self.late_events(),
            dropped_events: self.dropped_events,
            dropped_midi: self.dropped_midi(),
            lost_midi: self.midi_lost(),
            trips: self.trips,
        }
    }

    /// Live events that played after their frame since the engine was
    /// created (G3): the host stamped a frame already rendered.
    pub fn late_events(&self) -> u64 {
        self.live.late()
    }

    /// Events lost to full per-block queues since the engine was created.
    /// Releases displace starts and locks when a queue is full (see
    /// [`EventQueue::push`]), so a loss here costs notes, never hangs one.
    pub fn dropped_events(&self) -> u64 {
        self.dropped_events
    }

    /// MIDI messages that missed their frame to a full queue since the
    /// engine was created: lost starts, and releases sent late.
    pub fn dropped_midi(&self) -> u64 {
        self.midi.dropped()
    }

    /// Times the guard has silenced a slot since the engine was created
    /// (wrapping). Poll it cheaply; when it moves, ask each slot with
    /// [`Engine::take_trip`].
    pub fn trips(&self) -> u32 {
        self.trips
    }

    /// The params a fault on `slot` restores: those that last played
    /// [`guard::CLEAN_MS`] clean, or its defaults (see [`guard`]). A tripped
    /// insert takes them when the host switches it on; other slots already
    /// have.
    pub fn clean_params(&self, slot: usize) -> &[f32] {
        self.slot(slot).map_or(&[], |s| s.guard.clean())
    }

    /// Slot positions in the current patch, occupied or not.
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }
}
