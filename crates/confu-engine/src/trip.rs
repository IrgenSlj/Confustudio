//! Which slot the guard silenced and what its params go back to, for the
//! interface: it switches the pedal off in the song, lights it, and gives
//! it its clean settings when it is switched on again.
//!
//! One trip at a time stands at the end of the status ([`crate::status`])
//! for [`KEPT`] reports, as a page may skip some; the next waits.

use crate::Engine;
use crate::status::Few;

/// Params one trip carries at most. The mixer has more, and its are
/// not told: the engine has put them back itself.
pub const PARAMS: usize = 88;

/// The reports a trip stands in before the next may take its place.
const KEPT: u8 = 8;

/// Its bytes in the status: number, slot, count and zero, then the params.
pub(crate) const LEN: usize = 8 + PARAMS * 4;

/// One slot the guard silenced.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Trip {
    /// Another for every trip, from 1 again after 65535; 0 is none yet.
    pub number: u16,
    /// The slot.
    pub slot: u16,
    params: Few<f32, PARAMS>,
}

impl Trip {
    /// The trip `number` of `slot`, whose clean params are `clean`.
    #[must_use]
    pub fn new(number: u16, slot: u16, clean: &[f32]) -> Self {
        let mut params = Few::default();
        if clean.len() <= PARAMS {
            for &value in clean {
                params.push(value);
            }
        }
        Self {
            number,
            slot,
            params,
        }
    }

    /// The params that last played clean, in the module's order; none when
    /// it has more than [`PARAMS`].
    #[must_use]
    pub fn clean(&self) -> &[f32] {
        self.params.as_slice()
    }

    /// Writes it as bytes through `put`, which takes a place and what goes
    /// there.
    pub(crate) fn encode(&self, mut put: impl FnMut(usize, &[u8])) {
        put(0, &self.number.to_le_bytes());
        put(2, &self.slot.to_le_bytes());
        put(4, &(self.clean().len() as u16).to_le_bytes());
        for (i, value) in self.clean().iter().enumerate() {
            put(8 + i * 4, &value.to_le_bytes());
        }
    }

    /// Reads it from its [`LEN`] bytes.
    pub(crate) fn decode(b: &[u8]) -> Self {
        let short = |at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
        let mut params = Few::default();
        for value in b[8..].chunks_exact(4).take(usize::from(short(4))) {
            params.push(f32::from_le_bytes([value[0], value[1], value[2], value[3]]));
        }
        Self {
            number: short(0),
            slot: short(2),
            params,
        }
    }
}

/// The trip on report, and how often it was.
#[derive(Debug, Default)]
pub(crate) struct Report {
    trip: Trip,
    /// Reports it has still to stand in.
    left: u8,
    /// The engine's count of trips once every slot was asked.
    seen: u32,
}

impl Engine {
    /// The trip to report now: call it once a status. Does not allocate.
    pub fn trip(&mut self) -> Trip {
        self.report.left = self.report.left.saturating_sub(1);
        if self.report.left == 0 && self.report.seen != self.trips {
            match (0..self.slots.len()).find(|&slot| self.take_trip(slot)) {
                Some(slot) => {
                    let number = self.report.trip.number.checked_add(1).unwrap_or(1);
                    let trip = Trip::new(number, slot as u16, self.clean_params(slot));
                    self.report.trip = trip;
                    self.report.left = KEPT;
                }
                None => self.report.seen = self.trips,
            }
        }
        self.report.trip
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(trip: &Trip) -> [u8; LEN] {
        let mut b = [0; LEN];
        trip.encode(|at, bytes| b[at..at + bytes.len()].copy_from_slice(bytes));
        b
    }

    #[test]
    fn a_trip_keeps_to_its_room() {
        let full: Vec<f32> = (0..PARAMS).map(|i| i as f32).collect();
        let trip = Trip::new(3, 0x0102, &full);
        assert_eq!(trip.clean(), full);
        // A count past the room reads as many as fit.
        let mut bytes = read(&trip);
        bytes[4] = 0xff;
        assert_eq!(Trip::decode(&bytes), trip);
        let over = Trip::new(3, 0x0102, &[0.5; PARAMS + 1]);
        assert_eq!(over, Trip::new(3, 0x0102, &[]), "too many are not told");
        assert_eq!(Trip::decode(&read(&over)), over);
    }

    /// Every module but the mixer can tell its params.
    #[test]
    fn all_but_the_mixer_fit_a_trip() {
        let over: Vec<&str> = (confu_modules::REGISTRY.iter())
            .filter(|d| d.params.len() > PARAMS)
            .map(|d| d.id)
            .collect();
        assert_eq!(over, ["confu.mixer"]);
    }
}
