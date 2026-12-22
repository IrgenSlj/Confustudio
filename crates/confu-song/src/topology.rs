//! Stable block identities and the groovebox's editable audio routing.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use confu_modules::mixer;
use confu_sdk::{
    Block as Shape, Family, ModuleDescriptor, ModuleKind, Notch, PortDescriptor, PortKind, fits,
};

use crate::key::KeySource;
use crate::layout::Slot;
use crate::modulators::{Modulator, Route};
use crate::project::{Track, descriptor};

/// Stable document identity. The compiler assigns engine slots separately.
pub type BlockId = u32;

/// Most blocks in a song, including sequencers and shared buses: a slot
/// each, all the engine has. Below it only the computer's load limits one.
pub const MAX_BLOCKS: usize = 256;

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
    /// Bypassing lets the effect's tail ring out instead of cutting it
    /// (delays and reverbs, see [`crate::compile::has_trails`]). Off by
    /// default: a bypass is as transparent as it can be.
    pub trails: bool,
    /// What a pedal with a key follows in place of its own input.
    pub key: Option<KeySource>,
}

impl Block {
    /// A placeholder for a pedal this build doesn't know (see [`MISSING`]).
    pub fn is_missing(&self) -> bool {
        self.module == MISSING.id
    }

    /// A block `id` playing `module`, at its defaults: on, no trails, no key.
    pub const fn new(id: BlockId, module: &'static str) -> Self {
        Self {
            id,
            module,
            bypass: false,
            trails: false,
            key: None,
        }
    }
}

const fn stereo(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

const STEREO: [PortDescriptor; 2] = [stereo("l", "Left"), stereo("r", "Right")];

/// The stand-in for an insert this build doesn't know, say a pedal from a
/// newer version. The song still loads: the block keeps its place, its
/// original module ID ([`Topology::missing`]) and its params, and writes them
/// back unchanged; the signal goes around it. It never reaches the engine
/// and can't be added by hand.
pub static MISSING: ModuleDescriptor = ModuleDescriptor {
    id: "confu.missing",
    name: "Missing pedal",
    version: 1,
    kind: ModuleKind::Effect,
    params: &[],
    inputs: &STEREO,
    outputs: &STEREO,
    block: Shape {
        family: Family::Effect,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &[],
        pages: &[],
    },
};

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
    /// The group this channel feeds instead of the master, by strip ID.
    pub group: Option<BlockId>,
}

/// Most groups in a song: one per mixer bus.
pub const MAX_GROUPS: usize = mixer::BUSES;

/// Longest group name, in characters (as track names).
pub const GROUP_NAME: usize = 8;

/// A group of channels, as in a console's subgroups or a studio's group
/// tracks: its members sum on a mixer bus, run through its inserts and its
/// strip (`confu.group`: gain, balance, mute, sends), and reach the master.
/// Its position in [`Topology::groups`] picks the bus (A, B, …).
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// The group strip; its ID addresses the group.
    pub strip: Block,
    /// Display name.
    pub name: String,
    /// Inserts in signal order, before the strip.
    pub effects: Vec<Block>,
    /// Swing its tracks add to the song's, `0..=1`.
    pub swing: f64,
}

/// Most return channels: one per mixer send.
pub const MAX_RETURNS: usize = mixer::SENDS;

/// A return channel, as on a console's aux returns: the sum of every
/// channel's send `send` (A = 0) runs through one pedal, wet only, into the
/// master at its return level. One pedal per return keeps the CPU cost of
/// a send predictable; an empty return is silent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Return {
    /// The mixer send that feeds it, zero based.
    pub send: usize,
    /// Its pedal, if any: at most one.
    pub effects: Vec<Block>,
}

/// Effect-chain location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chain {
    /// A voice, addressed by its instrument block ID.
    Voice(BlockId),
    /// The master inserts, between the master bus and the final limiter.
    Master,
    /// A group's inserts, addressed by its strip block ID.
    Group(BlockId),
    /// A return channel's pedal, addressed by its send (A = 0).
    Return(usize),
}

