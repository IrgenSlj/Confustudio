//! Offline comparison of complete oversampled pedal switches. Run explicitly
//! with `cargo run --release -p confu-render --example bypass_audition`.

use confu_dsp::math;
use confu_engine::{BypassMode, Cable, Engine, Patch, PatchOutput};
use confu_render::{render_engine, wav::write_f32};
use confu_sdk::{EventQueue, PrepareContext, ProcessContext, Transport};

const RATE: u32 = 48_000;
const BLOCK: usize = 128;
const FRAMES: usize = RATE as usize * 2;
const ALIGN: usize = 1_440; // 30 ms to move the dry path.
const CROSSFADE: usize = 480; // 10 ms after alignment.
const SETTLE: usize = ALIGN + CROSSFADE;
// Full off/on switches just before drum hits, then three rapid commands.
const SWITCHES: [(usize, bool); 5] = [
    (23_904, false),
    (47_904, true),
    (71_904, false),
    (72_096, true),
    (72_384, false),
];

fn source(tone: Option<u32>) -> Patch {
    let json = if let Some(hz) = tone {
        format!(
            r#"{{"modules":[{{"slot":0,"type":"confu.osc",
                "params":{{"freq":{hz},"level":0.3,"waveform":3}}}}],"output":[0,"out"]}}"#
        )
    } else {
        r#"{"tempo":120,"modules":[
            {"slot":0,"type":"confu.drums"},
            {"slot":1,"type":"confu.seq","data":[
                [0,0,0.8,1,0,0.5],[3,0.166667,0.6,1,0,0.5],
                [4,0.083333,0.8,1,0,0.5],[8,0,0.8,1,0,0.5],
                [11,0.166667,0.6,1,0,0.5],[12,0.083333,0.8,1,0,0.5]
            ]}
        ],"cables":[{"from":[1,"events"],"to":[0,"events"]}],"output":[0,"out"]}"#
            .to_owned()
    };
    Patch::from_json(&json, &confu_modules::MODULES).unwrap()
}

