//! B2: graphs are built off the audio thread and switched whole between
//! blocks; the old graph is dropped on the control side.
//!
//! The support allocator fails any test whose `Engine::process` or
//! `Engine::install` touches the heap.

#[path = "render/support.rs"]
mod support;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use confu_engine::{Cable, Engine, Graph, Patch, Redraw, Refused};
use confu_rt::{ring, trash};

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;
/// Blocks between edits.
const EVERY: usize = 64;

fn beat() -> Patch {
    Patch::from_json(
        include_str!("../../../examples/beat.json"),
        &confu_modules::MODULES,
    )
    .unwrap()
}

/// `next` as a live edit of `prev`: every module in both keeps running in
/// its slot, except as `moved` says (`(old, new)`) and those in `rebuilt`.
fn live(prev: &Patch, mut next: Patch, moved: &[(usize, usize)], rebuilt: &[usize]) -> Patch {
    let carry = prev
        .modules
        .iter()
        .map(|m| m.slot)
        .filter(|s| !rebuilt.contains(s))
        .filter_map(|s| match moved.iter().find(|(from, _)| *from == s) {
            Some(&pair) => Some(pair),
            None => next.modules.iter().any(|m| m.slot == s).then_some((s, s)),
        })
        .collect();
    next.carry = Some(carry);
    next
}

fn renumber(patch: &mut Patch, from: usize, to: usize) {
    let at = |s: usize| if s == from { to } else { s };
    for m in &mut patch.modules {
        m.slot = at(m.slot);
    }
    for cable in &mut patch.cables {
        *cable = match *cable {
            Cable::Audio { from: f, to: t } => Cable::Audio {
                from: (at(f.0), f.1),
                to: (at(t.0), t.1),
            },
            Cable::Events { from: f, to: t } => Cable::Events {
                from: at(f),
                to: at(t),
            },
            Cable::Notes { of, to: t } => Cable::Notes {
                of: at(of),
                to: at(t),
            },
            Cable::Control { from: f, to: t } => Cable::Control {
                from: at(f),
                to: at(t),
            },
        };
    }
}

fn touches(cable: &Cable, slot: usize) -> bool {
    match *cable {
        Cable::Audio { from, to } => from.0 == slot || to.0 == slot,
        Cable::Events { from, to }
        | Cable::Notes { of: from, to }
        | Cable::Control { from, to } => from == slot || to == slot,
    }
}

/// Live edits of the reference song: a synth moves slot, the delay is
/// rebuilt, the reverb leaves and comes back with a new tempo, and the
/// synth moves home.
fn edits() -> Vec<Patch> {
    let beat = beat();
    let mut out: Vec<Patch> = Vec::new();

    let mut next = beat.clone();
    renumber(&mut next, 7, 12);
    out.push(live(&beat, next, &[(7, 12)], &[]));

    let prev = out.last().unwrap().clone();
    out.push(live(&prev, prev.clone(), &[], &[9]));

    let prev = out.last().unwrap().clone();
    let mut next = prev.clone();
    next.modules.retain(|m| m.slot != 10);
    next.cables.retain(|c| !touches(c, 10));
    out.push(live(&prev, next, &[], &[]));

    let prev = out.last().unwrap().clone();
    let mut next = prev.clone();
    next.modules
        .extend(beat.modules.iter().filter(|m| m.slot == 10).cloned());
    next.cables
        .extend(beat.cables.iter().filter(|c| touches(c, 10)).copied());
    next.tempo = 128.0;
    out.push(live(&prev, next, &[], &[]));

    let prev = out.last().unwrap().clone();
    let mut next = prev.clone();
    renumber(&mut next, 12, 7);
    out.push(live(&prev, next, &[(12, 7)], &[]));
    out
}

fn blocks(edits: usize) -> usize {
    (edits + 1) * EVERY
}

/// The edits through [`Engine::load`], each before block `EVERY / 2 + k * EVERY`.
fn reference(edits: &[Patch]) -> Vec<f32> {
    let mut engine = Engine::with_patch(&confu_modules::MODULES, SR, BLOCK, &beat());
    engine.play();
    let mut out = Vec::new();
    let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
    for b in 0..blocks(edits.len()) {
        if b % EVERY == EVERY / 2
            && let Some(patch) = edits.get(b / EVERY)
        {
            engine.load(patch);
        }
        engine.process(&mut l, &mut r);
        out.extend_from_slice(&l);
        out.extend_from_slice(&r);
    }
    out
}

