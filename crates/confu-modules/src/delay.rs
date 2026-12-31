//! `confu.delay`: tempo-synced stereo ping-pong delay.
//!
//! Mono in (typically a mixer send), stereo out. The left line feeds the
//! right, the right feeds back into the left through a damping low-pass.
//! Time changes glide (like tape) instead of clicking.

use confu_dsp::{
    math,
    rest::Stillness,
    smooth::{Multiplicative, OnePole},
};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Transport, Unit,
};

const TIME: usize = 0;
const FEEDBACK: usize = 1;
const TONE: usize = 2;
const MIX: usize = 3;
const DRY: usize = 4;

/// Delay times in beats for the `time` param: 1/16, 1/8, dotted 1/8, 1/4,
/// dotted 1/4, 1/2.
pub const DIVISIONS: [f64; 6] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0];

/// Longest delay, in seconds; longer synced times are clamped.
pub const MAX_SECONDS: f32 = 3.0;

const PARAMS: [ParamDescriptor; 5] = [
    ParamDescriptor {
        id: "time",
        name: "Time",
        unit: Unit::None,
        min: 0.0,
        max: 5.0,
        default: 2.0,
        curve: Curve::Stepped(6),
        smoothing: Smoothing::None,
        labels: &["1/16", "1/8", "3/16", "1/4", "3/8", "1/2"],
    },
    ParamDescriptor {
        id: "feedback",
        name: "Feedback",
        unit: Unit::Percent,
        min: 0.0,
        max: 0.95,
        default: 0.45,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "tone",
        name: "Tone",
        unit: Unit::Hz,
        min: 500.0,
        max: 16_000.0,
        default: 4_000.0,
        curve: Curve::Exponential,
        smoothing: Smoothing::None,
        labels: &[],
    },
    ParamDescriptor {
        id: "mix",
        name: "Wet",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 1.0,
        curve: Curve::Linear,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "dry",
        name: "Dry",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 0.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: 20.0 },
        labels: &[],
    },
];

const fn input(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

const INPUTS: [PortDescriptor; 3] = [
    input("in", "Mono Send"),
    input("l", "Left"),
    input("r", "Right"),
];

const OUTPUTS: [PortDescriptor; 2] = [
    PortDescriptor {
        id: "l",
        name: "Left",
        kind: PortKind::Audio,
        channels: 1,
    },
    PortDescriptor {
        id: "r",
        name: "Right",
        kind: PortKind::Audio,
        channels: 1,
    },
];

/// Its code name, empty for now: it shows its plain name.
const CODE_NAME: &str = "";

/// Descriptor for `confu.delay`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.delay",
    name: crate::named(CODE_NAME, "Delay"),
    version: 4,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &INPUTS,
    outputs: &OUTPUTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["time", "feedback", "tone", "mix", "dry"],
        pages: &[Page {
            name: "Delay",
            params: &["time", "feedback", "tone", "mix", "dry"],
        }],
    },
};

/// Frames of the [`DIVISIONS`] step that `time` picks at `tempo`.
pub(crate) fn frames(time: f32, tempo: f64, sample_rate: f32) -> f32 {
    let index = (libm::roundf(time).max(0.0) as usize).min(DIVISIONS.len() - 1);
    (DIVISIONS[index] * 60.0 / tempo) as f32 * sample_rate
}

/// Moves a repeat's `time` to `target`. While sound is on the line it glides
/// there, as a tape changes speed; an `empty` one, as at the start of a song,
/// has nothing to bend and is there at once.
pub(crate) fn follow(time: &mut Multiplicative, target: f32, empty: bool) {
    if empty {
        time.reset(target);
    } else {
        time.set_target(target);
    }
}

/// The delay.
#[derive(Debug, Default)]
pub struct Delay {
    lines: [Vec<f32>; 2],
    write: usize,
    still: [Stillness; 2],
    time: Multiplicative,
    feedback: OnePole,
    mix: OnePole,
    dry: OnePole,
    damp: f32,
    damp_state: f32,
    sample_rate: f32,
}

