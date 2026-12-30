//! MIDI clock out: 24 pulses a quarter note, start, continue, stop and song
//! position, on the frames of the engine's clock (PLATFORM, "MIDI and
//! external gear").
//!
//! A port that joins a song under way is told the next sixteenth at once and
//! continues on it, since a song position counts sixteenths. The clock runs
//! while the song does.

use confu_sdk::{PPQ, Transport};

/// Ticks between two pulses.
const PULSE: f64 = PPQ / 24.0;
/// Pulses in a sixteenth, which a song position counts.
const SIXTEENTH: u64 = 6;

const POSITION: u8 = 0xF2;
const PULSED: u8 = 0xF8;
const START: u8 = 0xFA;
const CONTINUE: u8 = 0xFB;
const STOP: u8 = 0xFC;

/// Which ports hear the clock, and how far it is.
#[derive(Debug, Default)]
pub(crate) struct ClockOut {
    /// A bit per port that is to hear it.
    ports: u16,
    /// Those that were started.
    running: u16,
    /// Those that were told where to come in.
    joining: u16,
    /// The pulse those come in on.
    entry: u64,
    /// The next pulse, counted from the song's start.
    next: u64,
    /// The pulses follow the song: `next` holds.
    going: bool,
}

impl ClockOut {
    /// Sets whether `port` hears it, from the next block on.
    pub fn set(&mut self, port: u8, on: bool) {
        let bit = 1_u16.checked_shl(u32::from(port)).unwrap_or(0);
        self.ports = if on {
            self.ports | bit
        } else {
            self.ports & !bit
        };
    }

    /// The messages of the `n` frames from `transport`'s: `send` takes a
    /// frame, the ports by their bits, and the bytes.
    pub fn render(
        &mut self,
        transport: &Transport,
        n: usize,
        mut send: impl FnMut(u64, u16, [u8; 3]),
    ) {
        if self.ports | self.running == 0 {
            self.going = false;
            return;
        }
        let frame = transport.frame;
        let stays = transport.playing && !transport.restarted;
        let ending = if stays {
            self.running & !self.ports
        } else {
            self.running
        };
        if ending != 0 {
            send(frame, ending, [STOP, 0, 0]);
            self.running &= !ending;
        }
        self.joining &= if stays { self.ports } else { 0 };
        self.going &= stays;
        if !transport.playing {
            return;
        }
        if !self.going {
            self.next = first(transport.tick_at(frame) / PULSE);
            self.going = true;
        }
        let new = self.ports & !(self.running | self.joining);
        if new != 0 {
            // Ports that join within one sixteenth come in together.
            let place = self.next.div_ceil(SIXTEENTH);
            self.entry = place * SIXTEENTH;
            self.joining |= new;
            if place > 0 {
                let [low, high] = [place & 0x7F, place >> 7 & 0x7F].map(|b| b as u8);
                send(frame, new, [POSITION, low, high]);
            }
        }
        let end = frame + n as u64;
        loop {
            let at = transport.frame_of(self.next as f64 * PULSE).max(frame);
            if at >= end {
                break;
            }
            if self.joining != 0 && self.next >= self.entry {
                let how = if self.next == 0 { START } else { CONTINUE };
                send(at, self.joining, [how, 0, 0]);
                self.running |= self.joining;
                self.joining = 0;
            }
            send(at, self.ports, [PULSED, 0, 0]);
            self.next += 1;
        }
    }
}

/// The first pulse at or after `pulses`; one that a rounding puts a hair
/// before a pulse is on it.
fn first(pulses: f64) -> u64 {
    (pulses - 1.0e-6).ceil().max(0.0) as u64
}
