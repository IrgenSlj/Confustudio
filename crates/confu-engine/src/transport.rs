//! The engine's transport: play, stop, seek, tempo and the click, all on
//! the one anchored clock ([`confu_sdk::Transport`]).

use crate::metronome::Click;
use crate::{Engine, patch};
use confu_sdk::{Event, EventKind, Meter};

impl Engine {
    /// Starts playback from the current position (and cancels a count-in).
    pub fn play(&mut self) {
        self.metronome.cancel();
        if !self.transport.playing {
            let tick = self.position();
            self.transport.playing = true;
            self.anchor(tick);
            if let Some(watch) = &mut self.watch {
                watch.restart();
            }
        }
    }

    /// Stops playback, keeping the position, and releases every note. Also
    /// cancels a count-in.
    pub fn stop(&mut self) {
        self.metronome.cancel();
        if self.transport.playing {
            let tick = self.position();
            self.transport.playing = false;
            self.anchor(tick);
            for s in self.slots.iter_mut().flatten() {
                s.host_events.push(Event::new(0, EventKind::AllNotesOff));
            }
        }
    }

    /// Clicks every beat while playing (runtime only, never in a song).
    pub fn set_click(&mut self, on: bool) {
        self.metronome.enabled = on;
    }

    /// Sets how it clicks.
    pub fn set_click_as(&mut self, click: Click) {
        self.metronome.set(click);
    }

    /// Sounds the plain tone to tune by, an A at 440 Hz, beside the program
    /// as the click is (runtime only, never in a song).
    pub fn set_tone(&mut self, on: bool) {
        self.metronome.tone = on;
    }

    /// How it clicks.
    pub fn click_as(&self) -> Click {
        self.metronome.click()
    }

    /// `true` when the beat click is on.
    pub fn click(&self) -> bool {
        self.metronome.enabled
    }

    /// Clicks `beats` beats at the current tempo, then starts playback on
    /// the exact frame the next beat would fall. Ignored while playing; a
    /// `Play` or `Stop` cancels it.
    pub fn count_in(&mut self, beats: u64) {
        if !self.transport.playing {
            self.metronome.count_in(
                self.frame,
                beats,
                self.transport.tempo,
                self.meter.bar_at(self.transport.anchor_tick).signature,
            );
        }
    }

    /// `true` while a count-in runs.
    pub fn counting_in(&self) -> bool {
        self.metronome.counting()
    }

    /// The click and the plain tone rendered with the most recent [`Engine::process`] call,
    /// aligned with its output when the call was at most `max_block`
    /// frames. Hosts add it to the monitored output only.
    pub fn click_buffer(&self) -> &[f32] {
        self.metronome.buffer()
    }

    /// Moves the playhead to `tick` (960 per quarter note).
    pub fn seek(&mut self, tick: f64) {
        self.anchor(tick.max(0.0));
    }

    /// Sets the song's tempo, clamped to [`patch::TEMPO_RANGE`]; gear whose
    /// clock leads keeps its own until it no longer does
    /// ([`Engine::follow_clock`]).
    pub fn set_tempo(&mut self, bpm: f64) {
        self.song_tempo(bpm);
    }

    /// Plays at `bpm`, clamped to [`patch::TEMPO_RANGE`], from here on. The
    /// musical position is continuous across the change.
    ///
    /// While playing, the new segment starts at the last frame already
    /// rendered, whose tick both segments share. A tick at or before it
    /// maps to a frame before the next block and a later one to a frame
    /// inside it or after, so a change never replays or skips a step. A
    /// segment that has rendered nothing yet just takes the new tempo.
    pub(crate) fn retune(&mut self, bpm: f64) {
        let bpm = bpm.clamp(patch::TEMPO_RANGE.0, patch::TEMPO_RANGE.1);
        let t = &mut self.transport;
        if !t.playing {
            // Stopped, the anchor tick is the position.
            t.anchor_frame = self.frame;
        } else if !self.pending_restart {
            // Taking the restart renders at least one frame of the segment.
            debug_assert!(t.anchor_frame < self.frame);
            let last = self.frame - 1;
            t.anchor_tick = t.tick_at(last);
            t.anchor_frame = last;
        }
        t.tempo = bpm;
    }

    /// Sets the signatures the song plays through. The bar lines move; the
    /// playhead and the notes stay.
    pub fn set_meter(&mut self, meter: Meter) {
        self.meter = meter;
        for slot in self.slots.iter_mut().flatten() {
            slot.module.follow_meter(&self.meter);
        }
    }

    fn anchor(&mut self, tick: f64) {
        self.transport.anchor_frame = self.frame;
        self.transport.anchor_tick = tick;
        self.pending_restart = true;
    }

    /// `true` while playing.
    pub fn playing(&self) -> bool {
        self.transport.playing
    }

    /// Tempo in BPM.
    pub fn tempo(&self) -> f64 {
        self.transport.tempo
    }

    /// Where the sequencers are, in ticks. Holds still while stopped.
    pub fn position(&self) -> f64 {
        if self.transport.playing {
            self.transport.tick_at(self.frame)
        } else {
            self.transport.anchor_tick
        }
    }

    /// The playhead as heard: the position the program latency ago, never
    /// before where playback started. Holds still while stopped (B5).
    pub fn playhead(&self) -> f64 {
        if self.transport.playing {
            let heard = self.frame.saturating_sub(self.latency as u64);
            self.transport
                .tick_at(heard)
                .max(self.transport.anchor_tick)
        } else {
            self.transport.anchor_tick
        }
    }

    /// How many frames the program output lags the sequencers: the
    /// latency of the slowest path to it.
    pub fn latency(&self) -> usize {
        self.latency
    }

    /// Whether a feedback cycle runs through a latent module, so no delay
    /// lines its audio up: the compiler should warn.
    pub fn latency_ambiguous(&self) -> bool {
        self.latency_ambiguous
    }

    /// Frames rendered since the engine was created.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Offset of the first bar line among the most recently rendered frames.
    /// Uses the same anchored tick-to-frame conversion as scheduled controls.
    pub fn last_bar_offset(&self, frames: usize) -> Option<usize> {
        self.last_bar(frames).map(|(offset, _)| offset)
    }

    /// The same, and the ticks the bar that begins there lasts.
    pub fn last_bar(&self, frames: usize) -> Option<(usize, f64)> {
        if !self.playing() || frames == 0 {
            return None;
        }
        let transport = self.transport;
        let start = self.frame.saturating_sub(frames as u64);
        let bar = self.meter.bar_at(transport.tick_at(start));
        for bar in [bar, self.meter.bar_at(bar.end())] {
            let tick = bar.start;
            // Before the anchor, frame_of clamps to it. A seek into the
            // middle of a bar must not produce a cue at the seek position.
            if tick < transport.anchor_tick {
                continue;
            }
            let frame = transport.frame_of(tick);
            if (start..self.frame).contains(&frame) {
                return Some(((frame - start) as usize, bar.signature.bar_ticks()));
            }
        }
        None
    }
}
