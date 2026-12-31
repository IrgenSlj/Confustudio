//! The side panels (D4): the instrument out on the bench at the device's
//! left, the effects rack at its right, past the side keys. They lie over
//! the device where the bench is too narrow, and the device never moves.
//! Open or shut is device state with no undo step; a panel owns the
//! fingers under it, and what it holds is a mode.
//!
//! On narrow windows and with a coarse primary pointer, a panel is a
//! drawer at the window's own size, full height from the window's left
//! or up to the side keys, one at a time. A veil over the rest holds the
//! device still until a tap on it or Escape shuts the drawer.

use confu_session::Select;
use confu_song::{Block, BlockId, descriptor};
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{Rgba, Tokens};
use confu_widgets::vector::Icon;
use egui::epaint::{CornerRadius, StrokeKind};
use egui::text::LayoutJob;
use egui::{
    FontFamily, Id, Rect, Response, Sense, Stroke, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};

use crate::action::Area;
use crate::action::Panels;
use crate::action::Press;
use crate::action::{Action, Ask};
use crate::actions::{self, Actions};
use crate::asks::{Asks, tip};
use crate::bar::word;
use crate::chains;
use crate::control::{Held, Locks, Param};
use crate::cuts::Cuts;
use crate::face;
use crate::mode::{Cx, Mode};
use crate::order;
use crate::picker::{self, Picker};
use crate::plain;
use crate::presets;
use crate::product::Product;
use crate::pull;
use crate::seq::Focus;
use crate::sound;
use crate::stage::OUTBOARD;
use crate::view::Bench;
use crate::views::Views;
use crate::wheel;

/// A panel's width, in device points.
const WIDTH: f32 = 360.0;
/// The bench between a panel and the device, or the side keys.
const GAP: f32 = 60.0;
/// The least bench kept between a panel and the window's edge.
const MARGIN: f32 = 16.0;
/// The header's height, and the inset of everything in the panel.
const HEAD: f32 = 56.0;
pub(crate) const INSET: f32 = 20.0;
/// The inside's width: what a panel's content is measured by.
pub(crate) const INSIDE: f32 = WIDTH - 2.0 * INSET;
/// The fine tuning's width in a row that wide, and Replace instrument's
/// beside it.
const FINE: f32 = 50.0;
const REPLACE: f32 = 152.0;
/// The board kept under a scrolled content's end.
const END: f32 = 16.0;
/// The close key's icon.
const CROSS: f32 = 16.0;
/// A drawer's width, in window pixels.
const DRAWER: f32 = 360.0;
/// The veil's black, out of 255.
const VEIL: u8 = 110;

/// A side, and what tells it apart.
#[derive(Clone, Copy)]
enum Side {
    Instrument,
    Effects,
    Pedals,
}

impl Side {
    /// Its drawer's name.
    fn drawer(self) -> Text {
        match self {
            Self::Instrument => Text::InstrumentDrawer,
            Self::Effects => Text::EffectsDrawer,
            Self::Pedals => Text::SendReturnPedals,
        }
    }

    /// Its region's name, the word in its head, and its close key's.
    fn words(self) -> [Text; 3] {
        match self {
            Self::Instrument => [
                Text::InstrumentPanel,
                Text::InstrumentPanel,
                Text::ClosePanel,
            ],
            Self::Effects => [Text::EffectsRack, Text::Effect, Text::CloseEffects],
            Self::Pedals => [Text::SendReturnPedals, Text::Effect, Text::CloseEffects],
        }
    }

    /// The panels with this one shut.
    fn shut(self, open: Panels) -> Panels {
        match self {
            Self::Instrument => Panels {
                instrument: false,
                ..open
            },
            Self::Effects => Panels {
                effects: false,
                ..open
            },
            Self::Pedals => Panels {
                pedals: false,
                ..open
            },
        }
    }
}

