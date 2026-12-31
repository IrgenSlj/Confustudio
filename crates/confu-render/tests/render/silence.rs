//! B11: a module that says it rests may be skipped, and skipping is exact.
//! Two copies of every module hear the same sound and notes; once the first
//! says it rests, a knob turns on both, and once it rests again it is skipped
//! while the second processes silence, then both hear the same again. Their
//! outputs must stay identical to the bit. Blocks sit off the 16-frame grid
//! the modules retune on.

use crate::support;

use confu_engine::{Activity, Engine, Patch};
use confu_sdk::{
    Curve, Event, EventKind, EventQueue, Module, ModuleDescriptor, NoteId, PrepareContext,
    ProcessContext, Transport,
};

const SR: f32 = 48_000.0;
const BLOCK: usize = 100;
/// Longest a tail may ring before the module rests: a delay's repeats take
/// most of a minute to die away to exact zero.
const RING: usize = 90 * SR as usize / BLOCK;
/// Blocks skipped while resting.
const SKIPPED: usize = 40;
/// Blocks compared after waking: sound, then its tail.
const AFTER: usize = 3 * SR as usize / BLOCK;

/// Modules that rest at their defaults once their tail is out, whether the
/// transport plays or not.
const SLEEPERS: &[&str] = &[
    "confu.drums",
    "confu.kit",
    "confu.synth",
    "confu.poly",
    "confu.piano",
    "confu.strings",
    "confu.mono",
    "confu.acid",
    "confu.echo",
    "confu.reverb",
    "confu.delay",
    "confu.eq",
    "confu.compressor",
    "confu.multiband",
    "confu.ducker",
    "confu.ensemble",
    "confu.autopan",
    "confu.punch",
    "confu.distortion",
    "confu.overdrive",
    "confu.fuzz",
    "confu.saturator",
    "confu.mixer",
    "confu.master",
    "confu.limiter",
    "confu.group",
];

/// Modules that rest at their defaults only while the transport is stopped:
/// playing, they follow its clock.
const STOPPED_SLEEPERS: &[&str] = &["confu.seq"];

struct Rig {
    module: Box<dyn Module>,
    d: &'static ModuleDescriptor,
    params: Vec<f32>,
    events_out: EventQueue,
    outputs: Vec<Vec<f32>>,
    transport: Transport,
}

impl Rig {
    fn new(d: &'static ModuleDescriptor, params: &[f32]) -> Self {
        let mut module = confu_modules::create(d.id).unwrap();
        module.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: BLOCK,
        });
        module.reset(params);
        support::bind_test_sample(module.as_mut());
        Self {
            module,
            d,
            params: params.to_vec(),
            events_out: EventQueue::new(),
            outputs: vec![vec![0.0; BLOCK]; d.outputs.len()],
            transport: Transport {
                playing: true,
                sample_rate: f64::from(SR),
                ..Transport::default()
            },
        }
    }

    /// Plays or stops at the playhead, as the engine does.
    fn roll(&mut self, playing: bool) {
        let t = &mut self.transport;
        t.anchor_tick = t.position(t.frame);
        t.anchor_frame = t.frame;
        t.restarted = true;
        t.playing = playing;
    }

    fn pass_time(&mut self) {
        self.transport.frame += BLOCK as u64;
        self.transport.restarted = false;
    }

    fn process(&mut self, input: &[f32], events: &[Event]) {
        let inputs: Vec<&[f32]> = self.d.inputs.iter().map(|_| input).collect();
        let mut outputs: Vec<&mut [f32]> = self.outputs.iter_mut().map(|o| &mut o[..]).collect();
        self.events_out.clear();
        self.module.process(&mut ProcessContext {
            frames: BLOCK,
            params: &self.params,
            events,
            events_out: &mut self.events_out,
            transport: &self.transport,
            connected_inputs: (1 << self.d.inputs.len()) - 1,
            inputs: &inputs,
            outputs: &mut outputs,
        });
        self.pass_time();
    }

    fn skip(&mut self) {
        self.module.skip(&self.transport, BLOCK);
        self.pass_time();
    }

    fn bits(&self) -> Vec<u32> {
        self.outputs.iter().flatten().map(|x| x.to_bits()).collect()
    }
}

