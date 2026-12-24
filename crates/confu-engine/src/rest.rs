//! What a slot's modulation gives now, and whether it moves anything: a
//! module at rest under a curve that stands still may sleep (B11).

use confu_sdk::{CONTROL_GRID, Transport};

use crate::Slot;
use crate::modulation::{Live, Now};

impl Live {
    /// What modulates the param at `tick`, `start` frames into the block: a
    /// sequencer that places a lane and a modulator ran before.
    pub(crate) fn sampled(&self, slots: &[Option<Slot>], tick: f64, start: usize) -> Now {
        let slot = |slot: usize| slots.get(slot).and_then(Option::as_ref);
        self.at(
            |seq| slot(seq)?.module.loop_at(tick),
            |seq| slot(seq)?.module.section_at(tick),
            |s| slot(s.slot).map_or(0.0, |from| from.outputs[s.port][start]),
        )
    }
}

impl Slot {
    /// Whether the module last heard the params in force in the `n` frames
    /// from `transport`'s: its own, and all that its curves and modulators
    /// give on the way. Leaves `effective` for the block to fill in again.
    pub(crate) fn hears_its_params(
        &mut self,
        slots: &[Option<Slot>],
        transport: &Transport,
        n: usize,
    ) -> bool {
        let descriptor = self.module.descriptor();
        for (k, value) in self.effective.iter_mut().enumerate() {
            *value = match self.locks[k] {
                Some(v) if self.beneath[k].is_none() => descriptor.params[k].clamp(v),
                _ => self.params[k],
            };
        }
        let first = (transport.frame.next_multiple_of(CONTROL_GRID) - transport.frame) as usize;
        for live in &self.modulation {
            let k = live.spec.param;
            let (base, heard) = (self.effective[k], self.heard[k]);
            let waits = self.hands[k] || self.locks[k].is_some() || self.beneath[k].is_some();
            let stands = |value: f32| value.to_bits() == heard.to_bits();
            let at = |start: usize| {
                let tick = transport.position(transport.frame + start as u64);
                let now = live.sampled(slots, tick, start);
                stands(live.moved(now, descriptor, base, waits, 0.0))
            };
            // Off the grid it holds what the last evaluation gave.
            let begins = match self.stale_modulation {
                true => at(0),
                false => first == 0 || stands(live.apply(descriptor, base, waits, 0.0)),
            };
            if !begins || !(first..n).step_by(CONTROL_GRID as usize).all(at) {
                return false;
            }
            self.effective[k] = heard;
        }
        let mut both = self.effective.iter().zip(&self.heard);
        both.all(|(now, heard)| now.to_bits() == heard.to_bits())
    }
}
