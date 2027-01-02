//! The mixer's settings as the engine takes them: one bank for every width of the mixer: the face on show moves
//! them, and a wider or narrower one takes over where it stood.

use confu_modules::clubmixer::desk::{self, SETTINGS};
use confu_sdk::ParamDescriptor;

use super::semantic::Binding;
use super::{Act, Cues, State};

/// A control of the mixer and the setting it moves.
#[derive(Clone, Copy)]
pub(super) struct Wire {
    param: usize,
    binding: Binding,
    /// For a light in a row: the value it stands for.
    pick: Option<f32>,
    /// It rises towards the start of its rail.
    up: bool,
}

/// The setting the control `name` moves, by its place in the module.
fn param(name: &str) -> Option<usize> {
    desk::find(match name {
        "master_fader" => "master_level",
        "booth" => "booth_level",
        "mic_mode" => "mic",
        name => name,
    })
}

/// What the module calls a setting.
fn name(param: usize) -> &'static str {
    SETTINGS[param].id
}

/// Where a setting stands until it is moved: as the module has it, and the
/// headphones ready to cue.
pub(super) fn rest(p: &ParamDescriptor) -> f32 {
    match p.id {
        "phones_level" => 0.75,
        "phones_mixing" => 0.5,
        "phones_mono" => 1.0,
        _ => p.default,
    }
}

/// The setting a light in a row picks a value of, and which.
fn pick(name: &str) -> Option<(&'static str, f32)> {
    Some(match name {
        "bfx_delay" => ("bfx_effect", 0.0),
        "bfx_echo" => ("bfx_effect", 1.0),
        "bfx_reverb" => ("bfx_effect", 2.0),
        "bfx_trans" => ("bfx_effect", 3.0),
        "bfx_flanger" => ("bfx_effect", 4.0),
        "bfx_phaser" => ("bfx_effect", 5.0),
        "bfx_ch1" => ("bfx_slot", 0.0),
        "bfx_ch2" => ("bfx_slot", 1.0),
        "bfx_ch3" => ("bfx_slot", 2.0),
        "bfx_ch4" => ("bfx_slot", 3.0),
        "bfx_master" => ("bfx_slot", 4.0),
        "scfx_filter" => ("scfx_effect", 1.0),
        "scfx_sweep" => ("scfx_effect", 2.0),
        "scfx_noise" => ("scfx_effect", 3.0),
        "scfx_dub_echo" => ("scfx_effect", 4.0),
        _ => return None,
    })
}

/// The headphones' switch, and its settings from left to right: the cue in the
/// left ear, both in both, and the cue in the right.
const SPLIT: &str = "phones_mono";
const EARS: [f32; 3] = [1.0, 0.0, 2.0];

impl Wire {
    pub(super) fn of(name: &str, binding: Binding) -> Option<Self> {
        let (id, pick) = pick(name).map_or((name, None), |(id, v)| (id, Some(v)));
        Some(Self {
            param: param(id)?,
            binding,
            pick,
            up: name.ends_with("_fader") || matches!(name, "master_att" | "bfx_level"),
        })
    }

    /// Where it rests, from 0 at the start of its travel to 1.
    pub(super) fn start(&self) -> f32 {
        self.place(rest(&SETTINGS[self.param]))
    }

    /// The setting at `t` of its travel. A knob with a cut and a boost has its
    /// rest in the middle.
    fn value(&self, t: f32) -> f32 {
        let p = &SETTINGS[self.param];
        if p.id == SPLIT {
            return EARS[(2.0 * t).round() as usize];
        }
        let t = if self.up { 1.0 - t } else { t };
        match self.middle() {
            Some(rest) if t < 0.5 => p.min + (rest - p.min) * 2.0 * t,
            Some(rest) => rest + (p.max - rest) * (2.0 * t - 1.0),
            None => p.min + (p.max - p.min) * t,
        }
    }

    /// Where the setting `v` stands on its travel.
    fn place(&self, v: f32) -> f32 {
        let p = &SETTINGS[self.param];
        if p.id == SPLIT {
            return EARS.iter().position(|&ear| ear == v).unwrap_or(1) as f32 / 2.0;
        }
        let t = match self.middle() {
            Some(rest) if v < rest => 0.5 * (v - p.min) / (rest - p.min),
            Some(rest) => 0.5 + 0.5 * (v - rest) / (p.max - rest),
            None => (v - p.min) / (p.max - p.min),
        };
        if self.up { 1.0 - t } else { t }
    }