struct Done<'a>(&'a AtomicBool);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

struct Run {
    out: Vec<f32>,
    worst_install: Duration,
    dropped_on_worker: usize,
}

/// A worker stages each edit and drops what the audio thread retires; the
/// audio thread installs each graph when it is due.
fn threaded(edits: &[Patch]) -> Run {
    let mut engine = Engine::with_patch(&confu_modules::MODULES, SR, BLOCK, &beat());
    let mut stager = engine.stager();
    let (mut graphs, mut arrived) = ring::channel::<Box<Graph>>(2);
    let (mut trash, mut collector) = trash::channel::<Box<Graph>>(2);
    let total = blocks(edits.len());
    let mut out = Vec::with_capacity(total * BLOCK * 2);
    let mut worst_install = Duration::ZERO;
    // Set when the audio loop ends, even by panic, so the worker stops.
    let done = AtomicBool::new(false);
    let dropped_on_worker = std::thread::scope(|scope| {
        let done = &done;
        let worker = scope.spawn(move || {
            // The control loop: stage the next edit while there is room
            // for it, and drop whatever the audio thread retired.
            let mut pending = edits.iter().map(|patch| stager.stage(patch.clone()));
            let mut next = pending.next();
            let mut dropped = 0;
            while !done.load(Ordering::Acquire) && (next.is_some() || dropped < edits.len()) {
                if let Some(graph) = next.take() {
                    match graphs.push(graph) {
                        Ok(()) => next = pending.next(),
                        Err(back) => next = Some(back),
                    }
                }
                dropped += collector.collect();
                std::thread::yield_now();
            }
            dropped + collector.collect()
        });
        let finished = Done(done);
        engine.play();
        let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
        for b in 0..total {
            if b % EVERY == EVERY / 2 && b / EVERY < edits.len() {
                let graph = loop {
                    match arrived.pop() {
                        Some(graph) => break graph,
                        None => std::thread::yield_now(),
                    }
                };
                // A host would retry at the next block; waiting keeps the
                // edits on the reference's blocks.
                let mut graph = graph;
                loop {
                    let start = Instant::now();
                    let result = engine.install(graph, &mut trash);
                    worst_install = worst_install.max(start.elapsed());
                    match result {
                        Ok(()) => break,
                        Err(Refused::Full(back)) => graph = back,
                        Err(Refused::Stale) => panic!("the stager follows the engine"),
                    }
                    std::thread::yield_now();
                }
            }
            engine.process(&mut l, &mut r);
            out.extend_from_slice(&l);
            out.extend_from_slice(&r);
        }
        drop(finished);
        worker.join().unwrap()
    });
    Run {
        out,
        worst_install,
        dropped_on_worker,
    }
}

#[test]
fn pattern_b2_graphs_staged_on_a_worker_play_like_direct_loads() {
    let edits = edits();
    let run = threaded(&edits);
    assert_eq!(run.dropped_on_worker, edits.len());
    let expected = reference(&edits);
    assert_eq!(run.out.len(), expected.len());
    let first = run
        .out
        .iter()
        .zip(&expected)
        .position(|(a, b)| a.to_bits() != b.to_bits());
    assert_eq!(first, None, "staged installs differ from direct loads");
    assert!(run.out.iter().any(|x| x.abs() > 0.01), "the song is silent");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "timing is meaningless in debug builds")]
fn pattern_b2_an_install_fits_the_block_budget() {
    let edits = edits();
    // Best of three: scheduling noise only ever adds time.
    let worst = (0..3)
        .map(|_| threaded(&edits).worst_install)
        .min()
        .unwrap();
    println!("worst install {worst:?}");
    assert!(worst < Duration::from_micros(300), "{worst:?}");
}

