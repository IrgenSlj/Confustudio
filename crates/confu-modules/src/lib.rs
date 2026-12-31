//! First-party modules and the registry that names them.
//!
//! Adding a module: write `src/<name>.rs` with a `DESCRIPTOR` and a type that
//! implements [`Module`], then add one line to the `modules!` list and its
//! feature to `Cargo.toml`. The generic tests in `confu-render` pick it up.

#![forbid(unsafe_code)]

use confu_sdk::{Module, ModuleDescriptor, ModuleFactory};

pub mod acid;
pub mod autopan;
mod bends;
pub mod clubmixer;
pub mod compressor;
pub mod deck;
pub mod delay;
pub mod distortion;
pub mod drums;
pub mod ducker;
pub mod echo;
pub mod ensemble;
pub mod eq;
pub mod fuzz;
pub mod group;
pub mod key;
pub mod kit;
pub mod lfo;
pub mod limiter;
pub mod master;
pub mod midi_out;
pub mod mixer;
pub mod mono;
pub mod multiband;
pub mod osc;
pub mod overdrive;
pub mod piano;
pub mod poly;
pub mod punch;
pub mod reverb;
pub mod sampler;
pub mod saturator;
pub mod seq;
pub mod strings;
pub mod synth;

pub use clubmixer::{back as clubreturn, strip as clubstrip};

/// A plain-named effect's display name: its code name once it has one,
/// else its plain name. Delay, Reverb and Ensemble keep an empty code name
/// for later.
const fn named(code: &'static str, plain: &'static str) -> &'static str {
    if code.is_empty() { plain } else { code }
}

/// One line per module: its feature, its file and how to make one. The
/// descriptor (id, version, params, ports) lives beside the DSP in its file;
/// this list yields [`REGISTRY`], [`create`] and the feature gate. Shipped
/// ids and param order never change; new modules go at the end.
macro_rules! modules {
    ($($feature:literal $module:ident => $make:expr;)*) => {
        /// Every module type this build knows, by descriptor.
        pub static REGISTRY: &[&ModuleDescriptor] = &[
            $(#[cfg(feature = $feature)] &$module::DESCRIPTOR,)*
        ];

        /// Instantiates a module by descriptor id. Allocates; never call
        /// this on the audio thread.
        pub fn create(id: &str) -> Option<Box<dyn Module>> {
            $(
                #[cfg(feature = $feature)]
                if id == $module::DESCRIPTOR.id {
                    return Some(Box::new($make));
                }
            )*
            None
        }
    };
}

modules! {
    "osc" osc => osc::Osc::new();
    "seq" seq => seq::Seq::new();
    "synth" synth => synth::Synth::new();
    "drums" drums => drums::Drums::new();
    "kit" kit => kit::Kit::default();
    "mixer" mixer => mixer::Mixer::new();
    "master" master => master::Master::new();
    "limiter" limiter => limiter::Limiter::new();
    "delay" delay => delay::Delay::new();
    "reverb" reverb => reverb::Reverb::new();
    "punch" punch => punch::Punch::new();
    "group" group => group::Group::new();
    "compressor" compressor => compressor::Compressor::new();
    "ducker" ducker => ducker::Ducker::new();
    "eq" eq => eq::Eq::new();
    "overdrive" overdrive => overdrive::Overdrive::new();
    "saturator" saturator => saturator::Saturator::new();
    "distortion" distortion => distortion::Distortion::new();
    "fuzz" fuzz => fuzz::Fuzz::new();
    "ensemble" ensemble => ensemble::Ensemble::new();
    "echo" echo => echo::Echo::new();
    "acid" acid => acid::Acid::new();
    "mono" mono => mono::Mono::new();
    "poly" poly => poly::Poly::new();
    "piano" piano => piano::Piano::new();
    "sampler" sampler => sampler::Sampler::default();
    "midi_out" midi_out => midi_out::MidiOut::new();
    "clubmixer" clubmixer => clubmixer::ClubMixer::default();
    "deck" deck => deck::Deck::default();
    "lfo" lfo => lfo::Lfo::default();
    "strings" strings => strings::Strings::new();
    "clubstrip" clubstrip => clubstrip::ClubStrip::default();
    "clubreturn" clubreturn => clubreturn::ClubReturn::default();
    "autopan" autopan => autopan::Autopan::default();
    "multiband" multiband => multiband::Multiband::default();
}

/// The sounds that come with the module `id`: a name, and the knobs that
/// differ from a new one. None for most.
pub fn sounds(id: &str) -> Vec<(&'static str, Vec<(&'static str, f32)>)> {
    #[cfg(feature = "kit")]
    if id == kit::DESCRIPTOR.id {
        let kits = kit::KITS.iter();
        return kits.map(|k| (k.name, k.knobs().collect())).collect();
    }
    #[cfg(feature = "strings")]
    if id == strings::DESCRIPTOR.id {
        let sounds = strings::SOUNDS.iter();
        return sounds
            .map(|&(name, knobs)| (name, knobs.to_vec()))
            .collect();
    }
    Vec::new()
}

/// The first-party modules as a [`ModuleFactory`], for the engine.
pub struct Modules;

/// The factory every first-party host passes to the engine.
pub static MODULES: Modules = Modules;

impl ModuleFactory for Modules {
    fn descriptors(&self) -> &'static [&'static ModuleDescriptor] {
        REGISTRY
    }

    fn create(&self, id: &str) -> Option<Box<dyn Module>> {
        create(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pattern_b3_one_declaration_per_module() {
        // The factory, the registry and the features are one list.
        assert_eq!(MODULES.descriptors().len(), REGISTRY.len());
        let manifest = include_str!("../Cargo.toml");
        for d in REGISTRY {
            assert!(core::ptr::eq(MODULES.descriptor(d.id).unwrap(), *d));
            assert_eq!(MODULES.create(d.id).unwrap().descriptor().id, d.id);
            let name = d.id.strip_prefix("confu.").unwrap();
            assert!(
                manifest.contains(&format!("\n{name} = [")),
                "{} has no feature",
                d.id
            );
        }
        assert!(MODULES.create("confu.unknown").is_none());
    }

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
                    confu_sdk::Smoothing::Multiplicative { ms } => {
                        assert!(ms > 0.0, "{at}: smoothing time must be positive");
                        assert!(p.min > 0.0, "{at}: multiplicative smoothing needs min > 0");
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
            // A control input is the set's to cable, not a notch to plug.
            let plugged = has(d.inputs, PortKind::Audio) || events_in;
            let top = notch(d.inputs, events_in).filter(|_| plugged);
            assert_eq!(b.input, top, "{id}: top notch");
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
