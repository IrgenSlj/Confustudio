//! The settings' decks: the row of consoles in small, to put in order, add
//! to and take from.

use super::*;
use crate::action::Change;
use crate::product::{DECKS, Kind, Product, Set};
use egui::{Order, Pos2, Vec2};

/// The small consoles' greatest height and the gap between two, in pixels.
const TALL: f32 = 150.0;
const GAP: f32 = 8.0;
/// Under them, their names' room.
const NAME: f32 = 24.0;
/// A small console's corner, its margin and its screen's height, in shares
/// of its height.
const CORNER: f32 = 0.035;
const MARGIN: f32 = 0.06;
const SCREEN: f32 = 0.3;

/// How tall the decks' page is with row keys `row` tall and `gap` apart.
pub(super) fn tall((row, gap): (f32, f32), point: f32) -> f32 {
    (TALL + NAME) * point + 5.0 * gap + 4.0 * row
}

/// The page, from `at` down over `width`.
pub(super) fn decks(
    ui: &Ui,
    (at, width): (Pos2, f32),
    device: &Device<'_>,
    (keys, asks): (&Keys<'_>, bool),
    actions: &mut Vec<Action>,
) {
    let (set, point) = (device.set, keys.point);
    let s = &keys.tokens.sizes;
    let (row, gap) = (s.touch_min * point, s.space_3 * point);
    let picture = Rect::from_min_size(at, vec2(width, (TALL + NAME) * point));
    consoles(ui, picture, device, keys, actions);
    let line = |i: f32| {
        let top = picture.bottom() + gap + i * (row + gap);
        Rect::from_min_size(pos2(at.x, top), vec2(width, row))
    };
    let halves = |rect: Rect| {
        let half = (width - gap) / 2.0;
        [
            rect.with_max_x(rect.left() + half),
            rect.with_min_x(rect.right() - half),
        ]
    };
    keys.note(ui, line(0.0), Text::DecksHelp);
    let on = set.on();
    let order: Vec<u8> = set.row().collect();
    let place = order.iter().position(|&tab| tab == on).unwrap_or(0) as u8;
    let last = order.len() as u8 - 1;
    let [left, right] = halves(line(1.0));
    if keys.key(ui, left, Text::MoveLeft, None).clicked() && place > 0 {
        actions.push(Action::Set(Change::Move(on, place - 1)));
    }
    if keys.key(ui, right, Text::MoveRight, None).clicked() && place < last {
        actions.push(Action::Set(Change::Move(on, place + 1)));
    }
    if set.decks().len() < usize::from(DECKS) {
        for (rect, product) in halves(line(2.0))
            .into_iter()
            .zip([Product::Gb1, Product::Pl1])
        {
            let name = format!("+ {}", product.name());
            if keys.named(ui, rect, (&name, None), None).clicked() {
                actions.push(Action::Set(Change::Beside(product, on)));
            }
        }
    } else {
        keys.note(ui, line(2.0), Text::DecksFull);
    }
    let deck = usize::from(on) < set.decks().len();
    let name = set.name_at(on);
    let ask = |asks| Action::Sheet(Some(Sheet::Settings(Page::Decks { asks })));
    if !deck {
        keys.note(ui, line(3.0), Text::MixerStays);
    } else if set.decks().len() < 2 {
        keys.note(ui, line(3.0), Text::LastDeckStays);
    } else if asks {
        let [yes, no] = halves(line(3.0));
        let named = format!("{}: {name}", Text::ConfirmDelete.name());
        if keys.named(ui, yes, (&named, None), None).clicked() {
            actions.extend([Action::Set(Change::Remove(on)), ask(false)]);
        }
        if keys.key(ui, no, Text::Cancel, None).clicked() {
            actions.push(ask(false));
        }
    } else {
        let named = format!("{} {name}", Text::DeleteDeck.name());
        if keys.named(ui, line(3.0), (&named, None), None).clicked() {
            actions.push(ask(true));
        }
    }
}

/// The consoles in small, in their order: a tap takes one in hand, a drag
/// along the row moves it.
fn consoles(ui: &Ui, rect: Rect, device: &Device<'_>, keys: &Keys<'_>, actions: &mut Vec<Action>) {
    let set = device.set;
    let px = |v: f32| v * keys.point;
    let row: Vec<u8> = set.row().collect();
    let shape = |tab: u8| {
        let size = set.product_at(tab).size();
        size.x / size.y
    };
    let wide: f32 = row.iter().map(|&tab| shape(tab)).sum();
    let gaps = (row.len() as f32 - 1.0) * px(GAP);
    let tall = px(TALL).min((rect.width() - gaps) / wide);
    let mut x = rect.center().x - (wide * tall + gaps) / 2.0;
    let top = rect.top() + (px(TALL) - tall) / 2.0;
    let seats: Vec<(u8, Rect)> = (row.iter())
        .map(|&tab| {
            let seat = Rect::from_min_size(pos2(x, top), vec2(shape(tab) * tall, tall));
            x = seat.right() + px(GAP);
            (tab, seat)
        })
        .collect();
    for &(tab, seat) in &seats {
        let id = ui.make_persistent_id(("small console", set.id_at(tab)));
        let r = ui.interact(seat, id, Sense::click_and_drag());
        let (name, on) = (set.name_at(tab), set.on() == tab);
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, &name));
        // How far it has been drawn, kept for the frame that lets it go.
        let by = if let Some(by) = r.total_drag_delta() {
            ui.data_mut(|d| d.insert_temp(id, by.x));
            by.x
        } else if r.drag_stopped() {
            ui.data_mut(|d| d.remove_temp::<f32>(id)).unwrap_or(0.0)
        } else {
            0.0
        };
        let seat = seat.translate(vec2(by, 0.0));
        let layer = egui::LayerId::new(Order::Tooltip, id);
        let painter = if by == 0.0 {
            ui.painter().clone()
        } else {
            ui.painter().clone().with_layer_id(layer)
        };
        small(
            &painter,
            seat,
            (set, tab),
            &device.looks.of(set, tab).tokens,
        );
        let corners = CornerRadius::same(round(CORNER * tall));
        let ring = Stroke::new(px(ON_RING), colour(keys.tokens.colours.focus));
        if on || r.has_focus() {
            painter.rect_stroke(seat, corners, ring, StrokeKind::Outside);
        }
        // Its name, as large as its console lets it be.
        let label = px(keys.tokens.styles.label_11.size);
        let size = label.min(1.3 * seat.width() / name.len() as f32);
        painter.text(
            seat.center_bottom() + vec2(0.0, px(NAME) / 2.0),
            Align2::CENTER_CENTER,
            &name,
            FontId::new(size, FontFamily::Proportional),
            colour(keys.tokens.colours.ink),
        );
        if r.clicked() {
            actions.push(Action::Set(Change::Show(tab)));
        }
        if r.drag_stopped() {
            let others = seats.iter().filter(|(other, _)| *other != tab);
            let before = others.filter(|(_, o)| o.center().x < seat.center().x);
            actions.push(Action::Set(Change::Move(tab, before.count() as u8)));
        }
    }
}

