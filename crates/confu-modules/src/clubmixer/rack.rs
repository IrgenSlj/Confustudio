//! The beat effects: pedals held inside the mixer. The slot's signal is sent
//! to the chosen one and what comes back is added, so the dry sound never
//! passes through here, and an effect that is off rings out.

use confu_dsp::{isolator::Isolator, smooth::LinearRamp};
use confu_sdk::{
    CONTROL_GRID, EventQueue, Module, PrepareContext, ProcessContext, Quality, Transport,
};

use super::{
    CHANNELS, FADE_MS,
    eq::{HIGH_HZ, LOW_HZ, set},
};
use crate::delay::DIVISIONS;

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

/// The most settings a pedal here has.
const MOST: usize = 9;

/// A pedal and what the rack sets on it; the rest stays as the pedal has it.
struct Pedal {
    module: Box<dyn Module>,
    params: [f32; MOST],
    /// Which of them follow the beat: its time, or its decay.
    timed: [Option<usize>; 2],
    /// How much of the send it hears: the chosen one all of it.
    feed: LinearRamp,
    /// It has been heard since the start, and its clocks run.
    used: bool,
    /// It sounds, or rings out.
    awake: bool,
}

impl Pedal {
    fn new(mut module: Box<dyn Module>, ctx: &PrepareContext) -> Self {
        module.prepare(ctx);
        let mut feed = LinearRamp::new(0.0);
        feed.set_time(FADE_MS, ctx.sample_rate);
        let about = module.descriptor();
        let mut params = [0.0; MOST];
        for (value, param) in params.iter_mut().zip(about.params) {
            *value = match param.id {
                // Only the effect, no dry sound.
                "dry" => 0.0,
                "mix" | "echo" => 1.0,
                // One head of the tape keeps the beat; three play a rhythm.
                "heads" => 0.0,
                _ => param.default,
            };
        }
        Self {
            timed: ["time", "decay"].map(|id| about.param_index(id)),
            module,
            params,
            feed,
            used: false,
            awake: false,
        }
    }

    /// Sets it to `beats`, one of the choices: the time between repeats, or a
    /// hall gone after four times as long.
    fn tune(&mut self, beats: f32, tempo: f64) {
        let length = 60.0 / tempo * DIVISIONS[(beats as usize).min(DIVISIONS.len() - 1)];
        let decay = ((4.0 * length) as f32).clamp(0.2, 12.0);
        for (at, value) in self.timed.into_iter().zip([beats, decay]) {
            if let Some(at) = at {
                self.params[at] = value;
            }
        }
    }
}

pub(super) struct Rack {
    pedals: Vec<Pedal>,
    /// How much of each channel, then of the master, goes in.
    sends: [LinearRamp; CHANNELS + 1],
    bands: [LinearRamp; 3],
    split: [Isolator; 2],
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

/// Where the rack stands in time: the block, and the tempo of each slot, for
/// those that say theirs.
pub(super) struct Clock<'a> {
    pub(super) transport: &'a Transport,
    pub(super) frames: usize,
    pub(super) tempos: [Option<&'a [f32]>; CHANNELS + 1],
}

impl Default for Rack {
    fn default() -> Self {
        Self {
            pedals: Vec::new(),
            sends: [LinearRamp::new(0.0); CHANNELS + 1],
            bands: [LinearRamp::new(1.0); 3],
            split: Default::default(),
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
        self.pedals = (["confu.delay", "confu.echo", "confu.reverb"].iter())
            .filter_map(|id| Some(Pedal::new(crate::create(id)?, ctx)))
            .collect();
        let ramps = self.sends.iter_mut().chain(&mut self.bands);
        for ramp in ramps.chain([&mut self.back]) {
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
        slots: [Option<[f32; 2]>; CHANNELS + 1],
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
            pedal.tune(self.beats, self.tempo);
            let params = pedal.module.descriptor().params.len();
            pedal.module.reset(&pedal.params[..params]);
            (pedal.used, pedal.awake) = (false, false);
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

    /// The slot's tempo at frame `i` of the block: tapped, or the source's
    /// own, or the song's. A deck that has stopped keeps the one it had.
    fn tempo_at(&self, clock: &Clock<'_>, i: usize) -> f64 {
        let tempo = if self.tapped > 0.0 {
            f64::from(self.tapped)
        } else if let Some(tempo) = clock.tempos[self.slot] {
            match tempo[i] {
                0.0 => self.tempo,
                tempo => f64::from(tempo),
            }
        } else {
            clock.transport.tempo_at(clock.transport.frame + i as u64)
        };
        tempo.clamp(20.0, 400.0)
    }

    /// Adds the effect to the block in `out`.
    pub(super) fn play(&mut self, clock: &Clock<'_>, out: &mut [&mut [f32]; 8]) {
        if self.fed {
            let [left, right, ..] = &mut self.buses;
            for (l, r) in left.iter_mut().zip(right).take(clock.frames) {
                let open: [f32; 3] = core::array::from_fn(|b| self.bands[b].tick());
                for (x, split) in [l, r].into_iter().zip(&mut self.split) {
                    let bands = split.split(*x);
                    *x = bands[0] * open[0] + bands[1] * open[1] + bands[2] * open[2];
                }
            }
        }
        for pedal in &mut self.pedals {
            let hears = self.fed && (pedal.feed.value() > 0.0 || pedal.feed.target() > 0.0);
            pedal.awake |= hears;
            pedal.used |= hears;
        }
        let [left, right, ..] = out;
        let mut from = 0;
        while from < clock.frames {
            // The tempo moves on the control grid alone, whatever the block.
            let frame = clock.transport.frame + from as u64;
            if frame.is_multiple_of(CONTROL_GRID) {
                self.tempo = self.tempo_at(clock, from);
            }
            let mut to = from + (CONTROL_GRID - frame % CONTROL_GRID) as usize;
            while to < clock.frames && self.tempo_at(clock, to) == self.tempo {
                to += CONTROL_GRID as usize;
            }
            let to = to.min(clock.frames);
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
            pedal.awake &= hears || !pedal.module.at_rest();
        }
    }

    /// The pedals' sound from frame `from` to `to`, at one tempo.
    fn run(&mut self, song: &Transport, from: usize, to: usize) {
        let frame = song.frame + from as u64;
        let transport = Transport {
            tempo: self.tempo,
            ramp: 0.0,
            frame,
            anchor_frame: frame,
            anchor_tick: song.tick_at(frame),
            restarted: song.restarted && from == 0,
            ..*song
        };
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
            pedal.tune(self.beats, self.tempo);
            let about = pedal.module.descriptor();
            // A pedal with a mono send has it first, and leaves it unplugged.
            let inputs: [&[f32]; 3] = [in_l, in_l, in_r];
            let mono = about.inputs.len() - 2;
            pedal.module.process(&mut ProcessContext {
                frames: to - from,
                params: &pedal.params[..about.params.len()],
                events: &[],
                events_out: &mut self.events,
                transport: &transport,
                connected_inputs: 0b11 << mono,
                inputs: &inputs[1 - mono..],
                outputs: &mut [&mut *out_l, &mut *out_r],
            });
            for i in 0..to - from {
                sum_l[i] += out_l[i];
                sum_r[i] += out_r[i];
            }
        }
    }
}
