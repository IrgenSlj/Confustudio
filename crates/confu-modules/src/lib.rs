//! First-party modules and the registry that names them.
//!
//! Adding a module: write `src/<name>.rs` with a `DESCRIPTOR` and a type that
//! implements [`Module`], then add it to [`REGISTRY`] and [`create`]. The
//! generic tests in `confu-render` pick it up automatically.

use confu_sdk::{Module, ModuleDescriptor};

pub mod acid;
pub mod compressor;
pub mod delay;
pub mod distortion;
pub mod drums;
pub mod ducker;
pub mod echo;
pub mod ensemble;
pub mod eq;
pub mod fuzz;
pub mod group;
pub mod limiter;
pub mod master;
pub mod mixer;
pub mod mono;
pub mod osc;
pub mod overdrive;
pub mod piano;
pub mod poly;
pub mod punch;
pub mod reverb;
pub mod sampler;
pub mod saturator;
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
    &limiter::DESCRIPTOR,
    &delay::DESCRIPTOR,
    &reverb::DESCRIPTOR,
    &punch::DESCRIPTOR,
    &group::DESCRIPTOR,
    &compressor::DESCRIPTOR,
    &ducker::DESCRIPTOR,
    &eq::DESCRIPTOR,
    &overdrive::DESCRIPTOR,
    &saturator::DESCRIPTOR,
    &distortion::DESCRIPTOR,
    &fuzz::DESCRIPTOR,
    &ensemble::DESCRIPTOR,
    &echo::DESCRIPTOR,
    &acid::DESCRIPTOR,
    &mono::DESCRIPTOR,
    &poly::DESCRIPTOR,
    &piano::DESCRIPTOR,
    &sampler::DESCRIPTOR,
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
        "confu.limiter" => Some(Box::new(limiter::Limiter::new())),
        "confu.delay" => Some(Box::new(delay::Delay::new())),
        "confu.reverb" => Some(Box::new(reverb::Reverb::new())),
        "confu.punch" => Some(Box::new(punch::Punch::new())),
        "confu.group" => Some(Box::new(group::Group::new())),
        "confu.compressor" => Some(Box::new(compressor::Compressor::new())),
        "confu.ducker" => Some(Box::new(ducker::Ducker::new())),
        "confu.eq" => Some(Box::new(eq::Eq::new())),
        "confu.overdrive" => Some(Box::new(overdrive::Overdrive::new())),
        "confu.saturator" => Some(Box::new(saturator::Saturator::new())),
        "confu.distortion" => Some(Box::new(distortion::Distortion::new())),
        "confu.fuzz" => Some(Box::new(fuzz::Fuzz::new())),
        "confu.ensemble" => Some(Box::new(ensemble::Ensemble::new())),
        "confu.echo" => Some(Box::new(echo::Echo::new())),
        "confu.acid" => Some(Box::new(acid::Acid::new())),
        "confu.mono" => Some(Box::new(mono::Mono::new())),
        "confu.poly" => Some(Box::new(poly::Poly::new())),
        "confu.piano" => Some(Box::new(piano::Piano::new())),
        "confu.sampler" => Some(Box::new(sampler::Sampler::default())),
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
                if p.curve == confu_sdk::Curve::Fader {
                    let db = p.min == confu_sdk::FADER_OFF_DB && p.max == 12.0;
                    let linear = p.unit != confu_sdk::Unit::Db && p.min == 0.0 && p.max > 0.0;
                    assert!(
                        (p.unit == confu_sdk::Unit::Db && db) || linear,
                        "{at}: a fader spans -60..+12 dB, or a linear gain from 0"
                    );
                }
                assert!(
                    descriptor.params[i + 1..].iter().all(|q| q.id != p.id),
                    "{at}: duplicate param id"
                );
                match p.curve {
                    confu_sdk::Curve::Stepped(n) => assert!(
                        p.labels.is_empty() || p.labels.len() == usize::from(n),
                        "{at}: a stepped param labels every position or none"
                    ),
                    _ => assert!(p.labels.is_empty(), "{at}: only stepped params have labels"),
                }
            }
        }
    }

    #[test]
    fn blocks_are_well_formed() {
        use confu_sdk::{ModuleKind, Notch, PortKind};
        for d in REGISTRY {
            let b = &d.block;
            let id = d.id;
            assert!(
                (1..=8).contains(&b.controls.len()),
                "{id}: a block puts 1..=8 big controls forward"
            );
            assert!(
                b.controls.len() >= d.params.len().min(4),
                "{id}: at least four big controls when there are four params"
            );
            for (i, c) in b.controls.iter().enumerate() {
                assert!(d.param_index(c).is_some(), "{id}: unknown control {c}");
                assert!(
                    !b.controls[i + 1..].contains(c),
                    "{id}: duplicate control {c}"
                );
            }
            let paged: Vec<&str> = b
                .pages
                .iter()
                .flat_map(|p| p.params.iter().copied())
                .collect();
            for p in d.params {
                let n = paged.iter().filter(|&&q| q == p.id).count();
                assert_eq!(n, 1, "{id}.{}: on {n} pages, must be on exactly one", p.id);
            }
            assert_eq!(
                paged.len(),
                d.params.len(),
                "{id}: pages name unknown params"
            );
            assert!(
                b.pages.iter().all(|p| !p.params.is_empty()),
                "{id}: empty page"
            );

            // Notches agree with what the module actually connects.
            let has =
                |ports: &[confu_sdk::PortDescriptor], kind| ports.iter().any(|p| p.kind == kind);
            let notch = |ports: &[confu_sdk::PortDescriptor], events: bool| {
                if has(ports, PortKind::Audio) {
                    Some(Notch::Sound)
                } else if events {
                    Some(Notch::Events)
                } else if has(ports, PortKind::Control) {
                    Some(Notch::Modulation)
                } else {
                    None
                }
            };
            let events_in = d.kind == ModuleKind::Instrument && b.input.is_some();
            assert_eq!(b.input, notch(d.inputs, events_in), "{id}: top notch");
            let events_out = d.kind == ModuleKind::Sequencer;
            assert_eq!(b.output, notch(d.outputs, events_out), "{id}: bottom notch");
        }
    }

    #[test]
    fn towers_fit_and_misfits_are_refused() {
        use confu_sdk::fits;
        // A track: pattern, sound, effects, the floor.
        let tower = [
            &seq::DESCRIPTOR,
            &synth::DESCRIPTOR,
            &delay::DESCRIPTOR,
            &reverb::DESCRIPTOR,
            &mixer::DESCRIPTOR,
            &master::DESCRIPTOR,
            &punch::DESCRIPTOR,
            &limiter::DESCRIPTOR,
        ];
        for pair in tower.windows(2) {
            assert!(fits(pair[0], pair[1]), "{} over {}", pair[0].id, pair[1].id);
        }
        assert!(fits(&seq::DESCRIPTOR, &drums::DESCRIPTOR));
        // Events into an effect, sound into an instrument, anything under a
        // sequencer: won't fit.
        assert!(!fits(&seq::DESCRIPTOR, &delay::DESCRIPTOR));
        assert!(!fits(&delay::DESCRIPTOR, &synth::DESCRIPTOR));
        assert!(!fits(&synth::DESCRIPTOR, &seq::DESCRIPTOR));
        assert!(!fits(&seq::DESCRIPTOR, &osc::DESCRIPTOR));
    }
}
