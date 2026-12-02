//! Stable block identities and the groovebox's editable audio routing.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use confu_modules::mixer;
use confu_sdk::{Family, ModuleDescriptor, PortKind, fits};

use crate::layout::Slot;
use crate::song::{Track, descriptor};

/// Stable document identity. The compiler assigns engine slots separately.
pub type BlockId = u32;

/// Most blocks in a song, including sequencers and shared buses.
pub const MAX_BLOCKS: usize = 64;

/// An instance of a registered module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    /// Stable instance identity.
    pub id: BlockId,
    /// Registry module identifier.
    pub module: &'static str,
    /// An insert switched off: it stays in its chain with its settings, the
    /// signal goes around it. Only inserts can be bypassed.
    pub bypass: bool,
}

impl Block {
    pub(crate) const fn new(id: BlockId, module: &'static str) -> Self {
        Self {
            id,
            module,
            bypass: false,
        }
    }
}

/// A mixer channel with one instrument and an ordered chain of insert effects.
/// Multiple sequencer lanes may play the same instrument, as in the drum kit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Voice {
    /// Mixer channel, zero based.
    pub channel: usize,
    /// The musical instrument.
    pub instrument: Block,
    /// Inserts in signal order.
    pub effects: Vec<Block>,
}

/// Effect-chain location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chain {
    /// A voice, addressed by its instrument block ID.
    Voice(BlockId),
    /// The master inserts, between the master bus and the final limiter.
    Master,
}

/// Routing for the groovebox. The mixer, two shared returns, the master bus
/// and the final limiter form the floor; the limiter is always last, so its
/// true-peak ceiling holds for everything above it. Voice chains and master inserts can be edited independently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Topology {
    /// Voice chains feeding mixer channels.
    pub voices: Vec<Voice>,
    /// Mixer block identity.
    pub mixer: BlockId,
    /// Delay and reverb return block identities.
    pub returns: [BlockId; 2],
    /// Master bus (`confu.master`: returns and gain) block identity.
    pub bus: BlockId,
    /// Final limiter (`confu.limiter`) block identity.
    pub limiter: BlockId,
    /// Master inserts, in signal order.
    pub master: Vec<Block>,
}

impl Topology {
    pub(crate) fn legacy() -> Self {
        Self {
            voices: [
                Block::new(Slot::DRUMS, "confu.drums"),
                Block::new(Slot::BASS, "confu.synth"),
                Block::new(Slot::LEAD, "confu.synth"),
            ]
            .into_iter()
            .enumerate()
            .map(|(channel, instrument)| Voice {
                channel,
                instrument,
                effects: Vec::new(),
            })
            .collect(),
            mixer: Slot::MIXER,
            returns: [Slot::DELAY, Slot::REVERB],
            bus: Slot::MASTER,
            limiter: Slot::LIMITER,
            master: vec![Block::new(Slot::PUNCH, "confu.punch")],
        }
    }

    /// The requested insert chain, if present.
    pub fn chain(&self, chain: Chain) -> Option<&[Block]> {
        match chain {
            Chain::Voice(id) => Some(&self.voice(id)?.effects),
            Chain::Master => Some(&self.master),
        }
    }

    pub(crate) fn chain_mut(&mut self, chain: Chain) -> Option<&mut Vec<Block>> {
        match chain {
            Chain::Voice(id) => Some(
                &mut self
                    .voices
                    .iter_mut()
                    .find(|v| v.instrument.id == id)?
                    .effects,
            ),
            Chain::Master => Some(&mut self.master),
        }
    }

    /// The voice owning an instrument block.
    pub fn voice(&self, id: BlockId) -> Option<&Voice> {
        self.voices.iter().find(|v| v.instrument.id == id)
    }

    /// Every audio block, including mixer and returns.
    pub fn blocks(&self) -> impl Iterator<Item = Block> + '_ {
        self.voices
            .iter()
            .flat_map(|voice| {
                core::iter::once(voice.instrument).chain(voice.effects.iter().copied())
            })
            .chain([
                Block::new(self.mixer, "confu.mixer"),
                Block::new(self.returns[0], "confu.delay"),
                Block::new(self.returns[1], "confu.reverb"),
                Block::new(self.bus, "confu.master"),
            ])
            .chain(self.master.iter().copied())
            .chain([Block::new(self.limiter, "confu.limiter")])
    }

    pub(crate) fn check(&self, tracks: &[Track]) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for id in self
            .blocks()
            .map(|block| block.id)
            .chain(tracks.iter().map(|track| track.seq))
        {
            if !ids.insert(id) {
                return Err(format!("block ID {id} is used twice"));
            }
            if ids.len() > MAX_BLOCKS {
                return Err(format!("a song can contain at most {MAX_BLOCKS} blocks"));
            }
        }

        let mut channels = BTreeSet::new();
        for voice in &self.voices {
            if voice.channel >= mixer::CHANNELS || !channels.insert(voice.channel) {
                return Err(format!(
                    "mixer channel {} is invalid or used twice",
                    voice.channel
                ));
            }
            let sound = module(voice.instrument)?;
            let seq = &confu_modules::seq::DESCRIPTOR;
            if sound.block.family != Family::Sound
                || !fits(seq, sound)
                || audio_outputs(sound).count() == 0
            {
                return Err(format!("{} cannot be played by a sequencer", sound.id));
            }
            check_chain(sound, &voice.effects)?;
        }
        let last = check_chain(&confu_modules::master::DESCRIPTOR, &self.master)?;
        if !fits(last, &confu_modules::limiter::DESCRIPTOR) {
            return Err(format!("the limiter cannot follow {}", last.id));
        }

        for track in tracks {
            if self.voice(track.target).is_none() {
                return Err(format!(
                    "track {} refers to missing instrument {}",
                    track.seq, track.target
                ));
            }
        }
        Ok(())
    }
}

fn module(block: Block) -> Result<&'static ModuleDescriptor, String> {
    descriptor(block.module).ok_or_else(|| format!("unknown module {}", block.module))
}

/// Checks an insert chain under `above` and returns its last module.
fn check_chain(
    mut above: &'static ModuleDescriptor,
    effects: &[Block],
) -> Result<&'static ModuleDescriptor, String> {
    for &block in effects {
        let effect = module(block)?;
        if effect.block.family != Family::Effect
            || !fits(above, effect)
            || stereo_input(effect).is_none()
            || audio_outputs(effect).count() != 2
        {
            return Err(format!(
                "{} cannot be inserted after {}",
                effect.id, above.id
            ));
        }
        above = effect;
    }
    Ok(above)
}

pub(crate) fn audio_outputs(desc: &ModuleDescriptor) -> impl Iterator<Item = &'static str> + '_ {
    desc.outputs
        .iter()
        .filter(|p| p.kind == PortKind::Audio)
        .map(|p| p.id)
}

pub(crate) fn stereo_input(desc: &ModuleDescriptor) -> Option<(&'static str, &'static str)> {
    let audio = |id| {
        desc.inputs
            .iter()
            .any(|p| p.kind == PortKind::Audio && p.id == id)
    };
    (audio("l") && audio("r")).then_some(("l", "r"))
}
