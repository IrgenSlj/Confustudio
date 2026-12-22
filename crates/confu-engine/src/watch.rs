//! One module's sound, watched for the spectrum the interface draws behind
//! it. An engine keeps nothing until its host makes room, and does nothing
//! until the page names a module.

use confu_dsp::display::{FLOOR_DB, SPECTRUM_BANDS, Scope, Spectrum};

use crate::Engine;
use crate::status::Bands;

pub(crate) struct Watch {
    slot: Option<usize>,
    scope: Scope,
    spectrum: Spectrum,
}

impl Watch {
    /// Keeps the block `slot` just played, if it is the one watched.
    pub(crate) fn hear(&mut self, slot: usize, outputs: &[Vec<f32>], n: usize) {
        if self.slot == Some(slot)
            && let Some(out) = outputs.first()
        {
            self.scope.push(&out[..n]);
        }
    }

    /// Stays with its module where a switch moved it, or lets go.
    pub(crate) fn follow(&mut self, to: impl FnOnce(usize) -> Option<usize>) {
        self.slot = self.slot.and_then(to);
    }
}

impl Engine {
    /// Makes room to watch a module ([`Engine::watch`]). Allocates: a host
    /// with a screen calls it once, before it plays.
    pub fn prepare_watch(&mut self) {
        self.watch = Some(Box::new(Watch {
            slot: None,
            scope: Scope::new(),
            spectrum: Spectrum::new(self.sample_rate),
        }));
    }

    /// Watches the first output of the module in `slot`, or none (runtime
    /// only, never in a song). Nothing without [`Engine::prepare_watch`].
    pub fn watch(&mut self, slot: Option<usize>) {
        let slot = slot.filter(|&slot| self.slot(slot).is_some());
        if let Some(watch) = self.watch.as_mut().filter(|w| w.slot != slot) {
            watch.slot = slot;
            watch.scope.clear();
        }
    }

    /// The slot of the module it watches.
    pub fn watching(&self) -> Option<usize> {
        self.watch.as_ref()?.slot
    }

    /// How loud the watched module is now, band by band; `None` when none
    /// is. Does not allocate.
    pub fn bands(&mut self) -> Option<Bands> {
        let watch = self.watch.as_mut()?;
        let slot = watch.slot? as u16;
        let mut db = [FLOOR_DB; SPECTRUM_BANDS];
        watch.spectrum.bands(&watch.scope, &mut db);
        Some(Bands::new(slot, &db))
    }
}
