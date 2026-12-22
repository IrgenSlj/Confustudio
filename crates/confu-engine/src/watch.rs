//! What the interface measures: one module's sound, for the spectrum it
//! draws behind it, and the program's loudness. An engine keeps nothing
//! until its host makes room, and does nothing until the page asks.

use confu_dsp::display::{FLOOR_DB, SPECTRUM_BANDS, Scope, Spectrum};
use confu_dsp::loudness::Meter;

use crate::Engine;
use crate::status::{Bands, Loudness};

pub(crate) struct Watch {
    slot: Option<usize>,
    scope: Scope,
    spectrum: Spectrum,
    meter: Meter,
    measuring: bool,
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

    /// Keeps the program just rendered, while its loudness is measured.
    pub(crate) fn program(&mut self, left: &[f32], right: &[f32]) {
        if self.measuring {
            self.meter.process(left, right);
        }
    }

    /// The transport starts: the loudness of a new take begins.
    pub(crate) fn restart(&mut self) {
        if self.measuring {
            self.meter.reset();
        }
    }

    /// Stays with its module where a switch moved it, or lets go.
    pub(crate) fn follow(&mut self, to: impl FnOnce(usize) -> Option<usize>) {
        self.slot = self.slot.and_then(to);
    }
}

impl Engine {
    /// Makes room to watch a module ([`Engine::watch`]) and to measure the
    /// loudness ([`Engine::measure`]). Allocates: a host with a screen
    /// calls it once, before it plays.
    pub fn prepare_watch(&mut self) {
        self.watch = Some(Box::new(Watch {
            slot: None,
            scope: Scope::new(),
            spectrum: Spectrum::new(self.sample_rate),
            meter: Meter::new(f64::from(self.sample_rate)),
            measuring: false,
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

    /// Measures the program's loudness, or stops (runtime only, never in a
    /// song). It starts anew when switched on and each time the transport
    /// starts, so the integrated loudness is that of the take. Nothing
    /// without [`Engine::prepare_watch`].
    pub fn measure(&mut self, on: bool) {
        if let Some(watch) = self.watch.as_mut().filter(|w| w.measuring != on) {
            watch.measuring = on;
            watch.meter.reset();
        }
    }

    /// The program's loudness now; `None` while it is not measured. Does
    /// not allocate.
    pub fn loudness(&self) -> Option<Loudness> {
        let watch = self.watch.as_ref().filter(|w| w.measuring)?;
        Some(Loudness {
            momentary: watch.meter.momentary() as f32,
            short_term: watch.meter.short_term() as f32,
            integrated: watch.meter.integrated() as f32,
        })
    }
}
