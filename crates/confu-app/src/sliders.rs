//! The screen's slider wheel, right of the display, as the first version
//! laid it: four sliders of the selected track's sound over a carousel of
//! their banks. A finger slides a slider up or down from where it stands,
//! never jumping to the touch; a sideways drag on one turns to the next
//! bank (left) or the one before (right) and leaves the sound alone. The
//! carousel shows three banks, the current one centred and lit, LED
//! arrows either side: a tap on a bank, an arrow or a sideways wheel
//! turns it. The wheel wraps.

use confu_session::Session;
use confu_song::BlockId;
use confu_surface::Policy;
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::{self, Role};
use egui::epaint::StrokeKind;
use egui::{
    Align2, Color32, FontFamily, FontId, Id, Rect, Response, Sense, Stroke, Ui, UiBuilder,
    WidgetInfo, pos2, vec2,
};

use crate::app::Action;
use crate::banks::{self, Bank, BankId};
use crate::control::{Control, Held, Param, Sideways, Target};
use crate::seq::light;
use crate::view::{Asks, pressed, steer};

/// The carousel's height, a finger's reach, and the gap above its line.
const WHEEL: f32 = 48.0;
const WHEEL_GAP: f32 = 4.0;
/// Of a bank's width, how far a drag along the rail goes to turn it.
const STRIDE: f32 = 0.65;
/// An LED arrow's reach across, and the gaps about the rail.
const ARROW: f32 = 48.0;
const GAP: f32 = 4.0;
/// A bank's tab: its height, its corners, its type, the current one's.
const TAB: f32 = 36.0;
const TAB_ROUND: f32 = 5.0;
const TAB_TYPE: f32 = 11.0;
const TAB_TYPE_ON: f32 = 12.0;
/// Between sliders, a surface's side margins, corners and least height.
const SLIDER_GAP: f32 = 5.0;
const MARGIN: f32 = 3.0;
const ROUND: f32 = 6.0;
const SURFACE: f32 = 44.0;
/// The label's and the value's type, and the gap to the surface.
const TYPE: f32 = 13.0;
const TYPE_GAP: f32 = 4.0;
/// The track's segments: lit, then dark, from the bottom; inset this far.
const LIT: f32 = 7.0;
const DARK: f32 = 3.0;
const INSET: f32 = 4.0;
/// The fill's strength, and the unlit segments'.
const FILL: f32 = 0.72;
const UNLIT: f32 = 0.106;
/// The surface's rim and the line over the carousel.
const RIM: f32 = 0.14;
const RULE: f32 = 0.11;
/// The sliders fade as a swipe carries them, to this at most.
const FADE_FLOOR: f32 = 0.35;
const FADE_OVER: f32 = 240.0;
/// An arrow held turns again after this long, then this often.
const REPEAT_FIRST_S: f64 = 0.42;
const REPEAT_S: f64 = 0.18;

/// The wheel's state: the bank showing, and how far a sideways drag
/// carries the sliders.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wheel {
    /// The bank showing.
    pub bank: BankId,
    /// How far a sideways drag on a slider carries them, in points.
    pub swipe: f32,
    /// The showing bank's tab takes the keyboard when the wheel next
    /// draws.
    pub focus: bool,
}

/// Draws the wheel over `rect` for the selected track; `mixer` while the
/// mixer shows. While a step is `held`, the instrument's sliders lock it.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    session: &Session,
    (wheel, mixer, held): (Wheel, bool, Option<usize>),
    tokens: &Tokens,
    asks: &mut Asks,
) {
    let project = session.project();
    let Some(track) = (session.selection().track()).and_then(|seq| banks::track(project, seq))
    else {
        return;
    };
    let held = held.and_then(|step| Held::of(session, step));
    let all = banks::of(project, track, mixer, held);
    let Some(bank) = all.get(banks::place(&all, wheel.bank)) else {
        return;
    };
    let led = colour(light(track, &tokens.colours)[1]);
    let c = &tokens.colours;
    ui.painter().vline(
        rect.left(),
        rect.y_range(),
        Stroke::new(1.0, colour(c.milk_100).gamma_multiply(RIM)),
    );
    let inner = rect.with_min_x(rect.left() + PAD);
    let carousel = Rect::from_min_max(pos2(inner.left(), inner.bottom() - WHEEL), inner.max);
    let label = Text::ScreenSliders.with(bank.name.name());
    let mut group = node(ui, inner, "screen sliders", (Role::Group, &label));
    // A sideways wheel anywhere here turns the bank; over the rail, any.
    let turned = crate::wheel::banks(&group, (group.scope_id(), inner), false);
    turn(&all, wheel.bank, turned, asks);
    let well = inner.with_max_y(carousel.top() - WHEEL_GAP);
    sliders(
        &mut group,
        well,
        (project, bank, wheel.swipe),
        held.map(|h| (h, track.target)),
        led,
        tokens,
        asks,
    );
    rail(&mut group, carousel, (&all, wheel), led, tokens, asks);
}

