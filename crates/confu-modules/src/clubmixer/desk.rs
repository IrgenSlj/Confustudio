//! Every setting of the console, for a face and for what is kept: those of
//! each channel's head, which its [`strip`] has, then the return's and the
//! mixer's own.

use confu_sdk::ParamDescriptor;

use super::{CHANNELS, DESCRIPTOR as MIXER, back::DESCRIPTOR as RETURN, descriptor::PARAMS, strip};

/// How many settings the strips have between them: each channel's own, then
/// the sound colour's, which every one follows. Their last, ON, is the
/// return's here.
const OWN: usize = CHANNELS * strip::OWN;
const HEADS: usize = strip::DESCRIPTOR.params.len() - 1 - strip::OWN + OWN;
const RETURNS: usize = HEADS + RETURN.params.len();

const OWN_IDS: [&str; OWN] = [
    "ch1_trim",
    "ch1_eq_low",
    "ch1_eq_mid",
    "ch1_eq_hi",
    "ch1_filter",
    "ch2_trim",
    "ch2_eq_low",
    "ch2_eq_mid",
    "ch2_eq_hi",
    "ch2_filter",
    "ch3_trim",
    "ch3_eq_low",
    "ch3_eq_mid",
    "ch3_eq_hi",
    "ch3_filter",
    "ch4_trim",
    "ch4_eq_low",
    "ch4_eq_mid",
    "ch4_eq_hi",
    "ch4_filter",
];

/// The settings, each by a name of its own.
pub static SETTINGS: [ParamDescriptor; RETURNS + PARAMS] = settings();

/// The module that has a setting, and its place there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// The strip of one channel, from 0.
    Strip(usize, usize),
    /// Every strip.
    Strips(usize),
    /// The pedals' return; a strip has the one of the same name too.
    Return(usize),
    /// The mixer.
    Mixer(usize),
}

/// Where the setting `i` of [`SETTINGS`] is.
#[must_use]
pub const fn at(i: usize) -> At {
    if i < OWN {
        At::Strip(i / strip::OWN, i % strip::OWN)
    } else if i < HEADS {
        At::Strips(i - OWN + strip::OWN)
    } else if i < RETURNS {
        At::Return(i - HEADS)
    } else {
        At::Mixer(i - RETURNS)
    }
}

const fn settings() -> [ParamDescriptor; RETURNS + PARAMS] {
    let mut all = [MIXER.params[0]; RETURNS + PARAMS];
    let mut i = 0;
    while i < all.len() {
        all[i] = match at(i) {
            At::Strip(_, param) => ParamDescriptor {
                id: OWN_IDS[i],
                ..strip::DESCRIPTOR.params[param]
            },
            At::Strips(param) => strip::DESCRIPTOR.params[param],
            At::Return(param) => RETURN.params[param],
            At::Mixer(param) => MIXER.params[param],
        };
        i += 1;
    }
    all
}

/// The place in [`SETTINGS`] of the one called `id`.
#[must_use]
pub fn find(id: &str) -> Option<usize> {
    SETTINGS.iter().position(|p| p.id == id)
}

/// Whether `channel`, from 0, is on air with the console's `settings`.
#[must_use]
pub fn on_air(channel: usize, settings: &[f32]) -> bool {
    let mixer = &settings[RETURNS..];
    super::program(channel, mixer, super::cross(mixer)) > 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mx1_core_every_setting_has_one_name_and_one_place() {
        for (i, p) in SETTINGS.iter().enumerate() {
            assert_eq!(find(p.id), Some(i), "{} is there twice", p.id);
            if let At::Strip(channel, param) = at(i) {
                let id = format!("ch{}_{}", channel + 1, strip::DESCRIPTOR.params[param].id);
                assert_eq!(p.id, id);
            }
        }
    }
}
