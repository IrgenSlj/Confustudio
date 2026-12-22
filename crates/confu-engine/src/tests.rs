#![cfg(test)]

use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

/// Wraps a real module and spoils one sample of its last output on
/// demand: 1 NaN, 2 infinity, 3 a runaway level.
struct Poison {
    inner: Box<dyn Module>,
    mode: Arc<AtomicU32>,
}

impl Module for Poison {
    fn descriptor(&self) -> &'static confu_sdk::ModuleDescriptor {
        self.inner.descriptor()
    }
    fn prepare(&mut self, ctx: &confu_sdk::PrepareContext) {
        self.inner.prepare(ctx);
    }
    fn reset(&mut self, params: &[f32]) {
        self.inner.reset(params);
    }
    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        self.inner.process(ctx);
        let bad = match self.mode.load(Ordering::Relaxed) {
            1 => f32::NAN,
            2 => f32::INFINITY,
            3 => RUNAWAY * 10.0,
            _ => return,
        };
        if let Some(out) = ctx.outputs.last_mut() {
            let k = out.len() / 2;
            out[k] = bad;
        }
    }
    fn latency_frames(&self) -> usize {
        self.inner.latency_frames()
    }
}

/// Wraps a real module: plays 0.5 on every output while `loud` is set,
/// and is at rest otherwise, as a tail that ends inside a block is.
struct Burst {
    inner: Box<dyn Module>,
    loud: Arc<AtomicU32>,
}

impl Module for Burst {
    fn descriptor(&self) -> &'static confu_sdk::ModuleDescriptor {
        self.inner.descriptor()
    }
    fn prepare(&mut self, ctx: &confu_sdk::PrepareContext) {
        self.inner.prepare(ctx);
    }
    fn reset(&mut self, params: &[f32]) {
        self.inner.reset(params);
    }
    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        self.inner.process(ctx);
        if self.loud.load(Ordering::Relaxed) == 1 {
            ctx.outputs.iter_mut().for_each(|o| o.fill(0.5));
        }
    }
    fn at_rest(&self) -> bool {
        self.loud.load(Ordering::Relaxed) == 0
    }
}

/// Records the transport of every block it processes.
struct Listener {
    inner: Box<dyn Module>,
    heard: Arc<std::sync::Mutex<Vec<Transport>>>,
}

impl Module for Listener {
    fn descriptor(&self) -> &'static confu_sdk::ModuleDescriptor {
        self.inner.descriptor()
    }
    fn prepare(&mut self, ctx: &confu_sdk::PrepareContext) {
        self.inner.prepare(ctx);
    }
    fn reset(&mut self, params: &[f32]) {
        self.inner.reset(params);
    }
    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        self.heard.lock().unwrap().push(*ctx.transport);
        self.inner.process(ctx);
    }
    fn at_rest(&self) -> bool {
        self.inner.at_rest()
    }
}

