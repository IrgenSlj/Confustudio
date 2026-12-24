//! Curves that change while the graph stays: a drawn point, or a curve
//! that comes or goes, without the song around it.
//!
//! The text is `{"curves": [{"slot", "type", "modulation"}, …]}`, each
//! modulation as in a [`crate::Patch`], of one param and without `sources`,
//! which stay as they are. One without `lanes` takes the param's away.

use confu_sdk::{ModuleDescriptor, ModuleFactory, ModuleKind};

use crate::modulation::{Live, Modulation};
use crate::patch::parse_modulation;
use crate::{Engine, Patch, Slot};

/// Lanes for params of running modules. After [`Engine::redraw`] it holds
/// what they had, to be dropped off the audio thread.
#[derive(Debug)]
pub struct Redraw(Vec<(usize, &'static ModuleDescriptor, Modulation)>);

impl Redraw {
    /// Whether `text` holds curves alone, and no patch.
    pub fn is(text: &str) -> bool {
        text.starts_with("{\"curves\"")
    }

    /// Reads and checks the text. Allocates.
    pub fn from_json(text: &str, factory: &dyn ModuleFactory) -> Result<Self, String> {
        let value = confu_json::parse(text).map_err(|e| e.to_string())?;
        let list = value.get("curves").and_then(confu_json::Value::as_array);
        let mut curves = Vec::new();
        for entry in list.ok_or("`curves` must be an array")? {
            let slot = crate::patch::slot_number(entry.get("slot"))?;
            let kind = entry.get("type").and_then(confu_json::Value::as_str);
            let descriptor = kind
                .and_then(|kind| factory.descriptor(kind))
                .ok_or_else(|| format!("slot {slot}: unknown module type"))?;
            let sources = |_, _: &str| Err("curves bring no `sources`".to_owned());
            let spec = entry.get("modulation").ok_or("`modulation` is missing")?;
            let spec = parse_modulation(spec, descriptor, &sources)?;
            spec.check(descriptor)?;
            curves.push((slot, descriptor, spec));
        }
        Ok(Self(curves))
    }
}

impl Slot {
    /// The state of `modulation`, with room for every param of `descriptor`.
    pub(crate) fn modulated(descriptor: &ModuleDescriptor, by: &[Modulation]) -> Vec<Live> {
        let mut live = Vec::with_capacity(descriptor.params.len());
        live.extend(by.iter().cloned().map(Live::new));
        live
    }
}

impl Engine {
    /// Puts the lanes of `redraw` in place between blocks, leaving the old
    /// ones in it. Real-time safe: moves and swaps, never allocates or
    /// frees. Returns false, changing nothing, when a slot does not hold the
    /// module named or a lane follows no sequencer that runs before it.
    pub fn redraw(&mut self, redraw: &mut Redraw) -> bool {
        let _scope = crate::heap_guard::Scope::enter("Engine::redraw");
        if !redraw.0.iter().all(|entry| self.takes(entry)) {
            return false;
        }
        for (slot, _, spec) in &mut redraw.0 {
            let Some(slot) = self.slots[*slot].as_mut() else {
                continue;
            };
            let at = (slot.modulation.iter()).position(|live| live.spec.param == spec.param);
            if let Some(at) = at {
                let live = &mut slot.modulation[at];
                core::mem::swap(&mut live.spec.lanes, &mut spec.lanes);
                live.spec.seq = spec.seq;
                if live.spec.lanes.is_empty() && live.spec.sources.is_empty() {
                    // Its lists are empty, so this frees nothing.
                    slot.modulation.swap_remove(at);
                }
            } else if !spec.lanes.is_empty() {
                let (param, seq) = (spec.param, spec.seq);
                slot.modulation.push(Live::new(Modulation {
                    param,
                    seq,
                    lanes: core::mem::take(&mut spec.lanes),
                    sources: Vec::new(),
                }));
            }
            slot.stale_modulation = true;
        }
        true
    }

    /// Whether one of a [`Redraw`]'s curves fits the running graph.
    fn takes(&self, (slot, descriptor, spec): &(usize, &ModuleDescriptor, Modulation)) -> bool {
        let running = |slot: usize| self.slots.get(slot).and_then(Option::as_ref);
        let turn = |slot: usize| self.order.iter().position(|&s| s == slot);
        let first = |seq: usize| {
            running(seq).is_some_and(|s| s.module.descriptor().kind == ModuleKind::Sequencer)
                && turn(seq) < turn(*slot)
        };
        let mut follows = spec.lanes.iter().filter_map(|lane| lane.seq.or(spec.seq));
        running(*slot).is_some_and(|s| s.module.descriptor().id == descriptor.id)
            && follows.all(first)
    }

    /// Takes what a host sends as text at once, a patch ([`Engine::load`])
    /// or curves alone ([`Engine::redraw`]), and returns the patch.
    /// Allocates and frees: call between blocks.
    pub fn receive(&mut self, text: &str) -> Result<Option<Patch>, String> {
        if Redraw::is(text) {
            let mut redraw = Redraw::from_json(text, self.factory)?;
            let fits = self.redraw(&mut redraw);
            return if fits { Ok(None) } else { Err(MISFIT.into()) };
        }
        let patch = Patch::from_json(text, self.factory)?;
        self.load(&patch);
        Ok(Some(patch))
    }
}

/// Why curves were refused.
pub const MISFIT: &str = "the curves are another graph's";