/// Between the display and the wheel.
const PAD: f32 = 12.0;

/// Asks for the bank `by` turns past `at`.
fn turn(all: &[Bank], at: BankId, by: i32, asks: &mut Asks) {
    if by != 0
        && let Some(to) = banks::turned(all, at, by)
    {
        asks.actions.push(Action::Bank(to));
    }
}

/// The bank's four sliders across `well`, carried `swipe` points by a
/// sideways drag; while a step is `held`, the instrument's lock it.
fn sliders(
    ui: &mut Ui,
    well: Rect,
    (project, bank, swipe): (&confu_song::Project, &Bank, f32),
    held: Option<(Held, BlockId)>,
    led: Color32,
    tokens: &Tokens,
    asks: &mut Asks,
) {
    let n = banks::SLIDERS as f32;
    let width = (well.width() - SLIDER_GAP * (n - 1.0)) / n;
    let fade = (1.0 - swipe.abs() / FADE_OVER).max(FADE_FLOOR);
    let ink = if swipe == 0.0 {
        led
    } else {
        led.gamma_multiply(fade)
    };
    let font = FontId::new(TYPE, FontFamily::Monospace);
    for (i, slider) in bank.sliders.iter().enumerate() {
        let lock = held.filter(|&(_, instrument)| {
            (slider.target.param()).is_some_and(|p| p.block == instrument)
        });
        let param = match (slider.target, lock) {
            (Target::Param(p), Some((h, _))) => Target::Param(Param { lock: Some(h), ..p }),
            (target, _) => target,
        };
        let locked = param.locked(project).is_some();
        let mut label = slider.label.to_uppercase();
        if locked {
            label = Text::SlLocked.with(label);
        }
        let name = match lock {
            Some(_) => Text::StepLockOf.with(&slider.name),
            None => slider.name.clone(),
        };
        let x = well.left() + i as f32 * (width + SLIDER_GAP) + swipe;
        let column = Rect::from_min_size(pos2(x, well.top()), vec2(width, well.height()));
        let painter = ui.painter_at(well);
        painter.text(
            column.center_top(),
            Align2::CENTER_TOP,
            label,
            font.clone(),
            ink,
        );
        let value = param.value(project);
        painter.text(
            column.center_bottom(),
            Align2::CENTER_BOTTOM,
            param.reads(project, value),
            font.clone(),
            ink,
        );
        let line = TYPE * 1.2 + TYPE_GAP;
        let surface = Rect::from_min_max(
            pos2(column.left() + MARGIN, column.top() + line),
            pos2(
                column.right() - MARGIN,
                (column.bottom() - line).max(column.top() + line + SURFACE),
            ),
        );
        let id = Id::unique(("screen slider", i));
        let r = ui.interact(surface, id, Sense::focusable_noninteractive());
        let travel = param.travel(project);
        r.widget_info(|| WidgetInfo::slider(true, value, &name));
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_orientation(accesskit::Orientation::Vertical);
            node.set_value(param.reads(project, value));
            if locked {
                node.set_description(Text::StepLocked.name());
            }
        });
        steer(ui, &r, param, travel, Sideways::Banks, asks);
        paint(ui, (surface, &r), (travel, param.bipolar()), ink, tokens);
        let track = surface.shrink(INSET);
        asks.controls.push(Control {
            owner: r.id.value(),
            rect: surface,
            policy: Policy::Newest,
            per_point: [0.0, -1.0 / f64::from(track.height().max(1.0))],
            target: param,
            also: None,
            sideways: Sideways::Banks,
            layer: r.layer_id,
        });
    }
}