#[test]
fn a_sleeping_slot_wakes_to_hear_every_transport_change() {
    let patch = Patch::from_json(
        r#"{"modules": [{"slot": 0, "type": "confu.overdrive"}], "output": [0, "l", "r"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::new(&confu_modules::MODULES, 48_000.0, 128);
    engine.load(&patch);
    engine.set_sleeping(true);
    let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
    let s = engine.slot_mut(0).unwrap();
    let inner = core::mem::replace(
        &mut s.module,
        confu_modules::create("confu.overdrive").unwrap(),
    );
    s.module = Box::new(Listener {
        inner,
        heard: heard.clone(),
    });
    let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
    let mut block = |engine: &mut Engine| engine.process(&mut l, &mut r);
    // On the first block a seek to where the transport already is
    // changes nothing but the restart.
    engine.seek(0.0);
    block(&mut engine);
    assert!(heard.lock().unwrap().last().unwrap().restarted);
    block(&mut engine);
    assert_eq!(engine.activity(0), Some(Activity::Asleep));

    type Change = (&'static str, fn(&mut Engine));
    let changes: [Change; 4] = [
        ("tempo", |e| e.set_tempo(140.0)),
        ("play", Engine::play),
        ("seek", |e| e.seek(1920.0)),
        ("stop", Engine::stop),
    ];
    for (name, change) in changes {
        change(&mut engine);
        let now = engine.transport;
        heard.lock().unwrap().clear();
        block(&mut engine);
        let heard_now = heard.lock().unwrap().first().copied();
        assert_eq!(
            heard_now.map(|t| (t.playing, t.tempo, t.anchor_tick)),
            Some((now.playing, now.tempo, now.anchor_tick)),
            "{name}: the slot hears the change"
        );
        block(&mut engine);
        assert_eq!(
            engine.activity(0),
            Some(Activity::Asleep),
            "{name}: then sleeps"
        );
    }
}

#[test]
fn a_slot_is_silent_from_its_first_sleeping_block() {
    let patch = Patch::from_json(
        r#"{"modules": [{"slot": 0, "type": "confu.overdrive"}], "output": [0, "l", "r"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::new(&confu_modules::MODULES, 48_000.0, 128);
    engine.load(&patch);
    engine.set_sleeping(true);
    let loud = Arc::new(AtomicU32::new(1));
    let s = engine.slot_mut(0).unwrap();
    let inner = core::mem::replace(
        &mut s.module,
        confu_modules::create("confu.overdrive").unwrap(),
    );
    s.module = Box::new(Burst {
        inner,
        loud: loud.clone(),
    });
    let (l, _) = block(&mut engine);
    assert!(l.iter().all(|&x| x == 0.5));
    loud.store(0, Ordering::Relaxed);
    let (l, r) = block(&mut engine);
    assert_eq!(engine.activity(0), Some(Activity::Asleep));
    assert!(
        l.iter().chain(&r).all(|&x| x == 0.0),
        "the last block repeats"
    );
}

/// Wraps a real module and emits `count` notes in every block.
struct Flood {
    inner: Box<dyn Module>,
    count: Arc<AtomicU32>,
}

impl Module for Flood {
    fn descriptor(&self) -> &'static confu_sdk::ModuleDescriptor {
        self.inner.descriptor()
    }
    fn prepare(&mut self, ctx: &confu_sdk::PrepareContext) {
        self.inner.prepare(ctx);
    }
    fn reset(&mut self, params: &[f32]) {
        self.inner.reset(params);
    }
    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        self.inner.process(ctx);
        for k in 0..self.count.load(Ordering::Relaxed) {
            let kind = EventKind::NoteOn {
                id: NoteId(k),
                pitch: 0.0,
                velocity: 1.0,
            };
            ctx.events_out.push(Event::new(0, kind));
        }
    }
}

#[test]
fn events_beyond_a_full_queue_count_as_dropped() {
    // A sequencer, wrapped to flood, into a synth. Queues hold 256.
    let patch = Patch::from_json(
        r#"{"modules": [{"slot": 0, "type": "confu.seq"}, {"slot": 1, "type": "confu.synth"}],
        "cables": [{"from": [0, "events"], "to": [1, "events"]}],
        "output": [1, "out"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::new(&confu_modules::MODULES, 48_000.0, 128);
    engine.load(&patch);
    let count = Arc::new(AtomicU32::new(300));
    let s = engine.slot_mut(0).unwrap();
    let inner = core::mem::replace(&mut s.module, confu_modules::create("confu.seq").unwrap());
    s.module = Box::new(Flood {
        inner,
        count: count.clone(),
    });
    block(&mut engine);
    assert_eq!(engine.dropped_events(), 44, "the source's own queue");
    // 100 host notes and the source's 200 overflow the synth's input.
    count.store(200, Ordering::Relaxed);
    for k in 0..100 {
        assert!(engine.note(1, true, k as f32 / 12.0, 1.0));
    }
    block(&mut engine);
    assert_eq!(engine.dropped_events(), 88, "the synth's input");
    assert_eq!(engine.counters().dropped_events, 88);
}

/// An oscillator into an overdrive, with the slot `poisoned` wrapped.
fn guarded(poisoned: usize) -> (Engine, Arc<AtomicU32>) {
    let patch = Patch::from_json(
        r#"{"modules": [
            {"slot": 0, "type": "confu.osc", "params": {"freq": 220, "level": 0.3}},
            {"slot": 1, "type": "confu.overdrive"}],
        "cables": [{"from": [0, "out"], "to": [1, "l"]}, {"from": [0, "out"], "to": [1, "r"]}],
        "output": [1, "l", "r"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::new(&confu_modules::MODULES, 48_000.0, 128);
    engine.load(&patch);
    let mode = Arc::new(AtomicU32::new(0));
    let s = engine.slot_mut(poisoned).unwrap();
    let id = s.module.descriptor().id;
    let spare = confu_modules::create(id).unwrap();
    let inner = core::mem::replace(&mut s.module, spare);
    s.module = Box::new(Poison {
        inner,
        mode: mode.clone(),
    });
    (engine, mode)
}

fn block(engine: &mut Engine) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
    engine.process(&mut l, &mut r);
    (l, r)
}

#[test]
fn an_insert_that_makes_bad_audio_switches_off_and_passes_its_input() {
    for bad in [1, 2, 3] {
        let (mut engine, mode) = guarded(1);
        let latency = engine.slot(1).unwrap().module.latency_frames();
        assert!(latency > 0, "the overdrive oversamples");
        block(&mut engine);
        let mut past = engine.slot(0).unwrap().outputs[0][..128].to_vec();
        assert_eq!(engine.trips(), 0);
        engine.take_peak(1);
        mode.store(bad, Ordering::Relaxed);
        let mut dry_peak = 0.0f32;
        for _ in 0..3 {
            // The trip block and the blocks after it are the dry input,
            // bit for bit, from the block's first sample, late by the
            // pedal's own latency so the timing never jumps (B5).
            let (l, r) = block(&mut engine);
            let dry = &engine.slot(0).unwrap().outputs[0][..128];
            dry_peak = dry.iter().fold(dry_peak, |m, x| m.max(x.abs()));
            past.extend_from_slice(dry);
            let late = &past[past.len() - 128 - latency..past.len() - latency];
            assert_eq!((&l[..], &r[..]), (late, late), "mode {bad}");
        }
        assert_eq!(engine.trips(), 1, "a switched-off pedal stops running");
        assert_eq!(engine.counters().trips, 1);
        assert!(engine.take_trip(1));
        assert!(!engine.take_trip(1) && !engine.take_trip(0));
        assert_eq!(
            engine.take_peak(1)[0],
            dry_peak,
            "the meter reads the dry input"
        );
        mode.store(0, Ordering::Relaxed);
        assert!(engine.set_bypass(1, BypassMode::Active));
        for _ in 0..8 {
            let (l, _) = block(&mut engine);
            assert!(l.iter().all(|x| x.is_finite()));
        }
        let (l, _) = block(&mut engine);
        assert_ne!(
            &l[..],
            &engine.slot(0).unwrap().outputs[0][..128],
            "it plays again"
        );
        assert_eq!(engine.trips(), 1);
    }
}

#[test]
fn a_source_that_makes_bad_audio_restores_clean_params_and_holds_silent() {
    let (mut engine, mode) = guarded(0);
    let level = engine
        .slot(0)
        .unwrap()
        .module
        .descriptor()
        .param_index("level")
        .unwrap();
    // 2.1 s at level 0.3 make it clean; then a fresh move to 0.9 faults.
    for _ in 0..788 {
        block(&mut engine);
    }
    assert!(engine.set_param(0, level, 0.9));
    block(&mut engine);
    mode.store(3, Ordering::Relaxed);
    let source = |e: &Engine| e.slot(0).unwrap().outputs[0][..128].to_vec();
    block(&mut engine);
    assert!(source(&engine).iter().all(|&x| x == 0.0));
    assert_eq!(engine.trips(), 1);
    assert!(engine.take_trip(0) && !engine.take_trip(1));
    assert_eq!(
        engine.slot(0).unwrap().params[level],
        0.3,
        "clean params are back"
    );
    assert_eq!(engine.clean_params(0)[level], 0.3);
    mode.store(0, Ordering::Relaxed);
    // Silent for 0.5 s (188 blocks of 128 at 48 kHz), checked, no retry.
    for _ in 0..188 {
        block(&mut engine);
        assert!(source(&engine).iter().all(|&x| x == 0.0));
    }
    let (l, _) = block(&mut engine);
    assert!(source(&engine).iter().any(|&x| x != 0.0) && l.iter().all(|x| x.is_finite()));
    // The hold did not run the module: it starts again from its reset.
    let (mut fresh, _) = guarded(0);
    block(&mut fresh);
    assert_eq!(
        source(&engine),
        source(&fresh),
        "resumes from its reset state"
    );
    assert_eq!(engine.trips(), 1);
    // A second fault within 2 s of waking falls back to the defaults.
    mode.store(3, Ordering::Relaxed);
    block(&mut engine);
    let default = engine.slot(0).unwrap().module.descriptor().params[level].default;
    assert_eq!(engine.slot(0).unwrap().params[level], default);
}

#[test]
fn a_fault_within_two_seconds_of_waking_falls_back_to_the_defaults() {
    // Faults `after` frames past the first block that runs after a hold.
    let level_after_fault = |after: u64| {
        let (mut engine, mode) = guarded(0);
        let level = engine.descriptor(0).unwrap().param_index("level").unwrap();
        // 2.1 s at the patch's 0.3 make it clean; then a fault holds.
        for _ in 0..788 {
            block(&mut engine);
        }
        mode.store(3, Ordering::Relaxed);
        block(&mut engine);
        mode.store(0, Ordering::Relaxed);
        for _ in 0..188 {
            block(&mut engine);
        }
        let woke = engine.frame();
        while engine.frame() < woke + after {
            block(&mut engine);
        }
        mode.store(3, Ordering::Relaxed);
        block(&mut engine);
        (
            engine.slot(0).unwrap().params[level],
            engine.descriptor(0).unwrap().params[level].default,
        )
    };
    // 2 s are 96000 frames: the last block inside starts 128 before.
    let (inside, default) = level_after_fault(96_000 - 128);
    assert_eq!(inside, default);
    let (outside, default) = level_after_fault(96_000);
    assert!(outside == 0.3 && default != 0.3, "the clean params");
}

#[test]
fn bar_cues_share_the_anchored_sample_clock_across_seek_and_tempo_change() {
    let mut engine = Engine::new(&confu_modules::MODULES, 400.0, 128);
    let render = |engine: &mut Engine, n: usize| {
        engine.process(&mut [0.0; 8][..n], &mut [0.0; 8][..n]);
        engine.last_bar_offset(n)
    };
    engine.set_tempo(100.0); // 4 ticks per sample.
    engine.seek(3_821.0);
    engine.play();
    assert_eq!(render(&mut engine, 3), None);
    engine.set_tempo(125.0); // 5 ticks per sample, starting at tick 3833.
    assert_eq!(render(&mut engine, 2), None);
    assert_eq!(render(&mut engine, 2), Some(0));
    assert_eq!(render(&mut engine, 2), None);
    engine.seek(7_680.0);
    assert_eq!(render(&mut engine, 1), Some(0));
    engine.stop();
    engine.seek(0.0);
    assert_eq!(render(&mut engine, 1), None);
    engine.play();
    assert_eq!(render(&mut engine, 1), Some(0));
}

#[test]
fn a_count_in_starts_playback_on_its_exact_frame_for_any_block_size() {
    // 120 BPM at 48 kHz: four beats are 96000 frames.
    for block in [1, 37, 128, 1000] {
        let mut engine = Engine::new(&confu_modules::MODULES, 48_000.0, block);
        engine.process(&mut vec![0.0; 77], &mut vec![0.0; 77]);
        engine.count_in(4);
        assert!(engine.counting_in());
        let mut clicked = 0;
        let mut started = None;
        let (mut l, mut r) = (vec![0.0; block], vec![0.0; block]);
        while engine.frame() < 77 + 100_000 {
            let before = engine.frame();
            engine.process(&mut l, &mut r);
            clicked += engine.click_buffer()[..block]
                .iter()
                .filter(|x| **x != 0.0)
                .count();
            assert!(l.iter().chain(&r).all(|x| *x == 0.0), "click leaked");
            if started.is_none() && engine.playing() {
                // The block where play began; the anchor is its frame.
                started = Some((before, engine.transport.anchor_frame));
            }
        }
        let (_, anchor) = started.expect("playback started");
        assert_eq!(anchor, 77 + 96_000, "block {block}");
        assert!(!engine.counting_in());
        assert!(
            clicked > 4 * 1_000,
            "block {block}: {clicked} click samples"
        );
    }
}

#[test]
fn a_note_just_before_the_count_in_downbeat_records_on_step_one() {
    let patch = Patch::from_json(
        r#"{"tempo":120,"modules":[{"slot":0,"type":"confu.seq"}],"cables":[]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    engine.count_in(4);
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    while !engine.playing() || engine.frame() < 96_000 + 24_000 {
        engine.process(&mut l, &mut r);
    }
    // An eighth at 120 BPM is 12000 frames.
    assert_eq!(engine.record_target(0, 96_000 - 12_000), Some((0, 0)));
    assert_eq!(engine.record_target(0, 96_000 - 12_001), None);
    assert_eq!(engine.record_target(0, 96_000 + 100), Some((0, 0)));
}

#[test]
fn repeat_hits_hand_back_whole_chords_when_the_buffer_fills() {
    let patch = Patch::from_json(
        r#"{"tempo":120,"modules":[{"slot":0,"type":"confu.seq"},
            {"slot":1,"type":"confu.osc"}],"cables":[]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    assert!(engine.set_repeat(1, (confu_sdk::PPQ / 4.0) as f32, repeat::Pattern::Repeat));
    engine.play();
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    engine.process(&mut l, &mut r);
    let since = engine.frame();
    for pitch in [0.0, 0.25, 0.5] {
        engine.note(1, true, pitch, 0.8);
    }
    while engine.frame() < 6_000 * 8 {
        engine.process(&mut l, &mut r);
    }
    // Seven lines of three notes, polled four at a time.
    let mut out = [RecordedHit::default(); 4];
    let (mut last, mut found) = (since, Vec::new());
    loop {
        let n = engine.repeat_hits(1, 0, last, &mut out);
        if n == 0 {
            break;
        }
        assert_eq!(n, 3, "a chord comes back whole");
        last = out[n - 1].hit.frame;
        found.extend(out[..n].iter().map(|h| h.hit.frame));
    }
    assert_eq!(found.len(), 21);
    assert!(found.chunks(3).all(|c| c[0] == c[1] && c[1] == c[2]));
    // A buffer that fills on a chord boundary is handed back whole.
    let mut out = [RecordedHit::default(); 6];
    let (mut last, mut counts) = (since, Vec::new());
    loop {
        let n = engine.repeat_hits(1, 0, last, &mut out);
        if n == 0 {
            break;
        }
        last = out[n - 1].hit.frame;
        counts.push(n);
    }
    assert_eq!(counts, [6, 6, 6, 3]);
}

#[test]
fn repeat_hits_wait_half_a_second_for_an_undecided_step() {
    // Repeats played while stopped fall before the sequencer's first
    // step: none records. Within half a second of the newest frame a
    // hit without a step may still get one, so the list stops there.
    let patch = Patch::from_json(
        r#"{"tempo":120,"modules":[{"slot":0,"type":"confu.seq"},
            {"slot":1,"type":"confu.osc"}],"cables":[]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    assert!(engine.set_repeat(1, (confu_sdk::PPQ / 4.0) as f32, repeat::Pattern::Repeat));
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    engine.note(1, true, 0.5, 0.8);
    while engine.repeat_logged < 3 {
        engine.process(&mut l, &mut r);
    }
    let stopped = engine.repeat_log[2].frame;
    engine.play();
    let mut buffer = vec![0.0; 128];
    let mut until = |engine: &mut Engine, frame: u64| {
        while engine.frame() < frame {
            let n = (frame - engine.frame()).min(128) as usize;
            let mut right = buffer.clone();
            engine.process(&mut buffer[..n], &mut right[..n]);
        }
    };
    let mut out = [RecordedHit::default(); 8];
    until(&mut engine, stopped + 24_000);
    assert_eq!(engine.repeat_hits(1, 0, 0, &mut out), 0);
    until(&mut engine, stopped + 24_001);
    let n = engine.repeat_hits(1, 0, 0, &mut out);
    assert!(n > 0 && out[0].hit.frame > stopped, "{n}");
    assert_eq!(out[0].step, 0);
}

#[test]
fn repeat_hits_record_the_arpeggio_on_swung_steps() {
    // 120 BPM at 48 kHz: a 1/16 step is 6000 frames; swing delays the odd ones.
    let patch = Patch::from_json(
        r#"{"tempo":120,"modules":[{"slot":0,"type":"confu.seq","params":{"swing":0.5}},
            {"slot":1,"type":"confu.osc"}],"cables":[]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    assert!(engine.set_repeat(1, (confu_sdk::PPQ / 4.0) as f32, repeat::Pattern::Up));
    engine.play();
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    engine.process(&mut l, &mut r);
    let since = engine.frame();
    engine.note(1, true, 0.5, 0.8);
    engine.note(1, true, 0.25, 0.8);
    let mut out = [RecordedHit::default(); 16];
    let mut found = Vec::new();
    let mut last = since;
    while engine.frame() < 6_000 * 9 {
        engine.process(&mut l, &mut r);
        // Polled while held, as the host does.
        let n = engine.repeat_hits(1, 0, last, &mut out);
        if let Some(hit) = out[..n].last() {
            last = hit.hit.frame;
        }
        found.extend(out[..n].iter().map(|h| (h.step, h.hit.pitch)));
    }
    engine.note(1, false, 0.5, 0.0);
    engine.note(1, false, 0.25, 0.0);
    // One note per line, low then high, each on its own step from step 2.
    assert_eq!(
        found[..6],
        [
            (1, 0.25),
            (2, 0.5),
            (3, 0.25),
            (4, 0.5),
            (5, 0.25),
            (6, 0.5)
        ]
    );
    // Another slot's hits stay out.
    assert_eq!(engine.repeat_hits(0, 0, since, &mut out), 0);
}

#[test]
fn pause_and_resume_play_every_step_once_on_the_same_ticks() {
    // 120 BPM at 48 kHz: a 1/16 step is 6000 frames.
    let patch = Patch::from_json(
        r#"{"tempo":120,"modules":[{"slot":0,"type":"confu.seq"}],"cables":[]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let step = confu_sdk::PPQ / 4.0;
    // Plays `frames` in uneven blocks, pausing at `pauses` (frames of
    // play), and lists the step each note-on fell on.
    let run = |pauses: &[u64]| {
        let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
        for i in 0..16 {
            assert!(engine.write_data(0, i, &[0.0, 1.0]));
        }
        engine.play();
        let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
        let (mut played, mut steps) = (0u64, Vec::new());
        let sizes = [128usize, 37, 101, 64, 5];
        let mut k = 0;
        let total = 6_000 * 12 - 3_000;
        while played < total {
            let next = pauses.iter().copied().find(|&p| p > played);
            let mut n = (sizes[k % sizes.len()] as u64).min(total - played);
            k += 1;
            if let Some(p) = next {
                n = n.min(p - played);
            }
            let n = n as usize;
            engine.process(&mut l[..n], &mut r[..n]);
            played += n as u64;
            if engine.emitted_note_on(0) {
                steps.push((engine.position() / step - 1e-6).floor() as i64);
            }
            if Some(played) == next {
                let at = engine.position();
                engine.stop();
                for _ in 0..40 {
                    engine.process(&mut l, &mut r);
                }
                assert_eq!(engine.position(), at, "a pause keeps the playhead");
                engine.play();
            }
        }
        (steps, engine.position())
    };
    let (straight, end) = run(&[]);
    assert_eq!(straight, (0..12).collect::<Vec<_>>());
    // Mid-step, a frame before a step, on a step and a frame after one.
    let (paused, paused_end) = run(&[1_000, 17_999, 30_000, 42_001]);
    assert_eq!(paused, straight);
    assert!((paused_end - end).abs() < 1e-6, "{paused_end} vs {end}");
}

#[test]
fn stop_cancels_a_count_in() {
    let mut engine = Engine::new(&confu_modules::MODULES, 48_000.0, 128);
    engine.count_in(4);
    engine.process(&mut [0.0; 128], &mut [0.0; 128]);
    engine.stop();
    for _ in 0..1_000 {
        engine.process(&mut [0.0; 128], &mut [0.0; 128]);
    }
    assert!(!engine.playing() && !engine.counting_in());
}

#[test]
fn order_is_topological_and_survives_cycles() {
    let audio = |a: usize, b: usize| Cable::Audio {
        from: (a, 0),
        to: (b, 0),
    };
    // 2 → 0 → 1, and 3 alone.
    let order = execution_order(4, &[audio(2, 0), audio(0, 1)], |_| true);
    assert_eq!(order, [2, 0, 1, 3]);
    // 0 ⇄ 1 is a cycle; 2 feeds it and runs first.
    let order = execution_order(3, &[audio(0, 1), audio(1, 0), audio(2, 0)], |_| true);
    assert_eq!(order, [2, 0, 1]);
    // Empty slots are skipped.
    let order = execution_order(3, &[], |i| i != 1);
    assert_eq!(order, [0, 2]);
    // Parallel edges count separately, and a self-edge reads the
    // previous block without excluding its slot from the ready heap.
    let cables = [
        audio(3, 0),
        Cable::Events { from: 3, to: 0 },
        audio(3, 1),
        audio(0, 0),
        audio(5, 6),
        audio(6, 5),
        audio(6, 2),
    ];
    assert_eq!(execution_order(7, &cables, |i| i != 4), [3, 0, 1, 2, 5, 6]);
}

/// Wraps a real module: writes 1.0 on every output at the first frame it
/// ever processes, silence after. Keeps the real module's latency.
struct Impulse {
    inner: Box<dyn Module>,
    fired: bool,
}

impl Module for Impulse {
    fn descriptor(&self) -> &'static confu_sdk::ModuleDescriptor {
        self.inner.descriptor()
    }
    fn prepare(&mut self, ctx: &confu_sdk::PrepareContext) {
        self.inner.prepare(ctx);
    }
    fn reset(&mut self, params: &[f32]) {
        self.inner.reset(params);
    }
    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        for out in ctx.outputs.iter_mut() {
            out.fill(0.0);
            if !self.fired {
                out[0] = 1.0;
            }
        }
        self.fired = true;
    }
    fn latency_frames(&self) -> usize {
        self.inner.latency_frames()
    }
}

/// Slot 0 fires an impulse; slot 1 is a 4× oversampled pedal, bypassed;
/// slot 2, a bypassed EQ, is where paths meet. `cables` wire them.
fn b5_engine(cables: &str) -> Engine {
    let json = format!(
        r#"{{"modules": [{{"slot": 0, "type": "confu.eq"}},
            {{"slot": 1, "type": "confu.saturator", "bypass": "cut"}},
            {{"slot": 2, "type": "confu.eq", "bypass": "cut"}}],
          "cables": [{cables}], "output": [2, "l", "r"]}}"#
    );
    let patch = Patch::from_json(&json, &confu_modules::MODULES).unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    let s = engine.slot_mut(0).unwrap();
    let inner = core::mem::replace(&mut s.module, confu_modules::create("confu.eq").unwrap());
    s.module = Box::new(Impulse {
        inner,
        fired: false,
    });
    engine
}

