//! The set's topology: a groovebox, and resident decks beside it, into one
//! mixer and limiter.

use alloc::collections::BTreeMap;
use alloc::{borrow::ToOwned, string::String, vec::Vec};

use confu_graph::{Endpoint, HELD, Module, Patch};
use confu_json::few::sort_few_by;

use crate::compile::wire_chain;
use crate::{Block, BlockId, Cue, Project, SampleRef, compile};

/// The left and right ports of each channel.
const STRIPS: [[&str; 2]; 4] = [
    ["ch1_l", "ch1_r"],
    ["ch2_l", "ch2_r"],
    ["ch3_l", "ch3_r"],
    ["ch4_l", "ch4_r"],
];

/// Where the source on each channel says its tempo.
const TEMPOS: [&str; 4] = ["ch1_tempo", "ch2_tempo", "ch3_tempo", "ch4_tempo"];

/// A deck with a take: who it is while it stays in the set, and where its
/// module is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Player {
    /// The same on whichever channel it plays.
    pub id: u8,
    /// Its module.
    pub slot: u32,
}

/// The most pedals on SEND / RETURN.
pub const PEDALS: usize = 3;

/// Where the pedals on SEND / RETURN are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Insert {
    /// Where they come back to their channel.
    pub back: u32,
    /// Each pedal in their document, and its module.
    pub pedals: [Option<(BlockId, u32)>; PEDALS],
}

/// Where the set's own modules are in a patch, outside the song's blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slots {
    /// The mixer all sources share.
    pub mixer: u32,
    /// The head of each channel that has a source, before the mixer.
    pub strips: [Option<u32>; STRIPS.len()],
    /// The resident decks, by their channels.
    pub decks: [Option<Player>; STRIPS.len()],
    /// The pedals on SEND / RETURN, while it has some on a channel with a
    /// source.
    pub insert: Option<Insert>,
}

impl Slots {
    /// The module of the deck `id`, once it has a take.
    pub fn deck(&self, id: u8) -> Option<u32> {
        let mut decks = self.decks.iter().flatten();
        Some(decks.find(|deck| deck.id == id)?.slot)
    }

    /// Cables the deck `leader`, once it has a take, to the others: their SYNC
    /// follows it, and so does an effect on the whole set.
    pub fn lead(&self, patch: &mut Patch, leader: u8) {
        let Some(from) = self.deck(leader) else {
            return;
        };
        (patch.cables).push(((from, "tempo"), (self.mixer, "tempo")));
        for to in self.decks.iter().flatten().filter(|to| to.slot != from) {
            let led = ["tempo", "beat"].map(|port| ((from, port), (to.slot, port)));
            patch.cables.extend(led);
        }
    }

