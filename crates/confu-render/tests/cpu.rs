//! CPU budgets: worst realistic load per module, as a percentage of one core
//! in real time at 48 kHz. Run in release only; debug timings mean nothing.
//!
//!     cargo test --release -p confu-render --test cpu -- --nocapture
//!
//! Budgets have headroom over this machine's measurements so CI runners pass;
//! they exist to catch order-of-magnitude regressions (a lost early-out, an
//! accidental per-sample `pow`). A phone is roughly 3–5× slower.

#[path = "render/support.rs"]
mod support;

use std::time::Instant;

use confu_sdk::{Event, EventKind, EventQueue, PrepareContext, ProcessContext, Transport};

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;
const SECONDS: usize = 4;

/// Percent of one core per module, worst case.
/// Measured on an Apple M-series laptop on 2026-11-30, then about 5×.
const BUDGETS: &[(&str, f64)] = &[
    ("confu.osc", 0.5),        // 0.10
    ("confu.seq", 0.25),       // 0.00
    ("confu.synth", 5.0),      // 1.02, eight voices
    ("confu.drums", 3.0),      // 0.55
    ("confu.kit", 5.5),        // 1.10, all 16 drums struck in turn (2026-12-24)
    ("confu.mixer", 6.5),      // 1.30, every EQ band on, channel meters (CI: up to 5.13)
    ("confu.master", 0.5),     // 0.03, the bus alone (2026-12-02)
    ("confu.limiter", 4.0),    // 0.24, true-peak lookahead (2026-12-10)
    ("confu.delay", 0.5),      // 0.02
    ("confu.reverb", 1.75),    // 0.34, eight drifting Hermite-read lines, low cut (2026-12-08)
    ("confu.punch", 3.0),      // 0.58, every effect on, the wash 0.35 of it (2026-12-22)
    ("confu.lfo", 0.25),       // one value a block
    ("confu.group", 0.5),      // 0.02
    ("confu.compressor", 1.5), // 0.49, detector HPF, Auto and Mix on
    ("confu.multiband", 3.0),  // 0.53, every band at work (2026-12-31)
    ("confu.eq", 2.0),         // 0.44, every band on, 48 dB cuts, six dynamic bands
    ("confu.overdrive", 6.0),  // 1.48, 4x loop with an ADAA clip (2026-12-10)
    ("confu.saturator", 8.0),  // 3.22, 4x tape RK2/RK4 at default drive (RK4 throughout: 5.5)
    ("confu.distortion", 6.0), // 2.20, 4x boost, gain and clip, ADAA and ADAA2
    ("confu.fuzz", 6.0),       // 1.38, 4x rectifier, bias shift and ADAA2 transistor clip
    ("confu.ensemble", 6.0),   // 1.23, three BBD lines with hiss, Strings at full mix
    ("confu.echo", 2.0),       // 0.90, BBD at 1/16 with every tap (tape: 0.37)
    ("confu.ducker", 0.5),     // 0.05, ducking every 1/16
    ("confu.autopan", 0.5),    // 0.16 (2026-12-26)
    ("confu.sampler", 41.0),   // 8.26, eight notes two octaves up: 256-tap reads (CI: up to 22.35)
    ("confu.piano", 10.0),     // eight notes, three strings per note, soundboard
    ("confu.strings", 12.0), // 2.43, eight notes on sixteen strings at twice the rate, body (2026-12-25)
    ("confu.poly", 16.5),    // 3.28, six voices, OTA, chorus, all sources (2026-12-05)
    ("confu.mono", 7.5),     // 1.49, three VCOs, noise, loop, filter FM, 2x ladder (2026-12-05)
    ("confu.acid", 3.0),     // 0.65, accent and full resonance, 2x diode ladder (2026-12-05)
    ("confu.midi_out", 0.25), // encodes events only
    ("confu.clubmixer", 4.0), // 0.76, four inputs, the hall as beat effect (2026-12-25)
    ("confu.clubreturn", 0.5), // 0.01 (2026-12-25)
    ("confu.clubstrip", 2.5), // 0.47, isolator, filter and dub echo (2026-12-25)
    ("confu.deck", 8.0),     // overlapping reads at twice speed
];

