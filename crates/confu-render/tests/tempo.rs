//! Tempo moves while playing: the position stays continuous, every step
//! plays exactly once on the frame its tick falls on, and synced delays
//! bend smoothly instead of clicking.

mod support;

use std::sync::{Arc, Mutex};

use confu_engine::repeat::Pattern;
use confu_engine::{Engine, Patch};
use confu_sdk::{
    Block, EventKind, Family, Module, ModuleDescriptor, ModuleFactory, ModuleKind, Notch, PPQ,
    PrepareContext, ProcessContext,
};

const SR: f32 = 48_000.0;
const BLOCK: u64 = 128;

/// A knob turned up, then quick jumps (tap tempo, typed values), then a
/// long turn up from the bottom: BPM at an engine frame.
fn schedule(frame: u64) -> f64 {
    let s = frame as f64 / f64::from(SR);
    if s < 4.0 {
        120.0 + 15.0 * s
    } else if s < 6.0 {
        [180.0, 75.0, 240.0, 60.0][(s * 4.0) as usize % 4]
    } else {
        60.0 + 35.0 * (s - 6.0)
    }
}

static PROBE: ModuleDescriptor = ModuleDescriptor {
    id: "test.probe",
    name: "Probe",
    version: 1,
    kind: ModuleKind::Instrument,
    params: &[],
    inputs: &[],
    outputs: &[],
    block: Block {
        family: Family::Sound,
        input: Some(Notch::Events),
        output: None,
        controls: &[],
        pages: &[],
    },
};

type Log = Arc<Mutex<Vec<(u64, f32)>>>;

/// Logs every note start as (engine frame, pitch).
struct Probe(Log);

impl Module for Probe {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &PROBE
    }
    fn prepare(&mut self, _: &PrepareContext) {}
    fn reset(&mut self, _: &[f32]) {}
    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let mut log = self.0.lock().unwrap();
        for e in ctx.events {
            if let EventKind::NoteOn {
                pitch, velocity, ..
            } = e.kind
                && velocity > 0.0
            {
                log.push((ctx.transport.frame + u64::from(e.offset), pitch));
            }
        }
    }
}

struct Probed(Log, &'static [&'static ModuleDescriptor]);

impl ModuleFactory for Probed {
    fn descriptors(&self) -> &'static [&'static ModuleDescriptor] {
        self.1
    }
    fn create(&self, id: &str) -> Option<Box<dyn Module>> {
        if id == PROBE.id {
            return Some(Box::new(Probe(self.0.clone())));
        }
        confu_modules::create(id)
    }
}

/// Plays `patch` (whose modules may include `test.probe`) in one-frame
/// calls for `seconds`, setting the scheduled tempo every block. `start`
/// runs after play. Returns the position at each frame and the note starts
/// the probe heard.
fn glide(
    patch: &str,
    seconds: u64,
    start: impl FnOnce(&mut Engine),
) -> (Vec<f64>, Vec<(u64, f32)>) {
    // Reserved and locked once, so the probe neither grows its log nor
    // creates its lock (lazily allocated on some platforms) inside process.
    let log = Log::new(Mutex::new(Vec::with_capacity(1 << 16)));
    drop(log.lock());
    let all = [confu_modules::REGISTRY, &[&PROBE]].concat();
    let factory: &'static Probed = Box::leak(Box::new(Probed(log.clone(), all.leak())));
    let patch = Patch::from_json(patch, factory).unwrap();
    let mut engine = Engine::with_patch(factory, SR, BLOCK as usize, &patch);
    engine.play();
    start(&mut engine);
    let frames = seconds * SR as u64;
    let mut ticks = Vec::with_capacity(frames as usize);
    let (mut l, mut r) = ([0.0], [0.0]);
    for frame in 0..frames {
        if frame % BLOCK == 0 {
            engine.set_tempo(schedule(frame));
        }
        ticks.push(engine.position());
        engine.process(&mut l, &mut r);
    }
    let heard = log.lock().unwrap().clone();
    (ticks, heard)
}

/// Where each `(tick, pitch)` must play: the first frame at or after it.
fn on_frames(ticks: &[f64], lines: impl Iterator<Item = (f64, f32)>) -> Vec<(u64, f32)> {
    let last = ticks[ticks.len() - 1];
    lines
        .take_while(|&(t, _)| t <= last)
        .map(|(t, pitch)| (ticks.partition_point(|&x| x < t) as u64, pitch))
        .collect()
}

/// Every expected note once, each exactly on its frame.
fn assert_heard(heard: &[(u64, f32)], want: &[(u64, f32)]) {
    let wrong = heard
        .iter()
        .zip(want)
        .position(|(g, e)| g.0 != e.0 || (g.1 - e.1).abs() > 1e-6);
    assert!(
        heard.len() == want.len() && wrong.is_none(),
        "heard {} notes for {}; first mismatch at {:?}: heard {:?}, want {:?}",
        heard.len(),
        want.len(),
        wrong,
        wrong.map(|i| heard[i]),
        wrong.map(|i| want[i]),
    );
}

