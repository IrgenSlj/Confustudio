//! First set topology: a groovebox and a resident deck into one mixer and limiter.

use alloc::{borrow::ToOwned, string::String, vec, vec::Vec};

use confu_graph::{Endpoint, Module, Patch};

use crate::{Cue, Project, SampleRef, compile};

/// The deck data address for a frame seek.
pub const DECK_SEEK: u32 = confu_modules::deck::SEEK as u32;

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
        Self::carry_slots(
            &self.patch,
            &next.patch,
            self.slots(),
            next.slots(),
            &mut carry,
        );
        carry
    }

    /// The deck and mixer slots, in that order.
    pub fn slots(&self) -> [u32; 2] {
        [self.deck, self.mixer]
    }

    /// Adds the two live set modules to a carry determined by song blocks.
    pub fn carry_slots(
        old: &Patch,
        next: &Patch,
        [old_deck, old_mixer]: [u32; 2],
        [deck, mixer]: [u32; 2],
        carry: &mut Vec<(u32, u32)>,
    ) {
        fn asset(patch: &Patch, deck: u32) -> Option<&(u32, Vec<f64>)> {
            patch
                .modules
                .iter()
                .find(|module| module.slot == deck)?
                .data
                .first()
        }
        carry.push((old_mixer, mixer));
        if asset(old, old_deck) == asset(next, deck) {
            carry.push((old_deck, deck));
        }
        carry.sort_unstable_by_key(|&(_, slot)| slot);
    }
}

/// Routes the groovebox before its output limiter and keeps that limiter on
/// set program. The incoming strip starts closed and its pre-fader cue is on.
pub fn compile_blend(project: &Project, cue: Cue, take: &SampleRef) -> Result<Blend, String> {
    blend_over(compile(project, cue), take)
}

/// [`compile_blend`] over the groovebox's compiled `patch`.
pub fn blend_over(mut patch: Patch, take: &SampleRef) -> Result<Blend, String> {
    let key = confu_assets::parse_key(&take.hash).ok_or("Invalid take digest.")?;
    if !(confu_assets::HEADER_BYTES + 4
        ..=confu_assets::HEADER_BYTES + confu_assets::MAX_SAMPLE_BYTES)
        .contains(&take.bytes)
    {
        return Err("The take must fit the resident playback budget.".to_owned());
    }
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
    patch.cables.retain(|&(_, (slot, _))| slot != limiter);
    let deck = patch.modules.len() as u32;
    let mixer = deck + 1;
    let words = key
        .chunks_exact(2)
        .map(|bytes| f64::from(u16::from_le_bytes([bytes[0], bytes[1]])))
        .collect();
    if let Some(size) = patch.assets.insert(take.hash.clone(), take.bytes)
        && size != take.bytes
    {
        return Err("The take size disagrees with the groovebox asset.".to_owned());
    }
    patch.modules.extend([
        Module {
            slot: deck,
            kind: "confu.deck",
            params: Default::default(),
            data: vec![(0, words)],
            modulation: Vec::new(),
            bypass: 0,
        },
        Module {
            slot: mixer,
            kind: "confu.clubmixer",
            params: [("ch2_fader".to_owned(), 0.0), ("ch2_cue".to_owned(), 1.0)].into(),
            data: Vec::new(),
            modulation: Vec::new(),
            bypass: 0,
        },
    ]);
    patch.cables.extend([
        (gb1[0], (mixer, "ch1_l")),
        (gb1[1], (mixer, "ch1_r")),
        ((deck, "l"), (mixer, "ch2_l")),
        ((deck, "r"), (mixer, "ch2_r")),
        ((mixer, "l"), (limiter, "l")),
        ((mixer, "r"), (limiter, "r")),
    ]);
    patch.cue = Some((mixer, "cue_l", "cue_r"));
    Ok(Blend { patch, deck, mixer })
}