/// A slider's surface: a dark well, its track in segments from the
/// bottom, lit up to the value, or from the middle when it runs both ways.
fn paint(
    ui: &Ui,
    (surface, r): (Rect, &Response),
    (travel, bipolar): (f64, bool),
    ink: Color32,
    tokens: &Tokens,
) {
    if !ui.is_rect_visible(surface) {
        return;
    }
    let c = &tokens.colours;
    let painter = ui.painter();
    let rim = Stroke::new(1.0, colour(c.milk_100).gamma_multiply(RIM));
    painter.rect(surface, ROUND, colour(c.ink_950), rim, StrokeKind::Inside);
    let track = surface.shrink(INSET);
    let level = track.bottom() - travel as f32 * track.height();
    let from = if bipolar {
        track.center().y
    } else {
        track.bottom()
    };
    let (lit_top, lit_bottom) = (level.min(from), level.max(from));
    let unlit = colour(c.milk_100).gamma_multiply(UNLIT);
    let mut y = track.bottom();
    while y > track.top() {
        let segment = Rect::from_x_y_ranges(track.x_range(), (y - LIT).max(track.top())..=y);
        painter.rect_filled(segment, 0.0, unlit);
        let lit = segment.intersect(Rect::from_x_y_ranges(track.x_range(), lit_top..=lit_bottom));
        if lit.is_positive() {
            painter.rect_filled(lit, 0.0, ink.gamma_multiply(FILL));
        }
        y -= LIT + DARK;
    }
    if bipolar {
        let centre = Stroke::new(1.0, colour(c.milk_50).gamma_multiply(0.56));
        painter.hline(track.x_range(), track.center().y, centre);
    }
    if r.has_focus() {
        let ring = Stroke::new(2.0, ink);
        painter.rect_stroke(surface.expand(2.0), ROUND, ring, StrokeKind::Outside);
    }
}

/// The carousel: LED arrows either side of the banks, three showing, the
/// current one centred and lit.
fn rail(
    ui: &mut Ui,
    carousel: Rect,
    (all, wheel): (&[Bank], Wheel),
    led: Color32,
    tokens: &Tokens,
    asks: &mut Asks,
) {
    let (c, at) = (&tokens.colours, wheel.bank);
    let rule = Stroke::new(1.0, colour(c.milk_100).gamma_multiply(RULE));
    ui.painter().hline(carousel.x_range(), carousel.top(), rule);
    // Each key takes the carousel's whole height for a finger; its face
    // is smaller.
    let row = carousel;
    let left = Rect::from_min_size(row.min, vec2(ARROW, row.height()));
    let right = left.translate(vec2(row.width() - ARROW, 0.0));
    let strip = Rect::from_min_max(
        pos2(left.right() + GAP, row.top()),
        pos2(right.left() - GAP, row.bottom()),
    );
    for (rect, by, text) in [(left, -1, Text::PreviousBank), (right, 1, Text::NextBank)] {
        let turns = arrow(ui, rect, (by, text), led, all.len() > 1);
        turn(all, at, turns, asks);
    }
    let list = node(
        ui,
        strip,
        "slider banks",
        (Role::TabList, Text::SliderBanks.name()),
    );
    let turned = crate::wheel::banks(&list, (list.scope_id(), strip), true);
    turn(all, at, turned, asks);
    let width = strip.width() / 3.0;
    turn(all, at, rotate(&list, strip, width), asks);
    let current = banks::place(all, at);
    let painter = list.painter_at(strip);
    for (i, bank) in all.iter().enumerate() {
        let x = strip.center().x + (i as f32 - current as f32) * width;
        let tab = Rect::from_center_size(pos2(x, strip.center().y), vec2(width, strip.height()));
        // Three show: the current bank and one either side.
        if i.abs_diff(current) > 1 {
            continue;
        }
        let on = i == current;
        let name = Text::BankOf.with(bank.name.name());
        let r = list.interact(
            tab.intersect(strip),
            Id::unique(("bank tab", i)),
            Sense::click(),
        );
        r.widget_info(|| WidgetInfo::labeled(Role::Tab, true, &name));
        if on && wheel.focus {
            list.memory_mut(|m| m.request_focus(r.id));
        }
        list.ctx()
            .accesskit_node_builder(r.id, |node| node.set_selected(on));
        // On the release, as a tap: a drag turns the rail instead.
        if r.clicked() && !on {
            asks.actions.push(Action::Bank(bank.id));
        }
        let face = Rect::from_center_size(tab.center(), vec2(width, TAB)).shrink(2.0);
        let (fill, edge, ink, size) = if on {
            (led.gamma_multiply(0.16), led, led, TAB_TYPE_ON)
        } else {
            (
                Color32::TRANSPARENT,
                led.gamma_multiply(0.4),
                colour(c.milk_100).gamma_multiply(0.5),
                TAB_TYPE,
            )
        };
        painter.rect(
            face,
            TAB_ROUND,
            fill,
            Stroke::new(1.0, edge),
            StrokeKind::Inside,
        );
        let font = FontId::new(size, FontFamily::Monospace);
        let text = bank.name.name().to_uppercase();
        let text = paint::fitted(&painter, text, (font, ink), face.width() - 2.0 * MARGIN);
        painter.galley(face.center() - text.size() / 2.0, text, ink);
        if r.has_focus() {
            let ring = Stroke::new(2.0, colour(c.led));
            painter.rect_stroke(face, TAB_ROUND, ring, StrokeKind::Inside);
        }
    }
}

