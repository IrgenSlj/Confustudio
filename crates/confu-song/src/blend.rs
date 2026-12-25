//! The set's topology: a groovebox, and a resident deck beside it, into one
//! mixer and limiter.

use alloc::{borrow::ToOwned, string::String, vec::Vec};

use confu_graph::{Endpoint, Module, Patch};
use confu_json::few::sort_few_by;

use crate::{Cue, Project, SampleRef, compile};

/// The left and right ports of each strip.
const STRIPS: [[&str; 2]; 4] = [
    ["ch1_l", "ch1_r"],
    ["ch2_l", "ch2_r"],
    ["ch3_l", "ch3_r"],
    ["ch4_l", "ch4_r"],
];

/// Where the set's own modules are in a patch, outside the song's blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slots {
    /// The mixer all sources share.
    pub mixer: u32,
    /// The resident deck, once it has a take.
    pub deck: Option<u32>,
}

impl Slots {
    /// Adds the set's live modules to a `carry` determined by song blocks:
    /// the mixer as it stands, and the deck's playhead while it has the same
    /// asset.
    pub fn carry(self, old: &Patch, to: Self, next: &Patch, carry: &mut Vec<(u32, u32)>) {
        fn asset(patch: &Patch, deck: u32) -> Option<&(u32, Vec<f64>)> {
            let deck = patch.modules.iter().find(|module| module.slot == deck)?;
            deck.data.first()
        }
        carry.push((self.mixer, to.mixer));
        if let (Some(from), Some(deck)) = (self.deck, to.deck)
            && asset(old, from) == asset(next, deck)
        {
            carry.push((from, deck));
        }
        sort_few_by(carry, |a, b| a.1 > b.1);
    }
}

/// The mixer and deck have identities outside the groovebox's document.
pub struct Blend {
    /// One graph and one engine clock.
    pub patch: Patch,
    /// The resident deck's slot.
    pub deck: u32,
    /// The mixer shared by both sources.
    pub mixer: u32,
}

impl Blend {
    /// Maps the carried groovebox blocks and the mixer's current state.
    /// The deck's playhead carries only while it has the same asset.
    pub fn carry(&self, next: &Self) -> Vec<(u32, u32)> {
        let mut carry = self.patch.carry(&next.patch);
        (self.slots()).carry(&self.patch, next.slots(), &next.patch, &mut carry);
        carry
    }

    /// The mixer's and the deck's slots.
    pub fn slots(&self) -> Slots {
        Slots {
            mixer: self.mixer,
            deck: Some(self.deck),
        }
    }
}

/// Puts the mixer between the groovebox of the compiled `patch`, on `strip`
/// counted from 0, and its output limiter, which stays on the set's program.
/// With the mixer at rest it sounds as without.
pub fn mixed(mut patch: Patch, strip: usize) -> Result<(Patch, u32), String> {
    let limiter = patch.output.0;
    let before = |side| {
        patch
            .cables
            .iter()
            .find(|(_, to)| *to == (limiter, side))
            .map(|&(from, _)| from)
    };
    let gb1: [Endpoint; 2] = [
        before("l").ok_or("The groovebox lacks its left pre-limiter tap.")?,
        before("r").ok_or("The groovebox lacks its right pre-limiter tap.")?,
    ];
    let ports = STRIPS.get(strip).ok_or("The mixer has four strips.")?;
    patch.cables.retain(|&(_, (slot, _))| slot != limiter);
    let mixer = patch.modules.len() as u32;
    patch.modules.push(module(mixer, "confu.clubmixer"));
    patch.cables.extend([
        (gb1[0], (mixer, ports[0])),
        (gb1[1], (mixer, ports[1])),
        ((mixer, "l"), (limiter, "l")),
        ((mixer, "r"), (limiter, "r")),
    ]);
    Ok((patch, mixer))
}

fn module(slot: u32, kind: &'static str) -> Module {
    Module {
        slot,
        kind,
        params: Default::default(),
        data: Vec::new(),
        modulation: Vec::new(),
        bypass: 0,
    }
}

/// Routes the groovebox before its output limiter and keeps that limiter on
/// set program. The incoming strip starts closed and its pre-fader cue is on.
pub fn compile_blend(project: &Project, cue: Cue, take: &SampleRef) -> Result<Blend, String> {
    blend_over(compile(project, cue), take)
}

/// [`compile_blend`] over the groovebox's compiled `patch`.
pub fn blend_over(patch: Patch, take: &SampleRef) -> Result<Blend, String> {
    let key = confu_assets::parse_key(&take.hash).ok_or("Invalid take digest.")?;
    if !(confu_assets::HEADER_BYTES + 4
        ..=confu_assets::HEADER_BYTES + confu_assets::MAX_SAMPLE_BYTES)
        .contains(&take.bytes)
    {
        return Err("The take must fit the resident playback budget.".to_owned());
    }
    let (mut patch, mixer) = mixed(patch, 0)?;
    let deck = mixer + 1;
    let words = key
        .chunks_exact(2)
        .map(|bytes| f64::from(u16::from_le_bytes([bytes[0], bytes[1]])))
        .collect();
    if let Some(size) = patch.assets.insert(take.hash.clone(), take.bytes)
        && size != take.bytes
    {
        return Err("The take size disagrees with the groovebox asset.".to_owned());
    }
    patch.modules[mixer as usize].params =
        [("ch2_fader".to_owned(), 0.0), ("ch2_cue".to_owned(), 1.0)].into();
    let mut player = module(deck, "confu.deck");
    player.data.push((0, words));
    patch.modules.push(player);
    let [l, r] = STRIPS[1];
    patch
        .cables
        .extend([((deck, "l"), (mixer, l)), ((deck, "r"), (mixer, r))]);
    patch.cue = Some((mixer, "cue_l", "cue_r"));
    Ok(Blend { patch, deck, mixer })
}
