//! The strips that stay at the right: the returns, and the master with its
//! three keys. Delete takes away what is selected, or resets the mix while
//! that is the master, and asks first; + RTN opens a return; SHIFT turns
//! every channel's page.

use confu_song::Chain;
use confu_widgets::strings::Text;
use egui::{Id, Rect, Ui};

use super::draw::{self, Face, Sheet, Under};
use super::meters::Source;
use super::{Desk, Key, Knob, NAME, PAN, Page, SOLO, Strip, level_id, param};
use crate::action::Action;
use crate::action::{Delete, Target};
use crate::asks::Asks;
use crate::chains;
use crate::clear;

/// Where a finger takes the master's three keys, in points from the
/// strip's top.
const CLEAR: (f32, f32) = (NAME, 127.0);
const ADD: (f32, f32) = (127.0, 179.0);
const SHIFT: (f32, f32) = (179.0, 234.0);

impl Desk<'_> {
    /// A return's strip: its screen opens its pedal in the effects rack,
    /// the pedal's first two knobs stand under it, then its level.
    pub(super) fn back(&mut self, ui: &Ui, at: (&Strip<'_>, Rect), send: usize, asks: &mut Asks) {
        let (tokens, project) = (self.cx.tokens, self.cx.session.project());
        let sheet = Sheet::of(at.1);
        let letter = chains::letter(send);
        let on = chains::current(self.cx.session) == Some(Chain::Return(send));
        let ring = on.then_some(tokens.colours.led);
        draw::body(ui.painter(), at.1, ring, tokens);
        let short = Text::ReturnShort.with(letter);
        draw::screen(ui.painter(), &sheet, (&short, Under::Nothing), tokens);
        let key = Key {
            id: Id::unique(("mixer return", send)),
            name: Text::OpenReturn.with(letter),
            tip: None,
            on: Some(on),
        };
        let does = vec![Action::Return(send)];
        let (_, focused) = self.key(ui, at, (0.0, NAME), key, does, asks);
        if focused {
            draw::ring(ui.painter(), sheet.screen(), draw::SCREEN, tokens);
        }
        let pedal = (project.topology().return_on(send)).and_then(|r| r.effects.first());
        let name = chains::name(send, pedal);
        let knobs = pedal.map_or(Vec::new(), |pedal| chains::knobs(project, pedal));
        for (n, param) in knobs.into_iter().enumerate() {
            let caption = chains::caption(&param);
            let knob = Knob {
                param,
                tip: None,
                name: &format!("{name} {caption}"),
                caption: &caption,
                close: false,
            };
            let span = [(NAME, PAN), (PAN, SOLO)][n];
            self.knob(ui, at, (sheet.knob(n > 0), span), knob, asks);
        }
        let bus = project.topology().bus;
        if let Some(level) = param(project, bus, &level_id(send)) {
            let lights = (Source::Channel(bus, send as u8), tokens.colours.led);
            let name = match pedal {
                Some(_) => Text::ReturnOf.with(name),
                None => name,
            };
            self.fader(ui, at, (level, &name), lights, asks);
        }
    }

    /// The master's strip: its screen, its three keys and its level.
    pub(super) fn main(&mut self, ui: &Ui, at: (&Strip<'_>, Rect), asks: &mut Asks) {
        let (tokens, project) = (self.cx.tokens, self.cx.session.project());
        let sheet = Sheet::of(at.1);
        let on = chains::current(self.cx.session) == Some(Chain::Master);
        let ring = on.then_some(tokens.colours.led);
        draw::dark(ui.painter(), at.1, ring, tokens);
        let words = (Text::MasterShort.name(), Under::Nothing);
        draw::screen(ui.painter(), &sheet, words, tokens);
        self.screen(ui, at, asks);
        match self.asked {
            Some(target) => self.sure(ui, at, target, asks),
            None => self.keys(ui, at, asks),
        }
        if let Some(gain) = param(project, project.topology().bus, "gain") {
            let lights = (Source::Output, tokens.colours.led);
            self.fader(ui, at, (gain, Text::Master.name()), lights, asks);
        }
    }

    /// The master's screen: a tap puts the clip lights out and takes the
    /// master in hand.
    fn screen(&mut self, ui: &Ui, at: (&Strip<'_>, Rect), asks: &mut Asks) {
        let key = Key {
            id: Id::unique("mixer clips"),
            name: Text::ClearClips.name().to_owned(),
            tip: Some(Text::ClearClips),
            on: Some(self.meters.clipped()),
        };
        let does = vec![Action::ClearClips, Action::Master];
        let (_, focused) = self.key(ui, at, (0.0, NAME), key, does, asks);
        if focused {
            let screen = Sheet::of(at.1).screen();
            draw::ring(ui.painter(), screen, draw::SCREEN, self.cx.tokens);
        }
    }

    /// Delete or Reset, + RTN and SHIFT.
    fn keys(&mut self, ui: &Ui, at: (&Strip<'_>, Rect), asks: &mut Asks) {
        let c = &self.cx.tokens.colours;
        let project = self.cx.session.project();
        let red = (c.red, c.milk_50);
        let target = clear::target(self.cx.session);
        let (word, name, tip, look) = match target {
            Some(Target::Mix) => {
                let name = Text::ResetMix.name().to_owned();
                let yellow = (c.acid_yellow, c.ink_900);
                (Text::ResetKey, name, Text::ResetMix, yellow)
            }
            Some(target) => {
                let name = Text::DeleteNamed.with(target.name(project));
                (Text::DeleteKey, name, Text::DeleteNamed, red)
            }
            None => {
                let name = Text::LastTrack.name().to_owned();
                (Text::DeleteKey, name, Text::DeleteNamed, red)
            }
        };
        let key = Key {
            id: Id::unique("mixer clear"),
            name,
            tip: Some(tip),
            on: None,
        };
        let does = target.map(|_| Action::Delete(Delete::Ask));
        self.plain(ui, at, CLEAR, key, Face::new(0, word, look), does, asks);

        let free = chains::free(project);
        let key = Key {
            id: Id::unique("mixer add return"),
            name: match free {
                Some(send) => Text::AddReturnOn.with(chains::letter(send)),
                None => Text::ReturnsFull.name().to_owned(),
            },
            tip: Some(Text::AddReturnOn),
            on: None,
        };
        let face = Face::new(1, Text::AddReturn, (c.raised, c.ink));
        self.plain(ui, at, ADD, key, face, free.map(Action::Return), asks);

        let (word, name) = self.page.words();
        let on = self.page != Page::Fader;
        let key = Key {
            id: Id::unique("mixer shift"),
            name: name.name().to_owned(),
            tip: Some(Text::ShiftFaders),
            on: Some(on),
        };
        let look = (c.dark_key, if on { c.acid_yellow } else { c.dark_key_ink });
        let mut face = Face::new(2, word, look);
        face.lit = on;
        self.plain(ui, at, SHIFT, key, face, Some(Action::Shift), asks);
    }

    /// While Delete asks about `target`: Confirm over the upper two keys,
    /// where a second tap lands, and Cancel in SHIFT's place.
    fn sure(&mut self, ui: &Ui, at: (&Strip<'_>, Rect), target: Target, asks: &mut Asks) {
        let c = &self.cx.tokens.colours;
        let (word, name, look) = match target {
            Target::Mix => {
                let name = Text::ConfirmReset.name().to_owned();
                (Text::ResetKey, name, (c.acid_yellow, c.ink_900))
            }
            target => {
                let name = Text::ConfirmDeleting.with(target.name(self.cx.session.project()));
                (Text::DeleteKey, name, (c.red, c.milk_50))
            }
        };
        let key = Key {
            id: Id::unique("mixer clear"),
            name,
            tip: None,
            on: None,
        };
        let mut face = Face::new(0, word, look);
        face.under = Some(Text::ConfirmKey);
        let does = Some(Action::Delete(Delete::Confirm));
        self.plain(ui, at, (CLEAR.0, ADD.1), key, face, does, asks);
        let key = Key {
            id: Id::unique("mixer shift"),
            name: Text::Cancel.name().to_owned(),
            tip: None,
            on: None,
        };
        let face = Face::new(2, Text::Cancel, (c.raised, c.ink));
        let does = Some(Action::Delete(Delete::Cancel));
        self.plain(ui, at, SHIFT, key, face, does, asks);
    }

    /// A key of the master's, which is off while it has nothing to do.
    #[expect(clippy::too_many_arguments, reason = "one key, told whole")]
    fn plain(
        &mut self,
        ui: &Ui,
        at: (&Strip<'_>, Rect),
        span: (f32, f32),
        key: Key,
        face: Face,
        does: Option<Action>,
        asks: &mut Asks,
    ) {
        let enabled = does.is_some();
        let does = Vec::from_iter(does);
        let (held, focused) = self.key(ui, at, span, key, does, asks);
        let sheet = Sheet::of(at.1);
        let state = (enabled, held && enabled);
        let rect = draw::plain(ui.painter(), &sheet, &face, state, self.cx.tokens);
        if focused {
            draw::ring(ui.painter(), rect, draw::KEY, self.cx.tokens);
        }
    }
}
