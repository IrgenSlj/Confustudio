//! A group's strip, above its key: its name, its balance, mute and solo of
//! its tracks, and the fader they all follow. SHIFT turns it to its sends;
//! it has no tone of its own.

use confu_song::{BlockId, Chain, Track};
use confu_widgets::strings::Text;
use egui::{Id, Rect, Ui};

use super::draw::{self, Sheet, Under};
use super::meters::Source;
use super::pages::Page;
use super::{Desk, Key, Knob, Lane, NAME, PAN, Strip};
use crate::action::{Action, StripKey};
use crate::asks::Asks;
use crate::chains;
use crate::strip::places;

impl Desk<'_> {
    pub(super) fn group(
        &mut self,
        ui: &Ui,
        at: (&Strip<'_>, Rect),
        group: BlockId,
        asks: &mut Asks,
    ) {
        let (tokens, project) = (self.cx.tokens, self.cx.session.project());
        let Some(named) = project.topology().group(group) else {
            return;
        };
        let sheet = Sheet::of(at.1);
        let on = chains::current(self.cx.session) == Some(Chain::Group(group));
        let ring = on.then_some(tokens.colours.led);
        draw::dark(ui.painter(), at.1, ring, tokens);
        let words = (Text::GroupShort.name(), Under::Words(&named.name));
        draw::screen(ui.painter(), &sheet, words, tokens);
        let name = Text::GroupOf.with(&named.name);
        let key = Key {
            id: Id::unique(("mixer group", group)),
            name: Text::GroupStrip.with(&named.name),
            tip: Some(Text::GroupOf),
            on: Some(on),
        };
        let does = vec![Action::MixKey(StripKey::Group(group, 0))];
        let (_, focused) = self.key(ui, at, (0.0, NAME), key, does, asks);
        if focused {
            draw::ring(ui.painter(), sheet.screen(), draw::SCREEN, tokens);
        }
        let lane = Lane {
            block: group,
            prefix: String::new(),
            name: &name,
            key: group,
        };
        if let Some(param) = lane.param(project, "pan") {
            let pan = Knob {
                param,
                tip: Some(Text::Pan),
                name: &Text::PanOf.with(&name),
                caption: Text::Pan.name(),
                close: false,
            };
            self.knob(ui, at, (sheet.knob(false), (NAME, PAN)), pan, asks);
        }
        let tracks: Vec<&Track> = places::members(project, group).collect();
        self.silence(ui, at, (&lane, &tracks), asks);
        if self.page == Page::Sends {
            self.knobs(ui, at, &lane, asks);
        } else if let Some(gain) = lane.param(project, "gain") {
            let lights = (Source::Channel(group, 0), tokens.colours.led);
            self.fader(ui, at, (gain, &name), lights, asks);
        }
    }
}
