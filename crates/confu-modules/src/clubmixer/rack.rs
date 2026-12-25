//! The beat effects: pedals held inside the mixer. The slot's signal is sent
//! to the chosen one and what comes back is added, so the dry sound never
//! passes through here, and an effect that is off rings out.

use confu_dsp::{isolator::Isolator, smooth::LinearRamp};
use confu_sdk::{EventQueue, PrepareContext, Quality, Transport};

use super::{
    CHANNELS, FADE_MS,
    eq::{HIGH_HZ, LOW_HZ, blend, set},
    motion::{Kind, Motion},
    pedal::{Clock, Pedal, at},
};

/// The settings, counted from the rack's first.
const EFFECT: usize = 0;
const SLOT: usize = 1;
const ON: usize = 2;
const LEVEL: usize = 3;
const BEATS: usize = 4;
const BANDS: usize = 5;
const TEMPO: usize = 8;

/// The slot of the master, after the channels'.
pub(super) const PROGRAM: usize = CHANNELS;
pub(super) const SLOTS: usize = CHANNELS + 1;

pub(super) struct Rack {
    pedals: Vec<Pedal>,
    /// The tempo each slot last said, for when it stops.
    pub(super) held: [f64; SLOTS],
    /// How much of each channel, then of the master, goes in.
    sends: [LinearRamp; SLOTS],
    bands: [LinearRamp; 3],
    split: [Isolator; 2],
    /// How much of the send goes through the bands: with all three open none
    /// does, so what comes back keeps step with the dry sound.
    banded: LinearRamp,
    /// What comes back: LEVEL, and the crossfader of the slot's channel.
    back: LinearRamp,
    chosen: usize,
    slot: usize,
    beats: f32,
    /// The tempo tapped, or 0 for the slot's own.
    tapped: f32,
    tempo: f64,
    /// Something goes in this block.
    fed: bool,
    /// Left and right of the send, a pedal's share of it, its sound, and all
    /// of theirs.
    buses: [Vec<f32>; 8],
    /// What a pedal would play on: none here does.
    events: EventQueue,
}

impl Default for Rack {
    fn default() -> Self {
        Self {
            pedals: Vec::new(),
            held: [120.0; SLOTS],
            sends: [LinearRamp::new(0.0); SLOTS],
            bands: [LinearRamp::new(1.0); 3],
            split: Default::default(),
            banded: LinearRamp::new(0.0),
            back: LinearRamp::new(0.0),
            chosen: 0,
            slot: 0,
            beats: 0.0,
            tapped: 0.0,
            tempo: 120.0,
            fed: false,
            buses: Default::default(),
            events: EventQueue::with_capacity(0),
        }
    }
}

impl Rack {
    pub(super) fn prepare(&mut self, ctx: &PrepareContext) {
        let ids = ["confu.delay", "confu.echo", "confu.reverb"];
        self.pedals = (ids.iter())
            .filter_map(|id| Some(Pedal::new(crate::create(id)?, ctx)))
            .collect();
        let moving = [Kind::Trans, Kind::Flanger, Kind::Phaser];
        (self.pedals).extend(moving.map(|kind| Pedal::new(Box::new(Motion::new(kind)), ctx)));
        let ramps = self.sends.iter_mut().chain(&mut self.bands);
        for ramp in ramps.chain([&mut self.back, &mut self.banded]) {
            ramp.set_time(FADE_MS, ctx.sample_rate);
        }
        for split in &mut self.split {
            split.set(LOW_HZ, HIGH_HZ, ctx.sample_rate);
        }
        for bus in &mut self.buses {
            bus.resize(ctx.max_block, 0.0);
        }
    }

    pub(super) fn set_quality(&mut self, quality: Quality) {
        for pedal in &mut self.pedals {
            pedal.module.set_quality(quality);
        }
    }

    /// Takes the rack's settings for a block. `slots` has, for each slot, how
    /// far its fader is up and what the crossfader leaves of it, or none for a
    /// channel without a source.
    pub(super) fn set(
        &mut self,
        params: &[f32],
        slots: [Option<[f32; 2]>; SLOTS],
        frames: usize,
        immediate: bool,
    ) {
        self.chosen = params[EFFECT] as usize;
        self.slot = params[SLOT] as usize;
        self.beats = params[BEATS];
        self.tapped = params[TEMPO];
        let on = params[ON] >= 0.5;
        for (i, (send, slot)) in self.sends.iter_mut().zip(slots).enumerate() {
            let open = slot.filter(|_| on && i == self.slot).map_or(0.0, |s| s[0]);
            set(send, open, immediate || slot.is_none());
        }
        let was = core::mem::replace(
            &mut self.fed,
            self.sends
                .iter()
                .any(|s| s.value() > 0.0 || s.target() > 0.0),
        );
        if immediate || (self.fed && !was) {
            self.split.iter_mut().for_each(Isolator::reset);
        }
        if self.fed {
            for side in &mut self.buses[..2] {
                side[..frames].fill(0.0);
            }
        }
        // What nobody hears moves at once.
        let still = immediate || !self.sounds();
        for (band, &open) in self.bands.iter_mut().zip(&params[BANDS..]) {
            set(band, open, immediate || !was);
        }
        let banded = f32::from(params[BANDS..TEMPO] != [1.0; 3]);
        set(&mut self.banded, banded, immediate || !was);
        for (i, pedal) in self.pedals.iter_mut().enumerate() {
            let feed = f32::from(i == self.chosen);
            set(&mut pedal.feed, feed, immediate || !was);
        }
        let past = slots[self.slot].map_or(1.0, |s| s[1]);
        set(&mut self.back, params[LEVEL] * past, still);
    }

