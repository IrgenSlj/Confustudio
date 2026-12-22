//! `confu.lfo`: a slow wave that moves other modules' params (A5).
//!
//! Its one output holds a value in `-1..=1`, evaluated on the
//! [`CONTROL_GRID`]. The wave is a drawn cycle, sent as data
//! ([`write_shape`]); a triangle until then.
//!
//! - **Synced**, a cycle lasts `rate` steps and the phase is a function of
//!   the playhead alone, so a seek, a loop and a render agree. While the song
//!   stands, so does the wave.
//! - **In Hz**, it runs on whether the song plays or not, from where a start
//!   of the song puts it. It counts its phase, so its speed can be modulated
//!   without a jump.
//!
//! The notes it restarts and fades in on come in as events.

use confu_dsp::math;
use confu_sdk::curve::{Point, cycle_at, sorted, wrap};
use confu_sdk::{
    Block, CONTROL_GRID, Curve, EventKind, Family, Meter, Module, ModuleDescriptor, ModuleKind,
    Notch, PPQ, Page, ParamDescriptor, PortDescriptor, PortKind, PrepareContext, ProcessContext,
    Smoothing, Transport, Unit,
};

/// Index of the switch between steps and Hz.
pub const SYNC: usize = 0;
/// Index of a synced cycle's length, in steps.
pub const RATE: usize = 1;
/// Index of the speed when not synced.
pub const HZ: usize = 2;
/// Index of the phase a cycle starts at.
pub const PHASE: usize = 3;
/// Index of what restarts it.
pub const RESTART: usize = 4;
/// Index of the fade-in after a note, in steps.
pub const FADE: usize = 5;
/// Index of the smoothing of its edges.
pub const SLEW: usize = 6;

/// Most points in a shape.
pub const MAX_POINTS: usize = 32;
/// The data address of the shape.
pub const SHAPE: usize = 0;

/// Ticks in a step, a sixteenth.
const STEP: f64 = PPQ / 4.0;

const fn param(
    id: &'static str,
    name: &'static str,
    unit: Unit,
    [min, max, default]: [f32; 3],
    curve: Curve,
    labels: &'static [&'static str],
) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit,
        min,
        max,
        default,
        curve,
        // Evaluated on the grid, where a step is a step.
        smoothing: Smoothing::None,
        labels,
    }
}

const PARAMS: [ParamDescriptor; 7] = [
    param(
        "sync",
        "Sync",
        Unit::None,
        [0.0, 1.0, 1.0],
        Curve::Stepped(2),
        &["Hz", "steps"],
    ),
    param(
        "rate",
        "Rate",
        Unit::None,
        [0.25, 256.0, 16.0],
        Curve::Exponential,
        &[],
    ),
    param(
        "hz",
        "Speed",
        Unit::Hz,
        [0.01, 40.0, 1.0],
        Curve::Exponential,
        &[],
    ),
    param(
        "phase",
        "Phase",
        Unit::Percent,
        [0.0, 1.0, 0.0],
        Curve::Linear,
        &[],
    ),
    param(
        "restart",
        "Restart",
        Unit::None,
        [0.0, 2.0, 0.0],
        Curve::Stepped(3),
        &["free", "bar", "note"],
    ),
    param(
        "fade",
        "Fade in",
        Unit::None,
        [0.0, 64.0, 0.0],
        Curve::Linear,
        &[],
    ),
    param(
        "slew",
        "Slew",
        Unit::Ms,
        [0.0, 500.0, 0.0],
        Curve::Linear,
        &[],
    ),
];

/// Descriptor for `confu.lfo`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.lfo",
    name: "LFO",
    version: 1,
    kind: ModuleKind::Modulator,
    params: &PARAMS,
    inputs: &[],
    outputs: &[PortDescriptor {
        id: "out",
        name: "Out",
        kind: PortKind::Control,
        channels: 1,
    }],
    block: Block {
        family: Family::Utility,
        input: None,
        output: Some(Notch::Modulation),
        controls: &["rate", "phase", "fade", "slew"],
        pages: &[
            Page {
                name: "Wave",
                params: &["sync", "rate", "hz", "phase"],
            },
            Page {
                name: "Start",
                params: &["restart", "fade", "slew"],
            },
        ],
    },
};