/// Frame and value of each nonzero sample.
type Hits = Vec<(usize, f32)>;

/// Frames and values of every nonzero sample in `blocks` blocks of `n`.
fn b5_hits(engine: &mut Engine, n: usize, blocks: usize) -> (Hits, Hits) {
    let (mut l, mut r) = (vec![0.0; n * blocks], vec![0.0; n * blocks]);
    for (l, r) in l.chunks_mut(n).zip(r.chunks_mut(n)) {
        engine.process(l, r);
    }
    let hits = |x: &[f32]| {
        x.iter()
            .copied()
            .enumerate()
            .filter(|&(_, v)| v != 0.0)
            .collect()
    };
    (hits(&l), hits(&r))
}

const B5_LATENCY: usize = confu_dsp::oversample::LATENCY_4X;

#[test]
fn pattern_b5_a_dry_path_meets_an_oversampled_pedal_in_time() {
    // Two paths into one input: through the pedal and around it. Without
    // compensation they comb: two impulses, the second one latency late.
    let mut engine = b5_engine(
        r#"{"from": [0, "l"], "to": [1, "l"]}, {"from": [0, "r"], "to": [1, "r"]},
           {"from": [1, "l"], "to": [2, "l"]}, {"from": [1, "r"], "to": [2, "r"]},
           {"from": [0, "l"], "to": [2, "l"]}, {"from": [0, "r"], "to": [2, "r"]}"#,
    );
    let (l, r) = b5_hits(&mut engine, 128, 2);
    assert_eq!(l, [(B5_LATENCY, 2.0)]);
    assert_eq!(r, [(B5_LATENCY, 2.0)]);
}