/// Blocks of sound in a phrase.
const SOUNDING: usize = 190;

/// Block `b` of a phrase: a two-note chord and a tone for 0.4 s, then
/// nothing.
fn phrase(b: usize, salt: f32) -> (Vec<f32>, Vec<Event>) {
    let sounding = b < SOUNDING;
    let input = (0..BLOCK)
        .map(|i| {
            let t = (b * BLOCK + i) as f32;
            if sounding {
                0.5 * (t * 0.031 * (1.0 + salt)).sin() + 0.2 * (t * 0.17).sin()
            } else {
                0.0
            }
        })
        .collect();
    let note = |pitch: f32, on: bool| {
        let id = NoteId((pitch * 12.0) as u32);
        Event::new(
            (b * 7 % BLOCK) as u32,
            if on {
                EventKind::NoteOn {
                    id,
                    pitch,
                    velocity: 0.8,
                }
            } else {
                EventKind::NoteOff { id, pitch }
            },
        )
    };
    let events = match b {
        0 => vec![note(salt - 1.0, true)],
        6 => vec![note(salt - 0.75, true)],
        150 => vec![note(salt - 1.0, false), note(salt - 0.75, false)],
        _ => vec![],
    };
    (input, events)
}

/// Param sets: the defaults, then seeded corners of the ranges.
fn param_sets(d: &ModuleDescriptor) -> Vec<Vec<f32>> {
    let mut sets = vec![d.params.iter().map(|p| p.default).collect::<Vec<_>>()];
    let mut seed = 0x9e37_79b9_u32 ^ d.id.len() as u32;
    for _ in 1..SETS {
        sets.push(
            d.params
                .iter()
                .map(|p| {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    let u = seed as f32 / u32::MAX as f32;
                    let v = p.min + u * (p.max - p.min);
                    p.clamp(match p.curve {
                        Curve::Stepped(_) => v.round(),
                        _ => v,
                    })
                })
                .collect(),
        );
    }
    sets
}

/// Plays a phrase until the module rests, stopping the transport after it
/// if `stops`; `None` if it never does.
fn ring_out(a: &mut Rig, stops: bool) -> Option<usize> {
    for k in 0..RING {
        if k > SOUNDING && a.module.at_rest() {
            return Some(k);
        }
        if k == SOUNDING && stops {
            a.roll(false);
        }
        let (input, events) = phrase(k, 0.0);
        a.process(&input, &events);
    }
    None
}

/// Processes silence in both until `a` rests, checking they agree; whether
/// it does.
fn settle(a: &mut Rig, b: &mut Rig, why: &str) -> bool {
    let silence = [0.0; BLOCK];
    // New params are heard first, as the engine runs a slot whose params
    // changed.
    for _ in 0..RING {
        a.process(&silence, &[]);
        b.process(&silence, &[]);
        assert_eq!(a.bits(), b.bits(), "{}: copies differ {why}", a.d.id);
        if a.module.at_rest() {
            return true;
        }
    }
    false
}

/// Param sets a module is tried at.
const SETS: usize = 4;

/// Skips a module at rest at one of its param sets, with the transport
/// playing on or stopped; the frames its tail rings, or `None` if it never
/// rests.
fn skips_exactly(d: &'static ModuleDescriptor, set: usize, stops: bool) -> Option<usize> {
    let sets = param_sets(d);
    let params = &sets[set];
    let mut a = Rig::new(d, params);
    let after = ring_out(&mut a, stops)?;
    // A second copy plays the same to the same point.
    let mut b = Rig::new(d, params);
    for k in 0..after {
        if k == SOUNDING && stops {
            b.roll(false);
        }
        let (input, events) = phrase(k, 0.0);
        b.process(&input, &events);
    }
    assert_eq!(a.bits(), b.bits(), "{}: copies differ", d.id);
    // A knob turns while it rests: it runs until it rests again.
    let turned = &sets[(set + 1) % sets.len()];
    a.params.clone_from(turned);
    b.params.clone_from(turned);
    if !settle(&mut a, &mut b, "after a knob turn") {
        // Some settings never rest (an arpeggio, a held effect): turned back,
        // it must.
        a.params.clone_from(params);
        b.params.clone_from(params);
        let rests = settle(&mut a, &mut b, "after the knob turned back");
        assert!(rests, "{} (set {set}) never rests again", d.id);
    }
    let silence = [0.0; BLOCK];
    for _ in 0..SKIPPED {
        a.skip();
        b.process(&silence, &[]);
        assert!(
            b.bits().iter().all(|&x| x == 0),
            "{} (set {set}) wrote more than +0.0 at rest",
            d.id
        );
        assert!(b.module.at_rest(), "{} (set {set}) woke on silence", d.id);
    }
    if stops {
        a.roll(true);
        b.roll(true);
    }
    for k in 0..AFTER {
        let (input, events) = phrase(k, 0.25);
        a.process(&input, &events);
        b.process(&input, &events);
        assert_eq!(
            a.bits(),
            b.bits(),
            "{} (set {set}) differs {k} blocks after waking",
            d.id
        );
    }
    Some((after - SOUNDING) * BLOCK)
}

