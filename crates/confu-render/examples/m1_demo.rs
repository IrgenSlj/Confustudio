//! Renders listening examples for the M1 DSP blocks into `target/demo/`.
//!
//!     cargo run -p confu-render --release --example m1_demo
//!
//! Each A/B pair differs only in the technique being demonstrated, so the
//! difference you hear is the point of the block.

use std::fs::{self, File};
use std::io::BufWriter;

use confu_dsp::env::Adsr;
use confu_dsp::filter::Ladder;
use confu_dsp::math;
use confu_dsp::osc::{Oscillator, Waveform};
use confu_dsp::saturate::{Saturator, tanh_curve};
use confu_render::wav;

const SR: f32 = 48_000.0;

/// Exponential sweep from `from` to `to` Hz over `seconds`, as a frequency
/// per sample.
fn sweep(from: f32, to: f32, seconds: f32) -> impl Iterator<Item = f32> {
    let n = (seconds * SR) as usize;
    (0..n).map(move |i| from * math::pow(to / from, i as f32 / n as f32))
}

fn write(name: &str, samples: &[f32]) {
    let path = format!("target/demo/{name}.wav");
    let file = File::create(&path).expect("create demo file");
    wav::write_f32(&mut BufWriter::new(file), SR as u32, 1, samples).expect("write demo file");
    println!("  {path}");
}

fn main() {
    fs::create_dir_all("target/demo").expect("create target/demo");
    println!("writing:");

    // 1. Saw sweep: band-limited vs naive. Listen for the naive version's
    //    whistling tones that move *down* while the pitch goes up: aliasing.
    let mut osc = Oscillator::new(Waveform::Saw);
    let band_limited: Vec<f32> = sweep(50.0, 12_000.0, 8.0)
        .map(|f| {
            osc.set_frequency(f, SR);
            0.25 * osc.tick()
        })
        .collect();
    write("01a_saw_sweep_band_limited", &band_limited);
    let mut phase = 0.0_f32;
    let naive: Vec<f32> = sweep(50.0, 12_000.0, 8.0)
        .map(|f| {
            phase = (phase + f / SR).fract();
            0.25 * (2.0 * phase - 1.0)
        })
        .collect();
    write("01b_saw_sweep_naive", &naive);

    // 2. Resonant ladder sweep over a 55 Hz saw, rising into self-oscillation.
    let mut osc = Oscillator::new(Waveform::Saw);
    osc.set_frequency(55.0, SR);
    let mut ladder = Ladder::default();
    let n = (8.0 * SR) as usize;
    let filtered: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let cutoff = 80.0 * math::pow(100.0, 0.5 - 0.5 * math::sin(math::TAU * t * 2.0 + 1.57));
            ladder.set(cutoff, 0.2 + 0.8 * t, SR);
            0.5 * ladder.tick(0.5 * osc.tick())
        })
        .collect();
    write("02_ladder_sweep_resonance_rising", &filtered);

    // 3. Hard saturation of a sine sweep: naive vs 4x oversampled. The naive
    //    version grows inharmonic grit in the high register.
    let mut sine = Oscillator::new(Waveform::Sine);
    let tone: Vec<f32> = sweep(200.0, 8_000.0, 6.0)
        .map(|f| {
            sine.set_frequency(f, SR);
            0.8 * sine.tick()
        })
        .collect();
    let naive_sat: Vec<f32> = tone.iter().map(|&x| 0.3 * tanh_curve(10.0 * x)).collect();
    write("03b_saturation_naive", &naive_sat);
    let mut sat = Saturator::default();
    sat.set(10.0, 0.0, SR);
    let os_sat: Vec<f32> = tone.iter().map(|&x| 3.0 * sat.tick(x)).collect();
    write("03a_saturation_4x_oversampled", &os_sat);

    // 4. Plucks: pulse through the ladder, shaped by the ADSR.
    let mut osc = Oscillator::new(Waveform::Pulse);
    osc.set_pulse_width(0.3);
    let mut ladder = Ladder::default();
    let mut env = Adsr::default();
    env.set(2.0, 180.0, 0.0, 180.0, SR);
    let notes = [110.0, 146.83, 164.81, 220.0, 196.0, 164.81, 146.83, 130.81];
    let step = (0.25 * SR) as usize;
    let plucks: Vec<f32> = (0..notes.len() * step * 2)
        .map(|i| {
            if i % step == 0 {
                osc.set_frequency(notes[(i / step) % notes.len()], SR);
                env.gate_on();
            }
            let e = env.tick();
            ladder.set(200.0 + 4_000.0 * e * e, 0.6, SR);
            0.6 * e * ladder.tick(osc.tick())
        })
        .collect();
    write("04_plucks_pulse_ladder_adsr", &plucks);
}