/// Params that put a module under its worst load where the defaults do not
/// (effects that rest bypassed).
const WORST_PARAMS: &[(&str, &[(&str, f32)])] = &[
    // Eight notes, each an octave above its recording and more.
    ("confu.sampler", &[("tune", 24.0)]),
    (
        "confu.piano",
        &[
            ("hardness", 1.0),
            ("body", 1.0),
            ("level", 1.0),
            ("bridge_coupling", 1.0),
        ],
    ),
    // All eighteen strings but two, none waiting for a late player.
    ("confu.strings", &[("players", 5.0), ("drift", 0.0)]),
    (
        "confu.poly",
        &[
            ("pulse", 1.0),
            ("sub", 1.0),
            ("noise", 1.0),
            ("pwm_source", 0.0),
            ("pw", 1.0),
            ("resonance", 1.0),
            ("osc_lfo", 1.0),
            ("filter_lfo", 1.0),
            ("hpf", 0.0),
            ("vel_cutoff", 1.0),
            ("vel_amp", 1.0),
            ("glide", 200.0),
        ],
    ),
    (
        "confu.mono",
        &[
            ("osc3_level", 1.0),
            ("noise_level", 1.0),
            ("loop", 1.0),
            ("emphasis", 1.0),
            ("mod_amount", 1.0),
            ("mod_filter", 1.0),
            ("osc1_wave", 1.0),
            ("osc2_wave", 1.0),
            ("mod_b", 2.0),
            ("mod_mix", 0.5),
            ("vel_cutoff", 1.0),
            ("vel_contour", 1.0),
            ("vel_loudness", 1.0),
            ("bend", 1.0),
        ],
    ),
    (
        "confu.acid",
        &[
            ("accented", 1.0),
            ("resonance", 1.0),
            ("env_mod", 1.0),
            ("voicing", 1.0),
        ],
    ),
    (
        "confu.punch",
        &[
            ("repeat", 1.0),
            ("tape", 1.0),
            ("filter", -0.6),
            ("crush", 0.5),
            ("resonance", 1.0),
            ("gate", 1.0),
            ("echo", 1.0),
            ("wash", 1.0),
        ],
    ),
    MIXER_EQ_ON,
    (
        "confu.echo",
        &[
            ("heads", 6.0),
            ("intensity", 1.2),
            ("wear", 1.0),
            ("mode", 1.0),
            ("time", 0.0),
        ],
    ),
    (
        "confu.eq",
        &[
            ("b1_on", 1.0),
            ("b1_slope", 2.0),
            ("b2_dyn", -12.0),
            ("b3_dyn", 6.0),
            ("b4_dyn", -12.0),
            ("b5_dyn", -12.0),
            ("b6_dyn", 6.0),
            ("b7_dyn", -12.0),
            ("b2_on", 1.0),
            ("b2_gain", 3.0),
            ("b3_on", 1.0),
            ("b3_gain", -4.0),
            ("b4_on", 1.0),
            ("b4_gain", 5.0),
            ("b5_on", 1.0),
            ("b5_gain", -6.0),
            ("b6_on", 1.0),
            ("b6_gain", 2.0),
            ("b7_on", 1.0),
            ("b7_gain", -3.0),
            ("b8_on", 1.0),
            ("b8_slope", 2.0),
        ],
    ),
    ("confu.ducker", &[("rate", 0.0), ("mix", 0.5)]),
    ("confu.deck", &[("play", 1.0), ("rate", 2.0)]),
    ("confu.clubreturn", &[("sr_on", 1.0), ("sr_level", 0.5)]),
    (
        "confu.clubstrip",
        &[("eq_low", 6.0), ("filter", -0.5), ("scfx_effect", 4.0)],
    ),
    (
        "confu.clubmixer",
        &[
            ("ch1_cue", 1.0),
            ("ch2_cue", 1.0),
            ("ch3_cue", 1.0),
            ("ch4_cue", 1.0),
            ("master_filter", 0.2),
            // The hall, the dearest of the beat effects, without its lows.
            ("bfx_on", 1.0),
            ("bfx_effect", 2.0),
            ("bfx_slot", 4.0),
            ("bfx_band_low", 0.0),
            ("mic", 2.0),
            ("phones_level", 1.0),
            ("phones_mixing", 0.5),
        ],
    ),
    (
        "confu.compressor",
        &[
            ("sc_hpf", 120.0),
            ("auto", 1.0),
            ("suppress", 1.0),
            ("mix", 0.5),
        ],
    ),
    (
        "confu.multiband",
        &[("low", 1.0), ("mid", 0.8), ("high", 0.6)],
    ),
];

