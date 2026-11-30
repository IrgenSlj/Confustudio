//! First-party modules and the registry that names them.
//!
//! Adding a module: write `src/<name>.rs` with a `DESCRIPTOR` and a type that
//! implements [`Module`], then add it to [`REGISTRY`] and [`create`]. The
//! generic tests in `confu-render` pick it up automatically.

use confu_sdk::{Module, ModuleDescriptor};

pub mod delay;
pub mod drums;
pub mod master;
pub mod mixer;
pub mod osc;
pub mod punch;
pub mod reverb;
pub mod seq;
pub mod synth;

/// Every module type this build knows, by descriptor.
pub static REGISTRY: &[&ModuleDescriptor] = &[
    &osc::DESCRIPTOR,
    &seq::DESCRIPTOR,
    &synth::DESCRIPTOR,
    &drums::DESCRIPTOR,
    &mixer::DESCRIPTOR,
    &master::DESCRIPTOR,
    &delay::DESCRIPTOR,
    &reverb::DESCRIPTOR,
    &punch::DESCRIPTOR,
];

/// Instantiates a module by descriptor id. Allocates; never call this on the
/// audio thread's hot path.
pub fn create(id: &str) -> Option<Box<dyn Module>> {
    match id {
        "confu.osc" => Some(Box::new(osc::Osc::new())),
        "confu.seq" => Some(Box::new(seq::Seq::new())),
        "confu.synth" => Some(Box::new(synth::Synth::new())),
        "confu.drums" => Some(Box::new(drums::Drums::new())),
        "confu.mixer" => Some(Box::new(mixer::Mixer::new())),
        "confu.master" => Some(Box::new(master::Master::new())),
        "confu.delay" => Some(Box::new(delay::Delay::new())),
        "confu.reverb" => Some(Box::new(reverb::Reverb::new())),
        "confu.punch" => Some(Box::new(punch::Punch::new())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_registered_module_can_be_created() {
        for descriptor in REGISTRY {
            let module = create(descriptor.id)
                .unwrap_or_else(|| panic!("{} is registered but not creatable", descriptor.id));
            assert_eq!(module.descriptor().id, descriptor.id);
        }
    }

    #[test]
    fn ids_are_unique_and_namespaced() {
        for (i, a) in REGISTRY.iter().enumerate() {
            assert!(a.id.starts_with("confu."), "{} is not namespaced", a.id);
            for b in &REGISTRY[i + 1..] {
                assert_ne!(a.id, b.id);
            }
        }
    }

    #[test]
    fn param_descriptors_are_well_formed() {
        for descriptor in REGISTRY {
            for (i, p) in descriptor.params.iter().enumerate() {
                let at = format!("{}.{}", descriptor.id, p.id);
                assert!(p.min < p.max, "{at}: min must be below max");
                assert!(
                    (p.min..=p.max).contains(&p.default),
                    "{at}: default out of range"
                );
                match p.smoothing {
                    confu_sdk::Smoothing::None => {}
                    confu_sdk::Smoothing::Exponential { ms }
                    | confu_sdk::Smoothing::Linear { ms } => {
                        assert!(ms > 0.0, "{at}: smoothing time must be positive");
                    }
                }
                if let confu_sdk::Curve::Stepped(n) = p.curve {
                    assert!(n >= 2, "{at}: stepped needs at least two positions");
                    assert_eq!(
                        p.smoothing,
                        confu_sdk::Smoothing::None,
                        "{at}: stepped params must not be smoothed"
                    );
                }
                if p.curve == confu_sdk::Curve::Exponential {
                    assert!(p.min > 0.0, "{at}: exponential curve needs min > 0");
                }
                assert!(
                    descriptor.params[i + 1..].iter().all(|q| q.id != p.id),
                    "{at}: duplicate param id"
                );
            }
        }
    }
}