#[test]
fn pattern_b5_ports_of_one_slot_line_up() {
    // A mixer's channels are ports: the left goes through the pedal, the
    // right around it, and both arrive together.
    let mut engine = b5_engine(
        r#"{"from": [0, "l"], "to": [1, "l"]}, {"from": [1, "l"], "to": [2, "l"]},
           {"from": [0, "r"], "to": [2, "r"]}"#,
    );
    let (l, r) = b5_hits(&mut engine, 32, 4);
    assert_eq!(l, [(B5_LATENCY, 1.0)]);
    assert_eq!(r, [(B5_LATENCY, 1.0)]);
}

#[test]
fn pattern_b5_a_reset_forgets_the_audio_in_flight() {
    // The impulse is inside the delays (the dry path's and the bypassed
    // pedal's) when the engine resets: nothing of it comes out after.
    let mut engine = b5_engine(
        r#"{"from": [0, "l"], "to": [1, "l"]}, {"from": [1, "l"], "to": [2, "l"]},
           {"from": [0, "l"], "to": [2, "l"]}"#,
    );
    assert!(b5_hits(&mut engine, 16, 1).0.is_empty());
    engine.reset();
    assert!(b5_hits(&mut engine, 16, 8).0.is_empty());
}

#[test]
fn pattern_b5_a_live_edit_keeps_the_audio_in_flight() {
    // The impulse is inside the dry path's delay when the same graph is
    // staged again live: it still comes out once, on time.
    let cables = r#"{"from": [0, "l"], "to": [1, "l"]}, {"from": [1, "l"], "to": [2, "l"]},
           {"from": [0, "l"], "to": [2, "l"]}"#;
    let mut engine = b5_engine(cables);
    let (l, _) = b5_hits(&mut engine, 16, 1);
    assert!(l.is_empty());
    let json = format!(
        r#"{{"modules": [{{"slot": 0, "type": "confu.eq"}},
            {{"slot": 1, "type": "confu.saturator", "bypass": "cut"}},
            {{"slot": 2, "type": "confu.eq", "bypass": "cut"}}],
          "cables": [{cables}], "output": [2, "l", "r"]}}"#
    );
    let patch = Patch::from_json(&json, &confu_modules::MODULES).unwrap();
    engine.replace(&patch, &[(0, 0), (1, 1), (2, 2)]);
    let (l, _) = b5_hits(&mut engine, 16, 3);
    assert_eq!(l, [(B5_LATENCY - 16, 2.0)]);
}

