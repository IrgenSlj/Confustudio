//! AccessKit controls for the board inventory. They edit the same live values
//! as fingers and put their bounds where the cached face is drawn.

use egui::accesskit::{Action, ActionData, HasPopup, Role, Toggled};
use egui::{EventFilter, Id, Key, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui};

use confu_widgets::board::{Board, Kind, Look};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;

use super::{Act, Console, Grip, Live};

#[derive(Clone, Copy)]
pub(super) enum Binding {
    Lamp(usize),
    Slide(usize),
    Knob(usize),
    Jog,
}

#[derive(Clone)]
pub(super) struct Control {
    id: Id,
    label: Box<str>,
    rect: Rect,
    binding: Option<Binding>,
    /// The level it shows, if it is a meter.
    meter: Option<usize>,
    /// It says what the beat effects go by.
    effects: bool,
    role: Role,
    value: Box<str>,
    positions: &'static [Text],
    upward: bool,
    headphone_mix: bool,
}

/// A control's place in the page, but for its face.
pub(super) fn id(name: &str) -> Id {
    Id::unique(("face control", name))
}

/// The key on the mixer in `slot` that opens its pedals.
pub(crate) fn pedals_key(slot: usize) -> Id {
    id("sr_pedals").with(slot)
}

impl Control {
    pub(super) fn new(name: &str, binding: Binding, rect: Rect) -> Option<Self> {
        let mut control = Self::named(name, rect)?;
        if super::deck::waits(name) {
            control.role = Role::Button;
            control.value = Text::Unavailable.name().into();
            return Some(control);
        }
        control.binding = Some(binding);
        control.headphone_mix = name == "phones_mixing";
        control.upward = matches!(name, "tempo" | "bfx_level") || name.ends_with("_fader");
        control.positions = match name {
            "direction" => &[Text::SlipReverse, Text::Forward, Text::Reverse],
            "mic_mode" => &[Text::MicOff, Text::MicOn, Text::TalkOver],
            "phones_mono" => &[Text::CueLeft, Text::BothEars, Text::CueRight],
            name if name.ends_with("_assign") => &[
                Text::CrossfaderSideA,
                Text::CrossfaderThru,
                Text::CrossfaderSideB,
            ],
            _ => &[],
        };
        Some(control)
    }

    /// The board's fixed displays and controls whose behaviour has yet to land.
    pub(super) fn readout(board: &Board, kind: &Kind, name: &str, origin: Pos2) -> Option<Self> {
        let own = || {
            board
                .looks
                .iter()
                .filter(|p| p.control == Some(kind.control) && p.state == 0)
        };
        let rect = own().map(|p| p.bounds).reduce(Rect::union)?;
        let mut control = Self::named(name, rect.translate(origin.to_vec2()))?;
        control.role = match kind.kind.as_ref() {
            "meter" => Role::Meter,
            "screen" | "jack" => Role::Label,
            "screen-key" | "joystick" => Role::Button,
            _ => return None,
        };
        control.value = if control.role == Role::Meter {
            Text::NoSignal.name().into()
        } else {
            let text: Vec<_> = own()
                .filter_map(|p| match &p.look {
                    Look::Text(label) => Some(label.text.as_str()),
                    _ => None,
                })
                .collect();
            if text.is_empty() && control.role == Role::Button {
                Text::Unavailable.name().into()
            } else {
                text.join(" ").into_boxed_str()
            }
        };
        Some(control)
    }

    fn named(name: &str, rect: Rect) -> Option<Self> {
        Some(Self {
            id: id(name),
            label: label(name)?.into_boxed_str(),
            rect,
            binding: None,
            meter: super::meter::source(name),
            effects: name == "bfx_screen",
            role: Role::Unknown,
            value: "".into(),
            positions: &[],
            upward: false,
            headphone_mix: false,
        })
    }

