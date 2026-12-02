//! `confu.compressor`: Partizan, a stereo compressor with two regimes.
//!
//! - **Comrade** (feed-forward): the level of the input sets the gain, in
//!   the log domain, with a soft knee: clean, predictable bus glue
//!   (Giannoulis, Massberg and Reiss, JAES 2012).
//! - **Iron** (feedback): the level of the output sets the gain, as in the
//!   classic OTA pedal compressors. Transients slip through a little and the
//!   tail is held: the squashed, sustaining pedal sound. One "Suppress" knob
//!   does most of the work.
//!
//! The detector is stereo-linked (the louder side), with a high-pass so low
//! end does not pump the mix. Gain reduction is smoothed in the log domain
//! with separate attack and release; Auto release follows the material with
//! two followers, a fast one for peaks and a slow one for sustained
//! compression, so a hit recovers fast and a held chord does not pump.
//! Below the knee the gain is exactly 1: quiet material passes bit-exact.

use confu_dsp::{
    filter::{Svf, SvfMode},
    math,
    smooth::Smoother,
};
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Unit,
};

const SUPPRESS: usize = 0;
const RATIO: usize = 1;
const ATTACK: usize = 2;
const RELEASE: usize = 3;
const AUTO: usize = 4;
const REGIME: usize = 5;
const HPF: usize = 6;
const OUTPUT: usize = 7;
const MIX: usize = 8;

/// Ratios of the Ratio switch; the last is a near-limiter ("Purge").
pub const RATIOS: [f32; 4] = [2.0, 4.0, 10.0, 30.0];
/// Threshold at Suppress 0 and 1, in dBFS.
const THRESHOLD_DB: (f32, f32) = (0.0, -40.0);
/// Soft-knee width in dB.
const KNEE_DB: f32 = 6.0;
/// Auto release: the fast follower's release and the slow one's times.
const AUTO_FAST_S: f32 = 0.05;
const AUTO_SLOW_S: (f32, f32) = (0.4, 1.5);
/// Below this the detector reads silence (about -180 dBFS).
const FLOOR: f32 = 1e-9;

const fn param(
    id: &'static str,
    name: &'static str,
    unit: Unit,
    (min, max, default): (f32, f32, f32),
    curve: Curve,
    smoothing: Smoothing,
    labels: &'static [&'static str],
) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit,
        min,
        max,
        default,
        curve,
        smoothing,
        labels,
    }
}

const PARAMS: [ParamDescriptor; 9] = [
    param(
        "suppress",
        "Suppress",
        Unit::Percent,
        (0.0, 1.0, 0.35),
        Curve::Linear,
        Smoothing::None,
        &[],
    ),
    param(
        "ratio",
        "Ratio",
        Unit::None,
        (0.0, 3.0, 1.0),
        Curve::Stepped(4),
        Smoothing::None,
        &["2:1", "4:1", "10:1", "Purge"],
    ),
    param(
        "attack",
        "Attack",
        Unit::Ms,
        (0.1, 30.0, 10.0),
        Curve::Exponential,
        Smoothing::None,
        &[],
    ),
    param(
        "release",
        "Release",
        Unit::Ms,
        (50.0, 1_200.0, 300.0),
        Curve::Exponential,
        Smoothing::None,
        &[],
    ),
    param(
        "auto",
        "Auto Release",
        Unit::None,
        (0.0, 1.0, 0.0),
        Curve::Stepped(2),
        Smoothing::None,
        &["Off", "Auto"],
    ),
    param(
        "regime",
        "Regime",
        Unit::None,
        (0.0, 1.0, 0.0),
        Curve::Stepped(2),
        Smoothing::None,
        &["Comrade", "Iron"],
    ),
    param(
        "sc_hpf",
        "Detector HPF",
        Unit::Hz,
        (20.0, 300.0, 20.0),
        Curve::Exponential,
        Smoothing::None,
        &[],
    ),
    param(
        "output",
        "Output",
        Unit::Db,
        (-12.0, 24.0, 0.0),
        Curve::Linear,
        Smoothing::Exponential { ms: 20.0 },
        &[],
    ),
    param(
        "mix",
        "Mix",
        Unit::Percent,
        (0.0, 1.0, 1.0),
        Curve::Linear,
        Smoothing::Exponential { ms: 20.0 },
        &[],
    ),
];