/// Where the panel on `side` stands beside `device`, within `screen`.
fn place(side: Side, device: Rect, screen: Rect) -> Rect {
    let x = match side {
        Side::Instrument => device.left() - GAP - WIDTH,
        Side::Effects | Side::Pedals => device.right() + OUTBOARD + GAP,
    };
    let x = x.clamp(
        screen.left() + MARGIN,
        (screen.right() - MARGIN - WIDTH).max(screen.left() + MARGIN),
    );
    let top = device.top().max(screen.top() + MARGIN);
    let bottom = device.bottom().min(screen.bottom() - MARGIN);
    Rect::from_min_max(pos2(x, top), pos2(x + WIDTH, bottom.max(top + HEAD)))
}

/// Where the drawer on `side` lies: full height, `k` points a pixel,
/// never past the side keys at the groovebox's right.
fn drawer(side: Side, device: Rect, screen: Rect, k: f32) -> Rect {
    let right = match side {
        Side::Pedals => screen.right(),
        _ => device.right().min(screen.right()),
    };
    let width = (DRAWER * k).min(right - screen.left()).max(HEAD * k);
    let x = match side {
        Side::Instrument => screen.left(),
        Side::Effects | Side::Pedals => right - width,
    };
    Rect::from_min_size(pos2(x, screen.top()), vec2(width, screen.height()))
}

/// A child of `ui` over `rect` that a screen reader reads as `role`.
fn node(ui: &mut Ui, rect: Rect, salt: Text, (role, label): (egui::accesskit::Role, Text)) -> Ui {
    let child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .id_salt((salt, label))
            .sense(Sense::click())
            .accessibility_role(role)
            .accessibility_label(label.name()),
    );
    // A region makes no response of its own: its bounds, for a screen
    // reader to place it, are set here.
    child
        .ctx()
        .accesskit_node_builder(child.unique_id(), |node| {
            node.set_bounds(egui::accesskit::Rect {
                x0: rect.min.x.into(),
                y0: rect.min.y.into(),
                x1: rect.max.x.into(),
                y1: rect.max.y.into(),
            });
        });
    child
}

/// The veil over the window under a drawer: it holds every finger and
/// key off the device, and a tap on it shuts the drawer.
fn veil(ui: &Ui, screen: Rect, (key, refocus): (Id, &mut Option<Id>), asks: &mut Asks) {
    egui::Area::new(Id::unique("drawer veil"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            let layer = ui.layer_id();
            ui.ctx().memory_mut(|m| m.set_modal_layer(layer));
            let r = ui.interact(screen, ui.make_persistent_id("veil"), Sense::click());
            let black = egui::Color32::from_black_alpha(VEIL);
            ui.painter().rect_filled(screen, 0.0, black);
            if r.clicked() {
                asks.actions.push(Action::Panels(Panels::default()));
                *refocus = Some(key);
            }
            asks.over.push((layer, screen, None));
        });
}

