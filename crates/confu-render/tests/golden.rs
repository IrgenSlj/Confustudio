//! Ratchet: no DSP metric may get worse than `tests/legacy/golden/metrics.json`.
//!
//! After a genuine improvement, regenerate the file with
//! `cargo run -p confu-cli --release -- measure --write-golden` and commit it.
//! Every metric is lower-is-better, so improvements only ever lower values.

mod support;

use confu_render::report::{dsp_metrics, parse_golden_json};

/// Allowed noise between machines and toolchains, in dB.
const TOLERANCE: f64 = 0.05;

#[test]
fn no_metric_regresses_against_the_golden_file() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/legacy/golden/metrics.json"
    );
    let text = std::fs::read_to_string(path).expect("tests/legacy/golden/metrics.json exists");
    let golden = parse_golden_json(&text).unwrap();
    let current = dsp_metrics();

    let mut failures = Vec::new();
    for g in &golden {
        match current.iter().find(|c| c.name == g.name) {
            Some(c) if c.value > g.value + TOLERANCE => failures.push(format!(
                "{}: {:.4} is worse than golden {:.4}",
                g.name, c.value, g.value
            )),
            Some(_) => {}
            None => failures.push(format!("{}: no longer measured", g.name)),
        }
    }
    for c in &current {
        if !golden.iter().any(|g| g.name == c.name) {
            failures.push(format!("{}: missing from the golden file", c.name));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
