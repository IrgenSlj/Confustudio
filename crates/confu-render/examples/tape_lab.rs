//! Bench and audition the magnetization stage before adding a tape pedal.
//! Run with `cargo run --release --locked -p confu-render --example tape_lab`
//! from the workspace. Writes level-matched WAVs to target/tape-lab.

use confu_dsp::{math, oversample::Oversampler4x, saturate::DcBlocker};
use confu_engine::{Engine, Patch};
use confu_render::{measure::analyze, render_engine, spectrum::harmonic_analysis, wav::write_f32};
use std::f64::consts::TAU;
use std::hint::black_box;
use std::time::Instant;

const RATE: usize = 48_000;
const BLOCK: usize = 128;
const FIELD_LIMIT: f32 = 8.0;
const REVERSIBLE: f32 = 0.35;
const COUPLING: f32 = 0.06;

/// L(x) = coth(x) - 1/x and its derivative, from the continued fraction
/// through denominator 11. No cancellation or singularity around zero.
fn langevin(x: f32) -> (f32, f32) {
    let z = x * x;
    let n = 3465.0 + z * (189.0 + z);
    let d = 10395.0 + z * (1260.0 + 21.0 * z);
    let ratio = n / d;
    let derivative = ratio + 2.0 * z * ((189.0 + 2.0 * z) - ratio * (1260.0 + 42.0 * z)) / d;
    (x * ratio, derivative)
}

/// Normalized Jiles–Atherton magnetization (Chowdhury, DAFx 2019, Eq. 18).
/// Field is linear over each oversampled segment, so RK4 integrates dM/dH
/// with its segment direction held constant. Ms and a are unity in these
/// units. The lab isolates hysteresis from AC bias and tape-head EQ.
#[derive(Default)]
struct Magnetization {
    field: f32,
    value: f32,
}

impl Magnetization {
    fn slope(field: f32, value: f32, direction: f32, width: f32) -> f32 {
        let (target, reversible) = langevin(field + COUPLING * value);
        let gap = target - value;
        let irreversible = if gap * direction > 0.0 {
            let weight = 1.0 - REVERSIBLE;
            weight * gap / (weight * direction * width - COUPLING * gap)
        } else {
            0.0
        };
        (irreversible + REVERSIBLE * reversible) / (1.0 - REVERSIBLE * COUPLING * reversible)
    }

    fn tick(&mut self, field: f32, width: f32) -> f32 {
        let field = field.clamp(-FIELD_LIMIT, FIELD_LIMIT);
        let delta = field - self.field;
        if delta != 0.0 {
            let direction = delta.signum();
            let half = self.field + delta * 0.5;
            let m = self.value;
            let k1 = delta * Self::slope(self.field, m, direction, width);
            let k2 = delta * Self::slope(half, m + 0.5 * k1, direction, width);
            let k3 = delta * Self::slope(half, m + 0.5 * k2, direction, width);
            let k4 = delta * Self::slope(field, m + k3, direction, width);
            self.value = (m + (k1 + 2.0 * (k2 + k3) + k4) / 6.0).clamp(-1.0, 1.0);
            self.field = field;
        }
        self.value
    }
}

#[derive(Clone, Copy)]
enum Model {
    SoftClip,
    Tape(f32),
}

#[derive(Default)]
struct Channel {
    oversampler: Oversampler4x,
    magnetization: Magnetization,
    dc: DcBlocker,
}

impl Channel {
    fn tick(&mut self, input: f32, drive: f32, model: Model, oversampled: bool) -> f32 {
        let mut stage = |x: f32| match model {
            Model::SoftClip => math::tanh(x * drive / 3.0),
            Model::Tape(width) => self.magnetization.tick(x * drive, width),
        };
        let out = if oversampled {
            self.oversampler.process(input, stage)
        } else {
            stage(input)
        };
        self.dc.tick(out)
    }
}

const MODELS: [(&str, Model); 3] = [
    ("soft-clip", Model::SoftClip),
    ("tape-narrow", Model::Tape(0.35)),
    ("tape-wide", Model::Tape(0.7)),
];

fn render(signal: &[f32], drive: f32, model: Model, oversampled: bool) -> Vec<f32> {
    let mut channel = Channel::default();
    signal
        .iter()
        .map(|&x| channel.tick(x, drive, model, oversampled))
        .collect()
}

fn sine(hz: usize, level: f32, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| level * (TAU * ((i * hz) % RATE) as f64 / RATE as f64).sin() as f32)
        .collect()
}

fn benchmark(signal: &[f32], model: Model) -> f64 {
    let mut stereo = [Channel::default(), Channel::default()];
    let mut times = Vec::new();
    let mut checksum = 0.0;
    for block in signal.chunks_exact(BLOCK).cycle().take(4000) {
        let begin = Instant::now();
        for &sample in black_box(block) {
            for channel in &mut stereo {
                checksum += channel.tick(sample, 5.0, model, true);
            }
        }
        times.push(begin.elapsed());
    }
    black_box(checksum);
    times.sort_unstable();
    times[times.len() * 95 / 100].as_secs_f64() * 1.0e6
}

