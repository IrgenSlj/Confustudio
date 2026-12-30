//! MIDI clock in: the song keeps time with gear (PLATFORM, "MIDI and
//! external gear").
//!
//! Each pulse comes with the frame it was heard on. A straight line through
//! the last four beats of them gives the gear's tempo and place, so a cable
//! that is early here and late there does not shake the song. The engine
//! then leans its own tempo toward the gear's place, so no note is skipped
//! or played twice; only past a beat apart does it jump.

use crate::status::Led;
use crate::{Engine, patch};
use confu_sdk::PPQ;

/// Ticks between two pulses.
const PULSE: f64 = PPQ / 24.0;
/// Pulses in a sixteenth, which a song position counts.
const SIXTEENTH: u64 = 6;
/// Pulses the line runs through: four beats.
const WINDOW: usize = 96;
/// Pulses a tempo can be read from, and those kept when it jumps.
const FEWEST: usize = 4;
/// Seconds a pulse may stray from the line before it counts as off it.
const STRAY: f64 = 0.003;
/// Pulses off the line, on one side, that make a new tempo.
const ASTRAY: i8 = 3;
/// Seconds without a pulse after which the gear begins again.
const GAP: f64 = 0.5;
/// How much faster or slower than the gear the song goes to meet it.
const LEAN: f64 = 0.1;

/// The gear's time: a pulse's frame, and frames a pulse.
#[derive(Clone, Copy, Debug)]
struct Line {
    /// The frame the newest pulse belongs on.
    at: f64,
    /// Frames from one pulse to the next.
    each: f64,
    /// How far the pulses lie from it, root mean square, in frames.
    spread: f64,
}

/// The gear the song follows, and what its clock said.
#[derive(Debug)]
pub(crate) struct ClockIn {
    /// The input port it is on.
    port: Option<u8>,
    /// The song's own tempo, for when nothing leads.
    song: f64,
    /// The newest pulses' frames, `pulses` counting them round.
    frames: [u64; WINDOW],
    pulses: usize,
    /// How many of them the line runs through.
    held: usize,
    /// Pulses off the line in a row, below zero for early ones.
    astray: i8,
    /// The place of the next pulse while it rolls, from the song's start.
    next: u64,
    /// The next pulse starts the song there.
    due: bool,
    /// The song runs with the gear's.
    rolling: bool,
    /// Starts and stops the gear made, wrapping.
    turns: u16,
}

impl ClockIn {
    /// Nothing followed, over a song at `tempo`.
    pub fn new(tempo: f64) -> Self {
        Self {
            port: None,
            song: tempo,
            frames: [0; WINDOW],
            pulses: 0,
            held: 0,
            astray: 0,
            next: 0,
            due: false,
            rolling: false,
            turns: 0,
        }
    }

    /// Whether the gear's tempo is known, so that it leads.
    pub fn leads(&self) -> bool {
        self.held >= FEWEST
    }

    /// Another song is there: the gear's tempo holds, its place does not.
    pub fn part(&mut self) {
        (self.due, self.rolling) = (false, false);
    }

    /// The frame `back` pulses before the newest.
    fn frame(&self, back: usize) -> u64 {
        self.frames[(self.pulses + WINDOW - 1 - back) % WINDOW]
    }

    /// The least-squares line through the pulses held.
    fn line(&self) -> Option<Line> {
        if !self.leads() {
            return None;
        }
        // Counted back from the newest, so the sums stay small and exact.
        let newest = self.frame(0);
        let n = self.held as f64;
        let y = |back| newest as f64 - self.frame(back) as f64;
        let middle = (n - 1.0) / 2.0;
        let mean = (0..self.held).map(y).sum::<f64>() / n;
        let (mut xy, mut yy) = (0.0, 0.0);
        for back in 0..self.held {
            let (dx, dy) = (back as f64 - middle, y(back) - mean);
            xy += dx * dy;
            yy += dy * dy;
        }
        let each = xy / (n * (n * n - 1.0) / 12.0);
        if each <= 0.0 {
            return None;
        }
        Some(Line {
            at: newest as f64 - (mean - each * middle),
            each,
            spread: confu_dsp::math::sqrt_f64(((yy - each * xy) / n).max(0.0)),
        })
    }