/// Routing for the groovebox. The mixer, its return channels, the master bus
/// and the final limiter form the floor; the limiter is always last, so its
/// true-peak ceiling holds for everything above it. Voice chains and master inserts can be edited independently.
#[derive(Clone, Debug, PartialEq)]
pub struct Topology {
    /// Voice chains feeding mixer channels.
    pub voices: Vec<Voice>,
    /// Mixer block identity.
    pub mixer: BlockId,
    /// Return channels, in send order.
    pub returns: Vec<Return>,
    /// Master bus (`confu.master`: returns and gain) block identity.
    pub bus: BlockId,
    /// Final limiter (`confu.limiter`) block identity.
    pub limiter: BlockId,
    /// Master inserts, in signal order.
    pub master: Vec<Block>,
    /// Groups, in bus order.
    pub groups: Vec<Group>,
    /// Blocks that make no sound and move params.
    pub modulators: Vec<Modulator>,
    /// What the modulators move, sorted by [`Route::ends`].
    pub routes: Vec<Route>,
    /// The original module ID of each [`MISSING`] insert.
    pub missing: BTreeMap<BlockId, String>,
}

impl Topology {
    /// The fixed routing every song had before routing was saved.
    pub fn legacy() -> Self {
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
                group: None,
            })
            .collect(),
            mixer: Slot::MIXER,
            returns: vec![
                Return {
                    send: 0,
                    effects: vec![Block::new(Slot::DELAY, "confu.delay")],
                },
                Return {
                    send: 1,
                    effects: vec![Block::new(Slot::REVERB, "confu.reverb")],
                },
            ],
            bus: Slot::MASTER,
            limiter: Slot::LIMITER,
            master: vec![Block::new(Slot::PUNCH, "confu.punch")],
            groups: Vec::new(),
            modulators: Vec::new(),
            routes: Vec::new(),
            missing: BTreeMap::new(),
        }
    }

    /// The group with this strip ID.
    pub fn group(&self, strip: BlockId) -> Option<&Group> {
        self.groups.iter().find(|g| g.strip.id == strip)
    }

    /// The zero-based mixer bus of a group.
    pub fn bus_of(&self, strip: BlockId) -> Option<usize> {
        self.groups.iter().position(|g| g.strip.id == strip)
    }

    /// The return channel on a send.
    pub fn return_on(&self, send: usize) -> Option<&Return> {
        self.returns.iter().find(|r| r.send == send)
    }

    /// Whether a block is a return channel's pedal.
    pub fn is_return(&self, id: BlockId) -> bool {
        self.returns
            .iter()
            .any(|r| r.effects.iter().any(|b| b.id == id))
    }

    /// The requested insert chain, if present.
    pub fn chain(&self, chain: Chain) -> Option<&[Block]> {
        match chain {
            Chain::Voice(id) => Some(&self.voice(id)?.effects),
            Chain::Master => Some(&self.master),
            Chain::Group(id) => Some(&self.group(id)?.effects),
            Chain::Return(send) => Some(&self.return_on(send)?.effects),
        }
    }

    /// The chain a block is part of: a voice's instrument and a group's
    /// strip with their inserts, the bus and the limiter with the
    /// master's. The mixer is in none.
    pub fn chain_of(&self, id: BlockId) -> Option<Chain> {
        let has = |blocks: &[Block]| blocks.iter().any(|b| b.id == id);
        if id == self.bus || id == self.limiter || has(&self.master) {
            return Some(Chain::Master);
        }
        let voice = (self.voices.iter()).find(|v| v.instrument.id == id || has(&v.effects));
        let group = (self.groups.iter()).find(|g| g.strip.id == id || has(&g.effects));
        let on = self.returns.iter().find(|r| has(&r.effects));
        voice
            .map(|v| Chain::Voice(v.instrument.id))
            .or(group.map(|g| Chain::Group(g.strip.id)))
            .or(on.map(|r| Chain::Return(r.send)))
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
            Chain::Group(id) => {
                Some(&mut self.groups.iter_mut().find(|g| g.strip.id == id)?.effects)
            }
            Chain::Return(send) => {
                Some(&mut self.returns.iter_mut().find(|r| r.send == send)?.effects)
            }
        }
    }

    /// Every insert chain: voices, groups, the master, then the returns.
    pub(crate) fn chains_mut(&mut self) -> impl Iterator<Item = &mut Vec<Block>> {
        self.voices
            .iter_mut()
            .map(|voice| &mut voice.effects)
            .chain(self.groups.iter_mut().map(|group| &mut group.effects))
            .chain(core::iter::once(&mut self.master))
            .chain(self.returns.iter_mut().map(|r| &mut r.effects))
    }

    /// Every insert, in [`Self::chains_mut`] order.
    pub(crate) fn inserts(&self) -> impl Iterator<Item = &Block> {
        self.voices
            .iter()
            .flat_map(|voice| &voice.effects)
            .chain(self.groups.iter().flat_map(|group| &group.effects))
            .chain(&self.master)
            .chain(self.returns.iter().flat_map(|r| &r.effects))
    }

    /// The voice owning an instrument block.
    pub fn voice(&self, id: BlockId) -> Option<&Voice> {
        self.voices.iter().find(|v| v.instrument.id == id)
    }

    /// Every block but the sequencers, including mixer, returns and
    /// modulators.
    pub fn blocks(&self) -> impl Iterator<Item = Block> + '_ {
        self.voices
            .iter()
            .flat_map(|voice| {
                core::iter::once(voice.instrument).chain(voice.effects.iter().copied())
            })
            .chain([
                Block::new(self.mixer, "confu.mixer"),
                Block::new(self.bus, "confu.master"),
            ])
            .chain(self.returns.iter().flat_map(|r| r.effects.iter().copied()))
            .chain(self.groups.iter().flat_map(|group| {
                group
                    .effects
                    .iter()
                    .copied()
                    .chain(core::iter::once(group.strip))
            }))
            .chain(self.master.iter().copied())
            .chain([Block::new(self.limiter, "confu.limiter")])
            .chain(self.modulators.iter().map(|m| m.block))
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

        for effect in self.inserts() {
            if effect.is_missing() != self.missing.contains_key(&effect.id) {
                return Err(format!(
                    "insert {} disagrees with its missing record",
                    effect.id
                ));
            }
        }
        self.check_keys(tracks)?;

        if self.missing.len() != self.blocks().filter(Block::is_missing).count() {
            return Err("a missing record names no insert".into());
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
        if self.groups.len() > MAX_GROUPS {
            return Err(format!("a song can contain at most {MAX_GROUPS} groups"));
        }
        for group in &self.groups {
            if group.strip.module != confu_modules::group::DESCRIPTOR.id || group.strip.bypass {
                return Err(format!("group {} needs a group strip", group.strip.id));
            }
            let name = group.name.chars().count();
            if name == 0 || name > GROUP_NAME {
                return Err(format!("group names have 1 to {GROUP_NAME} characters"));
            }
            // A bus sums sound, so the chain starts as an insert chain would.
            check_chain(&confu_modules::mixer::DESCRIPTOR, &group.effects)?;
        }
        for voice in &self.voices {
            if let Some(group) = voice.group
                && self.group(group).is_none()
            {
                return Err(format!(
                    "channel {} is in missing group {group}",
                    voice.channel + 1
                ));
            }
        }
        if self.returns.len() > MAX_RETURNS
            || self.returns.windows(2).any(|w| w[0].send >= w[1].send)
            || self.returns.iter().any(|r| r.send >= MAX_RETURNS)
        {
            return Err(format!(
                "returns need distinct sends A–H, in order, at most {MAX_RETURNS}"
            ));
        }
        for r in &self.returns {
            if r.effects.len() > 1 {
                return Err(format!(
                    "a return holds one pedal; return {} has more",
                    r.send
                ));
            }
            // A send is a mono sum, so the pedal starts as an insert would.
            check_chain(&confu_modules::mixer::DESCRIPTOR, &r.effects)?;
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
        for modulator in &self.modulators {
            if tracks.iter().all(|track| track.seq != modulator.track) {
                let (id, track) = (modulator.block.id, modulator.track);
                return Err(format!("modulator {id} hears missing track {track}"));
            }
        }
        self.check_modulators()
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

#[cfg(test)]
mod tests {
    /// A song holds as many blocks as the engine has slots, no fewer.
    #[test]
    fn a_song_fills_the_engine() {
        assert_eq!(super::MAX_BLOCKS, confu_engine::MAX_SLOTS);
    }
}
