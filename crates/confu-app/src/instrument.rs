//! The focused track's instrument in its side panel: its presets and what a
//! sampler or a kit loads, then its face or plain sections with the track's
//! actions under them, which the wheel or a finger scrolls. The actions
//! stand at the panel's foot while all of it fits.

use confu_session::Select;
use confu_song::{Block, BlockId, Command, Project, Track, Voice, descriptor};
use confu_widgets::strings::Text;
use egui::{Rect, Ui, WidgetInfo, pos2, vec2};

use crate::action::{Action, Press};
use crate::actions::{self, Actions, Came, Of};
use crate::asks::Asks;
use crate::chooser::{Chooser, Form};
use crate::control::{Held, Locks, Param};
use crate::cuts::Cuts;
use crate::face;
use crate::mode::{Cx, Mode};
use crate::order;
use crate::picker::{self, Picker};
use crate::plain;
use crate::room::Roll;
use crate::seq::Focus;
use crate::sound;

/// The board kept under a scrolled content's end.
const END: f32 = 16.0;

/// The panel of the track in focus.
#[derive(Default)]
pub struct Instrument {
    /// The track's actions.
    actions: Actions,
    /// How far the face and the actions are scrolled.
    roll: Roll,
    /// The machine picker, while it shows in place of the rest.
    picker: Picker,
    /// The sound presets.
    presets: Chooser,
    /// The selected step whose removable locks are shown.
    remove_lock: Option<Held>,
    /// Whether the actions come in sight with the next frame.
    reveal: bool,
}

impl Instrument {
    /// Whether Escape is the panel's own, not the key to shut it.
    pub fn hold_escape(&self) -> bool {
        self.actions.hold_escape() || self.picker.is_open() || self.presets.hold_escape()
    }

    /// The bar of the sound presets.
    #[cfg(test)]
    pub(crate) fn presets(&self) -> &Chooser {
        &self.presets
    }

    /// Shows the machine picker, scrolled to its top.
    pub fn pick(&mut self) {
        self.picker.open();
        self.roll = Roll::default();
    }

    /// Presses an action of `track` from the keyboard, as the panel next
    /// shows. A delete asked out of sight, with the panel not `shown` or
    /// the picker over it, asks again.
    pub fn press(&mut self, track: BlockId, press: Press, shown: bool) {
        let seen = shown && !self.picker.is_open();
        self.picker = Picker::default();
        self.actions.press(track, press, seen);
    }
}

impl Mode for Instrument {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        if self.picker.is_open() {
            self.pick_one(cx, ui, rect, asks);
        } else if let Some(focus) = Focus::of(cx.session) {
            let topology = cx.session.project().topology();
            if let Some(voice) = topology.voice(focus.track.target) {
                self.draw(ui, rect, (cx, &focus, voice), asks);
            }
        }
        self.roll.settle(ui);
    }
}