    fn middle(&self) -> Option<f32> {
        let p = &SETTINGS[self.param];
        (p.min < p.default && p.default < p.max && matches!(self.binding, Binding::Knob(_)))
            .then_some(p.default)
    }
}

/// The mixer's settings, by their places in the module.
pub(super) struct Desk {
    pub(super) settings: Vec<f32>,
    /// The face that moves them: the last one drawn.
    face: Option<usize>,
    /// One has left its rest since the start.
    moved: bool,
}

impl Default for Desk {
    fn default() -> Self {
        Self {
            settings: SETTINGS.iter().map(rest).collect(),
            face: None,
            moved: false,
        }
    }
}

impl State {
    /// A take with `cues` came in for the player in `slot`: its deck waits,
    /// the mixer's channel `strip`, from 0, closed and in the headphones.
    pub(crate) fn prepare_take(&mut self, slot: usize, strip: usize, cues: &Cues) {
        self.cue_up(slot, cues);
        self.read_desk();
        for (name, value) in [("fader", 0.0), ("cue", 1.0)] {
            if let Some(i) = param(&format!("ch{}_{name}", strip + 1)) {
                self.desk.settings[i] = value;
            }
        }
        self.write_desk();
    }

    /// The mixer's settings as its face has them now, in the module's order.
    pub(crate) fn desk(&mut self) -> &[f32] {
        self.read_desk();
        &self.desk.settings
    }

    /// Puts the mixer's setting `id` at `value`.
    pub(crate) fn sets(&mut self, id: &str, value: f32) {
        self.read_desk();
        if let Some(at) = param(id) {
            self.desk.settings[at] = value;
            self.write_desk();
        }
    }

    /// Whether the mixer has work: a setting has left its rest at some time.
    pub(crate) fn mixing(&mut self) -> bool {
        self.read_desk();
        let mut settings = SETTINGS.iter().zip(&self.desk.settings);
        self.desk.moved = self.desk.moved || settings.any(|(p, &v)| v != rest(p));
        self.desk.moved
    }

    /// Whether the microphone's switch is on.
    pub(crate) fn talks(&mut self) -> bool {
        self.read_desk();
        param("mic").is_some_and(|at| self.desk.settings[at] >= 0.5)
    }

    /// Whether a channel, or the master, is in the headphones.
    pub(crate) fn cueing(&self) -> bool {
        let mut settings = SETTINGS.iter().zip(&self.desk.settings);
        settings.any(|(p, &v)| p.id.ends_with("_cue") && v >= 0.5)
    }

    /// `slot` is drawn: a mixer's face that was not on show takes the settings.
    pub(super) fn show_desk(&mut self, slot: usize) {
        if !self.slots[slot].live.wires.is_empty() && self.desk.face != Some(slot) {
            self.read_desk();
            self.desk.face = Some(slot);
            self.write_desk();
        }
    }

    /// `slot` is drawn: its screen says what the beat effects go by.
    pub(super) fn show_effects(&mut self, slot: usize) {
        if self.desk.face == Some(slot) {
            self.read_desk();
            let source = if self.pace > 0.0 { self.pace } else { 120.0 };
            (self.slots[slot].rack).follow(&self.desk.settings, source);
        }
    }

    fn read_desk(&mut self) {
        let Some(face) = self.desk.face.map(|slot| &mut self.slots[slot]) else {
            return;
        };
        face.rack.settle(&mut self.desk.settings);
        for wire in &face.live.wires {
            self.desk.settings[wire.param] = match wire.binding {
                Binding::Lamp(i) if wire.pick.is_some() => {
                    match wire.pick.filter(|_| face.live.on(Some(i), &face.values)) {
                        Some(value) => value,
                        // The colour effects may all be out.
                        None if name(wire.param) == "scfx_effect"
                            && wire.pick == Some(self.desk.settings[wire.param]) =>
                        {
                            0.0
                        }
                        None => continue,
                    }
                }
                Binding::Lamp(i) => f32::from(face.live.on(Some(i), &face.values)),
                Binding::Slide(i) => wire.value(face.places[i]),
                Binding::Knob(i) => wire.value(face.turns[i]),
                Binding::Jog => continue,
            };
        }
    }

