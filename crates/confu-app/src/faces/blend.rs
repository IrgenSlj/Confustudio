//! The mixer's settings, and the player's keys, as the engine takes them. The
//! settings are one bank for every width of the mixer: the face on show moves
//! them, and a wider or narrower one takes over where it stood.

use confu_modules::clubmixer::DESCRIPTOR as MIXER;
use confu_sdk::ParamDescriptor;

use super::semantic::Binding;
use super::{Act, Console, State};

/// A control of the mixer and the setting it moves.
#[derive(Clone, Copy)]
pub(super) struct Wire {
    param: usize,
    binding: Binding,
    /// It rises towards the start of its rail.
    up: bool,
}

/// The setting the control `name` moves, by its place in the module.
fn param(name: &str) -> Option<usize> {
    MIXER.param_index(match name {
        "master_fader" => "master_level",
        "booth" => "booth_level",
        "mic_mode" => "mic",
        name => name,
    })
}

/// Where a setting stands until it is moved: as the module has it, and the
/// headphones ready to cue.
fn rest(p: &ParamDescriptor) -> f32 {
    match p.id {
        "phones_level" => 0.75,
        "phones_mixing" => 0.5,
        "phones_mono" => 1.0,
        _ => p.default,
    }
}

impl Wire {
    pub(super) fn of(name: &str, binding: Binding) -> Option<Self> {
        Some(Self {
            param: param(name)?,
            binding,
            up: name.ends_with("_fader") || matches!(name, "master_att" | "phones_mono"),
        })
    }

    /// Where it rests, from 0 at the start of its travel to 1.
    pub(super) fn start(&self) -> f32 {
        self.place(rest(&MIXER.params[self.param]))
    }

    /// The setting at `t` of its travel. A knob with a cut and a boost has its
    /// rest in the middle.
    fn value(&self, t: f32) -> f32 {
        let p = &MIXER.params[self.param];
        let t = if self.up { 1.0 - t } else { t };
        match self.middle() {
            Some(rest) if t < 0.5 => p.min + (rest - p.min) * 2.0 * t,
            Some(rest) => rest + (p.max - rest) * (2.0 * t - 1.0),
            None => p.min + (p.max - p.min) * t,
        }
    }

    /// Where the setting `v` stands on its travel.
    fn place(&self, v: f32) -> f32 {
        let p = &MIXER.params[self.param];
        let t = match self.middle() {
            Some(rest) if v < rest => 0.5 * (v - p.min) / (rest - p.min),
            Some(rest) => 0.5 + 0.5 * (v - rest) / (p.max - rest),
            None => (v - p.min) / (p.max - p.min),
        };
        if self.up { 1.0 - t } else { t }
    }

    fn middle(&self) -> Option<f32> {
        let p = &MIXER.params[self.param];
        (p.min < p.default && p.default < p.max && matches!(self.binding, Binding::Knob(_)))
            .then_some(p.default)
    }
}

/// The mixer's settings, by their places in the module.
pub(super) struct Desk {
    settings: Vec<f32>,
    /// The face that moves them: the last one drawn.
    face: Option<usize>,
}

impl Default for Desk {
    fn default() -> Self {
        Self {
            settings: MIXER.params.iter().map(rest).collect(),
            face: None,
        }
    }
}

/// What the player's face asks of its deck.
pub(crate) struct Transport {
    pub seek: bool,
    pub playing: bool,
}

impl State {
    pub(crate) fn bind_blend(&mut self, slots: Option<[usize; 2]>) {
        if self.blend != slots {
            for [deck, _] in [self.blend, slots].into_iter().flatten() {
                self.slots[deck].park();
                self.slots[deck].ready = false;
                self.slots[deck].seek = false;
            }
            self.blend = slots;
        }
    }

    /// A take came in: its deck waits at the start, its channel closed and in
    /// the headphones.
    pub(crate) fn prepare_take(&mut self) {
        if let Some([deck, _]) = self.blend {
            self.slots[deck].park();
            self.slots[deck].seek = true;
            self.read_desk();
            for (name, value) in [("ch2_fader", 0.0), ("ch2_cue", 1.0)] {
                if let Some(i) = param(name) {
                    self.desk.settings[i] = value;
                }
            }
            self.write_desk();
        }
    }

