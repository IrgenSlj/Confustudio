//! `confu.master`: the stereo master bus.
//!
//! Sums the main input and the stereo return channels A–H (one per send)
//! and applies master gain.
//! The master inserts follow it, then `confu.limiter` as the last stage.

use confu_dsp::smooth::Smoother;
use confu_sdk::{
    Block, Curve, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, ParamDescriptor,
    PortDescriptor, PortKind, PrepareContext, ProcessContext, Smoothing, Taps, Unit,
};

use crate::mixer::{Measure, SENDS};

/// The sum before the master's gain, after the returns A–H among the
/// module's own channels ([`Module::taps`]).
pub const SUM: usize = SENDS;
/// Frames per inner chunk.
const CHUNK: usize = 64;

const PARAMS: [ParamDescriptor; 1 + SENDS] = [
    ParamDescriptor {
        id: "gain",
        name: "Gain",
        unit: Unit::Db,
        min: -60.0,
        max: 12.0,
        default: 0.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: 10.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "return_a",
        name: "Return A",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 1.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: 10.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "return_b",
        name: "Return B",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 1.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: 10.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "return_c",
        name: "Return C",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 1.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: 10.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "return_d",
        name: "Return D",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 1.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: 10.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "return_e",
        name: "Return E",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 1.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: 10.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "return_f",
        name: "Return F",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 1.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: 10.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "return_g",
        name: "Return G",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 1.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: 10.0 },
        labels: &[],
    },
    ParamDescriptor {
        id: "return_h",
        name: "Return H",
        unit: Unit::Percent,
        min: 0.0,
        max: 1.0,
        default: 1.0,
        curve: Curve::Fader,
        smoothing: Smoothing::Exponential { ms: 10.0 },
        labels: &[],
    },
];

const fn port(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

const INPUTS: [PortDescriptor; 2 + 2 * SENDS] = [
    port("l", "Left"),
    port("r", "Right"),
    port("return_a_l", "Return A Left"),
    port("return_a_r", "Return A Right"),
    port("return_b_l", "Return B Left"),
    port("return_b_r", "Return B Right"),
    port("return_c_l", "Return C Left"),
    port("return_c_r", "Return C Right"),
    port("return_d_l", "Return D Left"),
    port("return_d_r", "Return D Right"),
    port("return_e_l", "Return E Left"),
    port("return_e_r", "Return E Right"),
    port("return_f_l", "Return F Left"),
    port("return_f_r", "Return F Right"),
    port("return_g_l", "Return G Left"),
    port("return_g_r", "Return G Right"),
    port("return_h_l", "Return H Left"),
    port("return_h_r", "Return H Right"),
];

const OUTPUTS: [PortDescriptor; 2] = [port("l", "Left"), port("r", "Right")];

/// Descriptor for `confu.master`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.master",
    name: "Master",
    version: 5,
    kind: ModuleKind::Mixer,
    params: &PARAMS,
    inputs: &INPUTS,
    outputs: &OUTPUTS,
    block: Block {
        family: Family::Utility,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["gain", "return_a", "return_b", "return_c"],
        pages: &[Page {
            name: "Master",
            params: &[
                "gain", "return_a", "return_b", "return_c", "return_d", "return_e", "return_f",
                "return_g", "return_h",
            ],
        }],
    },
};

/// The master bus.
#[derive(Debug)]
pub struct Master {
    /// Gain, then the return levels A–H.
    smoothers: [Smoother; 1 + SENDS],
    /// Where the gain's fader stood last, and its linear gain there.
    fader: (f32, f32),
    /// Post-level `[peak_l, peak_r, energy]` per return for the last block.
    meters: [[f32; 3]; SENDS],
    /// The meters measure before the returns' levels.
    prefader: bool,
    /// Who listens to the returns at their levels, and to the [`SUM`].
    taps: Option<Box<Taps>>,
}

impl Default for Master {
    fn default() -> Self {
        Self::new()
    }
}

impl Master {
    /// A master bus at default params.
    pub fn new() -> Self {
        Self {
            smoothers: PARAMS.map(|p| Smoother::new(p.smoothing, p.default, 48_000.0)),
            fader: (0.0, confu_sdk::fader_gain(0.0)),
            meters: [[0.0; 3]; SENDS],
            prefader: false,
            taps: None,
        }
    }
}

impl Module for Master {
    fn taps(&mut self) -> Option<&mut Option<Box<Taps>>> {
        Some(&mut self.taps)
    }

    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.smoothers = PARAMS.map(|p| Smoother::new(p.smoothing, p.default, ctx.sample_rate));
    }

    fn reset(&mut self, params: &[f32]) {
        for (s, &p) in self.smoothers.iter_mut().zip(params) {
            s.reset(p);
        }
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        for (s, &p) in self.smoothers.iter_mut().zip(ctx.params.iter()) {
            s.set_target(p);
        }
        let inp = ctx.inputs;
        let params = ctx.params;
        let connected = ctx.connected_inputs;
        let [out_l, out_r] = ctx.outputs else {
            return;
        };
        let (gain, returns) = self.smoothers.split_at_mut(1);
        let meters = &mut self.meters;
        *meters = [[0.0; 3]; SENDS];
        let mut start = 0;
        while start < ctx.frames {
            let end = (start + CHUNK).min(ctx.frames);
            let mut taps = self.taps.as_deref_mut();
            out_l[start..end].copy_from_slice(&inp[0][start..end]);
            out_r[start..end].copy_from_slice(&inp[1][start..end]);
            for (k, s) in returns.iter_mut().enumerate() {
                let port = 2 + 2 * k;
                if connected & (3 << port) == 0 {
                    // No return channel on this send: its level just lands.
                    s.reset(params[1 + k]);
                    continue;
                }
                let meter = &mut meters[k];
                let [mut tap] = taps.as_mut().map_or([None], |t| t.write([k]));
                for i in start..end {
                    let level = s.tick();
                    let (x, y) = (inp[port][i], inp[port + 1][i]);
                    let (l, r) = (level * x, level * y);
                    out_l[i] += l;
                    out_r[i] += r;
                    if let Some([tl, tr]) = &mut tap {
                        (tl[i], tr[i]) = (l, r);
                    }
                    if self.prefader {
                        meter.measure(x, y);
                    } else {
                        meter.measure(l, r);
                    }
                }
            }
            if let [Some([l, r])] = taps.map_or([None], |t| t.write([SUM])) {
                l[start..end].copy_from_slice(&out_l[start..end]);
                r[start..end].copy_from_slice(&out_r[start..end]);
            }
            for i in start..end {
                let at = gain[0].tick();
                if at.to_bits() != self.fader.0.to_bits() {
                    self.fader = (at, confu_sdk::fader_gain(at));
                }
                let g = self.fader.1;
                out_l[i] *= g;
                out_r[i] *= g;
            }
            start = end;
        }
        let inv_n = 1.0 / ctx.frames.max(1) as f32;
        for meter in meters.iter_mut() {
            meter[2] *= inv_n;
        }
    }

    fn meter_before_fader(&mut self, on: bool) {
        self.prefader = on;
    }

    fn channel_meter(&self, channel: usize) -> Option<[f32; 3]> {
        self.meters.get(channel).copied()
    }

    fn at_rest(&self) -> bool {
        self.smoothers.iter().all(Smoother::settled)
            && self.meters.iter().flatten().all(|&m| m == 0.0)
    }
}