#[test]
fn perform_tempo_glide_plays_every_step_once_on_its_frame() {
    // Sixteen steps, each pitched by its index, so a note names its step.
    let steps: Vec<String> = (0..16)
        .map(|k| format!("[{k}, {}, 1.0]", f64::from(k) / 24.0))
        .collect();
    let (ticks, heard) = glide(
        &format!(
            r#"{{"tempo": 120, "modules": [
                {{"slot": 0, "type": "confu.seq", "data": [{}]}},
                {{"slot": 1, "type": "test.probe"}}],
            "cables": [{{"from": [0, "events"], "to": [1, "events"]}}]}}"#,
            steps.join(",")
        ),
        10,
        |_| {},
    );

    // The position never jumps: each frame advances by the old or the new
    // tempo's step.
    let step = |f: u64| schedule(f - f % BLOCK) * PPQ / (60.0 * f64::from(SR));
    for f in 1..ticks.len() as u64 {
        let d = ticks[f as usize] - ticks[f as usize - 1];
        let (lo, hi) = (step(f - 1).min(step(f)), step(f - 1).max(step(f)));
        assert!(
            d >= lo * (1.0 - 1e-9) && d <= hi * (1.0 + 1e-9),
            "frame {f}: advanced {d} ticks, tempo step {lo}..{hi}"
        );
    }

    let st = PPQ / 4.0;
    let want = on_frames(
        &ticks,
        (0..).map(|k: u64| (k as f64 * st, (k % 16) as f32 / 24.0)),
    );
    assert_heard(&heard, &want);
}

#[test]
fn perform_tempo_glide_repeats_a_held_note_once_per_line() {
    let (ticks, heard) = glide(
        r#"{"tempo": 120, "modules": [{"slot": 0, "type": "test.probe"}]}"#,
        10,
        |engine| {
            engine.set_repeat(0, 240.0, Pattern::Repeat);
            engine.note(0, true, 0.0, 1.0);
        },
    );
    // The press, then every grid line after the guard.
    let want = on_frames(
        &ticks,
        core::iter::once((0.0, 0.0)).chain((1..).map(|k: u64| (k as f64 * 240.0, 0.0))),
    );
    assert_heard(&heard, &want);
}

/// Peak second difference: a click shows as a spike far above what a
/// smooth tone reaches.
fn roughness(x: &[f32]) -> f32 {
    x.windows(3)
        .map(|w| (w[0] - 2.0 * w[1] + w[2]).abs())
        .fold(0.0, f32::max)
}

/// A 220 Hz sine through a synced delay, wet only, with the tempo held or
/// turned by `glide` BPM per second from 120.
fn delayed_sine(effect: &str, params: &str, glide: f64) -> Vec<f32> {
    let patch = Patch::from_json(
        &format!(
            r#"{{"tempo": 120, "modules": [
                {{"slot": 0, "type": "confu.osc", "params": {{"freq": 220, "waveform": 3}}}},
                {{"slot": 1, "type": "{effect}", "params": {params}}}],
            "cables": [{{"from": [0, "out"], "to": [1, "l"]}},
                       {{"from": [0, "out"], "to": [1, "r"]}}],
            "output": [1, "l", "r"]}}"#
        ),
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, SR, BLOCK as usize, &patch);
    engine.play();
    let frames = 6 * SR as usize;
    let mut out = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    for (i, (l, r)) in out
        .chunks_mut(BLOCK as usize)
        .zip(right.chunks_mut(BLOCK as usize))
        .enumerate()
    {
        let s = (i as u64 * BLOCK) as f64 / f64::from(SR);
        if s > 1.0 {
            engine.set_tempo(120.0 + glide * (s - 1.0));
        }
        engine.process(l, r);
    }
    out.split_off(SR as usize)
}

#[test]
fn perform_tempo_glide_bends_synced_delays_without_clicks() {
    for (effect, params) in [
        (
            "confu.delay",
            r#"{"feedback": 0, "mix": 1, "dry": 0, "tone": 20000}"#,
        ),
        ("confu.echo", r#"{"intensity": 0, "dry": 0}"#),
    ] {
        let held = roughness(&delayed_sine(effect, params, 0.0));
        for glide in [5.0, -5.0, 20.0] {
            let turned = roughness(&delayed_sine(effect, params, glide));
            println!("{effect} {glide:+} BPM/s: roughness {turned:.2e}, held {held:.2e}");
            assert!(
                turned <= 1.25 * held,
                "{effect} at {glide:+} BPM/s: roughness {turned} against {held} held"
            );
        }
    }
}
