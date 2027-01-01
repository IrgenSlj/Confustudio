//! The knobs of other gear: which control each MIDI controller turns in this
//! song, learned with a finger on the control.

use alloc::format;
use alloc::string::String;

use super::*;

/// The controllers a song can learn: from 120 on they are messages to a whole
/// channel, such as all notes off.
pub const CONTROLLERS: u8 = 120;

/// A knob, fader or button of MIDI gear.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Knob {
    /// Its channel, 1 to [`MIDI_CHANNELS`].
    pub channel: u8,
    /// Its controller number, `< CONTROLLERS`.
    pub controller: u8,
}

/// What a knob turns: a block's param, or a `swing` or `tempo` that is no
/// param. A track's and a group's own swing goes by its block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turned {
    /// The block, or none: the song that plays.
    pub block: Option<BlockId>,
    /// The param; without a block `tempo` or `swing`.
    pub param: String,
}

impl Project {
    /// What each knob turns.
    pub fn knobs(&self) -> &BTreeMap<Knob, Turned> {
        &self.knobs
    }

    /// Ties `knob` to `to`, or lets it go, and returns what it turned.
    pub(crate) fn map_knob(
        &mut self,
        knob: Knob,
        to: Option<Turned>,
    ) -> Result<Option<Turned>, String> {
        if !(1..=MIDI_CHANNELS).contains(&knob.channel) || knob.controller >= CONTROLLERS {
            return Err(format!("no knob {} there", knob.controller));
        }
        let Some(to) = to else {
            return Ok(self.knobs.remove(&knob));
        };
        if !self.turns(&to) {
            return Err(format!("nothing to turn called `{}`", to.param));
        }
        Ok(self.knobs.insert(knob, to))
    }

    fn turns(&self, to: &Turned) -> bool {
        let Some(block) = to.block else {
            return matches!(to.param.as_str(), "tempo" | "swing");
        };
        if self.topology.missing.contains_key(&block) {
            return true;
        }
        let known = |d: &ModuleDescriptor| check_param_value(d, &to.param, 0.0).is_ok();
        (to.param == "swing" && self.topology.group(block).is_some())
            || (to.param == "fine" && self.tracks.iter().any(|t| t.seq == block))
            || self.block_descriptor(block).is_some_and(known)
    }
}