/// Draws panels on the bench or as a drawer sized in window pixels.
/// `keys` take the focus back when a panel shuts.
pub fn show(
    ui: &Ui,
    (views, cx): (&mut Views, &Cx<'_>),
    bench: Bench,
    (close, keys): (&Icon, [Id; 2]),
    asks: &mut Asks,
) {
    views.keys = Some(keys);
    let open = views.panels;
    if !open.any() {
        if let Some(key) = views.refocus.take() {
            ui.memory_mut(|m| m.request_focus(key));
        }
        return;
    }
    let screen = ui.ctx().content_rect();
    let k = if bench.drawer_layout {
        1.0 / bench.scale
    } else {
        1.0
    };
    let tokens = bench.drawer_layout.then(|| cx.tokens.scaled(k));
    let cx = &Cx {
        tokens: tokens.as_ref().unwrap_or(cx.tokens),
        held: views
            .seq
            .held
            .filter(|_| views.area == Area::Sequencer)
            .and_then(|step| Held::of(cx.session, step)),
        ..*cx
    };
    let mut refocus = None;
    // On the pads' place they are the middle's.
    let song = bench.product == Product::Gb1 && !cx.settings.on_pads;
    let mixer = matches!(bench.product, Product::Mx1(_));
    let sides = [
        (Side::Instrument, open.instrument && song, keys[0]),
        (Side::Effects, open.effects && song, keys[1]),
        (Side::Pedals, open.pedals && mixer, keys[1]),
    ];
    for (side, shown, key) in sides {
        if !shown {
            continue;
        }
        let (rect, order) = if bench.drawer_layout {
            veil(ui, screen, (key, &mut refocus), asks);
            (
                drawer(side, bench.device, screen, k),
                egui::Order::Foreground,
            )
        } else {
            (place(side, bench.device, screen), egui::Order::Middle)
        };
        let [region, kind, shut] = side.words();
        egui::Area::new(Id::unique(("side panel", region)))
            .order(order)
            .fixed_pos(rect.min)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                let role = egui::accesskit::Role::Region;
                let ui = &mut if bench.drawer_layout {
                    let dialog = (egui::accesskit::Role::Dialog, side.drawer());
                    node(
                        &mut node(ui, rect, region, dialog),
                        rect,
                        region,
                        (role, region),
                    )
                } else {
                    node(ui, rect, region, (role, region))
                };
                ui.set_min_size(rect.size());
                body(ui, rect, cx.tokens.colours.body, cx.tokens);
                let title = match side {
                    Side::Instrument => chains::track(cx.session),
                    Side::Effects => views.effects.title(cx.session),
                    Side::Pedals => views.pedals.title(cx.session),
                };
                let head = head(
                    ui,
                    (rect, k),
                    (side, title, kind, shut),
                    (close, cx.tokens),
                    asks,
                );
                if head {
                    asks.actions.push(Action::Panels(side.shut(open)));
                    refocus = Some(key);
                }
                let inside = rect.shrink2(vec2(INSET * k, 0.0));
                let top = rect.top() + HEAD * k;
                let inside = Rect::from_min_max(pos2(inside.left(), top), inside.max);
                let mode: &mut dyn Mode = match side {
                    Side::Instrument => &mut views.instrument,
                    Side::Effects => &mut views.effects,
                    Side::Pedals => &mut views.pedals,
                };
                ui.scope_builder(UiBuilder::new().max_rect(inside).id_salt(region), |ui| {
                    mode.show(cx, ui, inside, asks);
                });
                asks.over.push((ui.layer_id(), rect, None));
            });
    }
    views.refocus = refocus.or(views.refocus);
}

/// The enclosure: the body's face with its shadow and four screws.
fn body(ui: &Ui, rect: Rect, fill: Rgba, tokens: &Tokens) {
    let s = &tokens.sizes;
    let painter = ui.painter();
    let corners = CornerRadius::same(round(s.radius_edge));
    paint::rounded_box(painter, rect, corners, fill, &tokens.shadows.device);
    let inset = s.space_3;
    let corners = [
        rect.left_top() + vec2(inset, inset),
        rect.right_top() + vec2(-inset, inset),
        rect.left_bottom() + vec2(inset, -inset),
        rect.right_bottom() + vec2(-inset, -inset),
    ];
    for (n, at) in corners.into_iter().enumerate() {
        paint::screw(painter, at, n as f32 * 0.7, fill, tokens);
    }
}

