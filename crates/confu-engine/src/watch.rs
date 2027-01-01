//! What the interface measures: one module's sound, for the spectrum its
//! pedal draws behind it; another's, for the picture or the tuner on the
//! screen; and the program's loudness. An engine keeps nothing
//! until its host makes room, and does nothing until the page asks.

use confu_dsp::display::{FLOOR_DB, SCOPE_COLUMNS, SPECTRUM_BANDS, Scope, Spectrum};
use confu_dsp::loudness::Meter;
use confu_dsp::pitch::Tuner;

use crate::Engine;
use crate::status::{Bands, Loudness, Picture, Show, Sight};

/// One module listened to, and what it played last.
struct Place {
    slot: Option<usize>,
    scope: Scope,
}

impl Place {
    const fn new() -> Self {
        Self {
            slot: None,
            scope: Scope::new(),
        }
    }

    /// Listens to the module in `slot` from here on, or to none.
    fn turn(&mut self, slot: Option<usize>) {
        if self.slot != slot {
            self.slot = slot;
            self.scope.clear();
        }
    }
}

pub(crate) struct Watch {
    pedal: Place,
    screen: Place,
    /// What the screen draws of its module.
    show: Show,
    tuner: Tuner,
    spectrum: Spectrum,
    meter: Meter,
    measuring: bool,
}

impl Watch {
    /// Keeps the block `slot` just played, if it is one watched.
    pub(crate) fn hear(&mut self, slot: usize, outputs: &[Vec<f32>], n: usize) {
        for place in [&mut self.pedal, &mut self.screen] {
            if place.slot == Some(slot)
                && let Some(out) = outputs.first()
            {
                place.scope.push(&out[..n]);
            }
        }
        if self.show == Show::Pitch
            && self.screen.slot == Some(slot)
            && let Some(out) = outputs.first()
        {
            self.tuner.push(&out[..n]);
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

    /// Stays with its modules where a switch moved them, or lets go.
    pub(crate) fn follow(&mut self, to: impl Fn(usize) -> Option<usize>) {
        self.pedal.slot = self.pedal.slot.and_then(&to);
        self.screen.slot = self.screen.slot.and_then(&to);
    }
}

impl Engine {
    /// Makes room to watch modules ([`Engine::watch`], [`Engine::look`])
    /// and to measure the loudness ([`Engine::measure`]). Allocates: a host with a screen
    /// calls it once, before it plays.
    pub fn prepare_watch(&mut self) {
        self.watch = Some(Box::new(Watch {
            pedal: Place::new(),
            screen: Place::new(),
            show: Show::default(),
            tuner: Tuner::new(self.sample_rate),
            spectrum: Spectrum::new(self.sample_rate),
            meter: Meter::new(f64::from(self.sample_rate)),
            measuring: false,
        }));
    }

    /// Watches the first output of the module in `slot`, or none (runtime
    /// only, never in a song). Nothing without [`Engine::prepare_watch`].
    pub fn watch(&mut self, slot: Option<usize>) {
        let slot = slot.filter(|&slot| self.slot(slot).is_some());
        if let Some(watch) = &mut self.watch {
            watch.pedal.turn(slot);
        }
    }

    /// Watches the first output of the module in `slot` for the screen, or
    /// none, as `show` says. As [`Engine::watch`].
    pub fn look(&mut self, slot: Option<usize>, show: Show) {
        let slot = slot.filter(|&slot| self.slot(slot).is_some());
        if let Some(watch) = &mut self.watch {
            if watch.screen.slot != slot || watch.show != show {
                watch.tuner.clear();
            }
            watch.screen.turn(slot);
            watch.show = show;
        }
    }

    /// The slot of the module the screen shows.
    pub fn looking(&self) -> Option<usize> {
        self.watch.as_ref()?.screen.slot
    }

    /// What the screen draws of its module now; `None` when it shows none.
    /// Does not allocate.
    pub fn sight(&mut self) -> Option<Sight> {
        let watch = self.watch.as_mut()?;
        let (slot, scope) = (watch.screen.slot? as u16, &watch.screen.scope);
        let picture = match watch.show {
            Show::Wave => {
                let mut columns = [0.0; SCOPE_COLUMNS * 2];
                scope.columns(self.sample_rate, 0.0, &mut columns);
                Picture::wave(&columns)
            }
            Show::Bands => {
                let mut db = [FLOOR_DB; SPECTRUM_BANDS];
                watch.spectrum.bands(scope, &mut db);
                Picture::bands(&db)
            }
            Show::Pitch => Picture::Pitch(watch.tuner.hz()),
        };
        Some(Sight {
            slot,
            rms: scope.rms(),
            picture,
        })
    }

    /// The slot of the module it watches.
    pub fn watching(&self) -> Option<usize> {
        self.watch.as_ref()?.pedal.slot
    }

    /// How loud the watched module is now, band by band; `None` when none
    /// is. Does not allocate.
    pub fn bands(&mut self) -> Option<Bands> {
        let watch = self.watch.as_mut()?;
        let slot = watch.pedal.slot? as u16;
        let mut db = [FLOOR_DB; SPECTRUM_BANDS];
        watch.spectrum.bands(&watch.pedal.scope, &mut db);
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