    fn show(&self, ui: &Ui, tokens: &Tokens, (slot, state): (usize, &mut Console)) {
        let rect = self.rect.translate(state.corner);
        if !ui.is_rect_visible(rect) {
            return;
        }
        let id = self.id.with(slot);
        let Some(binding) = self.binding else {
            ui.interact(rect, id, Sense::hover());
            ui.ctx().accesskit_node_builder(id, |node| {
                node.set_role(self.role);
                node.set_label(self.label.as_ref());
                node.set_bounds(egui::accesskit::Rect::new(
                    rect.min.x.into(),
                    rect.min.y.into(),
                    rect.max.x.into(),
                    rect.max.y.into(),
                ));
                if self.role == Role::Button {
                    node.set_disabled();
                    node.set_description(self.value.as_ref());
                } else {
                    let level = self.meter.map_or(0, |i| state.levels[i].percent());
                    match level {
                        _ if self.effects => node.set_value(state.rack.text()),
                        0 => node.set_value(self.value.as_ref()),
                        n => node.set_value(format!("{n}%")),
                    }
                }
            });
            return;
        };
        // Raw pointer events still belong to the finger zones.
        let r = ui.interact(rect, id, Sense::focusable_noninteractive());
        if r.enabled() {
            self.operate(ui, &r, state, binding);
        }
        if r.has_focus() {
            // The caller moves face paint from its local coordinates.
            let stroke = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus_led));
            ui.painter()
                .rect_stroke(self.rect.expand(2.0), 4, stroke, StrokeKind::Outside);
        }
    }

    fn operate(&self, ui: &Ui, r: &Response, state: &mut Console, binding: Binding) {
        match binding {
            Binding::Lamp(i) => {
                let focused = r.has_focus();
                let clicks = ui.input_mut(|input| {
                    let mut clicks = usize::from(
                        focused && (input.key_pressed(Key::Enter) || input.key_pressed(Key::Space)),
                    );
                    input.consume_accesskit_action_requests(r.id, |request| {
                        if request.action != Action::Click {
                            return false;
                        }
                        clicks += 1;
                        true
                    });
                    clicks
                });
                for _ in 0..clicks {
                    drop(state.press(i));
                    state.lift(i);
                }
                let act = state.live.lamps[i].act;
                if matches!(act, Act::Key { .. }) && clicks > 0 {
                    state.tapped.push(i);
                    ui.ctx().request_repaint();
                }
                let down = state.lamp_down(i);
                let current = state.values[i];
                let source = state.live.source(i);
                ui.ctx().accesskit_node_builder(r.id, |node| {
                    node.set_label(self.label.as_ref());
                    node.add_action(Action::Click);
                    let on = match act {
                        Act::Light { on, .. } => current == on,
                        Act::Pad { stored, .. } => current == stored,
                        Act::Key { .. } if source.is_some() => source == state.hears,
                        Act::Key { .. } => down,
                    };
                    let role = match act {
                        Act::Light {
                            row: Some(_),
                            stays: true,
                            ..
                        } => Role::RadioButton,
                        Act::Light { .. } if Some(i) != state.live.play => Role::CheckBox,
                        _ => Role::Button,
                    };
                    node.set_role(role);
                    if source.is_some() {
                        node.set_has_popup(HasPopup::Listbox);
                        node.set_expanded(source == state.lists);
                    }
                    if state.live.ranges(i) {
                        node.set_value(state.range().1);
                    }
                    node.set_toggled(if on { Toggled::True } else { Toggled::False });
                });
            }
            Binding::Slide(i) => {
                let travel = state.live.slides[i].travel;
                let max = f32::from(travel.stops.saturating_sub(1)).max(1.0);
                let orient = |t| if self.upward { 1.0 - t } else { t };
                let at = orient(state.places[i]) * max;
                if let Some(to) = change(ui, r, at, max, travel.stops > 1, 0.05) {
                    state.yield_grip(
                        |grip| matches!(grip, Grip::Slide { slide, .. } if *slide == i),
                    );
                    state.places[i] = travel.settle(orient(to / max));
                }
                let value = orient(state.places[i]) * max;
                let place = self.positions.get(value.round() as usize);
                let spoken = if state.live.tempo == Some(i) {
                    Some(crate::deck::change(state.fader()))
                } else {
                    place.map(|p| p.name().to_owned())
                };
                self.range(ui, r, value, max, travel.stops > 1, spoken.as_deref());
            }
            Binding::Knob(i) => {
                if let Some(to) = change(ui, r, state.turns[i], 1.0, false, 0.05) {
                    state.yield_grip(|grip| matches!(grip, Grip::Knob { knob, .. } if *knob == i));
                    state.turns[i] = state.live.knobs[i].settle(to);
                }
                let value = state.turns[i];
                let spoken = self.headphone_mix.then(|| {
                    let master = (100.0 * value).round() as u32;
                    format!(
                        "{}, {}",
                        Text::PhonesCuePercent.with(100 - master),
                        Text::PhonesMasterPercent.with(master)
                    )
                });
                self.range(ui, r, value, 1.0, false, spoken.as_deref());
            }
            Binding::Jog => {
                let at = state.spin.angle.to_degrees().round().rem_euclid(360.0);
                let angle = change(ui, r, at, 359.0, true, 1.0).map_or(at, |to| {
                    state.yield_grip(|grip| matches!(grip, Grip::Jog));
                    state.spin.set_angle(to.to_radians());
                    state.feel();
                    to
                });
                self.range(
                    ui,
                    r,
                    angle,
                    359.0,
                    true,
                    Some(&Text::JogDegrees.with(angle)),
                );
            }
        }
    }

    fn range(
        &self,
        ui: &Ui,
        r: &Response,
        value: f32,
        max: f32,
        discrete: bool,
        spoken: Option<&str>,
    ) {
        slider(ui, r, self.label.as_ref(), (value, max), discrete, spoken);
    }
}