/// Banks a drag along the rail turns this frame: one each time the
/// finger goes most of a bank's width, on as it goes left, while it goes.
fn rotate(ui: &Ui, strip: Rect, width: f32) -> i32 {
    let r = ui.interact(strip, Id::unique("bank rail"), Sense::DRAG);
    let key = r.id.with("from");
    let Some(at) = r.interact_pointer_pos().filter(|_| r.dragged()) else {
        ui.data_mut(|d| d.remove::<f32>(key));
        return 0;
    };
    let from = ui.data(|d| d.get_temp::<f32>(key));
    let from = from.or_else(|| ui.input(|i| i.pointer.press_origin()).map(|p| p.x));
    let Some(from) = from else {
        return 0;
    };
    let stride = width * STRIDE;
    let steps = ((from - at.x) / stride).trunc();
    ui.data_mut(|d| d.insert_temp(key, from - steps * stride));
    steps as i32
}

/// An LED arrow: turns one bank on a press, and on while held. Returns
/// the banks it turns this frame.
fn arrow(ui: &Ui, rect: Rect, (by, text): (i32, Text), led: Color32, live: bool) -> i32 {
    let id = Id::unique(("bank arrow", by));
    let sense = if live { Sense::click() } else { Sense::hover() };
    let r = ui.interact(rect, id, sense);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, live, text.name()));
    let now = ui.input(|i| i.time);
    let key = id.with("repeat");
    let mut turns = 0;
    if live && pressed(ui, &r) {
        turns += 1;
        ui.data_mut(|d| d.insert_temp(key, now + REPEAT_FIRST_S));
    } else if live && r.is_pointer_button_down_on() {
        let next: Option<f64> = ui.data(|d| d.get_temp(key));
        if let Some(next) = next {
            if now >= next {
                turns += 1;
                ui.data_mut(|d| d.insert_temp(key, now + REPEAT_S));
            }
            ui.ctx()
                .request_repaint_after_secs((next - now).max(0.0) as f32);
        }
    }
    let ink = if !live {
        led.gamma_multiply(0.3)
    } else if r.is_pointer_button_down_on() {
        led
    } else {
        led.gamma_multiply(0.85)
    };
    // Two chevrons, dotted like LEDs, pointing the way it turns.
    let painter = ui.painter();
    let c = rect.center();
    let (w, h) = (6.0, 6.0);
    let dir = by as f32;
    for shift in [-3.0, 3.0] {
        let tip = pos2(c.x + dir * (shift + w / 2.0), c.y);
        let back = tip.x - dir * w;
        let points = [pos2(back, c.y - h), tip, pos2(back, c.y + h)];
        painter.line(points.to_vec(), Stroke::new(2.4, ink));
    }
    turns * by
}

/// A child of `ui` over `rect` that a screen reader reads as `role`.
pub(crate) fn node(ui: &mut Ui, rect: Rect, salt: &str, (role, label): (Role, &str)) -> Ui {
    let child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .id_salt(salt)
            .sense(Sense::hover())
            .accessibility_role(role)
            .accessibility_label(label),
    );
    child
        .ctx()
        .accesskit_node_builder(child.unique_id(), |node| {
            node.set_bounds(accesskit::Rect {
                x0: rect.min.x.into(),
                y0: rect.min.y.into(),
                x1: rect.max.x.into(),
                y1: rect.max.y.into(),
            });
        });
    child
}
