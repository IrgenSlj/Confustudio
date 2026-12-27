//! The generic quality bar every module must meet. See `docs/PLAN.md` §3.
//!
//! M0 checks finiteness, DC and headroom. Sample-rate stability, smoothing
//! clicks, denormals and CPU budgets are added in M1.

use std::sync::Arc;

use confu_assets::{Sample, canonical};
use confu_sdk::{Module, ModuleDescriptor, ModuleKind, PortDescriptor, PortKind, PrepareContext};

use crate::{measure::Stats, render_outputs};

/// Largest permitted DC offset at default params.
pub const MAX_DC: f32 = 1.0e-3;

/// Largest permitted peak at default params: +6 dBFS.
pub const MAX_PEAK: f32 = 2.0;

/// Returns one message per failed check; empty means it passed.
pub fn basic(stats: &Stats) -> Vec<String> {
    let mut failures = Vec::new();
    if !stats.finite {
        failures.push("output contains NaN or infinity".to_owned());
    }
    if stats.dc.abs() >= MAX_DC {
        failures.push(format!("DC offset {:.2e} exceeds {MAX_DC:.0e}", stats.dc));
    }
    if stats.peak > MAX_PEAK {
        failures.push(format!("peak {:.1} dBFS exceeds +6 dBFS", stats.peak_db()));
    }
    failures
}

/// The fixture's output buffers, in descriptor order.
pub struct Diagnostic {
    /// One buffer per signal output port.
    pub outputs: Vec<Vec<f32>>,
    /// The fixture installed a recording for playback.
    pub recording: bool,
}

/// Prepares the same one-second module fixture for the CLI and quality tests.
///
/// # Errors
/// The module cannot be created or its recording cannot be loaded.
pub fn diagnose(
    descriptor: &ModuleDescriptor,
    sample_rate: f32,
    block: usize,
) -> Result<Diagnostic, String> {
    let mut module = confu_modules::create(descriptor.id)
        .ok_or_else(|| format!("{} is registered but not creatable", descriptor.id))?;
    module.prepare(&PrepareContext {
        sample_rate,
        max_block: block,
    });
    let mut params: Vec<_> = descriptor.params.iter().map(|p| p.default).collect();
    // PL-1 starts paused. Open the transport for the recording fixture.
    if descriptor.id == confu_modules::deck::DESCRIPTOR.id {
        let play = descriptor
            .param_index("play")
            .ok_or("deck has no play control")?;
        params[play] = 1.0;
    }
    module.reset(&params);
    let recording = bind_test_sample(module.as_mut())?;
    let outputs = render_outputs(
        module.as_mut(),
        &params,
        sample_rate as usize,
        block,
        f64::from(sample_rate),
        descriptor.outputs.len(),
    );
    Ok(Diagnostic { outputs, recording })
}

/// Binds the suite's stereo recording to the sampler or deck.
///
/// # Errors
/// The fixture cannot be built or the module does not bind it.
pub fn bind_test_sample(module: &mut dyn Module) -> Result<bool, String> {
    if !matches!(module.descriptor().id, "confu.sampler" | "confu.deck") {
        return Ok(false);
    }
    const FRAMES: usize = 4096;
    let tone = |cycles: f32| {
        (0..FRAMES)
            .map(|frame| {
                if frame + 1 == FRAMES {
                    0.0
                } else {
                    let time = frame as f32 / (FRAMES - 1) as f32;
                    0.3 * (time * cycles * std::f32::consts::TAU).sin()
                }
            })
            .collect::<Vec<_>>()
    };
    let bytes = canonical(44_100, &[&tone(12.0_f32), &tone(20.0)])?;
    let sample = Sample::from_canonical(&bytes)?;
    if !module.write_data(0, &[0.0; 16]) || !module.sample_keys().contains(&[0; 32]) {
        return Err(format!(
            "{} did not accept the test recording",
            module.descriptor().id
        ));
    }
    module.bind_sample(&[0; 32], Arc::new(sample));
    Ok(true)
}

/// Checks a measured port using the kind of signal it carries.
pub fn signal(
    descriptor: &ModuleDescriptor,
    port: &PortDescriptor,
    stats: &Stats,
    recording: bool,
) -> Vec<String> {
    match port.kind {
        PortKind::Audio => {
            let mut failed = basic(stats);
            if recording && stats.peak == 0.0 {
                failed.push("the test recording is silent".into());
            }
            failed
        }
        PortKind::Control if !stats.finite => {
            vec!["control output contains NaN or infinity".into()]
        }
        // A modulator emits normalized control. Other control ports can
        // carry quantities such as tempo in BPM.
        PortKind::Control if descriptor.kind == ModuleKind::Modulator && stats.peak > 1.0 => {
            vec!["modulator output exceeds the normalized range".into()]
        }
        PortKind::Control => Vec::new(),
    }
}