/// The data write that draws `shape`: `[at, value, tension]` for each point.
pub fn write_shape(shape: impl IntoIterator<Item = [f64; 3]>) -> (u32, Vec<f64>) {
    (SHAPE as u32, shape.into_iter().flatten().collect())
}

/// The module.
#[derive(Debug)]
pub struct Lfo {
    /// `len` points, never none.
    shape: [Point; MAX_POINTS],
    len: usize,
    meter: Meter,
    sample_rate: f64,
    /// The tick of the last note, for the phase and the fade.
    note: f64,
    /// Its frame, until the next evaluation.
    noted: Option<u64>,
    /// The phase counted in Hz, since the frame `counted`.
    cycles: f64,
    counted: Option<u64>,
    /// The first tick of the bar it last evaluated in.
    bar: f64,
    /// The output, held to the next evaluation.
    value: f32,
}

impl Default for Lfo {
    fn default() -> Self {
        let point = |at, value| Point {
            at,
            value,
            tension: 0.0,
        };
        let mut shape = [point(0.0, 0.0); MAX_POINTS];
        shape[1] = point(0.25, 1.0);
        shape[2] = point(0.75, -1.0);
        Self {
            shape,
            len: 3,
            meter: Meter::default(),
            sample_rate: 48_000.0,
            note: 0.0,
            noted: None,
            cycles: 0.0,
            counted: None,
            bar: 0.0,
            value: 0.0,
        }
    }
}

impl Lfo {
    /// A note came at an engine frame.
    fn hear(&mut self, frame: u64, transport: &Transport) {
        self.note = transport.position(frame);
        self.noted = Some(frame);
    }

    fn evaluate(&mut self, params: &[f32], transport: &Transport, frame: u64) {
        let tick = transport.position(frame);
        let bar = self.meter.bar_at(tick).start;
        let restart = params[RESTART] as u8;
        let noted = self.noted.take();
        let first = self.counted.is_none();
        let turned = if params[SYNC] >= 0.5 {
            let origin = match restart {
                0 => 0.0,
                1 => bar,
                _ => self.note,
            };
            (tick - origin) / (f64::from(params[RATE]) * STEP)
        } else {
            let since = match restart {
                2 => noted,
                1 if bar != self.bar => Some(frame),
                _ => None,
            };
            if let Some(from) = since {
                self.cycles = 0.0;
                self.counted = Some(from);
            }
            let passed = frame - self.counted.unwrap_or(frame);
            let turn = passed as f64 * f64::from(params[HZ]) / self.sample_rate;
            self.cycles = wrap(self.cycles + turn, 1.0);
            self.cycles
        };
        self.counted = Some(frame);
        self.bar = bar;

        let phase = wrap(turned + f64::from(params[PHASE]), 1.0);
        let mut value = cycle_at(&self.shape[..self.len], phase);
        // A jump back before the note leaves nothing to fade in.
        let since = tick - self.note;
        let fade = f64::from(params[FADE]) * STEP;
        if (0.0..fade).contains(&since) {
            value *= (since / fade) as f32;
        }
        self.value = if params[SLEW] > 0.0 && !first {
            let samples = params[SLEW] * 1e-3 * self.sample_rate as f32;
            let near = math::exp(-(CONTROL_GRID as f32) / samples);
            value + (self.value - value) * near
        } else {
            value
        };
    }
}

