//! The focused track's instrument: its page, its sounds on the ribbon, and
//! the keys that replace, tune, colour, name and delete it.

use super::*;
use crate::action::Target;
use crate::action::{Ask, Sheet};
use crate::control::{Locks, Param};
use crate::cuts::Cuts;
use crate::face::page;
use crate::picker::Offer;
use crate::presets::Sounds;
use crate::{plain, sound, tune};
use confu_session::Select;
use confu_song::{Block, Track};

/// The arrows beside the sound's name and the name, on the ribbon.
const BACK: (f32, f32) = (214.6, 39.3);
const NAME: (f32, f32) = (257.1, 163.6);
const NEXT: (f32, f32) = (424.0, 39.3);

impl State {
    pub(super) fn instrument(&mut self, cx: &Cx, ui: &mut Ui, grid: &Grid, asks: &mut Asks) {
        let project = cx.session.project();
        let voice = Focus::of(cx.session)
            .and_then(|focus| Some((focus.track, project.topology().voice(focus.track.target)?)));
        let Some((track, voice)) = voice else {
            self.machines(ui, grid, (project, None), cx.tokens, asks);
            return;
        };
        let block = &voice.instrument;
        if !self.named(cx, ui, grid.bar, asks) {
            self.sounds(cx, ui, grid.bar, (track, block), asks);
        }
        match (self.list, cx.held) {
            (Some(List::Tracks), _) => self.machines(ui, grid, (project, None), cx.tokens, asks),
            (Some(List::Machines), _) => {
                self.machines(ui, grid, (project, Some(track)), cx.tokens, asks);
            }
            (Some(List::Locks), Some(held)) => self.locks(cx, ui, grid, (block, held), asks),
            _ => {
                self.list = None;
                self.page(cx, ui, grid, (track, block), asks);
            }
        }
        self.track_keys(cx, ui, grid.tray, (track, block), asks);
    }

    /// The ribbon: the sound the instrument plays and the arrows to the one
    /// before and after; and while a step is held, its locks and Done.
    fn sounds(
        &mut self,
        cx: &Cx,
        ui: &Ui,
        ribbon: Rect,
        (track, block): (&Track, &Block),
        asks: &mut Asks,
    ) {
        let (project, tokens) = (cx.session.project(), cx.tokens);
        let look = Look {
            tokens,
            led: tokens.colours.led,
            ribbon,
        };
        let mut lined = vec![self.tabs(Shows::Instrument, ui, &look, asks)];
        lined.extend(column::history(cx, ui, column::ENDS, &look, asks));
        let sounds = Sounds::of(project, block, &cx.settings.presets);
        let any = sounds.any();
        for (at, text, says, by) in [
            (BACK, Text::PreviousPreset, "\u{2039}", -1),
            (NEXT, Text::NextPreset, "\u{203a}", 1),
        ] {
            let at = (column::part(ribbon, at), Id::unique("bay").with(text));
            let r = black::key(ui, at, (text, says), any, &look);
            let label = text.with(&track.name);
            r.widget_info(|| WidgetInfo::labeled(Role::Button, any, &label));
            if any && r.clicked() {
                let load = sounds
                    .round(by)
                    .and_then(|at| sounds.load(at, project, block));
                asks.actions.extend(load.map(Action::Load));
            }
        }
        lined.push(column::part(ribbon, BACK));
        let words = (Text::SoundPlayed, Text::SoundPlayed.name(), sounds.name());
        column::named(ui, column::inlay(ribbon, NAME), words, &look);
        if let Some(held) = cx.held {
            let (left, wide) = (ROOM.0, ROOM.1 / 2.0);
            let any = !steps_locks(project, held).is_empty();
            let locks = column::part(ribbon, (left, wide));
            let at = (locks, Id::unique("bay").with(Text::StepLocks));
            let on = self.list == Some(List::Locks);
            if self.switch(ui, at, (Text::StepLocks, "LOCKS"), (any, on), &look) {
                self.list = (!on).then_some(List::Locks);
            }
            let done = column::part(ribbon, (left + wide, wide));
            let at = (done, Id::unique("bay").with(Text::Done));
            if black::key(ui, at, (Text::Done, "DONE"), true, &look).clicked() {
                asks.actions.push(Action::Select(Select::Unpick));
            }
            lined.extend([locks, done]);
        }
        black::parted(ui.painter(), &lined, tokens);
    }

