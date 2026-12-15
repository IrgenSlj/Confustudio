//! The mixer in the middle: a strip a track, its level and its mute.

use confu_song::{Project, Slot, Track};
use confu_widgets::strings::Text;
use confu_widgets::tokens::Tokens;
use egui::{Rect, Ui};

use crate::app::Action;
use crate::control::Param;
use crate::mode::{Cx, Mode};
use crate::view::{self, Asks, tip};

/// The mixer's own state: none yet.
#[derive(Default)]
pub struct State;

impl Mode for State {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        let column = egui::Layout::top_down(egui::Align::Min);
        view::band(ui, rect, column, |ui| {
            let project = cx.session.project();
            for track in project.tracks() {
                strip(ui, project, track, cx.tokens, asks);
            }
        });
    }
}

/// A track's name, its channel fader and its mute.
fn strip(ui: &mut Ui, project: &Project, track: &Track, tokens: &Tokens, asks: &mut Asks) {
    let Some(channel) = project.topology().voice(track.target).map(|v| v.channel) else {
        return;
    };
    ui.horizontal(|ui| {
        ui.label(&track.name);
        if let Some(gain) = Param::of(project, Slot::MIXER, &format!("ch{}_gain", channel + 1)) {
            let label = Text::Level.with(&track.name);
            view::fader(ui, project, gain, label, tokens, asks);
        }
        if let Some(mute) = Param::of(project, Slot::MIXER, &format!("ch{}_mute", channel + 1)) {
            let mut muted = mute.value(project) >= 0.5;
            let r = ui
                .toggle_value(&mut muted, Text::Mute.name())
                .accessible_name(Text::MuteOf.with(&track.name));
            let r = tip(r, Text::Mute);
            if r.changed() {
                asks.actions
                    .push(Action::Edit(mute.set(if muted { 1.0 } else { 0.0 })));
            }
        }
    });
}
