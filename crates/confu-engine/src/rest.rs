//! What lets a slot sleep (B11): the silence it hears, and what its
//! modulation gives now. A module at rest under a curve that stands still may
//! sleep.

use confu_sdk::{CONTROL_GRID, Transport};

use crate::modulation::{Live, Now};
use crate::{Activity, Slot};

const GRID: usize = CONTROL_GRID as usize;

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
    /// Sums each input port's sources, each through its delay, into its
    /// buffer, and says whether all of it is silence: the slot is the one at
    /// `index`, moved out of `slots`. A source that has not run yet this
    /// block (a cycle) still holds the previous block. Silence adds nothing,
    /// so it is not added: a port that hears only silence keeps its zeros.
    pub(crate) fn gather(&mut self, index: usize, slots: &[Option<Slot>], n: usize) -> bool {
        let mut quiet = true;
        for (port, (sources, input)) in self.sources.iter_mut().zip(&mut self.inputs).enumerate() {
            let mut summing = false;
            for c in sources {
                let (buf, silent) = if c.slot == index {
                    (&self.outputs[c.port], self.silent)
                } else if let Some(s) = slots[c.slot].as_ref() {
                    (&s.outputs[c.port], s.silent)
                } else {
                    continue;
                };
                let silent = silent >> c.port & 1 == 1;
                if silent && c.delay.holds_silence() {
                    continue;
                }
                quiet = false;
                let sum = &mut input[..n];
                if !core::mem::replace(&mut summing, true) {
                    sum.fill(0.0);
                }
                c.delay.add(&buf[..n], silent, sum);
            }
            let bit = 1 << port;
            if summing {
                self.still &= !bit;
            } else if self.still & bit == 0 {
                self.still |= bit;
                input.fill(0.0);
            }
        }
        quiet
    }

    /// Adds what the host's input brings to `ports`, once their cables are
    /// gathered. Whether it is silence.
    pub(crate) fn hear(&mut self, ports: [usize; 2], sides: [&[f32]; 2]) -> bool {
        let mut quiet = true;
        let both = 1 + usize::from(ports[0] != ports[1]);
        for (port, side) in ports.into_iter().zip(sides).take(both) {
            if side.iter().all(|x| *x == 0.0) {
                continue;
            }
            quiet = false;
            self.still &= !(1 << port);
            for (sum, x) in self.inputs[port].iter_mut().zip(side) {
                *sum += x;
            }
        }
        quiet
    }

    /// Skips the module for a block of `n` frames it would have written
    /// silence in, and leaves the slot as running it would have. The params
    /// in force are those it last heard ([`Slot::hears_its_params`]).
    pub(crate) fn sleep(&mut self, transport: &Transport, n: usize) {
        self.module.skip(transport, n);
        self.fresh = false;
        if !core::mem::replace(&mut self.zeroed, true) {
            self.outputs.iter_mut().for_each(|o| o.fill(0.0));
        }
        self.guard.played(&self.params, n);
        self.silent = u128::MAX;
        self.activity = Activity::Asleep;
    }

    /// Whether the module last heard the params in force in the `n` frames
    /// from `transport`'s: its own, and all that its curves and modulators
    /// give on the way. If so, the modulation has moved on by the block;
    /// if not, `effective` is for the block to fill in again.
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
            if !begins || !(first..n).step_by(GRID).all(at) {
                return false;
            }
            self.effective[k] = heard;
        }
        let mut both = self.effective.iter().zip(&self.heard);
        if !both.all(|(now, heard)| now.to_bits() == heard.to_bits()) {
            return false;
        }
        // It holds what the block's last evaluation gave.
        let last = (first < n).then(|| first + (n - 1 - first) / GRID * GRID);
        if let Some(start) = last.or(self.stale_modulation.then_some(0)) {
            let tick = transport.position(transport.frame + start as u64);
            for live in &mut self.modulation {
                live.now = live.sampled(slots, tick, start);
                live.shown = self.heard[live.spec.param];
            }
            self.stale_modulation = false;
        }
        true
    }
}
