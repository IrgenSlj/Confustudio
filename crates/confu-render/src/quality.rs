//! The generic quality bar every module must meet. See `docs/PLAN.md` §3.
//!
//! M0 checks finiteness, DC and headroom. Sample-rate stability, smoothing
//! clicks, denormals and CPU budgets are added in M1.

use crate::measure::Stats;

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
