//! Every registered module must pass the generic quality bar and render
//! deterministically. New modules are covered automatically.

use confu_render::{measure, quality};

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;

#[test]
fn every_module_meets_the_basic_quality_bar() {
    for descriptor in confu_modules::REGISTRY {
        for sample_rate in [44_100.0, 48_000.0, 96_000.0] {
            let fixture = quality::diagnose(descriptor, sample_rate, BLOCK).unwrap();
            for (port, samples) in descriptor.outputs.iter().zip(fixture.outputs) {
                let failures = quality::signal(
                    descriptor,
                    port,
                    &measure::analyze(&samples),
                    fixture.recording,
                );
                assert!(
                    failures.is_empty(),
                    "{}.{} at {sample_rate} Hz: {failures:?}",
                    descriptor.id,
                    port.id
                );
            }
        }
    }
}

#[test]
fn every_module_renders_bit_identically_twice() {
    for descriptor in confu_modules::REGISTRY {
        let a = quality::diagnose(descriptor, SR, BLOCK).unwrap();
        let b = quality::diagnose(descriptor, SR, BLOCK).unwrap();
        for ((port, a), b) in descriptor.outputs.iter().zip(a.outputs).zip(b.outputs) {
            assert!(
                a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits()),
                "{}.{} is not deterministic",
                descriptor.id,
                port.id
            );
        }
    }
}