fn production(patch: &Patch, pedal: &str, block: usize) -> Vec<f32> {
    let description = format!(r#"{{"modules":[{{"slot":2,"type":"{pedal}"}}]}}"#);
    let mut patch = patch.clone();
    patch.modules.extend(
        Patch::from_json(&description, &confu_modules::MODULES)
            .unwrap()
            .modules,
    );
    for channel in 0..2 {
        patch.cables.push(Cable::Audio {
            from: (0, 0),
            to: (2, channel),
        });
    }
    patch.output = Some(PatchOutput {
        slot: 2,
        left: 0,
        right: 1,
    });
    let mut engine = Engine::with_patch(&confu_modules::MODULES, RATE as f32, block, &patch);
    engine.play();
    let mut audio = Vec::with_capacity(FRAMES);
    for (frame, enabled) in SWITCHES.into_iter().chain([(FRAMES, true)]) {
        audio.extend(render_engine(&mut engine, frame - audio.len()).0);
        assert!(engine.set_bypass(
            2,
            if enabled {
                BypassMode::Active
            } else {
                BypassMode::Cut
            }
        ));
    }
    audio
}

/// Reversible transition with optional dry alignment before the wet fade.
/// The pedal starts from reset at the beginning of the transition.
fn prototype(dry: &[f32], pedal: &str, align: usize, crossfade: usize) -> Vec<f32> {
    let mut module = confu_modules::create(pedal).unwrap();
    let params: Vec<_> = module
        .descriptor()
        .params
        .iter()
        .map(|p| p.default)
        .collect();
    module.prepare(&PrepareContext {
        sample_rate: RATE as f32,
        max_block: 1,
    });
    module.reset(&params);
    let latency = module.latency_frames() as f32;
    let curve = |samples: usize, length: usize| {
        let t = samples as f32 / length as f32;
        // Cubic smoothstep with zero slope at both settled states.
        t * t * (3.0 - 2.0 * t)
    };
    let delayed = |i: usize, samples: f32| {
        let whole = samples as usize;
        let fraction = samples - whole as f32;
        let a = dry[i.saturating_sub(whole)];
        let b = dry[i.saturating_sub(whole + 1)];
        a + fraction * (b - a)
    };
    let mut events = EventQueue::new();
    let mut transport = Transport {
        sample_rate: f64::from(RATE),
        playing: true,
        ..Transport::default()
    };
    let mut commands = SWITCHES.into_iter().peekable();
    let mut enabled = true;
    let end = align + crossfade;
    let mut pos = end;
    let mut audio = Vec::with_capacity(dry.len());
    for (i, &sample) in dry.iter().enumerate() {
        if commands.peek().is_some_and(|(frame, _)| *frame == i) {
            enabled = commands.next().unwrap().1;
            if enabled && pos == 0 {
                module.reset(&params);
            }
        }
        pos = if enabled {
            (pos + 1).min(end)
        } else {
            pos.saturating_sub(1)
        };
        if pos == 0 {
            audio.push(sample);
            continue;
        }
        transport.frame = i as u64;
        let ([mut left], [mut right]) = ([0.0], [0.0]);
        let input = std::slice::from_ref(&sample);
        module.process(&mut ProcessContext {
            frames: 1,
            params: &params,
            events: &[],
            events_out: &mut events,
            connected_inputs: 0b11,
            transport: &transport,
            inputs: &[input, input],
            outputs: &mut [
                std::slice::from_mut(&mut left),
                std::slice::from_mut(&mut right),
            ],
        });
        let gain = curve(pos.saturating_sub(align), crossfade);
        let delay = if align == 0 {
            0.0
        } else {
            latency * curve(pos.min(align), align)
        };
        audio.push(left * gain + delayed(i, delay) * (1.0 - gain));
    }
    audio
}

fn rms(samples: &[f32]) -> f32 {
    let power = samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32;
    power.sqrt()
}

fn main() {
    let output =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/bypass-review");
    std::fs::create_dir_all(&output).unwrap();
    for pedal in [
        "confu.overdrive",
        "confu.distortion",
        "confu.saturator",
        "confu.fuzz",
    ] {
        for tone in [Some(120), Some(660), Some(8_000), None] {
            let label = tone.map_or_else(|| "drums".to_owned(), |hz| format!("{hz}hz"));
            let patch = source(tone);
            let mut reference =
                Engine::with_patch(&confu_modules::MODULES, RATE as f32, BLOCK, &patch);
            reference.play();
            let (dry, _) = render_engine(&mut reference, FRAMES);
            let current = production(&patch, pedal, BLOCK);
            let aligned = prototype(&dry, pedal, ALIGN, CROSSFADE);
            let short = prototype(&dry, pedal, 0, 192);
            let renders = [
                ("current", &current),
                ("aligned", &aligned),
                ("short", &short),
            ];
            assert_eq!(current, production(&patch, pedal, 37));
            for (_, signal) in renders {
                assert!(signal.iter().all(|x| x.is_finite()));
                assert_eq!(signal[..SWITCHES[0].0], current[..SWITCHES[0].0]);
                for (start, end) in [(23_904 + SETTLE, 47_904), (72_384 + SETTLE, FRAMES)] {
                    assert_eq!(signal[start..end], dry[start..end], "{pedal} {label}");
                }
            }

            // Same gain for all files, including both settled states.
            let peak = renders
                .iter()
                .flat_map(|(_, samples)| samples.iter())
                .map(|x| x.abs())
                .fold(0.0, f32::max);
            assert!(peak > 0.001);
            for (name, samples) in renders {
                let clip: Vec<_> = samples.iter().map(|x| x * (0.85 / peak)).collect();
                let path = output.join(format!("{pedal}-{label}-{name}.wav"));
                write_f32(&mut std::fs::File::create(path).unwrap(), RATE, 1, &clip).unwrap();
                if tone.is_some() {
                    let dip = |frame: usize| {
                        let before = rms(&samples[frame - 2_400..frame]);
                        let after = rms(&samples[frame + SETTLE..frame + SETTLE + 2_400]);
                        let low = samples[frame - 120..frame + SETTLE + 120]
                            .windows(240)
                            .map(rms)
                            .fold(f32::INFINITY, f32::min);
                        math::gain_to_db(low / before.min(after))
                    };
                    println!(
                        "{pedal} {label} {name}: off dip {:.2} dB, on dip {:.2} dB",
                        dip(23_904),
                        dip(47_904)
                    );
                } else {
                    let attack = |hit| rms(&samples[hit..hit + CROSSFADE]);
                    println!(
                        "{pedal} {label} {name}: drum attack RMS off {:.5}, on {:.5}",
                        attack(24_000),
                        attack(48_000),
                    );
                }
                let re_toggle_step = samples[71_903..72_384 + SETTLE]
                    .windows(2)
                    .map(|pair| (pair[1] - pair[0]).abs())
                    .fold(0.0, f32::max);
                println!("{pedal} {label} {name}: max retoggle sample step {re_toggle_step:.5}");
            }
        }
    }
}