impl Delay {
    /// A delay; call `prepare` before use.
    pub fn new() -> Self {
        Self::default()
    }

    fn target_samples(&self, params: &[f32], tempo: f64) -> f32 {
        frames(params[TIME], tempo, self.sample_rate).clamp(1.0, self.capacity() as f32 - 2.0)
    }

    fn capacity(&self) -> usize {
        self.lines[0].len()
    }

    /// Nothing is on the lines.
    fn is_empty(&self) -> bool {
        self.still.iter().all(|s| s.fills(self.capacity()))
    }

    /// Reads `delay` samples behind the write head, interpolating linearly.
    /// The whole and fractional parts are split before indexing, so the
    /// fraction keeps full precision however long the line is.
    #[inline]
    fn read(line: &[f32], write: usize, delay: f32) -> f32 {
        let len = line.len();
        let whole = delay as usize;
        let frac = delay - whole as f32;
        let newer = line[(write + len - whole) % len];
        let older = line[(write + 2 * len - whole - 1) % len];
        newer + (older - newer) * frac
    }
}

impl Module for Delay {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        let len = (MAX_SECONDS * ctx.sample_rate) as usize + 4;
        self.lines = [vec![0.0; len], vec![0.0; len]];
        self.time.set_time(120.0, ctx.sample_rate);
        self.feedback.set_time(20.0, ctx.sample_rate);
        self.dry.set_time(20.0, ctx.sample_rate);
        self.mix.set_time(20.0, ctx.sample_rate);
    }

    fn reset(&mut self, params: &[f32]) {
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.write = 0;
        self.still.iter_mut().for_each(Stillness::clear);
        self.damp_state = 0.0;
        // Any time will do: the first block finds the lines empty.
        let t = self.target_samples(params, 120.0);
        self.time.reset(t);
        self.feedback.reset(params[FEEDBACK]);
        self.mix.reset(params[MIX]);
        self.dry.reset(params[DRY]);
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        if self.capacity() == 0 {
            return;
        }
        let target = self.target_samples(ctx.params, ctx.transport.tempo);
        let empty = self.is_empty();
        follow(&mut self.time, target, empty);
        self.feedback.set_target(ctx.params[FEEDBACK]);
        self.mix.set_target(ctx.params[MIX]);
        self.damp = 1.0 - math::exp(-math::TAU * ctx.params[TONE] / self.sample_rate);
        self.dry.set_target(ctx.params[DRY]);
        let stereo = ctx.input_connected(1) || ctx.input_connected(2);
        let [send, left, right, ..] = ctx.inputs else {
            return;
        };
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        let len = self.capacity();
        for i in 0..ctx.frames {
            let delay = self.time.tick();
            let fb = self.feedback.tick();
            let wet = self.mix.tick();
            let l = Self::read(&self.lines[0], self.write, delay);
            let r = Self::read(&self.lines[1], self.write, delay);
            self.damp_state += (r - self.damp_state) * self.damp;
            if math::abs(self.damp_state) < 1.0e-20 {
                self.damp_state = 0.0;
            }
            let input = if stereo {
                (left[i] + right[i]) * 0.5
            } else {
                send[i]
            };
            self.lines[0][self.write] = input + fb * self.damp_state;
            self.lines[1][self.write] = l;
            self.write = (self.write + 1) % len;
            let dry = self.dry.tick();
            if stereo {
                out_l[i] = wet * l + dry * left[i];
                out_r[i] = wet * r + dry * right[i];
            } else {
                out_l[i] = wet * l;
                out_r[i] = wet * r;
            }
        }
        for (still, line) in self.still.iter_mut().zip(&self.lines) {
            still.hear(line, self.write, ctx.frames);
        }
    }

    fn at_rest(&self) -> bool {
        self.damp_state == 0.0
            && self.time.settled()
            && [&self.feedback, &self.mix, &self.dry]
                .iter()
                .all(|s| s.settled())
            && self.is_empty()
    }

    fn skip(&mut self, _: &Transport, frames: usize) {
        self.write = (self.write + frames) % self.capacity().max(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::echo::Echo;
    use confu_sdk::EventQueue;

    const SR: f32 = 48_000.0;
    const BLOCK: usize = 128;

    /// One head an eighth behind, without wobble, and only the repeats.
    fn params(pedal: &dyn Module) -> Vec<f32> {
        let d = pedal.descriptor();
        let mut params: Vec<f32> = d.params.iter().map(|p| p.default).collect();
        for (id, value) in [("time", 1.0), ("dry", 0.0), ("heads", 0.0), ("wear", 0.0)] {
            if let Some(k) = d.param_index(id) {
                params[k] = value;
            }
        }
        params
    }

    /// `blocks` more of `pedal` at `tempo`, a click on their first frame if
    /// `click`: both sides added.
    fn run(pedal: &mut dyn Module, tempo: f64, blocks: usize, click: bool) -> Vec<f32> {
        let params = params(pedal);
        let transport = Transport {
            tempo,
            ..Transport::default()
        };
        let mut out = Vec::new();
        for block in 0..blocks {
            let mut input = [0.0; BLOCK];
            input[0] = f32::from(u8::from(click && block == 0));
            let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
            let inputs: &[&[f32]] = &[&input, &input, &input];
            pedal.process(&mut ProcessContext {
                frames: BLOCK,
                params: &params,
                events: &[],
                events_out: &mut EventQueue::new(),
                transport: &transport,
                connected_inputs: 0b11,
                inputs: &inputs[..pedal.descriptor().inputs.len()],
                outputs: &mut [&mut l, &mut r],
            });
            out.extend(l.iter().zip(&r).map(|(l, r)| l + r));
        }
        out
    }

    fn pedals() -> [Box<dyn Module>; 2] {
        let mut pedals: [Box<dyn Module>; 2] = [Box::new(Delay::new()), Box::<Echo>::default()];
        for pedal in &mut pedals {
            pedal.prepare(&PrepareContext {
                sample_rate: SR,
                max_block: BLOCK,
            });
            let params = params(&**pedal);
            pedal.reset(&params);
        }
        pedals
    }

    /// Where the loudest sample is, and an eighth at `tempo`, in frames.
    fn first(sound: &[f32], tempo: f64) -> (f64, f64) {
        let loudest = |a: &usize, b: &usize| sound[*a].abs().total_cmp(&sound[*b].abs());
        let at = (0..sound.len()).max_by(loudest).unwrap();
        (at as f64, 30.0 * f64::from(SR) / tempo)
    }

    #[test]
    fn the_first_repeat_of_a_song_is_on_its_beat() {
        for mut pedal in pedals() {
            let sound = run(&mut *pedal, 174.0, 100, true);
            let (at, eighth) = first(&sound, 174.0);
            let id = pedal.descriptor().id;
            assert!((at - eighth).abs() < 6.0, "{id}: {at} for {eighth}");
        }
    }

    #[test]
    fn a_tempo_turned_in_silence_holds_from_the_next_sound_on() {
        for mut pedal in pedals() {
            run(&mut *pedal, 90.0, 20, false);
            let sound = run(&mut *pedal, 174.0, 100, true);
            let (at, eighth) = first(&sound, 174.0);
            let id = pedal.descriptor().id;
            assert!((at - eighth).abs() < 6.0, "{id}: {at} for {eighth}");
        }
    }

    #[test]
    fn a_tempo_turned_while_it_repeats_glides_and_arrives() {
        for mut pedal in pedals() {
            run(&mut *pedal, 120.0, 10, true);
            run(&mut *pedal, 133.3, 1_500, true);
            let sound = run(&mut *pedal, 133.3, 120, true);
            let mut other = pedals().into_iter();
            let id = pedal.descriptor().id;
            let mut fresh = other.find(|p| p.descriptor().id == id).unwrap();
            let asked = run(&mut *fresh, 133.3, 120, true);
            assert_eq!(first(&sound, 133.3), first(&asked, 133.3), "{id}");
        }
    }
}