    /// Starts over, silent.
    pub(super) fn reset(&mut self) {
        for pedal in &mut self.pedals {
            pedal.reset(self.beats, self.tempo);
        }
    }

    /// Whether anything goes in or still rings.
    pub(super) fn works(&self) -> bool {
        self.fed || self.sounds()
    }

    fn sounds(&self) -> bool {
        self.pedals.iter().any(|pedal| pedal.awake)
    }

    /// Runs the clocks of the pedals at rest on.
    pub(super) fn skip(&mut self, song: &Transport, frames: usize) {
        for pedal in self.pedals.iter_mut().filter(|pedal| pedal.used) {
            pedal.module.skip(song, frames);
        }
    }

    /// Whether `slot` sends something this block.
    pub(super) fn hears(&self, slot: usize) -> bool {
        self.sends[slot].value() > 0.0 || self.sends[slot].target() > 0.0
    }

    /// Whether the rack stands after the microphone, on the master.
    pub(super) fn last(&self) -> bool {
        self.slot == PROGRAM || self.hears(PROGRAM)
    }

    /// The frame `i` of `slot`, on its way in.
    #[inline]
    pub(super) fn hear(&mut self, slot: usize, i: usize, sound: [f32; 2]) {
        let open = self.sends[slot].tick();
        for (side, x) in self.buses.iter_mut().zip(sound) {
            side[i] += x * open;
        }
    }

    /// Adds the effect to the block in `out`.
    pub(super) fn play(&mut self, clock: &Clock<'_, SLOTS>, out: &mut [&mut [f32]; 8]) {
        if self.fed {
            let [left, right, ..] = &mut self.buses;
            for (l, r) in left.iter_mut().zip(right).take(clock.frames) {
                let open: [f32; 3] = core::array::from_fn(|b| self.bands[b].tick());
                let mix = self.banded.tick();
                if mix == 0.0 {
                    continue;
                }
                for (x, split) in [l, r].into_iter().zip(&mut self.split) {
                    let bands = split.split(*x);
                    let kept = bands[0] * open[0] + bands[1] * open[1] + bands[2] * open[2];
                    *x = blend(*x, kept, mix);
                }
            }
        }
        for pedal in &mut self.pedals {
            let hears = self.fed && (pedal.feed.value() > 0.0 || pedal.feed.target() > 0.0);
            pedal.wakes = hears && !pedal.awake;
            pedal.awake |= hears;
            pedal.used |= hears;
        }
        let [left, right, ..] = out;
        let (slot, tapped) = (self.slot, f64::from(self.tapped));
        let tempo = |i| match tapped {
            0.0 => clock.tempo(slot, i),
            tapped => tapped.clamp(20.0, 400.0),
        };
        let mut from = 0;
        while from < clock.frames {
            let to = clock.span(from, &mut self.tempo, &tempo);
            self.run(clock.transport, from, to);
            for i in from..to {
                let back = self.back.tick();
                left[i] += self.buses[6][i] * back;
                right[i] += self.buses[7][i] * back;
            }
            from = to;
        }
        for pedal in &mut self.pedals {
            let hears = self.fed && (pedal.feed.value() > 0.0 || pedal.feed.target() > 0.0);
            pedal.awake &= hears || pedal.rings();
        }
    }

    /// The pedals' sound from frame `from` to `to`, at one tempo.
    fn run(&mut self, song: &Transport, from: usize, to: usize) {
        let transport = at(song, from, self.tempo);
        let [send_l, send_r, in_l, in_r, out_l, out_r, sum_l, sum_r] =
            self.buses.each_mut().map(|bus| &mut bus[from..to]);
        sum_l.fill(0.0);
        sum_r.fill(0.0);
        for pedal in &mut self.pedals {
            if !pedal.awake {
                if pedal.used {
                    pedal.module.skip(&transport, to - from);
                }
                continue;
            }
            for i in 0..to - from {
                let feed = if self.fed { pedal.feed.tick() } else { 0.0 };
                in_l[i] = send_l[i] * feed;
                in_r[i] = send_r[i] * feed;
            }
            let buses = [&mut *in_l, &mut *in_r, &mut *out_l, &mut *out_r];
            let transport = Transport {
                restarted: transport.restarted || (pedal.wakes && from == 0),
                ..transport
            };
            pedal.play(buses, self.beats, &transport, &mut self.events);
            for i in 0..to - from {
                sum_l[i] += out_l[i];
                sum_r[i] += out_r[i];
            }
        }
    }
}