impl Module for Lfo {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = f64::from(ctx.sample_rate);
    }

    fn reset(&mut self, _params: &[f32]) {
        self.note = 0.0;
        self.noted = None;
        self.cycles = 0.0;
        self.counted = None;
        self.bar = 0.0;
        self.value = 0.0;
    }

    fn follow_meter(&mut self, meter: &Meter) {
        self.meter = *meter;
    }

    fn write_data(&mut self, offset: usize, data: &[f32]) -> bool {
        let (points, rest) = data.as_chunks::<3>();
        if offset != SHAPE || !rest.is_empty() || !(1..=MAX_POINTS).contains(&points.len()) {
            return false;
        }
        let mut shape = self.shape;
        for (to, &[at, value, tension]) in shape.iter_mut().zip(points) {
            *to = Point {
                at: f64::from(at),
                value,
                tension,
            };
        }
        let valid = sorted(&shape[..points.len()], 1.0, -1.0);
        if valid {
            self.shape = shape;
            self.len = points.len();
        }
        valid
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let transport = ctx.transport;
        if transport.restarted {
            self.cycles = 0.0;
            self.counted = Some(transport.frame);
        }
        let mut notes = (ctx.events.iter())
            .filter(|e| matches!(e.kind, EventKind::NoteOn { .. }))
            .map(|e| transport.frame + u64::from(e.offset))
            .peekable();
        let mut start = 0;
        while start < ctx.frames {
            let frame = transport.frame + start as u64;
            let past = frame % CONTROL_GRID;
            if past == 0 || self.counted.is_none() {
                // A note right here counts, before what it moves plays it.
                while let Some(at) = notes.next_if(|&at| at <= frame) {
                    self.hear(at, transport);
                }
                self.evaluate(ctx.params, transport, frame);
            }
            let end = ctx.frames.min(start + (CONTROL_GRID - past) as usize);
            ctx.outputs[0][start..end].fill(self.value);
            start = end;
        }
        // Later ones wait for the next evaluation, in the next block.
        notes.for_each(|at| self.hear(at, transport));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_sdk::{Event, EventQueue, Flags, NoteId};

    const SR: f32 = 48_000.0;

    fn lfo(set: &[(usize, f32)]) -> (Lfo, Vec<f32>) {
        let mut lfo = Lfo::default();
        lfo.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: 48_000,
        });
        let mut params: Vec<f32> = PARAMS.iter().map(|p| p.default).collect();
        for &(index, value) in set {
            params[index] = value;
        }
        lfo.reset(&params);
        (lfo, params)
    }

    fn note(offset: u32) -> Event {
        Event {
            offset,
            kind: EventKind::NoteOn {
                id: NoteId(1),
                pitch: 0.0,
                velocity: 1.0,
            },
            flags: Flags::LIVE,
        }
    }

    fn run(
        (lfo, params): &mut (Lfo, Vec<f32>),
        transport: &Transport,
        frames: usize,
        events: &[Event],
    ) -> Vec<f32> {
        let mut out = vec![0.0; frames];
        lfo.process(&mut ProcessContext {
            frames,
            params,
            events,
            events_out: &mut EventQueue::for_block(frames),
            transport,
            connected_inputs: 0,
            inputs: &[],
            outputs: &mut [&mut out],
        });
        out
    }

    /// At 120 BPM a step lasts 6,000 frames.
    fn playing(frame: u64) -> Transport {
        Transport {
            playing: true,
            frame,
            ..Transport::default()
        }
    }

    #[test]
    fn a_synced_wave_stands_where_the_playhead_does() {
        // A quarter into its cycle of four steps it is at its top, and 32
        // frames before and after just as far below.
        let near = |frame| run(&mut lfo(&[(RATE, 4.0)]), &playing(frame), 1, &[])[0];
        assert_eq!(near(5_968), near(6_032));
        assert!(near(6_000) == 1.0 && near(6_032) < 1.0);
        // Parked, it holds.
        let mut wave = lfo(&[(RATE, 4.0)]);
        let parked = Transport {
            anchor_tick: 240.0,
            frame: 640,
            ..Transport::default()
        };
        assert!(
            run(&mut wave, &parked, 9_600, &[])
                .iter()
                .all(|&x| x == 1.0)
        );
        // The phase moves its start.
        let mut late = lfo(&[(RATE, 4.0), (PHASE, 0.25)]);
        assert_eq!(run(&mut late, &playing(0), 1, &[])[0], 1.0);
    }

    #[test]
    fn a_wave_in_hz_runs_while_parked_and_changes_speed_without_a_jump() {
        let mut wave = lfo(&[(SYNC, 0.0), (HZ, 2.0)]);
        let parked = Transport::default();
        let out = run(&mut wave, &parked, 24_000, &[]);
        assert!((out[6_016] - 0.997_333).abs() < 1e-4, "{}", out[6_016]);
        assert!((out[18_016] + 0.997_333).abs() < 1e-4);
        // Ten times as fast, each evaluation still moves by ten times.
        wave.1[HZ] = 20.0;
        let next = Transport {
            frame: 24_000,
            ..parked
        };
        let faster = run(&mut wave, &next, 4_800, &[]);
        assert!((faster[0] - out[23_999]).abs() < 0.06);
        // The song starting puts it back at its start.
        let started = Transport {
            restarted: true,
            ..playing(28_800)
        };
        assert_eq!(run(&mut wave, &started, 1, &[])[0], 0.0);
    }

    #[test]
    fn a_wave_in_hz_restarts_on_a_bar_and_on_a_note() {
        let mut wave = lfo(&[(SYNC, 0.0), (HZ, 1.0), (RESTART, 1.0)]);
        wave.0
            .follow_meter(&confu_sdk::Signature::new(2, 4).unwrap().into());
        // A bar of 2/4 lasts 48,000 frames, less than this wave's phase of
        // half a cycle earlier would show.
        wave.1[HZ] = 0.75;
        let out = run(&mut wave, &playing(0), 48_032, &[]);
        assert!(out[47_999] < -0.9);
        assert_eq!(out[48_000], 0.0);
        let mut wave = lfo(&[(SYNC, 0.0), (HZ, 1.0), (RESTART, 2.0)]);
        let out = run(&mut wave, &playing(0), 9_632, &[note(9_600)]);
        assert!(out[9_599] > 0.7);
        assert_eq!(out[9_600], 0.0);
    }

    #[test]
    fn it_fades_in_from_a_note_and_slews_its_edges() {
        // A flat top fades in over two steps.
        let mut wave = lfo(&[(FADE, 2.0)]);
        assert!(wave.0.write_data(SHAPE, &[0.0, 1.0, 0.0]));
        let out = run(&mut wave, &playing(19_200), 12_032, &[note(0)]);
        assert_eq!(out[0], 0.0);
        assert!((out[6_016] - 0.501_333).abs() < 1e-3, "{}", out[6_016]);
        assert_eq!(out[12_000], 1.0);
        // Moved back before the note, it is whole.
        assert_eq!(run(&mut wave, &playing(64), 1, &[])[0], 1.0);
        // A square's edge takes the slew's time to fall by two thirds.
        let mut wave = lfo(&[(RATE, 2.0), (SLEW, 10.0)]);
        let square = [
            0.0, 1.0, 0.0, 0.499, 1.0, 0.0, 0.5, 0.0, 0.0, 0.999, 0.0, 0.0,
        ];
        assert!(wave.0.write_data(SHAPE, &square));
        let out = run(&mut wave, &playing(0), 12_000, &[]);
        assert_eq!(out[0], 1.0, "starts where the wave is");
        let edge = out[6_016 + 480 - 32];
        assert!((edge - math::exp(-1.0)).abs() < 0.03, "{edge}");
    }

    #[test]
    fn it_refuses_a_shape_it_cannot_read_and_keeps_its_own() {
        let mut wave = lfo(&[]).0;
        let (at, data) = write_shape([[0.0, 0.5, 0.0], [0.5, -0.5, 1.0]]);
        let data: Vec<f32> = data.iter().map(|&x| x as f32).collect();
        assert!(wave.write_data(at as usize, &data));
        for bad in [
            &[][..],
            &[0.0, 0.5],
            &[0.5, 0.5, 0.0, 0.5, 0.5, 0.0],
            &[1.0, 0.5, 0.0],
            &[0.0, 1.5, 0.0],
            &[0.0, 0.5, f32::NAN],
            &[0.0; 3 * (MAX_POINTS + 1)],
        ] {
            assert!(!wave.write_data(SHAPE, bad), "{bad:?}");
        }
        assert!(!wave.write_data(1, &data));
        assert_eq!((wave.len, wave.shape[1].value), (2, -0.5));
        let most: Vec<f32> = (0..MAX_POINTS)
            .flat_map(|i| [i as f32 / MAX_POINTS as f32, 1.0, -1.0])
            .collect();
        assert!(wave.write_data(SHAPE, &most));
    }
}