/// The chain impulse → pedal → output: the program is the pedal's latency
/// late.
const B5_CHAIN: &str = r#"{"from": [0, "l"], "to": [1, "l"]}, {"from": [0, "r"], "to": [1, "r"]},
    {"from": [1, "l"], "to": [2, "l"]}, {"from": [1, "r"], "to": [2, "r"]}"#;

#[test]
fn metronome_clicks_as_it_was_last_told() {
    use crate::metronome::{Click, Sound};
    let mut engine = b5_engine(B5_CHAIN);
    let click = Click {
        level: -30.0,
        sound: Sound::Low,
        accent: false,
        clicks: 3,
    };
    engine.set_click_as(click);
    assert_eq!(engine.click_as(), click);
}

/// The first frame the click sounds after play.
fn first_click(engine: &mut Engine) -> Option<usize> {
    engine.set_click(true);
    engine.play();
    let (mut l, mut r) = (vec![0.0; 64], vec![0.0; 64]);
    (0..4).find_map(|block| {
        engine.process(&mut l, &mut r);
        let at = engine.click_buffer()[..64].iter().position(|x| *x != 0.0)?;
        Some(block * 64 + at)
    })
}

#[test]
fn pattern_b5_read_ahead_the_playhead_and_click_wait_for_the_program() {
    let mut engine = b5_engine(B5_CHAIN);
    assert_eq!(engine.latency(), B5_LATENCY);
    assert!(!engine.latency_ambiguous());
    let mut dry = b5_engine(r#"{"from": [0, "l"], "to": [2, "l"]}"#);
    assert_eq!(dry.latency(), 0);
    let on_time = first_click(&mut dry).unwrap();
    assert_eq!(
        first_click(&mut engine),
        Some(on_time + B5_LATENCY),
        "with the downbeat heard"
    );

    let mut engine = b5_engine(B5_CHAIN);
    engine.play();
    let (mut l, mut r) = (vec![0.0; 16], vec![0.0; 16]);
    engine.process(&mut l, &mut r);
    assert_eq!(engine.playhead(), 0.0, "nothing heard yet past the start");
    assert!(engine.position() > 0.0);
    for _ in 0..8 {
        engine.process(&mut l, &mut r);
    }
    let heard = engine.transport.tick_at(144 - B5_LATENCY as u64);
    assert_eq!(engine.playhead(), heard);
    engine.stop();
    assert_eq!(engine.playhead(), engine.position(), "stopped, they agree");
}

#[test]
fn pattern_b5_read_ahead_a_cycle_through_a_latent_pedal_is_ambiguous() {
    let back = r#", {"from": [2, "l"], "to": [0, "l"]}"#;
    assert!(b5_engine(&format!("{B5_CHAIN}{back}")).latency_ambiguous());
    let around = r#"{"from": [0, "l"], "to": [2, "l"]}, {"from": [2, "l"], "to": [0, "l"]}"#;
    assert!(
        !b5_engine(around).latency_ambiguous(),
        "no latent module in the loop"
    );
}

#[test]
fn pattern_b5_read_ahead_a_press_records_where_the_player_heard_it() {
    let patch = Patch::from_json(
        r#"{"tempo":120,"modules":[{"slot":0,"type":"confu.seq"},
            {"slot":1,"type":"confu.saturator"}],"cables":[],"output":[1,"l","r"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
    assert_eq!(engine.latency(), B5_LATENCY);
    engine.count_in(4);
    let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
    while !engine.playing() || engine.frame() < 96_000 + 24_000 {
        engine.process(&mut l, &mut r);
    }
    // The downbeat is heard the latency after it plays.
    let heard = |f: u64| f + B5_LATENCY as u64;
    assert_eq!(
        engine.record_target(0, heard(96_000 - 12_000)),
        Some((0, 0))
    );
    assert_eq!(engine.record_target(0, heard(96_000 - 12_001)), None);
}

#[test]
fn a_report_at_full_scale_exactly_is_a_clip_and_one_just_under_is_not() {
    let mut engine = Engine::new(&confu_modules::MODULES, 48_000.0, 128);
    let json = r#"{"modules": [{"slot": 0, "type": "confu.mixer"}], "cables": []}"#;
    engine.load(&Patch::from_json(json, &confu_modules::MODULES).unwrap());
    let mut clips = |peak: f32| {
        engine.slot_mut(0).unwrap().channels[0].peak = peak;
        let mut levels = status::Levels::default();
        engine.take_levels(&mut levels);
        levels.as_slice()[0].clips
    };
    assert_eq!(clips(1.0_f32.next_down()), 0);
    assert_eq!(clips(1.0), 1);
}
