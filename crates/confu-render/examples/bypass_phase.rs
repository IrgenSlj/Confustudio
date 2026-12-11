//! Isolates the combing due to phase at the middle of a bypass crossfade on
//! the oversampled drive pedals: `cargo run --release -p confu-render
//! --example bypass_phase`.

use confu_engine::{Engine, Patch};

const SR: f32 = 48_000.0;

fn insert(module: &str, params: &str, bypass: &str) -> Patch {
    let bypass = if bypass.is_empty() {
        String::new()
    } else {
        format!(r#", "bypass": "{bypass}""#)
    };
    Patch::from_json(
        &format!(
            r#"{{"modules": [
            {{"slot": 0, "type": "confu.osc", "params": {{"level": 0.5, "freq": 220}}}},
            {{"slot": 1, "type": "{module}", "params": {params}{bypass}}}
        ],
        "cables": [
            {{"from": [0, "out"], "to": [1, "l"]}},
            {{"from": [0, "out"], "to": [1, "r"]}}
        ],
        "output": [1, "l", "r"]}}"#
        ),
        &confu_modules::MODULES,
    )
    .unwrap()
}

fn dry() -> Patch {
    Patch::from_json(
        r#"{"modules": [{"slot": 0, "type": "confu.osc", "params": {"level": 0.5, "freq": 220}}],
        "output": [0, "out"]}"#,
        &confu_modules::MODULES,
    )
    .unwrap()
}

fn render(engine: &mut Engine, frames: usize, block: usize) -> Vec<f32> {
    let mut left = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    for (l, r) in left.chunks_mut(block).zip(right.chunks_mut(block)) {
        engine.process(l, r);
    }
    left
}

fn main() {
    let tone = |mut patch: Patch, hz| {
        let source = &mut patch.modules[0];
        for (id, value) in [("freq", hz), ("level", 0.3), ("waveform", 3.0)] {
            source.params[source.descriptor.param_index(id).unwrap()] = value;
        }
        render(
            &mut Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch),
            28_800,
            128,
        )
    };
    let fundamental = |samples: &[f32], hz: f32, delay: f32| {
        let whole = delay.floor() as usize;
        let fraction = f64::from(delay.fract());
        let mut re = 0.0;
        let mut im = 0.0;
        // The last 4,800 samples contain whole cycles at the frequencies
        // below, keeping the harmonics out of the fundamental estimate.
        for i in 24_000..28_800 {
            let a = f64::from(samples[i - whole]);
            let b = f64::from(samples[i - whole - 1]);
            let sample = a + fraction * (b - a);
            let (sin, cos) =
                (std::f64::consts::TAU * f64::from(hz) * i as f64 / f64::from(SR)).sin_cos();
            re += sample * cos;
            im += sample * sin;
        }
        let level = re.hypot(im);
        assert!(level > 1e-6);
        (re / level, im / level)
    };
    for module in [
        "confu.overdrive",
        "confu.distortion",
        "confu.saturator",
        "confu.fuzz",
    ] {
        for hz in [120.0, 440.0, 660.0, 700.0, 1_000.0, 3_000.0, 8_000.0] {
            let dry = tone(dry(), hz);
            let wet = tone(insert(module, "{}", ""), hz);
            let wet = fundamental(&wet, hz, 0.0);
            let midpoint = |delay| {
                let d = fundamental(&dry, hz, delay);
                20.0 * (0.5 * (wet.0 + d.0).hypot(wet.1 + d.1)).log10()
            };
            println!(
                "{module:17} {hz:4.0} Hz  current {:6.2} dB  delayed {:6.2} dB",
                midpoint(0.0),
                midpoint(confu_modules::create(module).unwrap().latency_frames() as f32)
            );
        }
    }
}