/// Reads `r` to a screen reader as a slider from 0 to `max`.
fn slider(
    ui: &Ui,
    r: &Response,
    label: &str,
    (value, max): (f32, f32),
    discrete: bool,
    spoken: Option<&str>,
) {
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_role(Role::Slider);
        node.set_label(label);
        node.set_numeric_value(f64::from(value));
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(f64::from(max));
        if discrete {
            node.set_numeric_value_step(1.0);
        }
        if let Some(spoken) = spoken {
            node.set_value(spoken);
        } else if !discrete {
            node.set_value(Text::Percent.with((100.0 * value).round()));
        }
        node.add_action(Action::SetValue);
        if value < max {
            node.add_action(Action::Increment);
        }
        if value > 0.0 {
            node.add_action(Action::Decrement);
        }
    });
}

/// Registers focus and access actions in the same order as the control sheet.
pub(super) fn show(ui: &Ui, tokens: &Tokens, live: &Live, (slot, state): (usize, &mut Console)) {
    for control in &live.controls {
        control.show(ui, tokens, (slot, state));
    }
}

/// The keys, the wheel and assistive tools set `(id, rect)`, by name and as it
/// is said to stand, on one of so many steps: the one they ask for.
pub(crate) fn stepped(
    ui: &Ui,
    (id, rect): (egui::Id, Rect),
    (name, said): (&str, &str),
    (at, steps): (usize, usize),
) -> Option<usize> {
    let r = ui.interact(rect, id, Sense::focusable_noninteractive());
    let most = (steps - 1) as f32;
    let to = change(ui, &r, at as f32, most, true, 1.0);
    slider(ui, &r, name, (at as f32, most), true, Some(said));
    to.map(|to| to as usize)
}

/// Folds each request once, so a held key or rapid series of steps can
/// move a control before the next paint without replaying on another pass.
fn change(ui: &Ui, r: &Response, value: f32, max: f32, discrete: bool, step: f32) -> Option<f32> {
    let step = if discrete { 1.0 } else { step };
    let focused = r.has_focus();
    if focused {
        let filter = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..Default::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
    }
    let settle = |v: f32| {
        let v = v.clamp(0.0, max);
        if discrete { v.round() } else { v }
    };
    let to = ui.input_mut(|input| {
        let mut to = value;
        if focused {
            let up = input.num_presses(Key::ArrowUp) + input.num_presses(Key::ArrowRight);
            let down = input.num_presses(Key::ArrowDown) + input.num_presses(Key::ArrowLeft);
            to = settle(to + step * (up as f32 - down as f32));
            if input.key_pressed(Key::Home) {
                to = 0.0;
            }
            if input.key_pressed(Key::End) {
                to = max;
            }
        }
        input.consume_accesskit_action_requests(r.id, |request| {
            to = match (request.action, &request.data) {
                (Action::SetValue, Some(ActionData::NumericValue(v))) if v.is_finite() => {
                    settle(*v as f32)
                }
                (Action::SetValue, _) => to,
                (Action::Increment, _) => settle(to + step),
                (Action::Decrement, _) => settle(to - step),
                _ => return false,
            };
            true
        });
        to
    });
    // The wheel over it takes the arrows' steps, with no press.
    let to = match crate::wheel::turns(ui, r) {
        0 => to,
        turned => settle(to + step * turned as f32),
    };
    (to != value).then_some(to)
}