/// The head: whose the panel is, what it holds, and the X.
/// Says whether the X was pressed.
fn head(
    ui: &mut Ui,
    (rect, k): (Rect, f32),
    (side, title, kind, shut): (Side, Option<String>, Text, Text),
    (close, tokens): (&Icon, &Tokens),
    asks: &mut Asks,
) -> bool {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD * k));
    let head = head.shrink2(vec2(INSET * k, 0.0));
    let key = Rect::from_center_size(
        pos2(
            head.right() - s.touch_min / 2.0 + s.space_2,
            head.center().y,
        ),
        vec2(s.touch_min, s.touch_min),
    );
    let painter = ui.painter().clone();
    let ink = colour(c.ink);
    if let Some(title) = title {
        let style = &tokens.styles.ui_16_bold;
        let mut job = LayoutJob::simple_singleline(
            title.clone(),
            egui::FontId::proportional(style.size),
            ink,
        );
        let width = (key.left() - head.left()) / 2.0;
        let left = if matches!(side, Side::Instrument) {
            let cap = Rect::from_min_size(
                pos2(head.left(), head.center().y - s.touch_min / 2.0),
                vec2(width, s.touch_min),
            );
            let r = ui.interact(cap, ui.make_persistent_id("audition track"), Sense::click());
            r.widget_info(|| {
                WidgetInfo::labeled(egui::Role::Button, true, Text::AuditionTrack.with(&title))
            });
            let face = cap.shrink2(vec2(0.0, s.space_2));
            let edge = if r.has_focus() {
                Stroke::new(s.stroke_bold, colour(c.focus_led))
            } else {
                Stroke::new(s.stroke, colour(c.edge))
            };
            painter.rect(
                face,
                s.radius_round,
                colour(c.raised),
                edge,
                StrokeKind::Inside,
            );
            if r.clicked() {
                asks.actions.push(Action::Audition);
            }
            cap.left() + s.space_2
        } else {
            let cap = head.with_max_x(head.left() + width);
            let r = ui.interact(cap, ui.make_persistent_id("title"), Sense::hover());
            r.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, &title));
            head.left()
        };
        job.wrap.max_width = head.left() + width - left - s.space_2;
        job.wrap.max_rows = 1;
        let galley = painter.layout_job(job);
        painter.galley(
            pos2(left, head.center().y - galley.size().y / 2.0),
            galley,
            ink,
        );
    }
    let label = &tokens.styles.label_11;
    let job = word(
        &kind.name().to_uppercase(),
        FontFamily::Proportional,
        label.size,
        label.tracking,
        colour(c.ink_muted),
    );
    let galley = painter.layout_job(job);
    let at = pos2(
        key.left() - s.space_2 - galley.size().x,
        head.center().y - galley.size().y / 2.0,
    );
    painter.galley(at, galley, colour(c.ink_muted));
    let r = ui.interact(key, ui.make_persistent_id(shut), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, shut.name()));
    let r = tip(r, shut);
    let size = vec2(1.0, close.view.height() / close.view.width()) * CROSS * k;
    close.paint(&painter, Rect::from_center_size(key.center(), size), ink);
    if r.has_focus() {
        let ring = Stroke::new(s.stroke_bold, colour(c.focus_led));
        let corners = CornerRadius::same(round(s.radius_round));
        painter.rect_stroke(key.shrink(4.0 * k), corners, ring, StrokeKind::Inside);
    }
    painter.hline(
        rect.x_range().shrink(INSET * k),
        rect.top() + HEAD * k - 0.5 * k,
        Stroke::new(k, colour(c.edge)),
    );
    // On the release, not the press: a press would shut the panel under
    // the finger, and its release, landing elsewhere, take the focus.
    r.clicked()
}

/// The focused track's instrument: Replace instrument, its actions, then
/// its face or plain sections, which the wheel or a finger scrolls.
#[derive(Default)]
pub struct Instrument {
    /// The track's name, colour and delete.
    actions: Actions,
    /// How far the face is scrolled.
    roll: Roll,
    /// The machine picker, while it shows in place of the rest.
    picker: Picker,
    /// The sound presets.
    presets: presets::Bar,
    /// The selected step whose removable locks are shown.
    remove_lock: Option<Held>,
}

impl Instrument {
    /// Whether Escape is the panel's own, not the key to shut it.
    pub fn hold_escape(&self) -> bool {
        self.actions.hold_escape() || self.picker.is_open() || self.presets.hold_escape()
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
        self.draw(cx, ui, rect, asks);
        self.roll.settle(ui);
    }
}

