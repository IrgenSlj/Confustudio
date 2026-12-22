//! Realtime safety: `process` must never allocate or free.
//!
//! The support allocator counts heap calls made by the current thread while
//! counting is switched on. Other tests in this binary run on other threads
//! and are not counted.

use crate::support::heap_calls_in as allocations_in;
use confu_engine::{DEFAULT_MAX_BLOCK, Engine, Patch};
use confu_sdk::{
    Block, Event, EventKind, EventQueue, Family, Module, ModuleDescriptor, ModuleFactory,
    ModuleKind, PrepareContext, ProcessContext, Transport,
};

#[test]
fn the_counter_catches_allocations() {
    // Guards the guard: if counting silently broke, the tests below would
    // pass vacuously.
    let count = allocations_in(|| {
        std::hint::black_box(vec![0u8; 64]);
    });
    assert!(count >= 1);
}

static LEAKY: ModuleDescriptor = ModuleDescriptor {
    id: "test.leaky",
    name: "Leaky",
    version: 1,
    kind: ModuleKind::Instrument,
    params: &[],
    inputs: &[],
    outputs: &[],
    block: Block {
        family: Family::Sound,
        input: None,
        output: None,
        controls: &[],
        pages: &[],
    },
};

/// Allocates on every block: what the heap guard exists to catch.
struct Leaky;

impl Module for Leaky {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &LEAKY
    }
    fn prepare(&mut self, _: &PrepareContext) {}
    fn reset(&mut self, _: &[f32]) {}
    fn process(&mut self, _: &mut ProcessContext<'_, '_>) {
        std::hint::black_box(Vec::<u8>::with_capacity(16));
    }
}

struct LeakyFactory;

impl ModuleFactory for LeakyFactory {
    fn descriptors(&self) -> &'static [&'static ModuleDescriptor] {
        static ALL: [&ModuleDescriptor; 1] = [&LEAKY];
        &ALL
    }
    fn create(&self, id: &str) -> Option<Box<dyn Module>> {
        (id == LEAKY.id).then(|| Box::new(Leaky) as Box<dyn Module>)
    }
}

/// B1: every render test binary runs the engine under the heap guard, so a
/// module that allocates fails whichever test plays it.
#[test]
#[should_panic(expected = "Engine::process touched the heap")]
fn pattern_b1_the_heap_guard_fails_an_allocating_module() {
    let patch = Patch::from_json(
        r#"{"modules": [{"slot": 0, "type": "test.leaky"}]}"#,
        &LeakyFactory,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&LeakyFactory, 48_000.0, DEFAULT_MAX_BLOCK, &patch);
    let (mut left, mut right) = ([0.0; 64], [0.0; 64]);
    engine.process(&mut left, &mut right);
}

#[test]
fn a_full_song_renders_without_allocating() {
    let patch = confu_engine::Patch::from_json(BEAT, &confu_modules::MODULES).unwrap();
    let mut engine =
        Engine::with_patch(&confu_modules::MODULES, 48_000.0, DEFAULT_MAX_BLOCK, &patch);
    engine.play();
    let mut left = vec![0.0; 48_000];
    let mut right = vec![0.0; 48_000];
    let mut ops = confu_engine::protocol::Encoder::default();
    ops.set_param(6, 3, 2_000.0)
        .note(7, true, 0.5, 1.0)
        .tempo(140.0)
        .write_data(0, 3, &[0.0, 1.0, 1.0, 0.0, 0.5])
        .seek(0.0);
    let mut cut = confu_engine::protocol::Encoder::default();
    cut.silence();
    let count = allocations_in(|| {
        // 16 s at 120 BPM: eight bars, with host control traffic.
        for second in 0..16 {
            if second == 8 {
                confu_engine::protocol::apply(&mut engine, &ops.bytes).unwrap();
            }
            engine.process(&mut left, &mut right);
        }
        engine.stop();
        engine.process(&mut left, &mut right);
        // A second Stop cuts the tails the first let ring.
        confu_engine::protocol::apply(&mut engine, &cut.bytes).unwrap();
        engine.process(&mut left, &mut right);
    });
    assert_eq!(count, 0, "the engine allocated {count} times");
    let peak = left
        .iter()
        .chain(&right)
        .fold(0.0_f32, |m, v| m.max(v.abs()));
    assert!(peak < 1e-6, "a tail rang on after the cut: {peak}");
}

