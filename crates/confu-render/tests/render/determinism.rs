//! Determinism (B8): every patch renders the same bits at any block size, at
//! every rate, from the start and after a locate.

use crate::support::on_every_core;
use confu_engine::{Engine, Patch};

const PATCHES: &[(&str, &str)] = &[
    (
        "acid-circuit",
        include_str!("../../../../examples/acid-circuit.json"),
    ),
    ("acid", include_str!("../../../../examples/acid.json")),
    ("beat", include_str!("../../../../examples/beat.json")),
    ("chords", include_str!("../../../../examples/chords.json")),
    ("mono", include_str!("../../../../examples/mono.json")),
    (
        "piano-coupled",
        include_str!("../../../../examples/piano-coupled.json"),
    ),
    ("piano", include_str!("../../../../examples/piano.json")),
    (
        "poly-arp",
        include_str!("../../../../examples/poly-arp.json"),
    ),
    ("poly", include_str!("../../../../examples/poly.json")),
];

/// (prepared block, host block): primes, the usual sizes, one host block
/// larger than prepared, and a prepared block of one.
const BLOCKS: &[(usize, usize)] = &[
    (128, 1),
    (128, 2),
    (128, 3),
    (128, 7),
    (128, 13),
    (128, 127),
    (128, 1_024),
    (1, 1),
    (61, 61),
    (1_024, 1_024),
    (1_024, 997),
];

const RATES: &[f32] = &[44_100.0, 48_000.0, 96_000.0];

fn render(text: &str, rate: f32, prepared: usize, host: usize, locate: Option<f64>) -> Vec<u32> {
    let patch = Patch::from_json(text, &confu_modules::MODULES).unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, rate, prepared, &patch);
    if let Some(tick) = locate {
        engine.seek(tick);
    }
    engine.play();
    let frames = (rate * 1.5) as usize;
    let mut left = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    for (l, r) in left.chunks_mut(host).zip(right.chunks_mut(host)) {
        engine.process(l, r);
    }
    left.iter()
        .zip(&right)
        .flat_map(|(l, r)| [l.to_bits(), r.to_bits()])
        .collect()
}

fn matrix(locate: Option<f64>) {
    let runs: Vec<_> = PATCHES
        .iter()
        .flat_map(|&patch| RATES.iter().map(move |&rate| (patch, rate)))
        .collect();
    on_every_core(&runs, |&((name, text), rate)| {
        same_at_any_block_size(name, text, rate, locate);
    });
}

fn same_at_any_block_size(name: &str, text: &str, rate: f32, locate: Option<f64>) {
    let reference = render(text, rate, 128, 128, locate);
    assert!(
        reference.iter().any(|&b| f32::from_bits(b) != 0.0),
        "{name} @ {rate} is silent"
    );
    for &(prepared, host) in BLOCKS {
        let other = render(text, rate, prepared, host, locate);
        let first = reference.iter().zip(&other).position(|(a, b)| a != b);
        assert_eq!(
            first, None,
            "{name} @ {rate} Hz, prepared {prepared}, host {host}, locate {locate:?}: \
             first differing sample (interleaved)"
        );
    }
}

#[test]
fn pattern_b8_block_size_matrix() {
    matrix(None);
}

#[test]
fn pattern_b8_block_size_matrix_after_a_locate() {
    // Off the grid, just before the second bar (960 ticks per quarter).
    matrix(Some(4.0 * 960.0 - 333.3));
}