fn label(name: &str) -> Option<String> {
    if let Some((channel, part)) = name.strip_prefix("ch").and_then(|n| n.split_once('_'))
        && let Ok(channel) = channel.parse::<u8>()
    {
        let text = match part {
            "input" => Text::ChannelInput,
            "trim" => Text::ChannelTrim,
            "eq_hi" => Text::ChannelHigh,
            "eq_mid" => Text::ChannelMid,
            "eq_low" => Text::ChannelLow,
            "filter" => Text::ChannelFilter,
            "meter" => Text::ChannelMeter,
            "cue" => Text::ChannelCue,
            "fader" => Text::ChannelFader,
            "mute" => Text::ChannelMute,
            "assign" => Text::ChannelAssign,
            _ => return None,
        };
        return Some(text.with(channel));
    }
    if let Some(letter) = name.strip_prefix("hot_cue_") {
        return Some(Text::HotCue.with(letter.to_ascii_uppercase()));
    }
    if let Some(channel) = name.strip_prefix("bfx_ch") {
        return Some(Text::BeatFxChannel.with(channel));
    }
    Some(
        match name {
            "play" => Text::DeckPlay,
            "cue" => Text::DeckCue,
            "sync" => Text::DeckSync,
            "tempo_master" => Text::TempoMaster,
            "tempo" => Text::TempoFader,
            "auto_cue" => Text::AutoCue,
            "tempo_range" => Text::TempoRange,
            "direction" => Text::DeckDirection,
            "slip" => Text::Slip,
            "quantize" => Text::Quantize,
            "jog_mode" => Text::Vinyl,
            "key_lock" => Text::KeyLock,
            "jog" => Text::Jog,
            "jog_weight" => Text::JogWeight,
            "fx_joystick" => Text::FxJoystick,
            "loop_in" => Text::LoopIn,
            "loop_out" => Text::LoopOut,
            "loop_exit" => Text::LoopExit,
            "beat_loop_4" => Text::BeatLoopFour,
            "beat_loop_8" => Text::BeatLoopEight,
            "beat_jump_back" => Text::BeatJumpBack,
            "beat_jump_fwd" => Text::BeatJumpForward,
            "track_prev" => Text::PreviousTrack,
            "track_next" => Text::NextTrack,
            "search_back" => Text::SearchBack,
            "search_fwd" => Text::SearchForward,
            "share" => Text::DeckShare,
            "crossfader" => Text::MixerCrossfader,
            "xf_curve" => Text::CrossfaderCurve,
            "ch_curve" => Text::ChannelCurve,
            "master_fader" => Text::MasterFader,
            "master_cue" => Text::MasterCue,
            "master_filter" => Text::MasterFilter,
            "master_att" => Text::MasterAttenuation,
            "master_meter_l" => Text::MasterMeterLeft,
            "master_meter_r" => Text::MasterMeterRight,
            "booth" => Text::BoothLevel,
            "mic_level" => Text::MicLevel,
            "mic_hi" => Text::MicHigh,
            "mic_low" => Text::MicLow,
            "mic_mode" => Text::MicMode,
            "phones_mono" => Text::PhonesMode,
            "phones_mixing" => Text::PhonesMix,
            "phones_level" => Text::PhonesLevel,
            "sr_level" => Text::SendReturnLevel,
            "sr_on" => Text::SendReturn,
            "sr_pedals" => Text::SendReturnPedals,
            "scfx_parameter" => Text::SoundColour,
            "scfx_dub_echo" => Text::ColourDubEcho,
            "scfx_sweep" => Text::ColourSweep,
            "scfx_noise" => Text::ColourNoise,
            "scfx_filter" => Text::ColourFilter,
            "bfx_screen" => Text::BeatFxDisplay,
            "bfx_level" => Text::BeatFxLevel,
            "bfx_band_low" => Text::BeatFxLow,
            "bfx_band_mid" => Text::BeatFxMid,
            "bfx_band_hi" => Text::BeatFxHigh,
            "bfx_delay" => Text::BeatFxDelay,
            "bfx_echo" => Text::BeatFxEcho,
            "bfx_reverb" => Text::BeatFxReverb,
            "bfx_trans" => Text::BeatFxTrans,
            "bfx_flanger" => Text::BeatFxFlanger,
            "bfx_phaser" => Text::BeatFxPhaser,
            "bfx_beat_down" => Text::BeatFxShorter,
            "bfx_beat_up" => Text::BeatFxLonger,
            "bfx_auto" => Text::BeatFxAuto,
            "bfx_tap" => Text::BeatFxTap,
            "bfx_util" => Text::BeatFxUtility,
            "bfx_master" => Text::BeatFxMaster,
            "bfx_on" => Text::BeatFxOn,
            _ => return None,
        }
        .name()
        .to_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asks::Asks;
    use crate::mirror::Mirror;
    use crate::product;
    use crate::set::Product;
    use confu_widgets::tokens::{STAGE, STUDIO};
    use egui::{Context, RawInput, vec2};

    #[test]
    fn faces_publish_the_control_inventory_in_both_looks() {
        for product in [
            Product::Pl1,
            Product::Mx1(1),
            Product::Mx1(2),
            Product::Mx1(3),
            Product::Mx1(4),
        ] {
            for theme in [STUDIO, STAGE] {
                let board = product::board(product, theme == STAGE).unwrap();
                let looks = crate::look::Looks::new(theme, &[]);
                let look = looks.unwrap().all;
                let tokens = &look.tokens;
                let ctx = Context::default();
                ctx.enable_accesskit();
                crate::fonts::dress(&ctx, tokens, true);
                let mut state = super::super::State::default();
                let corner = vec2(12.0, 24.0);
                let mut frame = |corner| {
                    let raw = RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            board.size + vec2(80.0, 80.0),
                        )),
                        ..RawInput::default()
                    };
                    let mut output = ctx.run_ui(raw, |ui| {
                        let live = product::face(ui, &look, (1.0, 0.0), (product, 0));
                        crate::faces::show(
                            ui,
                            tokens,
                            (Some(1), corner),
                            live,
                            &mut state,
                            &mut Asks::default(),
                        );
                    });
                    output.textures_delta.clear();
                    output.platform_output.accesskit_update.unwrap()
                };
                let first = frame(corner);
                let shifted = frame(corner + vec2(30.0, 20.0));
                for kind in &board.kinds {
                    let name = &board.controls[usize::from(kind.control)];
                    let id = Id::unique(("face control", name.as_ref()))
                        .with(1_usize)
                        .accesskit_id();
                    let find = |tree: &egui::accesskit::TreeUpdate| {
                        tree.nodes.iter().position(|(key, _)| *key == id)
                    };
                    let present = board
                        .looks
                        .iter()
                        .any(|p| p.control == Some(kind.control) && p.state == 0);
                    if !present {
                        assert!(
                            find(&first).is_none(),
                            "{product:?} shows absent control {name}"
                        );
                        continue;
                    }
                    let at = find(&first).unwrap_or_else(|| {
                        panic!("{product:?} {theme:?} has no semantic node for {name}")
                    });
                    let node = &first.nodes[at].1;
                    assert!(node.label().is_some_and(|s| !s.is_empty()), "{name}");
                    let bounds = node.bounds().unwrap();
                    let moved = shifted.nodes[find(&shifted).unwrap()].1.bounds().unwrap();
                    assert!((moved.x0 - bounds.x0 - 30.0).abs() < 0.001, "{name}");
                    assert!((moved.y0 - bounds.y0 - 20.0).abs() < 0.001, "{name}");
                    match kind.kind.as_ref() {
                        "meter" => {
                            assert_eq!(node.role(), Role::Meter, "{name}");
                            assert_eq!(node.value(), Some(Text::NoSignal.name()), "{name}");
                            assert!(!node.supports_action(Action::Focus), "{name}");
                        }
                        "jack" | "screen" => assert_eq!(node.role(), Role::Label, "{name}"),
                        kind if matches!(kind, "screen-key" | "joystick")
                            && &**name != "tempo_range"
                            || super::super::deck::waits(name) =>
                        {
                            assert_eq!(node.role(), Role::Button, "{name}");
                            assert!(
                                node.is_disabled() && !node.supports_action(Action::Click),
                                "{name}"
                            );
                        }
                        "fader" | "xfader" | "knob" | "digital" | "switch3" | "slide3"
                        | "lever3" | "jog" => {
                            assert_eq!(node.role(), Role::Slider, "{name}");
                            assert!(
                                node.numeric_value().is_some()
                                    && node.supports_action(Action::SetValue),
                                "{name}"
                            );
                        }
                        _ => {
                            assert!(
                                node.toggled().is_some() && node.supports_action(Action::Click),
                                "{name}"
                            );
                        }
                    }
                }
                let mut mirror = Mirror::default();
                let mut out = Vec::new();
                mirror.write(&shifted, 0.0, 1.0, &mut out);
                assert!(!out.is_empty());
                out.clear();
                mirror.write(&frame(corner + vec2(30.0, 20.0)), 250.0, 1.0, &mut out);
                assert!(
                    out.is_empty(),
                    "{product:?} {theme:?} publishes changes while still"
                );
            }
        }
    }
}