/// A single-threaded host (the worklet) builds one module per block and
/// keeps rendering meanwhile.
#[test]
fn pattern_b2_staging_steps_between_blocks() {
    let edits = edits();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, SR, BLOCK, &beat());
    let mut stager = engine.stager();
    let (mut trash, mut collector) = trash::channel::<Box<Graph>>(1);
    engine.play();
    let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
    let mut out = Vec::new();
    let mut staging = None;
    let mut steps = Vec::new();
    let mut taken = 0;
    for b in 0..blocks(edits.len()) {
        if b % EVERY == 0 && b / EVERY < edits.len() {
            staging = Some(stager.begin(edits[b / EVERY].clone()));
            taken = 0;
        }
        if b % EVERY == EVERY / 2 && b / EVERY < edits.len() {
            let graph = stager.finish(staging.take().unwrap());
            steps.push(taken);
            engine.install(graph, &mut trash).unwrap();
            collector.collect();
        } else if let Some(staging) = staging.as_mut() {
            taken += usize::from(staging.step());
        }
        engine.process(&mut l, &mut r);
        out.extend_from_slice(&l);
        out.extend_from_slice(&r);
    }
    // Only new modules are built: the rebuilt delay, then the reverb.
    assert_eq!(steps, [0, 1, 0, 1, 0]);
    assert!(
        out == reference(&edits),
        "stepped installs differ from direct loads"
    );
}

#[test]
fn pattern_b2_a_graph_begun_against_another_is_refused() {
    let edits = edits();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, SR, BLOCK, &beat());
    let mut stager = engine.stager();
    let (mut trash, mut collector) = trash::channel::<Box<Graph>>(1);
    let _first = stager.stage(edits[0].clone());
    // Begun against the first edit, which never went in: slot 12 is empty.
    let second = stager.stage(edits[1].clone());
    let before = engine.order().to_vec();
    assert!(matches!(
        engine.install(second, &mut trash),
        Err(Refused::Stale)
    ));
    assert_eq!(engine.order(), before);
    assert_eq!(
        collector.collect(),
        1,
        "the refused graph goes to the trash"
    );
}

#[test]
fn pattern_b2_a_full_trash_hands_the_graph_back() {
    let edits = edits();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, SR, BLOCK, &beat());
    let mut stager = engine.stager();
    let (mut trash, mut collector) = trash::channel::<Box<Graph>>(1);
    engine
        .install(stager.stage(edits[0].clone()), &mut trash)
        .unwrap();
    let Err(Refused::Full(graph)) = engine.install(stager.stage(edits[1].clone()), &mut trash)
    else {
        panic!("the trash had no room");
    };
    assert_eq!(collector.collect(), 1);
    engine.install(graph, &mut trash).unwrap();
}

/// The support allocator fails it too when a curve touches the heap on its
/// way in.
#[test]
fn a_curve_alone_goes_in_between_blocks_and_sounds_as_a_live_load() {
    let curve = |lanes: &str| {
        let text = format!(
            "{{\"curves\":[{{\"slot\":10,\"type\":\"confu.reverb\",\
             \"modulation\":{{\"param\":\"mix\",\"seq\":4{lanes}}}}}]}}"
        );
        Redraw::from_json(&text, &confu_modules::MODULES).unwrap()
    };
    let lanes =
        |share: f32| format!(",\"lanes\":[{{\"pattern\":0,\"points\":[[0,{share},0],[8,1,0.5]]}}]");
    let patch = |lanes: &str| {
        let mut patch = beat();
        if !lanes.is_empty() {
            let text = include_str!("../../../examples/beat.json");
            let at = text.find("\"confu.reverb\"").unwrap() + "\"confu.reverb\"".len();
            let lanes = lanes.replace("{\"pattern\"", "{\"seq\":4,\"pattern\"");
            let modulation = format!(",\"modulation\":[{{\"param\":\"mix\"{lanes}}}]");
            let text = format!("{}{modulation}{}", &text[..at], &text[at..]);
            patch = Patch::from_json(&text, &confu_modules::MODULES).unwrap();
        }
        live(&beat(), patch, &[], &[])
    };
    // Drawn, moved, gone, drawn again.
    let steps = [lanes(0.0), lanes(0.4), String::new(), lanes(0.9)];
    let play = |alone: bool, steps: &[String]| {
        let mut engine = Engine::with_patch(&confu_modules::MODULES, SR, BLOCK, &beat());
        engine.play();
        let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
        let mut out = Vec::new();
        for lanes in steps {
            for _ in 0..EVERY {
                engine.process(&mut l, &mut r);
                out.extend_from_slice(&l);
                out.extend_from_slice(&r);
            }
            if alone {
                assert!(engine.redraw(&mut curve(lanes)));
            } else {
                engine.load(&patch(lanes));
            }
        }
        engine.process(&mut l, &mut r);
        out.extend_from_slice(&l);
        out
    };
    let alone = play(true, &steps);
    assert!(
        alone == play(false, &steps),
        "a curve alone differs from a load"
    );
    assert!(
        alone != play(true, &[const { String::new() }; 4]),
        "it is heard"
    );
}