    /// Adds the set's live modules to a `carry` determined by song blocks:
    /// the mixer and its channels as they stand, and each deck's playhead while
    /// it has the same asset.
    pub fn carry(self, old: &Patch, to: Self, next: &Patch, carry: &mut Vec<(u32, u32)>) {
        fn asset(patch: &Patch, deck: u32) -> Option<&(u32, Vec<f64>)> {
            let deck = patch.modules.iter().find(|module| module.slot == deck)?;
            deck.data.first()
        }
        carry.push((self.mixer, to.mixer));
        let strips = self.strips.into_iter().zip(to.strips);
        carry.extend(strips.filter_map(|(from, to)| from.zip(to)));
        if let Some((from, to)) = self.insert.zip(to.insert) {
            let module = |patch: &Patch, slot| {
                let module = patch.modules.iter().find(|m| m.slot == slot)?;
                Some((module.kind, module.bypass == HELD))
            };
            carry.push((from.back, to.back));
            for (id, slot) in to.pedals.into_iter().flatten() {
                let mut old_ones = from.pedals.iter().flatten();
                if let Some(&(_, was)) = old_ones.find(|pedal| pedal.0 == id)
                    && module(old, was) == module(next, slot)
                {
                    carry.push((was, slot));
                }
            }
        }
        for deck in to.decks.into_iter().flatten() {
            if let Some(from) = self.deck(deck.id)
                && asset(old, from) == asset(next, deck.slot)
            {
                carry.push((from, deck.slot));
            }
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
    /// All of the set's own modules.
    pub slots: Slots,
}

impl Blend {
    /// Maps the carried groovebox blocks and the mixer's current state.
    /// The deck's playhead carries only while it has the same asset.
    pub fn carry(&self, next: &Self) -> Vec<(u32, u32)> {
        let mut carry = self.patch.carry(&next.patch);
        (self.slots).carry(&self.patch, next.slots, &next.patch, &mut carry);
        carry
    }
}

/// Puts the mixer between the groovebox of the compiled `patch`, on `strip`
/// counted from 0, and its output limiter, which stays on the set's program.
/// With the mixer at rest it sounds as without. A set without a groovebox has
/// no `strip` for it, and does not hear it.
pub fn mixed(mut patch: Patch, strip: Option<usize>) -> Result<(Patch, Slots), String> {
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
    let mixer = add(&mut patch, "confu.clubmixer");
    patch.cables.extend([
        ((mixer, "l"), (limiter, "l")),
        ((mixer, "r"), (limiter, "r")),
    ]);
    let mut slots = Slots {
        mixer,
        strips: [None; STRIPS.len()],
        decks: [None; STRIPS.len()],
        insert: None,
    };
    if let Some(strip) = strip {
        slots.feed(&mut patch, Some(gb1), strip)?;
    }
    Ok((patch, slots))
}

/// Adds a module of `kind`, and says where it is.
fn add(patch: &mut Patch, kind: &'static str) -> u32 {
    let slot = patch.modules.len() as u32;
    patch.modules.push(module(slot, kind));
    slot
}

impl Slots {
    /// Cables a stereo source, if it is one in the patch, to the head of the
    /// channel `strip`, and that to the mixer.
    fn feed(
        &mut self,
        patch: &mut Patch,
        from: Option<[Endpoint; 2]>,
        strip: usize,
    ) -> Result<u32, String> {
        let ports = STRIPS.get(strip).ok_or("The mixer has four strips.")?;
        let head = add(patch, "confu.clubstrip");
        for (i, (side, port)) in ["l", "r"].into_iter().zip(*ports).enumerate() {
            let source = from.map(|from| (from[i], (head, side)));
            patch.cables.extend(source);
            patch.cables.push(((head, side), (self.mixer, port)));
        }
        self.strips[strip] = Some(head);
        Ok(head)
    }

    /// Adds the deck `id` with `take` on the channel `strip`, and says where
    /// its module is.
    pub fn join(
        &mut self,
        patch: &mut Patch,
        strip: usize,
        id: u8,
        take: &SampleRef,
    ) -> Result<u32, String> {
        let key = confu_assets::parse_key(&take.hash).ok_or("Invalid take digest.")?;
        // A long one comes in pages, whatever it would take whole.
        const MOST: usize = confu_assets::HEADER_BYTES + 8 * confu_assets::pages::MAX_FRAMES;
        if !(confu_assets::HEADER_BYTES + 4..=MOST).contains(&take.bytes) {
            return Err("The take is empty or too long.".to_owned());
        }
        if let Some(size) = patch.assets.insert(take.hash.clone(), take.bytes)
            && size != take.bytes
        {
            return Err("The take size disagrees with the groovebox asset.".to_owned());
        }
        let slot = add(patch, "confu.deck");
        let words = key
            .chunks_exact(2)
            .map(|bytes| f64::from(u16::from_le_bytes([bytes[0], bytes[1]])))
            .collect();
        patch.modules[slot as usize].data.push((0, words));
        let head = self.feed(patch, Some([(slot, "l"), (slot, "r")]), strip)?;
        for to in [(head, "tempo"), (self.mixer, TEMPOS[strip])] {
            patch.cables.push(((slot, "tempo"), to));
        }
        self.decks[strip] = Some(Player { id, slot });
        Ok(slot)
    }

    /// Brings the host's input in on the channel `strip`, in place of what
    /// played there, which runs on unheard. A patch has one.
    pub fn hear(&mut self, patch: &mut Patch, strip: usize) -> Result<u32, String> {
        let head = match self.strips.get(strip).copied().flatten() {
            None => self.feed(patch, None, strip)?,
            Some(head) => {
                let tempo = (self.mixer, TEMPOS[strip]);
                (patch.cables).retain(|&(_, to)| to.0 != head && to != tempo);
                head
            }
        };
        patch.input = Some((head, "l", "r"));
        Ok(head)
    }

    /// Brings the host's input in at the mixer's microphone, its left side: a
    /// voice has one.
    pub fn talk(&self, patch: &mut Patch) {
        patch.input = Some((self.mixer, "mic", "mic"));
    }

    /// Puts the pedals `on`, as the document they are in compiled to `rack`,
    /// between the head of the channel `strip` and the mixer. Without a pedal
    /// or a source there the set stays as it is.
    pub fn insert(&mut self, patch: &mut Patch, strip: usize, rack: &Patch, on: &[Block]) {
        let Some(head) = self.strips.get(strip).copied().flatten() else {
            return;
        };
        let mut slots = BTreeMap::new();
        for block in on.iter().take(PEDALS) {
            let from = rack.slots.get(&block.id);
            let from = from.and_then(|slot| rack.modules.iter().find(|m| m.slot == *slot));
            if let Some(from) = from {
                let slot = patch.modules.len() as u32;
                patch.modules.push(Module {
                    slot,
                    ..from.clone()
                });
                slots.insert(block.id, slot);
            }
        }
        if slots.is_empty() {
            return;
        }
        let on = on.iter().filter(|block| slots.contains_key(&block.id));
        let on: Vec<Block> = on.copied().collect();
        let back = add(patch, "confu.clubreturn");
        for (from, _) in &mut patch.cables {
            if from.0 == head {
                from.0 = back;
            }
        }
        let mut wet = ((head, "send_l"), Some((head, "send_r")));
        wire_chain(&mut patch.cables, &mut wet, &on, &slots);
        patch.cables.extend([
            ((head, "l"), (back, "l")),
            ((head, "r"), (back, "r")),
            (wet.0, (back, "back_l")),
            (wet.1.unwrap_or(wet.0), (back, "back_r")),
        ]);
        let mut pedals = [None; PEDALS];
        for (place, block) in pedals.iter_mut().zip(&on) {
            *place = Some((block.id, slots[&block.id]));
        }
        self.insert = Some(Insert { back, pedals });
    }
}

fn module(slot: u32, kind: &'static str) -> Module {
    Module {
        slot,
        kind,
        params: Default::default(),
        data: Vec::new(),
        modulation: Vec::new(),
        bypass: 0,
        fine: 0.0,
    }
}

/// Routes the groovebox before its output limiter and keeps that limiter on
/// set program. The incoming strip starts closed and its pre-fader cue is on.
pub fn compile_blend(project: &Project, cue: Cue, take: &SampleRef) -> Result<Blend, String> {
    blend_over(compile(project, cue), take)
}

/// [`compile_blend`] over the groovebox's compiled `patch`.
fn blend_over(patch: Patch, take: &SampleRef) -> Result<Blend, String> {
    let (mut patch, mut slots) = mixed(patch, Some(0))?;
    let deck = slots.join(&mut patch, 1, 1, take)?;
    let mixer = slots.mixer;
    patch.modules[mixer as usize].params =
        [("ch2_fader".to_owned(), 0.0), ("ch2_cue".to_owned(), 1.0)].into();
    patch.cue = Some((mixer, "cue_l", "cue_r"));
    Ok(Blend {
        patch,
        deck,
        mixer,
        slots,
    })
}