/// Every channel's EQ working (a flat EQ is skipped).
const MIXER_EQ_ON: (&str, &[(&str, f32)]) = (
    "confu.mixer",
    &[
        ("ch1_eq_low", 6.0),
        ("ch1_eq_mid", -6.0),
        ("ch1_eq_high", 4.0),
        ("ch2_eq_low", 6.0),
        ("ch2_eq_mid", -6.0),
        ("ch2_eq_high", 4.0),
        ("ch3_eq_low", 6.0),
        ("ch3_eq_mid", -6.0),
        ("ch3_eq_high", 4.0),
        ("ch4_eq_low", 6.0),
        ("ch4_eq_mid", -6.0),
        ("ch4_eq_high", 4.0),
        ("ch5_eq_low", 6.0),
        ("ch5_eq_mid", -6.0),
        ("ch5_eq_high", 4.0),
        ("ch6_eq_low", 6.0),
        ("ch6_eq_mid", -6.0),
        ("ch6_eq_high", 4.0),
        ("ch7_eq_low", 6.0),
        ("ch7_eq_mid", -6.0),
        ("ch7_eq_high", 4.0),
        ("ch8_eq_low", 6.0),
        ("ch8_eq_mid", -6.0),
        ("ch8_eq_high", 4.0),
    ],
);

/// The reference song, whole engine.
const SONG_BUDGET: f64 = 15.0;

/// The stick's effects at rest: the pedal sits in every master chain.
const PUNCH_AT_REST: f64 = 0.25;

/// Renders a module at `worst` params, or at its defaults, under worst-case load: all eight synth voices
/// (a note every block, eight pitches), every drum voice retriggered, a tone
/// on every input, a playing transport. Returns percent of real time.
fn cost(id: &str, worst: &[(&str, f32)]) -> f64 {
    let d = confu_modules::REGISTRY.iter().find(|d| d.id == id).unwrap();
    let mut m = confu_modules::create(id).unwrap();
    m.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: BLOCK,
    });
    let mut params: Vec<f32> = d.params.iter().map(|p| p.default).collect();
    for (param, value) in worst {
        params[d.param_index(param).unwrap()] = *value;
    }
    m.reset(&params);
    support::bind_test_sample(m.as_mut());
    let tone: Vec<f32> = (0..BLOCK).map(|i| (i as f32 * 0.07).sin() * 0.3).collect();
    let inputs: Vec<&[f32]> = d.inputs.iter().map(|_| &tone[..]).collect();
    let mut outs = vec![vec![0.0_f32; BLOCK]; d.outputs.len()];
    let mut events_out = EventQueue::new();
    // Sequencer: a full pattern so it emits notes.
    let step: Vec<f32> = (0..64)
        .flat_map(|i| [i as f32 / 64.0, 1.0, 1.0, 0.0, 0.5])
        .collect();
    m.write_data(0, &step);

    let blocks = SECONDS * SR as usize / BLOCK;
    let start = Instant::now();
    for b in 0..blocks {
        if id == "confu.deck" && b.is_multiple_of(2) {
            let frame = if b.is_multiple_of(4) { 0.0 } else { 1024.0 };
            assert!(m.write_data(confu_modules::deck::SEEK, &[frame]));
        }
        // The drums lie from C4 up, and so do the piano's loudest notes.
        let from_c4 = ["confu.piano", "confu.drums", "confu.kit"].contains(&id);
        let k = (b % if id == "confu.kit" { 16 } else { 8 }) as f32;
        let events = [Event::new(
            (b % BLOCK) as u32,
            EventKind::NoteOn {
                id: confu_sdk::NoteId(0),
                pitch: k / 12.0 - if from_c4 { 0.0 } else { 1.0 },
                velocity: 1.0,
            },
        )];
        let transport = Transport {
            playing: true,
            tempo: 174.0,
            frame: (b * BLOCK) as u64,
            ..Transport::default()
        };
        let mut refs: Vec<&mut [f32]> = outs.iter_mut().map(|o| &mut o[..]).collect();
        events_out.clear();
        m.process(&mut ProcessContext {
            connected_inputs: (1 << d.inputs.len()) - 1,
            frames: BLOCK,
            params: &params,
            events: &events,
            events_out: &mut events_out,
            transport: &transport,
            inputs: &inputs,
            outputs: &mut refs,
        });
        std::hint::black_box(&outs);
    }
    100.0 * start.elapsed().as_secs_f64() / SECONDS as f64
}

/// The best of three: scheduling noise only ever adds time.
fn best(id: &str, worst: &[(&str, f32)]) -> f64 {
    (0..3)
        .map(|_| cost(id, worst))
        .fold(f64::INFINITY, f64::min)
}