    /// The machines on the pads, in place of `track`'s or for a new track.
    fn machines(
        &mut self,
        ui: &mut Ui,
        grid: &Grid,
        (project, track): (&Project, Option<&Track>),
        tokens: &Tokens,
        asks: &mut Asks,
    ) {
        let offers: Vec<Offer> = (Offer::all())
            .filter(|offer| track.is_none() || offer.replaces())
            .collect();
        let tiles = (offers.iter()).map(|o| choice(o.name(), o.kind(), o.fits(project, track)));
        if let Some(at) = self.lay(ui, grid, Text::MachinePicker, tiles, tokens) {
            asks.actions.extend(offers[at].choose(project, track));
            self.list = None;
        }
    }

    /// The held step's locks on the pads: a tap takes one away.
    fn locks(
        &mut self,
        cx: &Cx,
        ui: &mut Ui,
        grid: &Grid,
        (block, held): (&Block, Held),
        asks: &mut Asks,
    ) {
        let project = cx.session.project();
        let params: Vec<Param> = (steps_locks(project, held).iter())
            .filter_map(|(id, _)| Param::of(project, block.id, id))
            .collect();
        let tiles = (params.iter()).map(|param| Tile {
            label: Text::RemoveStepLockOf.with(param.descriptor.name),
            ..choice(param.descriptor.name, "", true)
        });
        if let Some(at) = self.lay(ui, grid, Text::RemoveStepLock, tiles, cx.tokens) {
            let lock = Some(Locks::Step(held));
            let param = Param { lock, ..params[at] };
            asks.actions.push(Action::Edit(param.unset()));
            self.list = None;
        }
    }

    /// The instrument's page; a sampler's recording and a kit's on the
    /// plate beside its knobs, else a press there plays the track.
    fn page(
        &mut self,
        cx: &Cx,
        ui: &mut Ui,
        grid: &Grid,
        (track, block): (&Track, &Block),
        asks: &mut Asks,
    ) {
        let (project, tokens) = (cx.session.project(), cx.tokens);
        let mut sections = Vec::new();
        if crate::face::face(block.module).is_none() {
            sections = plain::sections(project, &cx.modes.sounding(track));
            for knob in sections.iter_mut().flat_map(|s| &mut s.knobs) {
                *knob = knob.within(cx.scene);
            }
        }
        let light = crate::seq::light(track, tokens)[1];
        let look = (cx.locks(), light, tokens);
        let of = (project, block, &sections[..]);
        let [plate, free] = page::show(ui, room(grid), of, look, asks);
        let tall = tokens.sizes.touch_min;
        let row = Rect::from_min_size(free.min, vec2(free.width(), tall));
        let under =
            |rows: f32| Rect::from_min_size(row.left_bottom(), row.size() * vec2(1.0, rows));
        if sound::plays(block.module) {
            sound::show(ui, row, (project, block.id, cx.mic), tokens, asks);
            if let Some(cuts) = Cuts::of(project, track, cx.modes) {
                sound::cuts(ui, under(sound::CUT_ROWS), &cuts, cx, asks);
            } else if project.sound_of(block.id).is_none() {
                sound::kits(ui, under(sound::kit_rows()), block.id, tokens, asks);
            }
            return;
        }
        if block.module == confu_modules::kit::DESCRIPTOR.id {
            sound::sample_kit(ui, row, track.seq, tokens, asks);
            return;
        }
        let r = ui.interact(plate, Id::unique("bay audition"), egui::Sense::click());
        let label = Text::AuditionTrack.with(&track.name);
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        if r.has_focus() {
            page::ring(ui.painter(), plate, tokens);
        }
        if r.clicked() {
            asks.actions.push(Action::Audition);
        }
    }