const BEAT: &str = include_str!("../../../../examples/beat.json");

/// Two bars in song mode, one per pattern, so the cutoff follows one lane
/// and then switches to the other.
#[test]
fn modulation_evaluates_without_allocating() {
    let patch = confu_engine::Patch::from_json(
        r#"{"modules": [
            {"slot": 0, "type": "confu.seq", "params": {"song": 1},
             "data": [[0, 0, 1, 1, 0, 0.5], [8, 5, 1, 1, 0, 0.5], [68, 3, 1, 1, 0, 0.5],
                      [8192, 0, 1], [8193, 1, 1]]},
            {"slot": 1, "type": "confu.synth", "modulation": [
                {"param": "cutoff", "seq": 0, "lanes": [
                    {"pattern": 0, "points": [[0, 0.1, 0], [8, 0.9, 0.5]]},
                    {"pattern": 1, "points": [[0, 0.7, 0], [12, 0.2, -0.5]]}],
                 "sources": [{"from": [3, "out"], "amount": 0.2}]}
            ]},
            {"slot": 2, "type": "confu.synth"},
            {"slot": 3, "type": "confu.lfo", "params": {"rate": 4, "restart": 2}}
        ],
        "cables": [{"from": [0, "events"], "to": [1, "events"]}, {"from": [0, "events"], "to": [3, "events"]}],
        "output": [1, "out"]}"#, &confu_modules::MODULES)
    .unwrap();
    let mut engine =
        Engine::with_patch(&confu_modules::MODULES, 48_000.0, DEFAULT_MAX_BLOCK, &patch);
    engine.play();
    let mut left = vec![0.0; 48_000];
    let mut right = vec![0.0; 48_000];
    let count = allocations_in(|| {
        for _ in 0..4 {
            engine.process(&mut left, &mut right);
            assert!(
                engine
                    .output_buffer(2, 0)
                    .unwrap()
                    .iter()
                    .all(|&x| x == 0.0)
            );
        }
    });
    assert_eq!(count, 0, "modulation allocated {count} times");
}

#[test]
fn every_module_processes_and_resets_without_allocating() {
    for descriptor in confu_modules::REGISTRY {
        let mut module = confu_modules::create(descriptor.id).unwrap();
        module.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: DEFAULT_MAX_BLOCK,
        });
        let params: Vec<f32> = descriptor.params.iter().map(|p| p.default).collect();
        module.reset(&params);
        crate::support::bind_test_sample(module.as_mut());

        let mut outputs_storage: Vec<Vec<f32>> = descriptor
            .outputs
            .iter()
            .map(|_| vec![0.0; DEFAULT_MAX_BLOCK])
            .collect();
        let tone: Vec<f32> = (0..DEFAULT_MAX_BLOCK)
            .map(|i| (i as f32 * 0.05).sin())
            .collect();
        let inputs: Vec<&[f32]> = descriptor.inputs.iter().map(|_| &tone[..]).collect();
        let mut outputs: Vec<&mut [f32]> = outputs_storage.iter_mut().map(|b| &mut b[..]).collect();
        let mut events_out = EventQueue::new();
        let notes = [
            Event::new(
                3,
                EventKind::NoteOn {
                    id: confu_sdk::NoteId(0),
                    pitch: 0.0,
                    velocity: 1.0,
                },
            ),
            Event::new(
                90,
                EventKind::NoteOff {
                    id: confu_sdk::NoteId(0),
                    pitch: 0.0,
                },
            ),
        ];

        let count = allocations_in(|| {
            for block in 0..375_u64 {
                let transport = Transport {
                    playing: true,
                    frame: block * DEFAULT_MAX_BLOCK as u64,
                    ..Transport::default()
                };
                events_out.clear();
                let mut ctx = confu_sdk::ProcessContext {
                    connected_inputs: 0,
                    frames: DEFAULT_MAX_BLOCK,
                    params: &params,
                    events: if block % 10 == 0 { &notes } else { &[] },
                    events_out: &mut events_out,
                    transport: &transport,
                    inputs: &inputs,
                    outputs: &mut outputs,
                };
                module.process(&mut ctx);
            }
            // A Silence record resets every module on the audio thread.
            module.reset(&params);
        });
        assert_eq!(count, 0, "{} allocated {count} times", descriptor.id);
    }
}