#[test]
#[cfg_attr(debug_assertions, ignore = "timing is meaningless in debug builds")]
fn perform_stick_mix_effects_cost_nothing_at_rest() {
    let pct = best("confu.punch", &[]);
    println!("confu.punch at rest {pct:.3}% of a core (budget {PUNCH_AT_REST}%)");
    assert!(pct < PUNCH_AT_REST, "{pct:.3}%");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "timing is meaningless in debug builds")]
fn every_module_stays_within_its_cpu_budget() {
    let mut failures = Vec::new();
    for d in confu_modules::REGISTRY {
        let budget = BUDGETS
            .iter()
            .find(|(id, _)| *id == d.id)
            .unwrap_or_else(|| panic!("{} has no CPU budget; add one", d.id))
            .1;
        let worst = (WORST_PARAMS.iter())
            .find(|(id, _)| *id == d.id)
            .map_or(&[][..], |(_, worst)| worst);
        let pct = best(d.id, worst);
        println!("{:<14} {pct:>6.2}% of a core (budget {budget}%)", d.id);
        if pct > budget {
            failures.push(format!("{}: {pct:.2}% > {budget}%", d.id));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "timing is meaningless in debug builds")]
fn the_reference_song_stays_within_budget() {
    let patch = confu_engine::Patch::from_json(
        include_str!("../../../examples/beat.json"),
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut best = f64::INFINITY;
    for _ in 0..3 {
        let mut e = confu_engine::Engine::with_patch(&confu_modules::MODULES, SR, BLOCK, &patch);
        e.play();
        let mut l = vec![0.0; BLOCK];
        let mut r = vec![0.0; BLOCK];
        let start = Instant::now();
        for _ in 0..SECONDS * SR as usize / BLOCK {
            e.process(&mut l, &mut r);
        }
        best = best.min(100.0 * start.elapsed().as_secs_f64() / SECONDS as f64);
    }
    println!("examples/beat.json {best:.2}% of a core (budget {SONG_BUDGET}%)");
    assert!(best < SONG_BUDGET, "{best:.2}%");
}

/// What the floor device plays: the Trailer in Light, at Light's rate.
const LIGHT_RATE: f32 = 32_000.0;

/// The Trailer's heaviest section, and how much of it is timed.
const HEAVIEST: &str = "Drop 2";
const TIMED_SECONDS: f32 = 4.0;

/// `device.floor-calibrates-ci`: the Trailer's time over the yardstick's when
/// it was last found good, per processor, as no two weigh the same work alike.
/// As the ledger builds it (`[profile.ledger]`): the whole-program pass of the
/// shipped build takes it from 5.3 to 3.0. The floor device's own load joins
/// it once it is read there.
const RATIO_THEN: &[(&str, f64)] = &[
    ("aarch64", 5.3), // an Apple M-series laptop, 2027-01-02
];

/// How far the ratio may drift before the Trailer counts as heavier.
const RATIO_ROOM: f64 = 1.1;

/// Seconds this machine takes for [`TIMED_SECONDS`] of the Trailer's heaviest
/// section in Light, after one bar of it to warm up.
fn trailer_in_light() -> f64 {
    let project = confu_song::Project::trailer();
    let cue = confu_song::Cue::arrangement(&project);
    let song = &project.songs()[0];
    let heaviest = (project.patterns().iter())
        .find(|p| p.name == HEAVIEST)
        .unwrap_or_else(|| panic!("the Trailer has no {HEAVIEST}"));
    let before = song
        .rows
        .iter()
        .take_while(|row| row.pattern != heaviest.id);
    let from: f64 = before.map(|row| row.ticks(song)).sum();
    let patch = confu_song::compile(&project, cue).to_json();
    let patch = confu_engine::Patch::from_json(&patch, &confu_modules::MODULES).unwrap();
    let mode = confu_engine::load::Mode::Light;
    let mut e =
        confu_engine::Engine::with_patch(&confu_modules::MODULES, LIGHT_RATE, BLOCK, &patch);
    e.set_step(mode.step());
    e.seek(from);
    e.play();
    let (mut l, mut r) = (vec![0.0; BLOCK], vec![0.0; BLOCK]);
    let blocks = |seconds: f32| (seconds * LIGHT_RATE) as usize / BLOCK;
    let mut peak = 0.0_f32;
    let mut play = |blocks: usize| {
        for _ in 0..blocks {
            e.process(&mut l, &mut r);
            peak = l.iter().fold(peak, |p, x| p.max(x.abs()));
        }
    };
    play(blocks(2.0));
    let start = Instant::now();
    play(blocks(TIMED_SECONDS));
    let seconds = start.elapsed().as_secs_f64();
    assert!(peak > 0.1, "the section sounds: {peak}");
    seconds
}

/// Seconds this machine takes for a fixed piece of work of the engine's kind:
/// recursive filters with a soft clip, four lanes wide and alone, and reads
/// between the samples of a table larger than the near caches. It is frozen:
/// it calls nothing of ours, so only the machine changes its time.
fn yardstick() -> f64 {
    const TABLE: usize = 1 << 18;
    const ROUNDS: usize = 72_000;
    let table: Vec<f32> = (0..TABLE)
        .map(|i| (i * 7919 % 65_536) as f32 / 32_768.0 - 1.0)
        .collect();
    let (mut wide, mut low, mut band) = ([0.0_f32; 4], [0.0_f32; 4], 0.0_f32);
    let (mut at, mut sum) = (0.0_f32, 0.0_f32);
    let mut block = [0.0_f32; 128];
    let start = Instant::now();
    for round in 0..ROUNDS {
        let step = 1.37 + (round % 7) as f32 * 0.11;
        for x in &mut block {
            at += step;
            if at >= (TABLE - 2) as f32 {
                at -= (TABLE - 2) as f32;
            }
            let (i, f) = (at as usize, at.fract());
            *x = table[i] + (table[i + 1] - table[i]) * f;
        }
        for x in &mut block {
            for lane in 0..4 {
                let drive = *x - wide[lane] * 0.6;
                let clipped = drive / (1.0 + drive * drive * 0.4);
                low[lane] += 0.21 * (clipped - low[lane]);
                wide[lane] += 0.17 * (low[lane] - wide[lane]);
            }
            band += 0.3 * ((wide[0] + wide[1] + wide[2] + wide[3]) * 0.25 - band);
            *x = if band > 0.0 {
                band / (1.0 + band)
            } else {
                band * 0.9
            };
        }
        sum += std::hint::black_box(&block)[round % 128];
    }
    let seconds = start.elapsed().as_secs_f64();
    std::hint::black_box(sum);
    seconds
}

/// A slow runner is slow at both, so the ratio holds where a time limit would
/// not: runners differ up to four times (see [`BUDGETS`]). Where no ratio is
/// written down yet, this only tells it. Seen red with the tape run twice in
/// series: 6.1.
#[test]
#[cfg_attr(debug_assertions, ignore = "timing is meaningless in debug builds")]
fn the_trailer_in_light_stays_within_its_ratio() {
    use std::io::Write as _;

    // In turn, so a change of the machine's pace meets both.
    let (mut song, mut yard) = (f64::INFINITY, f64::INFINITY);
    for _ in 0..5 {
        yard = yard.min(yardstick());
        song = song.min(trailer_in_light());
    }
    let ratio = song / yard;
    let load = 100.0 * song / f64::from(TIMED_SECONDS);
    let arch = std::env::consts::ARCH;
    // Past the test's own capture: CI's ratio is read from its log.
    writeln!(
        std::io::stderr(),
        "{HEAVIEST} in Light on {arch}: {load:.2}% of a core, {ratio:.3} yardsticks of {:.0} ms",
        yard * 1000.0
    )
    .unwrap();
    if let Some((_, then)) = RATIO_THEN.iter().find(|(on, _)| *on == arch) {
        assert!(
            ratio < then * RATIO_ROOM,
            "{ratio:.3} yardsticks, {then} before"
        );
    }
}

/// The Sampler's auto-chop over its longest take: 260 ms to 660 ms when it
/// was written; the budget is what a person waits for without wondering.
#[test]
#[cfg_attr(debug_assertions, ignore = "timing is meaningless in debug builds")]
fn four_minutes_are_chopped_before_anyone_wonders() {
    let second = SR as usize;
    // Eight decaying hits a second over a little hiss.
    let mut x = 0x2545_f491_u32;
    let pcm: Vec<f32> = (0..second * 240)
        .map(|i| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            let noise = x as f32 / 2_147_483_648.0 - 1.0;
            noise * (0.001 + 0.8 * (-((i % (second / 8)) as f32) / 900.0).exp())
        })
        .collect();
    let mut best = f64::INFINITY;
    for _ in 0..3 {
        let start = Instant::now();
        let hits = confu_assets::cuts::hits(&pcm, SR as u32, confu_assets::cuts::AMOUNT);
        best = best.min(start.elapsed().as_secs_f64());
        assert!((1_900..=1_930).contains(&hits.len()), "{}", hits.len());
    }
    println!("4 minutes chopped in {:.0} ms", best * 1000.0);
    assert!(best < 1.5, "{best:.2} s");
}