impl Instrument {
    /// The machine picker in place of the rest.
    fn pick_one(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        let project = cx.session.project();
        let track = Focus::of(cx.session).map(|f| f.track);
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.picker.escape();
        }
        let well = rect.shrink2(vec2(0.0, cx.tokens.sizes.space_3));
        let u = well.width() / picker::WIDTH;
        let tall = self.picker.height(project, track);
        let scroll = self.roll.roll(ui, well, (tall + END, u), asks);
        let at = pos2(well.left(), well.top() - scroll * u);
        let look = (cx.tokens, cx.icons);
        self.picker
            .show(ui, (at, u, well), (project, track), look, asks);
        if !self.picker.is_open() {
            self.roll = Roll::default();
        }
    }

    fn draw(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        (cx, focus, voice): (&Cx, &Focus<'_>, &Voice),
        asks: &mut Asks,
    ) {
        let (project, block) = (cx.session.project(), &voice.instrument);
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && !self.presets.escape() {
            self.actions.escape();
        }
        let top = self.loads(ui, rect, (cx, focus, block), asks);
        let well = Rect::from_min_max(pos2(rect.left(), top + cx.tokens.sizes.space_3), rect.max);
        let (well, under, reset) = if let Some(face) = face::face(block.module) {
            self.remove_lock = self.remove_lock.filter(|&step| Some(step) == cx.held);
            let well = cx.held.map_or(well, |held| {
                step_controls(ui, well, (cx, block, held), &mut self.remove_lock, asks)
            });
            let u = well.width() / face::WIDTH;
            let (scrolled, under) = self.rolled(ui, well, (face.height, u), cx, asks);
            let at = pos2(well.left(), well.top() - scrolled);
            let light = crate::seq::light(focus.track, cx.tokens)[1];
            let look = (project, block, face);
            let how = (cx.settings.order(block.module), cx.locks(), light);
            let order = face::show(ui, (at, u, well), look, how, cx.tokens, asks);
            keep(cx, block, order, asks);
            (well, under, project.undress(block.id, |_| true))
        } else {
            let (under, reset) = self.plain(ui, well, (cx, focus, block), asks);
            (well, under, reset)
        };
        self.act(ui, (well, under), (project, focus.track, reset), cx, asks);
    }

    /// The rows that stay over the scrolled part: the presets, and what a
    /// sampler or a kit loads. Where they end.
    fn loads(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        (cx, focus, block): (&Cx, &Focus<'_>, &Block),
        asks: &mut Asks,
    ) -> f32 {
        let (project, s) = (cx.session.project(), &cx.tokens.sizes);
        let bar = Rect::from_min_size(
            pos2(rect.left(), rect.top() + s.space_3),
            vec2(rect.width(), s.touch_min),
        );
        let look = (project, block, focus.track.name.as_str());
        self.presets.only(&[block.id]);
        let place = (bar, ui.ctx().content_rect(), Form::Whole);
        (self.presets).show(ui, place, look, (cx.settings, cx.tokens), asks);
        let row = bar.translate(vec2(0.0, s.touch_min));
        let rows = |n: f32| Rect::from_min_size(row.left_bottom(), row.size() * vec2(1.0, n));
        if sound::plays(block.module) {
            sound::show(ui, row, (project, block.id, cx.mic), cx.tokens, asks);
            if let Some(cuts) = Cuts::of(project, focus.track, cx.modes) {
                let rows = rows(sound::CUT_ROWS);
                sound::cuts(ui, rows, &cuts, cx, asks);
                return rows.bottom();
            }
            if project.sound_of(block.id).is_none() {
                let rows = rows(sound::kit_rows());
                sound::kits(ui, rows, block.id, cx.tokens, asks);
                return rows.bottom();
            }
            return row.bottom();
        }
        if block.module == confu_modules::kit::DESCRIPTOR.id {
            sound::sample_kit(ui, row, focus.track.seq, cx.tokens, asks);
            return row.bottom();
        }
        bar.bottom()
    }

    /// The sections of an instrument without a face, scrolled through
    /// `well`: where the actions stand, and what takes the knobs on show
    /// back, which on a kit are one drum's.
    fn plain(
        &mut self,
        ui: &mut Ui,
        well: Rect,
        (cx, focus, block): (&Cx, &Focus<'_>, &Block),
        asks: &mut Asks,
    ) -> (Rect, Option<Command>) {
        let (project, s) = (cx.session.project(), &cx.tokens.sizes);
        let order = cx.settings.order(block.module);
        let mut sections = order::ordered(
            plain::sections(project, &cx.modes.sounding(focus.track)),
            |s| s.id,
            order,
        );
        for knob in sections.iter_mut().flat_map(|s| &mut s.knobs) {
            *knob = knob.within(cx.scene);
        }
        let inside = well.shrink2(vec2(s.space_3, 0.0));
        let tall = s.space_3 + plain::height(&sections, inside.width());
        let (scrolled, under) = self.rolled(ui, well, (tall, 1.0), cx, asks);
        let at = pos2(inside.left(), inside.top() + s.space_3 - scrolled);
        let draw = (at, inside.width(), well);
        let machine = descriptor(block.module).map_or(block.module, |d| d.name);
        let look = (project, machine, &sections[..]);
        let order = plain::show(ui, draw, look, cx.tokens, asks);
        keep(cx, block, order, asks);
        let shown = |id: &str| {
            let mut knobs = sections.iter().flat_map(|s| &s.knobs);
            knobs.any(|k| k.block == block.id && k.descriptor.id == id)
        };
        (under, project.undress(block.id, shown))
    }

    /// Scrolls what is `tall` units high, `u` points a unit, with the
    /// actions under it through `well`: how far, in points, and where the
    /// actions stand.
    fn rolled(
        &mut self,
        ui: &Ui,
        well: Rect,
        (tall, u): (f32, f32),
        cx: &Cx,
        asks: &mut Asks,
    ) -> (f32, Rect) {
        let block = Actions::tall(cx.tokens);
        let (end, foot) = (tall * u + END, well.height() - END - block);
        let whole = (end + block + END) / u;
        if core::mem::take(&mut self.reveal) || self.actions.waits() {
            self.roll.to(whole);
        }
        let scrolled = self.roll.roll(ui, well, (whole, u), asks) * u;
        let top = well.top() + end.max(foot) - scrolled;
        let under = Rect::from_min_size(pos2(well.left(), top), vec2(well.width(), block));
        (scrolled, under)
    }

    /// The track's actions in `under`, seen through `well`.
    fn act(
        &mut self,
        ui: &mut Ui,
        (well, under): (Rect, Rect),
        (project, track, reset): (&Project, &Track, Option<Command>),
        cx: &Cx,
        asks: &mut Asks,
    ) {
        let of = Of {
            project,
            track,
            reset,
            presets: !cx.settings.presets.is_empty(),
        };
        match self.actions.show(ui, (under, well), of, cx.tokens, asks) {
            Some(Came::Replace) => {
                self.picker.replace();
                self.roll = Roll::default();
            }
            // The keyboard walked to one out of sight.
            Some(Came::Unseen) => {
                self.reveal = true;
                ui.ctx().request_repaint();
            }
            None => {}
        }
    }
}

/// Keeps a new `order` of the sections of `block`'s module, if a drag made
/// one.
fn keep(cx: &Cx, block: &Block, order: Option<Vec<String>>, asks: &mut Asks) {
    if let Some(order) = order {
        let mut settings = cx.settings.clone();
        settings.orders.insert(block.module.to_owned(), order);
        asks.actions.push(Action::Settings(settings));
    }
}

/// Keeps the step-edit actions visible while its instrument face scrolls.
fn step_controls(
    ui: &mut Ui,
    well: Rect,
    (cx, block, held): (&Cx<'_>, &Block, Held),
    remove_lock: &mut Option<Held>,
    asks: &mut Asks,
) -> Rect {
    let tokens = cx.tokens;
    let s = &tokens.sizes;
    let project = cx.session.project();
    let done = Rect::from_min_size(
        pos2(well.right() - 2.0 * s.touch_min, well.top()),
        vec2(2.0 * s.touch_min, s.touch_min),
    );
    if crate::asks::pressed(
        ui,
        &actions::key(
            ui,
            done,
            ("step edit done", Text::Done.name()),
            (true, false),
            tokens,
        ),
    ) {
        asks.actions.push(Action::Select(Select::Unpick));
        *remove_lock = None;
    }
    let menu = Rect::from_min_max(well.min, pos2(done.left() - s.space_2, done.bottom()));
    let step = project
        .sequence(held.track, held.pattern)
        .and_then(|sequence| sequence.steps[held.step].as_ref());
    let enabled = step.is_some_and(|step| !step.locks.is_empty());
    let open = *remove_lock == Some(held);
    let key = actions::key(
        ui,
        menu,
        ("step locks", Text::RemoveStepLock.name()),
        (enabled, false),
        tokens,
    );
    if enabled && crate::asks::pressed(ui, &key) {
        *remove_lock = (!open).then_some(held);
    }
    let mut bottom = done.bottom();
    if *remove_lock == Some(held) {
        let width = (well.width() - s.space_2) / 2.0;
        let locked = step.into_iter().flat_map(|step| &step.locks);
        for (index, (id, _)) in locked.enumerate() {
            let Some(param) = Param::of(project, block.id, id) else {
                continue;
            };
            let x = well.left() + (index % 2) as f32 * (width + s.space_2);
            let y = done.bottom() + (index / 2) as f32 * s.touch_min;
            let choice = Rect::from_min_size(pos2(x, y), vec2(width, s.touch_min));
            bottom = choice.bottom();
            let name = param.descriptor.name;
            let key = actions::key(ui, choice, (id, name), (true, false), tokens);
            key.widget_info(|| {
                WidgetInfo::labeled(egui::Role::Button, true, Text::RemoveStepLockOf.with(name))
            });
            if crate::asks::pressed(ui, &key) {
                asks.actions.push(Action::Edit(
                    Param {
                        lock: Some(Locks::Step(held)),
                        ..param
                    }
                    .unset(),
                ));
                *remove_lock = None;
            }
        }
    }
    Rect::from_min_max(pos2(well.left(), bottom + s.space_3), well.max)
}
