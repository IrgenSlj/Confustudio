//! Dynamic quality bar for every registered module: param jumps never click,
//! tails never go subnormal, and every module settles to exact silence.

use crate::support::on_every_core;
use confu_sdk::{
    Event, EventKind, EventQueue, Module, ModuleDescriptor, PrepareContext, ProcessContext,
    Smoothing, Transport,
};

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;

/// Renders a module block by block. `params_at(block)` gives the params;
/// `drive` says whether inputs get a tone and the note is held.
fn render(
    d: &'static ModuleDescriptor,
    blocks: usize,
    mut params_at: impl FnMut(usize) -> Vec<f32>,
    drive_until: usize,
) -> Vec<f32> {
    let mut m: Box<dyn Module> = confu_modules::create(d.id).unwrap();
    m.prepare(&PrepareContext {
        sample_rate: SR,
        max_block: BLOCK,
    });
    m.reset(&params_at(0));
    let mut outs = vec![vec![0.0_f32; BLOCK]; d.outputs.len()];
    let mut tone = vec![0.0_f32; BLOCK];
    let mut events_out = EventQueue::new();
    let mut out = Vec::with_capacity(blocks * BLOCK);
    for b in 0..blocks {
        let driving = b < drive_until;
        for (i, t) in tone.iter_mut().enumerate() {
            let n = (b * BLOCK + i) as f64;
            *t = if driving {
                (0.25 * (std::f64::consts::TAU * 220.0 * n / f64::from(SR)).sin()) as f32
            } else {
                0.0
            };
        }
        // Retrigger the note every half second while driving, so
        // percussive instruments are sounding at any param jump.
        let mut events = Vec::new();
        if driving && b % 188 == 0 {
            for pitch in [0.0, 1.0 / 12.0, 2.0 / 12.0] {
                events.push(Event::new(
                    0,
                    EventKind::NoteOn {
                        id: confu_sdk::NoteId(0),
                        pitch,
                        velocity: 1.0,
                    },
                ));
            }
        }
        if b == drive_until {
            events.push(Event::new(0, EventKind::AllNotesOff));
        }
        let params = params_at(b);
        let transport = Transport {
            playing: false,
            frame: (b * BLOCK) as u64,
            ..Transport::default()
        };
        let inputs: Vec<&[f32]> = d.inputs.iter().map(|_| &tone[..]).collect();
        let mut refs: Vec<&mut [f32]> = outs.iter_mut().map(|o| &mut o[..]).collect();
        events_out.clear();
        m.process(&mut ProcessContext {
            connected_inputs: 0,
            frames: BLOCK,
            params: &params,
            events: &events,
            events_out: &mut events_out,
            transport: &transport,
            inputs: &inputs,
            outputs: &mut refs,
        });
        for i in 0..BLOCK {
            // All outputs, summed: a click on any port counts.
            out.push(outs.iter().map(|o| o[i]).sum());
        }
    }
    out
}

/// Params that make an effect that rests bypassed actually process (a held
/// repeat is left out: a loop never settles, by design).
const ACTIVE_PARAMS: &[(&str, &[(&str, f32)])] = &[
    ("confu.punch", &[("filter", -0.6), ("crush", 0.5)]),
    MIXER_EQ_ON,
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

fn defaults(d: &ModuleDescriptor) -> Vec<f32> {
    d.params.iter().map(|p| p.default).collect()
}

/// Largest sample-to-sample step in a window.
fn max_step(x: &[f32]) -> f32 {
    x.windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn smoothed_params_never_click_when_they_jump() {
    // The signal's own largest step at the defaults, which a smoothed jump
    // also passes through (a bipolar filter is loudest at its centre).
    let rests = on_every_core(confu_modules::REGISTRY, |d| {
        max_step(&render(d, 240, |_| defaults(d), 240)[19_200..])
    });
    let smoothed = |(d, rest): (&&'static ModuleDescriptor, f32)| {
        let d = *d;
        let params = d.params.iter().enumerate();
        let smoothed = params.filter(|(_, p)| p.smoothing != Smoothing::None);
        smoothed.map(move |(index, _)| (d, rest, index))
    };
    let modules = confu_modules::REGISTRY.iter().zip(rests);
    let params: Vec<_> = modules.flat_map(smoothed).collect();
    let failures = on_every_core(&params, |&(d, rest, index)| clicks(d, rest, index)).concat();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// Jumps param `index` of `d` across its range, both ways; a line for each
/// jump with a larger step than the sound has at either end or at `rest`.
fn clicks(d: &'static ModuleDescriptor, rest: f32, index: usize) -> Vec<String> {
    // At block 200 (~0.53 s), while sound is running.
    let jump = 200;
    let p = &d.params[index];
    let mut failures = Vec::new();
    for (from, to) in [(p.min, p.max), (p.max, p.min)] {
        let params_at = |b| {
            let mut v = defaults(d);
            v[index] = if b < jump { from } else { to };
            v
        };
        let x = render(d, 400, params_at, 400);
        let at = jump * BLOCK;
        let around = max_step(&x[at - 64..at + 2_400]);
        let steady = max_step(&x[at - 9_600..at - 64])
            .max(max_step(&x[at + 4_800..]))
            .max(rest);
        if around > 1.5 * steady + 1.0e-3 {
            failures.push(format!(
                "{}.{} {from}→{to}: step {around:.4} vs steady {steady:.4}",
                d.id, p.id
            ));
        }
    }
    failures
}

#[test]
fn tails_never_go_subnormal_and_settle_to_exact_silence() {
    let mut failures = Vec::new();
    for d in confu_modules::REGISTRY {
        if d.id == "confu.osc" {
            continue; // a free-running tone has no tail
        }
        // One second of sound, then a minute of silence. Effects that rest
        // bypassed run with their processing on.
        let blocks = 61 * 48_000 / BLOCK;
        let mut params = defaults(d);
        for (_, worst) in ACTIVE_PARAMS.iter().filter(|(m, _)| *m == d.id) {
            for (id, value) in *worst {
                params[d.param_index(id).unwrap()] = *value;
            }
        }
        let x = render(d, blocks, |_| params.clone(), 48_000 / BLOCK);
        if let Some(i) = x.iter().position(|s| s.is_subnormal()) {
            failures.push(format!("{}: subnormal output at sample {i}", d.id));
        }
        let last = &x[x.len() - 4_800..];
        if let Some(s) = last.iter().find(|s| **s != 0.0) {
            failures.push(format!("{}: still {s:e} after a minute of silence", d.id));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