#[test]
fn pattern_b11_skipping_a_resting_module_is_exact() {
    let runs: Vec<_> = confu_modules::REGISTRY
        .iter()
        .flat_map(|&d| (0..SETS).flat_map(move |set| [(d, set, false), (d, set, true)]))
        .collect();
    let tails = support::on_every_core(&runs, |&(d, set, stops)| skips_exactly(d, set, stops));
    let mut awake = Vec::new();
    for stops in [false, true] {
        let resting: Vec<_> = (runs.iter().zip(&tails))
            .filter(|((_, set, s), _)| *set == 0 && *s == stops)
            .filter_map(|((d, ..), tail)| Some((d.id, (*tail)?)))
            .collect();
        let more = if stops { STOPPED_SLEEPERS } else { &[] };
        for id in SLEEPERS.iter().chain(more) {
            if !resting.iter().any(|(r, _)| r == id) {
                awake.push((*id, stops));
            }
        }
        for (id, frames) in &resting {
            println!(
                "{id:<18} rests {:.2} s after its phrase (stopped: {stops})",
                *frames as f32 / SR
            );
        }
    }
    assert!(
        awake.is_empty(),
        "never rest at their defaults (name, stopped): {awake:?}"
    );
}

/// A song that stops sleeps its idle slots and wakes them when it plays
/// again, and renders the same to the bit as one that never sleeps.
#[test]
fn pattern_b11_idle_slots_sleep_in_a_song() {
    let patch = Patch::from_json(
        include_str!("../../../../examples/beat.json"),
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engines = [true, false].map(|sleeping| {
        let mut e = Engine::with_patch(&confu_modules::MODULES, SR, BLOCK, &patch);
        e.set_sleeping(sleeping);
        e
    });
    let mut mixer_slept = false;
    // Play, stop until every tail is out, play again.
    for (blocks, playing) in [
        (4 * SR as usize / BLOCK, true),
        (RING, false),
        (AFTER, true),
    ] {
        for e in &mut engines {
            if playing {
                e.play();
            } else {
                e.stop();
            }
        }
        for k in 0..blocks {
            let mut out = [[[0.0; BLOCK]; 2]; 2];
            for (e, [l, r]) in engines.iter_mut().zip(&mut out) {
                e.process(l, r);
            }
            let bits = |o: &[[f32; BLOCK]; 2]| {
                o.as_flattened()
                    .iter()
                    .map(|x| x.to_bits())
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                bits(&out[0]),
                bits(&out[1]),
                "block {k} (playing: {playing}) differs"
            );
            if !playing && k + 1 == blocks {
                let asleep = |e: &Engine, s| e.activity(s) == Some(Activity::Asleep);
                let e = &engines[0];
                mixer_slept = (0..e.slot_count()).any(|s| {
                    e.descriptor(s).is_some_and(|d| d.id == "confu.mixer") && asleep(e, s)
                });
                let e = &engines[1];
                assert!(
                    !(0..e.slot_count()).any(|s| asleep(e, s)),
                    "with sleep off every slot runs"
                );
            }
        }
    }
    assert!(mixer_slept, "the mixer stays awake in a stopped song");
}
