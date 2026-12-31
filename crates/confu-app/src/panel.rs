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

use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{Rgba, Tokens};
use confu_widgets::vector::Icon;
use egui::epaint::{CornerRadius, StrokeKind};
use egui::text::LayoutJob;
use egui::{FontFamily, Id, Rect, Sense, Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2};

use crate::action::Action;
use crate::action::Area;
use crate::action::Panels;
use crate::asks::{Asks, tip};
use crate::bar::word;
use crate::chains;
use crate::control::Held;
use crate::mode::{Cx, Mode};
use crate::product::Product;
use crate::room::{INSET, WIDTH};
use crate::stage::OUTBOARD;
use crate::view::Bench;
use crate::views::Views;

/// The bench between a panel and the device, or the side keys.
const GAP: f32 = 60.0;
/// The least bench kept between a panel and the window's edge.
const MARGIN: f32 = 16.0;
/// The header's height.
const HEAD: f32 = 56.0;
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