fn write(name: &str, samples: &[f32]) -> std::io::Result<()> {
    let mut file = std::io::BufWriter::new(std::fs::File::create(format!(
        "target/tape-lab/{name}.wav"
    ))?);
    write_f32(&mut file, RATE as u32, 1, samples)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all("target/tape-lab")?;
    let patch = Patch::from_json(
        r#"{"tempo":118,"modules":[
            {"slot":0,"type":"confu.drums"},
            {"slot":1,"type":"confu.seq","data":[
                [0,0,0.84,1,0,0.5],[1,0.166667,0.52,1,0,0.5],
                [4,0.083333,0.79,1,0,0.5],[6,0.166667,0.51,1,0,0.5],
                [8,0,0.72,1,0,0.5],[11,0,0.62,1,0,0.5],
                [12,0.083333,0.78,1,0,0.5],[14,0.166667,0.5,1,0,0.5]
            ]}
        ],"cables":[{"from":[1,"events"],"to":[0,"events"]}],"output":[0,"out"]}"#,
        &confu_modules::MODULES,
    )?;
    let mut engine = Engine::with_patch(&confu_modules::MODULES, RATE as f32, BLOCK, &patch);
    engine.play();
    let (drums, _) = render_engine(&mut engine, 8 * RATE);
    let bass = sine(83, 0.18, drums.len());
    let signal: Vec<_> = drums.iter().zip(bass).map(|(&x, y)| x * 0.45 + y).collect();
    let mut dry_path = Oversampler4x::new();
    let dry: Vec<_> = signal
        .iter()
        .map(|&x| dry_path.process(x, |sample| sample))
        .collect();
    let reference = analyze(&dry).rms;
    write("dry", &dry)?;

    for (name, model) in MODELS {
        let mut wet = render(&signal, 5.0, model, true);
        let makeup = reference / analyze(&wet).rms;
        wet.iter_mut().for_each(|x| *x *= makeup);
        let level = analyze(&wet);
        assert!(level.finite && level.peak < 1.0);
        write(name, &wet)?;

        // The aligned dry path runs through the same linear 4× path.
        // Fade out and back while the nonlinear path keeps its history.
        let mut transition = Vec::with_capacity(wet.len());
        let mut max_switch_step = 0.0_f32;
        for (i, (&a, &b)) in dry.iter().zip(&wet).enumerate() {
            let n = 480;
            let midpoint = 3 * RATE;
            let start = 2 * RATE;
            let end = (i.saturating_sub(start).min(n)) as f32 / n as f32;
            let back = (i.saturating_sub(midpoint).min(n)) as f32 / n as f32;
            let mix = 1.0 - end + back;
            let y = a + (b - a) * (mix * mix * (3.0 - 2.0 * mix));
            if (start..start + n).contains(&i) || (midpoint..midpoint + n).contains(&i) {
                max_switch_step = max_switch_step.max(f32::abs(y - transition[i - 1]));
            }
            transition.push(y);
        }
        assert_eq!(
            &transition[2 * RATE + 480..3 * RATE],
            &dry[2 * RATE + 480..3 * RATE]
        );
        write(&format!("{name}-bypass"), &transition)?;

        let peak = analyze(&render(&sine(307, 2.0, 2 * RATE), 8.0, model, true));
        assert!(peak.finite && peak.peak < 1.25);
        println!(
            "{name:12} RMS {:+.2} dBFS, matched peak {:+.2} dBFS, overload peak {:+.2} dBFS, switch Δ {:.3}, stereo block p95 {:.1} µs",
            level.rms_db(),
            level.peak_db(),
            peak.peak_db(),
            max_switch_step,
            benchmark(&signal, model)
        );
        for hz in [1009, 7013, 9973] {
            let input = sine(hz, 0.65, 2 * RATE);
            let alias = |os| {
                let output = render(&input, 6.0, model, os);
                harmonic_analysis(&output[RATE..], hz).aliasing_db()
            };
            println!(
                "  {hz:4} Hz alias + noise {:6.1} dB at 1×, {:6.1} dB at 4×",
                alias(false),
                alias(true)
            );
        }
    }

    let mut model = Magnetization::default();
    let mut crossing = [0.0; 2];
    let mut area = 0.0_f64;
    let mut previous = 0.0;
    for i in 0..=4_000 {
        let field = match i {
            0..=1000 => i as f32 * -0.003,
            1001..=3000 => -3.0 + (i - 1000) as f32 * 0.003,
            _ => 3.0 - (i - 3000) as f32 * 0.003,
        };
        let output = model.tick(field, 0.7);
        if i >= 1000 {
            area += f64::from(output * (field - previous));
        }
        if i == 2000 {
            crossing[0] = output;
        }
        if i == 4000 {
            crossing[1] = output;
        }
        previous = field;
    }
    assert!(crossing[0] < -0.05 && crossing[1] > 0.05);
    println!("Wide loop M at H=0 {crossing:.4?}, signed area {area:.3}");
    Ok(())
}