impl Instrument {
    fn draw(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        let project = cx.session.project();
        let focus = Focus::of(cx.session);
        let track = focus.as_ref().map(|f| f.track);
        if self.picker.is_open() {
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
            return;
        }
        let Some(focus) = focus else {
            return;
        };
        let topology = project.topology();
        let Some(voice) = topology.voice(focus.track.target) else {
            return;
        };
        let s = &cx.tokens.sizes;
        let top = Rect::from_min_size(
            pos2(rect.left(), rect.top() + s.space_3),
            vec2(rect.width(), s.touch_min),
        );
        let mut keys = top;
        let mut wide = (rect.width() - s.space_2) / 2.0;
        if focus.track.tunes() {
            let u = rect.width() / INSIDE;
            let fine = top.with_min_x(top.right() - FINE * u);
            let inside = fine.shrink2(vec2(0.0, s.space_1));
            crate::tune::fine(ui, inside, focus.track, cx.tokens, asks);
            keys.max.x = fine.left() - s.space_2;
            wide = REPLACE * u;
        }
        let replace = keys.with_max_x(keys.left() + wide);
        let export = keys.with_min_x(replace.right() + s.space_2);
        let words = ("export track", Text::ExportTrack.name());
        if actions::key(ui, export, words, (true, false), cx.tokens).clicked() {
            let ask = Ask::SaveSong(Some(focus.track.seq));
            asks.actions.push(Action::Page(ask));
        }
        let words = ("replace instrument", Text::ReplaceInstrument.name());
        if actions::key(ui, replace, words, (true, false), cx.tokens).clicked() {
            self.picker.replace();
            self.roll = Roll::default();
            return;
        }
        let row = Rect::from_min_size(
            pos2(rect.left(), replace.bottom()),
            vec2(rect.width(), s.touch_min),
        );
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && !self.presets.escape() {
            self.actions.escape();
        }
        let room = ui.ctx().content_rect();
        (self.actions).show(ui, (row, room), (project, focus.track), cx.tokens, asks);
        let block = &voice.instrument;
        let bar = row.translate(vec2(0.0, s.touch_min));
        let look = (project, block, focus.track.name.as_str());
        (self.presets).show(ui, bar, look, (cx.settings, cx.tokens), asks);
        let mut top = bar.bottom();
        if sound::plays(block.module) {
            let row = bar.translate(vec2(0.0, s.touch_min));
            sound::show(ui, row, (project, block.id, cx.mic), cx.tokens, asks);
            top = row.bottom();
            if let Some(cuts) = Cuts::of(project, focus.track, cx.modes) {
                let rows = row.size() * vec2(1.0, sound::CUT_ROWS);
                let rows = Rect::from_min_size(row.left_bottom(), rows);
                sound::cuts(ui, rows, &cuts, cx, asks);
                top = rows.bottom();
            } else if project.sound_of(block.id).is_none() {
                let rows = row.size() * vec2(1.0, sound::kit_rows());
                let rows = Rect::from_min_size(row.left_bottom(), rows);
                sound::kits(ui, rows, block.id, cx.tokens, asks);
                top = rows.bottom();
            }
        } else if block.module == confu_modules::kit::DESCRIPTOR.id {
            let row = bar.translate(vec2(0.0, s.touch_min));
            sound::sample_kit(ui, row, focus.track.seq, cx.tokens, asks);
            top = row.bottom();
        }
        let well = Rect::from_min_max(pos2(rect.left(), top + s.space_3), rect.max);
        let Some(face) = face::face(block.module) else {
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
            let tall = plain::height(&sections, inside.width());
            let scroll = self.roll.roll(ui, well, (tall + END, 1.0), asks);
            let at = pos2(inside.left(), inside.top() + s.space_3 - scroll);
            let draw = (at, inside.width(), well);
            let machine = descriptor(block.module).map_or(block.module, |d| d.name);
            let look = (project, machine, &sections[..]);
            if let Some(order) = plain::show(ui, draw, look, cx.tokens, asks) {
                let mut settings = cx.settings.clone();
                settings.orders.insert(block.module.to_owned(), order);
                asks.actions.push(Action::Settings(settings));
            }
            return;
        };
        self.remove_lock = self.remove_lock.filter(|&step| Some(step) == cx.held);
        let well = cx.held.map_or(well, |held| {
            step_controls(ui, well, (cx, block, held), &mut self.remove_lock, asks)
        });
        let u = well.width() / face::WIDTH;
        let scroll = self.roll.roll(ui, well, (face.height + END, u), asks);
        let at = pos2(well.left(), well.top() - scroll * u);
        let order = cx.settings.order(block.module);
        let light = crate::seq::light(focus.track, cx.tokens)[1];
        let look = (project, block, face);
        if let Some(order) = face::show(
            ui,
            (at, u, well),
            look,
            (order, cx.locks(), light),
            cx.tokens,
            asks,
        ) {
            let mut settings = cx.settings.clone();
            settings.orders.insert(block.module.to_owned(), order);
            asks.actions.push(Action::Settings(settings));
        }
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

/// How far a panel's content is scrolled, by the wheel or a finger on it.
#[derive(Default)]
pub(crate) struct Roll {
    /// How far it is scrolled, in its units.
    scroll: f32,
    /// Where it was scrolled when a finger took it: the finger moves it
    /// by how far it has gone since, not by where the pointer last was.
    held: f32,
    /// What it scrolls this frame, and how far that goes, in points and in
    /// its units, until the wheel is settled.
    over: Option<(Response, f32, f32)>,
}

impl Roll {
    /// Scrolls content `tall` units high, `u` points a unit, through
    /// `rect`; how far it is scrolled now.
    pub(crate) fn roll(
        &mut self,
        ui: &Ui,
        rect: Rect,
        (tall, u): (f32, f32),
        asks: &mut Asks,
    ) -> f32 {
        let along = |way: Vec2| way.y;
        self.along(ui, rect, (tall, u), along, asks)
    }

    /// The same for content `wide` units wide that scrolls sideways.
    pub(crate) fn sideways(
        &mut self,
        ui: &Ui,
        rect: Rect,
        (wide, u): (f32, f32),
        asks: &mut Asks,
    ) -> f32 {
        let along = |way: Vec2| way.x;
        self.along(ui, rect, (wide, u), along, asks)
    }

    fn along(
        &mut self,
        ui: &Ui,
        rect: Rect,
        (long, u): (f32, f32),
        along: impl Fn(Vec2) -> f32,
        asks: &mut Asks,
    ) -> f32 {
        let board = ui.interact(rect, ui.scope_id().with("roll"), Sense::DRAG);
        (asks.over).push((board.layer_id, board.interact_rect, Some(board.id)));
        let most = (long - along(rect.size()) / u).max(0.0);
        if let Some(pull) = pull::of(ui, &board) {
            if pull.began {
                self.held = self.scroll;
            }
            if pull.slides {
                self.scroll = self.held - along(pull.gone) / u;
            }
        }
        self.scroll = self.scroll.clamp(0.0, most);
        // A scroll under way goes on, whatever comes under the pointer.
        let under_way = wheel::holds(ui, &board);
        self.over = Some((board, most, u));
        if under_way {
            self.settle(ui);
        }
        self.scroll
    }

    /// How far it is scrolled.
    pub(crate) fn scrolled(&self) -> f32 {
        self.scroll
    }

    /// Scrolls to `scroll`, as far as that goes.
    pub(crate) fn to(&mut self, scroll: f32) {
        self.scroll = scroll;
    }

    /// Whether a finger is on it rather than on a control.
    pub(crate) fn held(&self, ui: &Ui) -> bool {
        (self.over.as_ref()).is_some_and(|(board, ..)| pull::of(ui, board).is_some())
    }

    /// Scrolls by the wheel that no control on it took, once they are
    /// drawn: it shows from the next frame.
    pub(crate) fn settle(&mut self, ui: &Ui) {
        if let Some((board, most, u)) = self.over.take() {
            let range = (self.scroll * u, most * u);
            let rolled = wheel::slide(ui, &board, range, ui.ctx().pixels_per_point(), true);
            if rolled != 0.0 {
                self.scroll = (self.scroll + rolled / u).clamp(0.0, most);
                ui.ctx().request_repaint();
            }
        }
    }
}
