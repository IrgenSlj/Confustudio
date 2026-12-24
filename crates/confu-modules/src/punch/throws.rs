//! What the stick throws a mix into: an echo, a wash of reverb, and a gate
//! in time. Each is asleep until its amount leaves zero, and asleep it
//! costs one comparison. A throw let go closes only what feeds it, so its
//! tail rings out over the untouched sound before it sleeps again.

use super::*;
use crate::reverb::Reverb;
use confu_dsp::filter;

/// The echo repeats every dotted eighth, in beats, or as near as its line
/// reaches.
const ECHO_BEATS: f64 = 0.75;
const MAX_ECHO_SECONDS: f32 = 1.5;
/// The echo's feedback at the ends of `echo_feedback`.
const FEEDBACK: [f32; 2] = [0.3, 0.85];
/// What the echo's loop keeps of the sound, in Hz: repeats thin out rather
/// than pile up.
const ECHO_BAND: [f32; 2] = [180.0, 4_500.0];
const ECHO_GLIDE_MS: f32 = 60.0;
/// The wash's decay at the ends of `wash_decay`, in seconds.
const DECAY: [f32; 2] = [1.5, 9.0];
/// How much of the dry sound a full throw takes away.
const ECHO_DUCK: f32 = 0.3;
const WASH_DUCK: f32 = 0.7;
/// How loud a full wash is beside the sound it is made of.
const WASH_LEVEL: f32 = 0.9;
/// Amounts glide this long.
const GLIDE_MS: f32 = 20.0;
/// A tail below this (-100 dB) for as long as its longest gap has ended.
const SILENT: f32 = 1e-5;
/// The wash's longest gap, in seconds.
const WASH_GAP: f32 = 0.35;
/// The gate opens and shuts this fast, in ms.
const EDGE_MS: f32 = 3.0;

fn lerp([a, b]: [f32; 2], t: f32) -> f32 {
    a + (b - a) * t
}

/// The echo throw.
#[derive(Debug, Default)]
pub(super) struct Echo {
    line: [Vec<f32>; 2],
    write: usize,
    /// Samples written since it woke: older ones are not its own.
    written: usize,
    delay: OnePole,
    amount: OnePole,
    feedback: OnePole,
    low: [filter::OnePole; 2],
    high: [filter::OnePole; 2],
    awake: bool,
    /// Samples since it last made a sound.
    quiet: usize,
    rate: f32,
}

impl Echo {
    pub fn prepare(&mut self, sr: f32) {
        let len = (MAX_ECHO_SECONDS * sr) as usize + 2;
        self.line = [vec![0.0; len], vec![0.0; len]];
        self.rate = sr;
        self.delay.set_time(ECHO_GLIDE_MS, sr);
        self.amount.set_time(GLIDE_MS, sr);
        self.feedback.set_time(GLIDE_MS, sr);
        for (high, low) in self.high.iter_mut().zip(&mut self.low) {
            high.set(ECHO_BAND[0], sr);
            low.set(ECHO_BAND[1], sr);
        }
    }

    pub fn reset(&mut self) {
        self.amount.reset(0.0);
        self.awake = false;
    }

    /// Whether it plays this block, thrown by `amount` with `feedback`.
    pub fn takes(&mut self, amount: f32, feedback: f32, tempo: f64) -> bool {
        if amount == 0.0 && !self.awake {
            return false;
        }
        let time = (ECHO_BEATS * 60.0 / tempo * f64::from(self.rate)) as f32;
        let time = time.clamp(1.0, (self.line[0].len() - 2) as f32);
        let feedback = lerp(FEEDBACK, feedback);
        if !self.awake {
            self.awake = true;
            self.written = 0;
            self.quiet = 0;
            self.delay.reset(time);
            self.feedback.reset(feedback);
            for f in self.high.iter_mut().chain(&mut self.low) {
                f.reset();
            }
        }
        self.delay.set_target(time);
        self.amount.set_target(amount);
        // Let go, it rings out as it was thrown.
        if amount != 0.0 {
            self.feedback.set_target(feedback);
        }
        true
    }

    #[inline]
    pub fn tick(&mut self, x: [f32; 2]) -> [f32; 2] {
        let amount = self.amount.tick();
        let feedback = self.feedback.tick();
        let delay = self.delay.tick();
        let back = delay as usize;
        let frac = delay - back as f32;
        let len = self.line[0].len();
        let duck = 1.0 - ECHO_DUCK * amount;
        let mut out = [0.0; 2];
        let mut loudest = 0.0f32;
        for ch in 0..2 {
            let line = &mut self.line[ch];
            // Before the first repeat there is nothing.
            let y = if self.written > back + 1 {
                let i = (self.write + len - back) % len;
                let older = if i == 0 { len - 1 } else { i - 1 };
                line[i] + (line[older] - line[i]) * frac
            } else {
                0.0
            };
            let into = x[ch] * amount + y * feedback;
            let kept = self.low[ch].lowpass(self.high[ch].highpass(into));
            line[self.write] = kept;
            loudest = loudest.max(math::abs(kept)).max(math::abs(y));
            out[ch] = x[ch] * duck + y;
        }
        self.write = (self.write + 1) % len;
        self.written = (self.written + 1).min(len);
        self.quiet = if amount != 0.0 || loudest > SILENT {
            0
        } else {
            self.quiet + 1
        };
        self.awake = self.quiet <= back + 1;
        out
    }

    pub fn awake(&self) -> bool {
        self.awake
    }
}

