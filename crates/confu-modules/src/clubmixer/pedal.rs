//! A pedal held inside the mixer, and the time it keeps.

use confu_dsp::smooth::LinearRamp;
use confu_sdk::{CONTROL_GRID, EventQueue, Module, PrepareContext, ProcessContext, Transport};

use super::FADE_MS;
use crate::delay::DIVISIONS;

/// The most settings a pedal here has.
const MOST: usize = 9;

/// A pedal and what the rack sets on it; the rest stays as the pedal has it.
pub(super) struct Pedal {
    pub(super) module: Box<dyn Module>,
    pub(super) params: [f32; MOST],
    /// Which of them follow the beat: its time, or its decay.
    timed: [Option<usize>; 2],
    /// How much of the send it hears: the chosen one all of it.
    pub(super) feed: LinearRamp,
    /// It comes on in this block: what moves with the beat starts here.
    pub(super) wakes: bool,
    /// It has been heard since the start, and its clocks run.
    pub(super) used: bool,
    /// It sounds, or rings out.
    pub(super) awake: bool,
}

impl Pedal {
    pub(super) fn new(mut module: Box<dyn Module>, ctx: &PrepareContext) -> Self {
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
            wakes: false,
            used: false,
            awake: false,
        }
    }

    /// Starts over, silent, at `beats` of `tempo`.
    pub(super) fn reset(&mut self, beats: f32, tempo: f64) {
        self.tune(beats, tempo);
        let params = self.module.descriptor().params.len();
        self.module.reset(&self.params[..params]);
        (self.used, self.awake) = (false, false);
    }

    /// Whether what it was given still sounds.
    pub(super) fn rings(&self) -> bool {
        !self.module.at_rest()
    }

    /// Gives its sound for `[left, right]` in the first two buses in the last
    /// two, at `beats` of the transport's tempo.
    pub(super) fn play(
        &mut self,
        [in_l, in_r, out_l, out_r]: [&mut [f32]; 4],
        beats: f32,
        transport: &Transport,
        events: &mut EventQueue,
    ) {
        self.tune(beats, transport.tempo);
        let about = self.module.descriptor();
        // A pedal with a mono send has it first, and leaves it unplugged.
        let inputs: [&[f32]; 3] = [in_l, in_l, in_r];
        let mono = about.inputs.len() - 2;
        self.module.process(&mut ProcessContext {
            frames: in_l.len(),
            params: &self.params[..about.params.len()],
            events: &[],
            events_out: events,
            transport,
            connected_inputs: 0b11 << mono,
            inputs: &inputs[1 - mono..],
            outputs: &mut [out_l, out_r],
        });
    }

    /// Sets it to `beats`, one of the choices: the time between repeats, or a
    /// hall gone after four times as long.
    pub(super) fn tune(&mut self, beats: f32, tempo: f64) {
        let length = 60.0 / tempo * DIVISIONS[(beats as usize).min(DIVISIONS.len() - 1)];
        let decay = ((4.0 * length) as f32).clamp(0.2, 12.0);
        for (at, value) in self.timed.into_iter().zip([beats, decay]) {
            if let Some(at) = at {
                self.params[at] = value;
            }
        }
    }
}

/// Where the block stands in time, and the tempo of each slot, for those that
/// say theirs.
pub(super) struct Clock<'a, const SLOTS: usize> {
    pub(super) transport: &'a Transport,
    pub(super) frames: usize,
    pub(super) tempos: [Option<&'a [f32]>; SLOTS],
    /// What each said last, before the block.
    pub(super) held: [f64; SLOTS],
}

/// The song's transport from frame `from` of its block on, at `tempo`.
pub(super) fn at(song: &Transport, from: usize, tempo: f64) -> Transport {
    let frame = song.frame + from as u64;
    Transport {
        tempo,
        ramp: 0.0,
        frame,
        anchor_frame: frame,
        anchor_tick: song.tick_at(frame),
        restarted: song.restarted && from == 0,
        ..*song
    }
}

impl<const SLOTS: usize> Clock<'_, SLOTS> {
    /// The tempo of `slot` at frame `i` of the block, on the control grid: the
    /// source's own, or the song's. A deck that has stopped keeps the last.
    pub(super) fn tempo(&self, slot: usize, i: usize) -> f64 {
        let tempo = match self.tempos[slot] {
            Some(tempo) => (0..=i)
                .rev()
                .step_by(CONTROL_GRID as usize)
                .map(|i| f64::from(tempo[i]))
                .find(|&tempo| tempo > 0.0)
                .unwrap_or(self.held[slot]),
            None => self.transport.tempo_at(self.transport.frame + i as u64),
        };
        tempo.clamp(20.0, 400.0)
    }

    /// Cuts the block where a tempo changes, on the control grid alone,
    /// whatever the block: `now` follows it from frame `from` on, as far as
    /// the frame that comes back.
    pub(super) fn span(&self, from: usize, now: &mut f64, tempo: &dyn Fn(usize) -> f64) -> usize {
        let frame = self.transport.frame + from as u64;
        if frame.is_multiple_of(CONTROL_GRID) {
            *now = tempo(from);
        }
        let mut to = from + (CONTROL_GRID - frame % CONTROL_GRID) as usize;
        while to < self.frames && tempo(to) == *now {
            to += CONTROL_GRID as usize;
        }
        to.min(self.frames)
    }

    /// Keeps in `held` what each slot says of its tempo by the end of the
    /// block.
    pub(super) fn hold(&self, held: &mut [f64; SLOTS]) {
        let frame = self.transport.frame + self.frames as u64 - 1;
        let since = (frame % CONTROL_GRID) as usize;
        if let Some(i) = (self.frames - 1).checked_sub(since) {
            for (slot, held) in held.iter_mut().enumerate() {
                if self.tempos[slot].is_some() {
                    *held = self.tempo(slot, i);
                }
            }
        }
    }
}