/// The console in `tab` in small over `rect`: its body and what marks its
/// kind, the pads, the wheel or the faders.
fn small(painter: &egui::Painter, rect: Rect, (set, tab): (&Set, u8), tokens: &Tokens) {
    let c = &tokens.colours;
    let tall = rect.height();
    let u = tall * MARGIN;
    let corners = CornerRadius::same(round(tall * CORNER));
    let edge = Stroke::new(tall * 0.008, colour(c.ink).gamma_multiply(0.4));
    painter.rect_filled(rect, corners, colour(c.body));
    painter.rect_stroke(rect, corners, edge, StrokeKind::Inside);
    let inside = rect.shrink(u);
    let product = set.product_at(tab);
    let plain = CornerRadius::ZERO;
    let screen = inside.with_max_y(inside.top() + tall * SCREEN);
    let lower = inside.with_min_y(screen.bottom() + u);
    match Kind::of(product) {
        Kind::Groover => {
            painter.rect_filled(screen, plain, colour(c.screen));
            let gap = u / 3.0;
            let side = (lower.size() - Vec2::splat(3.0 * gap)) / 4.0;
            for i in 0..16 {
                let at = vec2((i % 4) as f32, (i / 4) as f32) * (side + Vec2::splat(gap));
                let lit = i % 4 == 0;
                let fill = if lit { c.track_drums } else { c.pad };
                painter.rect_filled(
                    Rect::from_min_size(lower.min + at, side),
                    plain,
                    colour(fill),
                );
            }
        }
        Kind::Player => {
            painter.rect_filled(screen, plain, colour(c.screen));
            let r = lower.width().min(lower.height()) / 2.0;
            painter.circle_filled(lower.center(), r, colour(c.ink_900));
            painter.circle_filled(lower.center(), r * 0.3, colour(c.pad));
        }
        Kind::Mixer => {
            let strips = set.decks().len() + 1;
            let step = inside.width() / strips as f32;
            for i in 0..strips {
                let x = inside.left() + (i as f32 + 0.5) * step;
                for knob in 0..4 {
                    let y = inside.top() + (0.5 + 1.6 * knob as f32) * u;
                    painter.circle_filled(pos2(x, y), u * 0.5, colour(c.ink_900));
                }
                let slot = Rect::from_x_y_ranges(
                    x - u * 0.12..=x + u * 0.12,
                    inside.top() + 0.55 * inside.height()..=inside.bottom(),
                );
                painter.rect_filled(slot, plain, colour(c.ink_900));
                let cap = Rect::from_center_size(
                    pos2(x, slot.top() + slot.height() * 0.3),
                    vec2(u * 1.2, u * 0.8),
                );
                painter.rect_filled(cap, plain, colour(c.pad));
            }
        }
    }
}