    /// Counts a pulse heard on `frame`, at `rate` frames a second.
    fn pulse(&mut self, frame: u64, rate: f64) {
        if self.held > 0 {
            let last = self.frame(0);
            if frame.saturating_sub(last) as f64 > GAP * rate {
                (self.held, self.astray) = (0, 0);
            } else if let Some(line) = self.line() {
                let off = frame as f64 - (line.at + line.each);
                let far = off.abs() > (2.0 * line.spread).max(STRAY * rate);
                let side = if off < 0.0 { -1 } else { 1 };
                self.astray = match (far, self.astray * side > 0) {
                    (false, _) => 0,
                    (true, true) => self.astray + side,
                    (true, false) => side,
                };
                if self.astray.abs() >= ASTRAY {
                    // With this one, those that were off and one before.
                    (self.held, self.astray) = (FEWEST - 1, 0);
                }
            }
        }
        self.frames[self.pulses % WINDOW] = frame;
        // Kept under twice the window, so it never wraps out of step.
        self.pulses = (self.pulses + 1) % WINDOW + WINDOW;
        self.held = (self.held + 1).min(WINDOW);
    }
}

impl Engine {
    /// Has the song follow the MIDI clock of input `port`: its tempo, and
    /// where its gear starts, stops and is sent to. `None`, the default,
    /// gives the song its own tempo back. The host passes the port's system
    /// messages to [`Engine::receive_midi`], each with the frame that was
    /// heard as it came.
    pub fn follow_clock(&mut self, port: Option<u8>) {
        if self.follow.port == port {
            return;
        }
        let (song, turns) = (self.follow.song, self.follow.turns);
        self.follow = ClockIn {
            port,
            turns,
            ..ClockIn::new(song)
        };
        self.retune(song);
    }

    /// The song's own tempo is `bpm`: heard while no gear leads.
    pub(crate) fn song_tempo(&mut self, bpm: f64) {
        self.follow.song = bpm.clamp(patch::TEMPO_RANGE.0, patch::TEMPO_RANGE.1);
        if !self.follow.leads() {
            self.retune(bpm);
        }
    }

    /// The tempo it plays at, and what gear has to do with it.
    pub fn led(&self) -> Led {
        Led {
            tempo: self.transport.tempo,
            turns: self.follow.turns,
            port: self.follow.port,
            on: self.follow.leads(),
        }
    }

    /// A system message from input `port`, heard on `frame`.
    pub(crate) fn lead(&mut self, port: u8, frame: u64, message: &[u8]) {
        if self.follow.port != Some(port) {
            return;
        }
        match *message {
            [0xF8, ..] => self.beat(frame),
            [0xFA, ..] => (self.follow.next, self.follow.due) = (0, true),
            [0xFB, ..] => self.follow.due = true,
            [0xFC, ..] => {
                self.follow.part();
                self.stop();
                self.follow.turns = self.follow.turns.wrapping_add(1);
            }
            [0xF2, low, high, ..] => {
                let sixteenth = u64::from(low & 0x7F) | u64::from(high & 0x7F) << 7;
                self.follow.next = sixteenth * SIXTEENTH;
                if self.follow.rolling {
                    self.follow.due = true;
                } else if !self.transport.playing {
                    self.seek(self.follow.next as f64 * PULSE);
                }
            }
            _ => {}
        }
    }

    /// One pulse of the gear.
    fn beat(&mut self, frame: u64) {
        let rate = self.transport.sample_rate;
        self.follow.pulse(frame, rate);
        if self.follow.due {
            self.follow.due = false;
            self.seek(self.follow.next as f64 * PULSE);
            if !self.follow.rolling {
                self.play();
                self.follow.rolling = true;
                self.follow.turns = self.follow.turns.wrapping_add(1);
            }
        }
        // The player's own Stop ends it until the gear starts again.
        self.follow.rolling &= self.transport.playing;
        if self.follow.rolling {
            self.follow.next += 1;
        }
        let Some(line) = self.follow.line() else {
            return;
        };
        let mut tempo = 60.0 * rate / (24.0 * line.each);
        if self.follow.rolling {
            // What is rendered now is heard the program's latency later.
            let heard = self.frame as f64 + self.latency as f64;
            let newest = (self.follow.next - 1) as f64;
            let place = (newest + (heard - line.at) / line.each) * PULSE;
            let behind = place - self.position();
            if behind.abs() > PPQ {
                self.seek(place.max(0.0));
            } else {
                // In beats. Hard while far, so a late start is made good in
                // a beat; soft when near, so a trembling cable is not heard.
                let behind = behind / PPQ;
                let lean = behind * (0.5 + 10.0 * behind.abs());
                tempo *= 1.0 + lean.clamp(-LEAN, LEAN);
            }
        }
        self.retune(tempo);
    }
}