    pub(super) fn write_desk(&mut self) {
        let Some(face) = self.desk.face.map(|slot| &mut self.slots[slot]) else {
            return;
        };
        for wire in &face.live.wires {
            let value = self.desk.settings[wire.param];
            match wire.binding {
                Binding::Lamp(i) => {
                    if let Act::Light { off, on, .. } = face.live.lamps[i].act {
                        let lit = wire.pick.map_or(value >= 0.5, |pick| value == pick);
                        face.values[i] = if lit { on } else { off };
                    }
                }
                Binding::Slide(i) => face.places[i] = wire.place(value),
                Binding::Knob(i) => face.turns[i] = wire.place(value),
                Binding::Jog => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::product::board;
    use crate::set::Product;

    /// Every control of the widest mixer that has a setting moves it from end
    /// to end, and rests where the setting does.
    #[test]
    fn mx1_controls_each_move_their_setting_through_its_whole_range() {
        let board = board(Product::Mx1(4), false).unwrap();
        let mut seen = Vec::new();
        for kind in &board.kinds {
            let name = &*board.controls[usize::from(kind.control)];
            let binding = match &*kind.kind {
                "knob" => Binding::Knob(0),
                "toggle" | "radio" => Binding::Lamp(0),
                "digital" | "fader" | "xfader" | "switch3" | "slide3" => Binding::Slide(0),
                _ => continue,
            };
            let Some(wire) = Wire::of(name, binding) else {
                continue;
            };
            seen.push(wire.param);
            if let Some(pick) = wire.pick {
                let labels = SETTINGS[wire.param].labels;
                let said = labels[pick as usize].to_lowercase().replace(' ', "_");
                assert!(name.ends_with(&said), "{name} picks {said}");
                continue;
            }
            let p = &SETTINGS[wire.param];
            assert_eq!(wire.value(wire.start()), rest(p), "{name}");
            if p.id == SPLIT {
                let places = [0.0, 0.5, 1.0];
                assert_eq!(places.map(|t| wire.value(t)), EARS);
                assert_eq!(EARS.map(|ear| wire.place(ear)), places);
                continue;
            }
            let mut ends = [wire.value(0.0), wire.value(1.0)];
            if wire.up {
                ends.reverse();
            }
            assert_eq!(ends, [p.min, p.max], "{name}");
            for t in [0.0, 0.2, 0.5, 0.9, 1.0] {
                assert!((wire.place(wire.value(t)) - t).abs() < 1e-5, "{name}");
            }
        }
        // All but the microphone's low cut and how talk-over ducks, which the
        // face has no control for, and what the effects' keys step and tap.
        let left: Vec<_> = (SETTINGS.iter().enumerate())
            .filter(|(i, _)| !seen.contains(i))
            .map(|(_, p)| p.id)
            .collect();
        let without = ["mic_low_cut", "talk_over_mode", "talk_over_depth"];
        assert_eq!(left, [&without[..], &["bfx_beats", "bfx_tempo"]].concat());
    }

    /// A deck more makes the mixer wider: its settings stay as they were, and
    /// a take that comes in closes its own channel alone.
    #[test]
    fn mx1_settings_stay_as_the_mixer_grows() {
        let look = crate::look::Looks::new(confu_widgets::tokens::STUDIO, &[])
            .unwrap()
            .all;
        let ctx = egui::Context::default();
        crate::fonts::dress(&ctx, &look.tokens, true);
        let mut state = State::default();
        let draw = |state: &mut State, width: u8| {
            let slot = usize::from(crate::set::DECKS + width - 1);
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let live = crate::product::face(ui, &look, (1.0, 0.0), (Product::Mx1(width), 0));
                let place = (Some(slot), egui::Vec2::ZERO);
                let asks = &mut crate::asks::Asks::default();
                crate::faces::show(ui, &look.tokens, place, live, state, asks);
            });
            output.textures_delta.clear();
            slot
        };
        let at = |id| param(id).unwrap();
        let resting: Vec<f32> = SETTINGS.iter().map(rest).collect();
        let slot = draw(&mut state, 2);
        assert_eq!(state.desk(), resting, "drawn, nothing has moved");

        let face = &mut state.slots[slot];
        let find = |id| face.live.wires.iter().find(|w| w.param == at(id)).unwrap();
        let (Binding::Knob(low), Binding::Slide(fader)) =
            (find("ch1_eq_low").binding, find("ch2_fader").binding)
        else {
            panic!("a knob and a fader");
        };
        (face.turns[low], face.places[fader]) = (0.0, 0.25);
        draw(&mut state, 3);
        let mut want = resting;
        (want[at("ch1_eq_low")], want[at("ch2_fader")]) = (-27.0, 0.75);
        assert_eq!(state.desk(), want);

        state.prepare_take(1, 1, &Cues::default());
        (want[at("ch2_fader")], want[at("ch2_cue")]) = (0.0, 1.0);
        assert_eq!(state.desk(), want);
    }
}
