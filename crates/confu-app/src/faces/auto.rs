//! AUTO CUE, the ninth pad. A tap fills the empty pads with cues, and a second
//! one takes those away again; a drag changes how they are laid, up and down
//! what they stand on, sideways how far apart.

use confu_modules::deck::{RESTORE, parts};
use confu_sdk::track::CUES;
use egui::Pos2;

use super::deck::Key;
use super::{Act, Console, State};
use confu_assets::parts::Auto;

/// How far a finger goes from one choice to the next, in points.
const STEP: f32 = 36.0;

/// The pad's own memory.
#[derive(Default)]
pub(super) struct AutoCue {
    /// How it lays cues.
    pub how: Auto,
    /// The pads it filled, A the lowest bit.
    pub laid: u8,
    /// The finger on it: where it landed, how cues were laid then, and
    /// whether it has chosen another way since.
    finger: Option<(Pos2, Auto, bool)>,
    /// To lay the cues, or to take them away.
    asks: Option<bool>,
    /// It was touched, so the screen is to show its page.
    shows: bool,
}

impl Console {
    fn autos(&self, lamp: usize) -> bool {
        self.live.key(lamp) == Some(Key::Auto)
    }

    /// A finger landed on `lamp` at `at`.
    pub(super) fn auto_down(&mut self, lamp: usize, at: Pos2) {
        if self.autos(lamp) {
            self.auto.finger = Some((at, self.auto.how, false));
            self.auto.shows = true;
        }
    }

    /// The finger on `lamp` moved to `at`.
    pub(super) fn auto_drag(&mut self, lamp: usize, at: Pos2) {
        let Some((from, was, _)) = self.auto.finger.filter(|_| self.autos(lamp)) else {
            return;
        };
        let by = (at - from) / STEP;
        let how = was.turned(-by.y as i32, by.x as i32);
        if how != self.auto.how {
            self.auto.finger = Some((from, was, true));
            self.lay(how);
        }
    }

    /// The finger left `lamp`: a tap does as the light now says.
    pub(super) fn auto_up(&mut self, lamp: usize) {
        if !self.autos(lamp) {
            return;
        }
        let chose = self.auto.finger.take().is_some_and(|(.., chose)| chose);
        if !chose {
            self.auto.asks = Some(self.live.on(Some(lamp), &self.values));
        }
        self.auto.shows = true;
    }

    /// The touch on `lamp` was not meant.
    pub(super) fn auto_cancel(&mut self, lamp: usize) {
        if let Some((_, was, true)) = self.auto.finger.take().filter(|_| self.autos(lamp)) {
            self.auto.how = was;
            // What was laid is laid again as it was.
            self.auto.asks = Some(self.auto.laid != 0);
        }
    }

    /// Lays the cues `how`, from the next frame on.
    fn lay(&mut self, how: Auto) {
        self.auto.how = how;
        self.auto.asks = Some(true);
    }

    /// Lights AUTO CUE while a pad has a cue of its own.
    pub(super) fn light_auto(&mut self) {
        for &(lamp, key) in &self.live.keys {
            if key == Key::Auto
                && let Act::Light { off, on, .. } = self.live.lamps[lamp].act
                && let Some(value) = self.values.get_mut(lamp)
            {
                *value = if self.auto.laid == 0 { off } else { on };
            }
        }
    }
}

impl State {
    /// How AUTO CUE of the player in `slot` lays cues.
    pub(crate) fn auto(&self, slot: usize) -> Auto {
        self.slots[slot].auto.how
    }

    /// The pads of the player in `slot` it filled, A the lowest bit.
    pub(crate) fn laid(&self, slot: usize) -> u8 {
        self.slots[slot].auto.laid
    }

    /// The screen of the player in `slot` picked `how`: cues are laid so.
    pub(crate) fn pick_auto(&mut self, slot: usize, how: Auto) {
        self.slots[slot].lay(how);
    }

    /// Whether AUTO CUE of the player in `slot` was touched since it was
    /// asked.
    pub(crate) fn auto_shows(&mut self, slot: usize) -> bool {
        core::mem::take(&mut self.slots[slot].auto.shows)
    }

    /// Does what AUTO CUE was asked over a take whose cues stand at `cues`,
    /// in seconds. `find` says the frames for new ones: how, clear of which,
    /// and how many at most.
    pub(crate) fn auto_cue(
        &mut self,
        slot: usize,
        cues: &[Option<f64>; CUES],
        find: impl FnOnce(Auto, &[f64], usize) -> Vec<u32>,
    ) {
        let face = &mut self.slots[slot];
        let Some(lays) = face.auto.asks.take() else {
            return;
        };
        let laid = core::mem::take(&mut face.auto.laid);
        let own = |i: u8| laid >> (i - 1) & 1 == 1;
        let mut kept = Vec::new();
        let mut free = Vec::new();
        for &(lamp, key) in &face.live.keys {
            if let Key::Hot(i) = key
                && let Act::Pad { empty, stored } = face.live.lamps[lamp].act
            {
                if own(i) || face.values[lamp] == empty {
                    free.push((lamp, i, [empty, stored]));
                } else {
                    kept.extend(cues[usize::from(i)]);
                }
            }
        }
        let found = if lays {
            find(face.auto.how, &kept, free.len())
        } else {
            Vec::new()
        };
        let mut found = found.into_iter();
        for (lamp, i, [empty, stored]) in free {
            if let Some(at) = found.next() {
                let [at, more] = parts(at);
                face.ask(RESTORE, &[f32::from(i), at, 0.0, more, 0.0]);
                face.values[lamp] = stored;
                face.auto.laid |= 1 << (i - 1);
            } else if own(i) {
                face.ask(RESTORE, &[f32::from(i), -1.0, 0.0]);
                face.values[lamp] = empty;
            }
        }
        face.light_auto();
    }
}