/// The reverb wash: the reverb pedal's own network, fed by the throw.
#[derive(Debug, Default)]
pub(super) struct Wash {
    reverb: Reverb,
    params: Vec<f32>,
    /// What feeds it, and what it makes, a block each.
    fed: Vec<f32>,
    made: [Vec<f32>; 2],
    amount: OnePole,
    awake: bool,
    quiet: usize,
    gap: usize,
}

impl Wash {
    pub fn prepare(&mut self, ctx: &PrepareContext) {
        self.reverb.prepare(ctx);
        let descriptor = self.reverb.descriptor();
        self.params = descriptor.params.iter().map(|p| p.default).collect();
        for (id, value) in [
            ("size", 1.0),
            ("damping", 7_000.0),
            ("predelay", 12.0),
            ("low_cut", 220.0),
            ("mix", 1.0),
            ("dry", 0.0),
        ] {
            if let Some(at) = descriptor.param_index(id) {
                self.params[at] = value;
            }
        }
        let block = || vec![0.0; ctx.max_block];
        self.fed = block();
        self.made = [block(), block()];
        self.amount.set_time(GLIDE_MS, ctx.sample_rate);
        self.gap = (WASH_GAP * ctx.sample_rate) as usize;
    }

    pub fn reset(&mut self) {
        self.amount.reset(0.0);
        self.awake = false;
    }

    pub fn awake(&self) -> bool {
        self.awake
    }

    /// Washes a block of `sound`, thrown by `amount` with `decay`.
    pub fn play(
        &mut self,
        (amount, decay): (f32, f32),
        sound: &mut [&mut [f32]; 2],
        (transport, events_out): (&Transport, &mut confu_sdk::EventQueue),
    ) {
        if amount == 0.0 && !self.awake {
            return;
        }
        if amount != 0.0 {
            let seconds = DECAY[0] * math::pow(DECAY[1] / DECAY[0], decay);
            if let Some(at) = self.reverb.descriptor().param_index("decay") {
                self.params[at] = seconds;
            }
        }
        if !self.awake {
            self.awake = true;
            self.quiet = 0;
            self.reverb.reset(&self.params);
        }
        self.amount.set_target(amount);
        let frames = sound[0].len().min(self.fed.len());
        for i in 0..frames {
            let amount = self.amount.tick();
            self.fed[i] = (sound[0][i] + sound[1][i]) * 0.5 * amount;
            let duck = 1.0 - WASH_DUCK * amount;
            for channel in sound.iter_mut() {
                channel[i] *= duck;
            }
        }
        let [left, right] = &mut self.made;
        self.reverb.process(&mut ProcessContext {
            connected_inputs: 1,
            frames,
            params: &self.params,
            events: &[],
            events_out,
            transport,
            inputs: &[&self.fed[..frames], &[], &[]],
            outputs: &mut [&mut left[..frames], &mut right[..frames]],
        });
        let mut loudest = 0.0f32;
        for (channel, made) in sound.iter_mut().zip(&self.made) {
            for (x, &y) in channel.iter_mut().zip(&made[..frames]) {
                *x += y * WASH_LEVEL;
                loudest = loudest.max(math::abs(y));
            }
        }
        self.quiet = if self.amount.value() != 0.0 || loudest > SILENT {
            0
        } else {
            self.quiet + frames
        };
        self.awake = self.quiet <= self.gap;
    }
}

/// The gate: each stretch of the grid plays its first half.
#[derive(Debug, Default)]
pub(super) struct Gate {
    depth: OnePole,
    /// How open it is, and how far it moves in a sample.
    open: f32,
    edge: f32,
    awake: bool,
    /// Where it is on the grid in beats, and how far a sample goes.
    beat: f64,
    step: f64,
    length: f64,
}

impl Gate {
    pub fn prepare(&mut self, sr: f32) {
        self.depth.set_time(GLIDE_MS, sr);
        self.edge = 1.0 / (EDGE_MS * 0.001 * sr);
    }

    pub fn reset(&mut self) {
        self.depth.reset(0.0);
        self.awake = false;
    }

    /// Whether it plays this block of `frames`, `depth` deep, on a grid of
    /// `length` beats: the song's while it plays, else its own.
    pub fn takes(&mut self, depth: f32, length: f64, t: &Transport, frames: usize) -> bool {
        if depth == 0.0 && !self.awake {
            return false;
        }
        if !self.awake {
            self.awake = true;
            self.open = 1.0;
            self.beat = 0.0;
        }
        self.depth.set_target(depth);
        self.length = length;
        if t.playing {
            let at = |frame: u64| t.tick_at(frame) / PPQ;
            self.beat = at(t.frame);
            self.step = (at(t.frame + frames as u64) - self.beat) / frames.max(1) as f64;
        } else {
            self.step = t.tempo / 60.0 / t.sample_rate;
        }
        true
    }

    #[inline]
    pub fn tick(&mut self, x: [f32; 2]) -> [f32; 2] {
        let depth = self.depth.tick();
        let cell = self.beat / self.length;
        self.beat += self.step;
        self.open = if cell - libm::floor(cell) < 0.5 {
            (self.open + self.edge).min(1.0)
        } else {
            (self.open - self.edge).max(0.0)
        };
        self.awake = depth != 0.0;
        let gain = 1.0 - depth * (1.0 - self.open);
        [x[0] * gain, x[1] * gain]
    }

    pub fn awake(&self) -> bool {
        self.awake
    }
}
