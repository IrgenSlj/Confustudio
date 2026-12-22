//! Every registered module must pass the generic quality bar and render
//! deterministically. New modules are covered automatically.

use crate::support;

use confu_render::{measure, quality, render_module};
use confu_sdk::{ModuleDescriptor, ModuleKind, PrepareContext};

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;

fn render_defaults(id: &str, sample_rate: f32) -> Vec<f32> {
    let descriptor = confu_modules::REGISTRY.iter().find(|d| d.id == id).unwrap();
    let mut module = confu_modules::create(id).unwrap();
    module.prepare(&PrepareContext {
        sample_rate,
        max_block: BLOCK,
    });
    let params: Vec<f32> = descriptor.params.iter().map(|p| p.default).collect();
    module.reset(&params);
    support::bind_test_sample(module.as_mut());
    render_module(module.as_mut(), &params, sample_rate as usize, BLOCK)
}

#[test]
fn every_module_meets_the_basic_quality_bar() {
    // A modulator makes no sound to judge.
    let sounds = |d: &&&ModuleDescriptor| d.kind != ModuleKind::Modulator;
    for descriptor in confu_modules::REGISTRY.iter().filter(sounds) {
        for sample_rate in [44_100.0, 48_000.0, 96_000.0] {
            let stats = measure::analyze(&render_defaults(descriptor.id, sample_rate));
            let failures = quality::basic(&stats);
            assert!(
                failures.is_empty(),
                "{} at {sample_rate} Hz: {failures:?}",
                descriptor.id
            );
        }
    }
}

#[test]
fn every_module_renders_bit_identically_twice() {
    for descriptor in confu_modules::REGISTRY {
        let a = render_defaults(descriptor.id, SR);
        let b = render_defaults(descriptor.id, SR);
        assert!(
            a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()),
            "{} is not deterministic",
            descriptor.id
        );
    }
}