    pub(crate) fn transport(&mut self) -> Option<Transport> {
        let [deck, _] = self.blend?;
        let player = &mut self.slots[deck];
        Some(Transport {
            playing: player.ready && player.live.on(player.live.play, &player.values),
            seek: core::mem::take(&mut player.seek),
        })
    }

    /// The mixer's settings as its face has them now, in the module's order.
    pub(crate) fn desk(&mut self) -> &[f32] {
        self.read_desk();
        &self.desk.settings
    }

    /// `slot` is drawn: a mixer's face that was not on show takes the settings.
    pub(super) fn show_desk(&mut self, slot: usize) {
        if !self.slots[slot].live.wires.is_empty() && self.desk.face != Some(slot) {
            self.read_desk();
            self.desk.face = Some(slot);
            self.write_desk();
        }
    }

    fn read_desk(&mut self) {
        let Some(face) = self.desk.face.map(|slot| &self.slots[slot]) else {
            return;
        };
        for wire in &face.live.wires {
            self.desk.settings[wire.param] = match wire.binding {
                Binding::Lamp(i) => f32::from(face.live.on(Some(i), &face.values)),
                Binding::Slide(i) => wire.value(face.places[i]),
                Binding::Knob(i) => wire.value(face.turns[i]),
                Binding::Jog => continue,
            };
        }
    }

    fn write_desk(&mut self) {
        let Some(face) = self.desk.face.map(|slot| &mut self.slots[slot]) else {
            return;
        };
        for wire in &face.live.wires {
            let value = self.desk.settings[wire.param];
            match wire.binding {
                Binding::Lamp(i) => {
                    if let Act::Light { off, on, .. } = face.live.lamps[i].act {
                        face.values[i] = if value >= 0.5 { on } else { off };
                    }
                }
                Binding::Slide(i) => face.places[i] = wire.place(value),
                Binding::Knob(i) => face.turns[i] = wire.place(value),
                Binding::Jog => {}
            }
        }
    }
}

impl Console {
    pub(super) fn park(&mut self) {
        if let Some(i) = self.live.play
            && let Act::Light { off, .. } = self.live.lamps[i].act
            && let Some(value) = self.values.get_mut(i)
        {
            *value = off;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::product::{Product, board};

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
                "toggle" => Binding::Lamp(0),
                "fader" | "xfader" | "switch3" | "slide3" => Binding::Slide(0),
                _ => continue,
            };
            let Some(wire) = Wire::of(name, binding) else {
                continue;
            };
            let p = &MIXER.params[wire.param];
            let mut ends = [wire.value(0.0), wire.value(1.0)];
            if wire.up {
                ends.reverse();
            }
            assert_eq!(ends, [p.min, p.max], "{name}");
            for t in [0.0, 0.2, 0.5, 0.9, 1.0] {
                assert!((wire.place(wire.value(t)) - t).abs() < 1e-5, "{name}");
            }
            assert_eq!(wire.value(wire.start()), rest(p), "{name}");
            seen.push(wire.param);
        }
        // All but the microphone's low cut and how talk-over ducks, which the
        // face has no control for.
        let left: Vec<_> = (MIXER.params.iter().enumerate())
            .filter(|(i, _)| !seen.contains(i))
            .map(|(_, p)| p.id)
            .collect();
        assert_eq!(left, ["mic_low_cut", "talk_over_mode", "talk_over_depth"]);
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
            let slot = usize::from(crate::product::DECKS + width - 1);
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
        let resting: Vec<f32> = MIXER.params.iter().map(rest).collect();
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

        state.bind_blend(Some([1, usize::from(crate::product::DECKS) + 2]));
        state.prepare_take();
        (want[at("ch2_fader")], want[at("ch2_cue")]) = (0.0, 1.0);
        assert_eq!(state.desk(), want);
    }
}