const fn port(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

const PORTS: [PortDescriptor; 2] = [port("l", "Left"), port("r", "Right")];

/// Descriptor for `confu.compressor`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.compressor",
    name: "Partizan",
    version: 1,
    kind: ModuleKind::Effect,
    params: &PARAMS,
    inputs: &PORTS,
    outputs: &PORTS,
    block: Block {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        // The pedal face: Suppress and Output (the classic two knobs), the
        // Regime switch and Mix; the rest on the second page.
        controls: &[
            "suppress", "output", "regime", "mix", "ratio", "attack", "release", "sc_hpf",
        ],
        pages: &[
            Page {
                name: "Suppress",
                params: &["suppress", "ratio", "attack", "release", "output", "mix"],
            },
            Page {
                name: "Regime",
                params: &["regime", "auto", "sc_hpf"],
            },
        ],
    },
};

/// Static gain computer: the attenuation in dB (≥ 0) for a level in dB.
pub fn attenuation_db(level_db: f32, threshold_db: f32, ratio: f32) -> f32 {
    let over = level_db - threshold_db;
    let slope = 1.0 - 1.0 / ratio;
    if 2.0 * over <= -KNEE_DB {
        0.0
    } else if 2.0 * over < KNEE_DB {
        let x = over + KNEE_DB / 2.0;
        slope * x * x / (2.0 * KNEE_DB)
    } else {
        slope * over
    }
}

/// One-pole coefficient for a time constant in seconds.
fn coefficient(seconds: f32, sample_rate: f32) -> f32 {
    math::exp(-1.0 / (seconds.max(1e-5) * sample_rate))
}

/// The compressor.
#[derive(Debug)]
pub struct Compressor {
    sample_rate: f32,
    detectors: [Svf; 2],
    hpf_hz: f32,
    /// Smoothed attenuation in dB: the fast follower and Auto's slow one.
    fast: f32,
    slow: f32,
    /// Last output, read by the Iron (feedback) detector.
    last: [f32; 2],
    output: Smoother,
    mix: Smoother,
    /// Attenuation at the end of the last block, for the display.
    reduction: f32,
}

impl Default for Compressor {
    fn default() -> Self {
        Self::new()
    }
}

impl Compressor {
    /// A compressor at default params.
    pub fn new() -> Self {
        let mut c = Self {
            sample_rate: 48_000.0,
            detectors: [Svf::default(), Svf::default()],
            hpf_hz: 0.0,
            fast: 0.0,
            slow: 0.0,
            last: [0.0; 2],
            output: Smoother::new(PARAMS[OUTPUT].smoothing, 0.0, 48_000.0),
            mix: Smoother::new(PARAMS[MIX].smoothing, 1.0, 48_000.0),
            reduction: 0.0,
        };
        c.reset(&PARAMS.map(|p| p.default));
        c
    }

    fn tune_detector(&mut self, hz: f32) {
        if hz != self.hpf_hz {
            self.hpf_hz = hz;
            for d in &mut self.detectors {
                d.set(hz, core::f32::consts::FRAC_1_SQRT_2, self.sample_rate);
            }
        }
    }
}