    /// The column beside it.
    fn track_keys(
        &mut self,
        cx: &Cx,
        ui: &Ui,
        tray: Rect,
        (track, block): (&Track, &Block),
        asks: &mut Asks,
    ) {
        let (project, tokens) = (cx.session.project(), cx.tokens);
        let pressed = (self.pressed.take())
            .filter(|&(seq, _)| seq == track.seq)
            .map(|(_, press)| press);
        let free = self.list.is_none();
        let machines = self.list == Some(List::Machines);
        let named = Named::Track(track.seq);
        let asked = self.asking.asks(named);
        let key = |at, text: Text, words| column::Key {
            at,
            text,
            label: text.name().to_owned(),
            words: (words, None),
            enabled: free,
            on: None,
            asks: false,
        };
        let replace = column::Key {
            enabled: free || machines,
            on: Some(machines),
            ..key((0, 1), Text::ReplaceInstrument, "REPLACE")
        };
        if column::key(ui, tray, &replace, tokens) {
            self.list = (!machines).then_some(List::Machines);
        }
        if column::key(ui, tray, &key((1, 1), Text::ExportTrack, "EXPORT"), tokens) {
            let ask = Ask::SaveSong(Some(track.seq));
            asks.actions.push(Action::Page(ask));
        }
        let paint = column::Key {
            label: Text::TrackColourOf.with(crate::colour::of(track, tokens)),
            on: Some(self.colour.is_open()),
            ..key((2, 1), Text::TrackColour, "COLOUR")
        };
        let r = column::press(ui, tray, &paint, tokens);
        if free {
            let window = ui.ctx().content_rect();
            let at = (&r, black::slot(tray, 2, 1), window);
            self.colour.under(ui, at, track, tokens, asks);
        }
        if free && track.tunes() {
            tune::fine_key(ui, black::slot(tray, 3, 1), track, tokens, asks);
        } else {
            let fine = column::Key {
                enabled: false,
                ..key((3, 1), Text::TrackFine, "FINE")
            };
            column::key(ui, tray, &fine, tokens);
        }
        let save = column::Key {
            label: Text::SavePreset.with(&track.name),
            ..key((4, 2), Text::SavePreset, "SAVE SOUND")
        };
        if column::key(ui, tray, &save, tokens) {
            self.rename(ui, Named::Sound(block.id), "");
        }
        let rename = column::key(ui, tray, &key((6, 1), Text::RenameTrack, "RENAME"), tokens);
        if rename || pressed == Some(action::Press::Rename) {
            self.rename(ui, named, &track.name);
        }
        // The last track stays.
        let last = project.tracks().len() == 1;
        let delete = column::Key {
            label: if asked {
                Text::ConfirmDelete.name().to_owned()
            } else {
                Text::DeleteTrack.name().to_owned()
            },
            enabled: free && !last,
            asks: asked,
            ..key(
                (7, 1),
                Text::DeleteTrack,
                if asked { "CONFIRM" } else { "DELETE" },
            )
        };
        let delete = column::key(ui, tray, &delete, tokens);
        if !last && (delete || pressed == Some(action::Press::Delete)) {
            let target = Target::Track(track.seq);
            if !target.recordings(project).is_empty() {
                asks.actions
                    .push(Action::Sheet(Some(Sheet::Delete(target))));
            } else if self.asking.press(ui, named) {
                asks.actions
                    .extend(target.command(project).map(Action::Edit));
            }
        }
    }
}

/// The locks of the step `held`.
fn steps_locks(project: &Project, held: Held) -> &[(String, f64)] {
    let step = (project.sequence(held.track, held.pattern))
        .and_then(|sequence| sequence.steps[held.step].as_ref());
    step.map_or(&[], |step| &step.locks)
}