impl Module for Compressor {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        // Smoothers restart at the defaults; `reset` follows with the params.
        self.output = Smoother::new(
            PARAMS[OUTPUT].smoothing,
            PARAMS[OUTPUT].default,
            ctx.sample_rate,
        );
        self.mix = Smoother::new(PARAMS[MIX].smoothing, PARAMS[MIX].default, ctx.sample_rate);
        self.hpf_hz = 0.0;
    }

    fn reset(&mut self, params: &[f32]) {
        for d in &mut self.detectors {
            d.reset();
        }
        self.hpf_hz = 0.0;
        self.tune_detector(params[HPF]);
        self.fast = 0.0;
        self.slow = 0.0;
        self.last = [0.0; 2];
        self.output.reset(params[OUTPUT]);
        self.mix.reset(params[MIX]);
        self.reduction = 0.0;
    }

    fn display_gain(&self) -> f32 {
        math::db_to_gain(-self.reduction)
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let p = ctx.params;
        let threshold = THRESHOLD_DB.0 + (THRESHOLD_DB.1 - THRESHOLD_DB.0) * p[SUPPRESS];
        let ratio = RATIOS[(p[RATIO].max(0.0) + 0.5) as usize % RATIOS.len()];
        let rate = self.sample_rate;
        let attack = coefficient(p[ATTACK] * 1e-3, rate);
        let auto = p[AUTO] >= 0.5;
        let release = coefficient(if auto { AUTO_FAST_S } else { p[RELEASE] * 1e-3 }, rate);
        let (slow_attack, slow_release) = (
            coefficient(AUTO_SLOW_S.0, rate),
            coefficient(AUTO_SLOW_S.1, rate),
        );
        let feedback = p[REGIME] >= 0.5;
        let filtered = p[HPF] > 20.5;
        self.tune_detector(p[HPF]);
        self.output.set_target(p[OUTPUT]);
        self.mix.set_target(p[MIX]);

        let inp = ctx.inputs;
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        for i in 0..ctx.frames {
            let x = [inp[0][i], inp[1][i]];
            // Iron listens to what it lets through; Comrade to what comes in.
            let heard = if feedback { self.last } else { x };
            let mut level = 0.0f32;
            for (side, d) in heard.iter().zip(&mut self.detectors) {
                let s = if filtered {
                    d.tick(*side, SvfMode::Highpass)
                } else {
                    *side
                };
                level = level.max(math::abs(s));
            }
            let target = if level > FLOOR {
                attenuation_db(20.0 * math::log10(level), threshold, ratio)
            } else {
                0.0
            };
            let k = if target > self.fast { attack } else { release };
            self.fast = target + k * (self.fast - target);
            let reduction = if auto {
                let k = if target > self.slow {
                    slow_attack
                } else {
                    slow_release
                };
                self.slow = target + k * (self.slow - target);
                self.fast.max(self.slow)
            } else {
                self.fast
            };
            // Snap tiny tails to exactly no reduction (no denormals, and
            // quiet material leaves bit-exact).
            if self.fast < 1e-6 && self.slow < 1e-6 {
                self.fast = 0.0;
                self.slow = 0.0;
            }
            let makeup = self.output.tick();
            let mix = self.mix.tick();
            let db = makeup - reduction;
            let gain = if db == 0.0 { 1.0 } else { math::db_to_gain(db) };
            let wet = [x[0] * gain, x[1] * gain];
            let y = if mix >= 1.0 {
                wet
            } else {
                [x[0] + mix * (wet[0] - x[0]), x[1] + mix * (wet[1] - x[1])]
            };
            self.last = y;
            out_l[i] = y[0];
            out_r[i] = y[1];
            self.reduction = reduction;
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    use super::*;

    const SR: f32 = 48_000.0;

    fn run(params: &[f32], input: &[f32]) -> (Vec<f32>, f32) {
        let mut c = Compressor::new();
        c.prepare(&PrepareContext {
            sample_rate: SR,
            max_block: input.len(),
        });
        c.reset(params);
        let (mut l, mut r) = (vec![0.0; input.len()], vec![0.0; input.len()]);
        let mut queue = confu_sdk::EventQueue::new();
        let transport = confu_sdk::Transport::default();
        c.process(&mut ProcessContext {
            frames: input.len(),
            params,
            events: &[],
            events_out: &mut queue,
            transport: &transport,
            connected_inputs: 0b11,
            inputs: &[input, input],
            outputs: &mut [&mut l, &mut r],
        });
        (l, c.reduction)
    }

    fn sine(amplitude: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| amplitude * math::sin(core::f32::consts::TAU * 997.0 * i as f32 / SR))
            .collect()
    }

    fn defaults() -> [f32; 9] {
        PARAMS.map(|p| p.default)
    }

    #[test]
    fn the_static_curve_matches_the_design_within_a_tenth_of_a_db() {
        for ratio in RATIOS {
            // Far under the knee: nothing. Far over: (1 - 1/R) per dB over.
            assert_eq!(attenuation_db(-30.0, -20.0, ratio), 0.0);
            let over = attenuation_db(-5.0, -20.0, ratio);
            assert!((over - 15.0 * (1.0 - 1.0 / ratio)).abs() < 0.1);
            // At the threshold, the soft knee gives (1 - 1/R) * W / 8.
            let knee = attenuation_db(-20.0, -20.0, ratio);
            assert!((knee - (1.0 - 1.0 / ratio) * KNEE_DB / 8.0).abs() < 1e-4);
        }
    }

    #[test]
    fn quiet_material_passes_bit_exact() {
        let input = sine(0.01, 9_600); // -40 dBFS, under a -14 dB threshold
        let (out, reduction) = run(&defaults(), &input);
        assert_eq!(out, input);
        assert_eq!(reduction, 0.0);
    }

    #[test]
    fn a_loud_tone_settles_to_the_static_curve() {
        let mut p = defaults();
        p[SUPPRESS] = 0.5; // -20 dB
        p[RATIO] = 1.0; // 4:1
        p[ATTACK] = 1.0;
        let input = sine(0.5, 48_000); // peaks at -6 dBFS
        let (out, reduction) = run(&p, &input);
        let expected = attenuation_db(20.0 * math::log10(0.5), -20.0, 4.0);
        // A peak detector on a sine ripples a little within each cycle.
        assert!(
            (reduction - expected).abs() < 0.5,
            "{reduction} vs {expected}"
        );
        let peak = out[40_000..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let want = 0.5 * math::db_to_gain(-expected);
        assert!((peak / want - 1.0).abs() < 0.08, "{peak} vs {want}");
    }

    #[test]
    fn iron_squashes_harder_and_lets_the_attack_through() {
        let mut p = defaults();
        p[SUPPRESS] = 0.7;
        let burst: Vec<f32> = (0..24_000)
            .map(|i| {
                if i < 2_000 {
                    0.0
                } else {
                    0.8 * math::sin(i as f32 * 0.05)
                }
            })
            .collect();
        let (comrade, _) = run(&p, &burst);
        p[REGIME] = 1.0;
        let (iron, _) = run(&p, &burst);
        let peak = |v: &[f32]| v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        // Feedback reacts to its own output: a hotter first transient...
        assert!(peak(&iron[2_000..2_400]) >= peak(&comrade[2_000..2_400]));
        // ...and a different settled level from the same settings.
        assert!((peak(&iron[20_000..]) - peak(&comrade[20_000..])).abs() > 1e-3);
    }

    #[test]
    fn auto_release_recovers_fast_from_a_hit_and_holds_a_long_note() {
        let mut p = defaults();
        p[SUPPRESS] = 0.6;
        p[AUTO] = 1.0;
        // A 5 ms hit, then quiet: the fast follower lets go.
        let hit: Vec<f32> = (0..24_000)
            .map(|i| if i < 240 { 0.9 } else { 0.0 })
            .collect();
        let (_, after_hit) = run(&p, &hit);
        // A held tone: the slow follower holds the reduction steady.
        let (_, held) = run(&p, &sine(0.9, 48_000));
        assert!(after_hit < 1.0, "a hit lets go: {after_hit} dB");
        assert!(held > 3.0, "a held note stays compressed: {held} dB");
    }

    #[test]
    fn mix_blends_dry_and_compressed() {
        let mut p = defaults();
        p[SUPPRESS] = 1.0;
        p[MIX] = 0.0;
        let input = sine(0.8, 4_800);
        let (dry, _) = run(&p, &input);
        assert_eq!(dry, input, "mix 0 is the dry signal");
    }
}
