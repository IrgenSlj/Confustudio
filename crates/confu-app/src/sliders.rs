//! The screen's slider wheel, right of the display: the selected track's
//! sound in three columns of sliders and digital knobs, over a carousel of
//! their banks. A finger slides a slider up or down from where it stands,
//! never jumping to the touch, and turns a knob the same way; a sideways
//! drag on one turns to the next bank (left) or the one before (right) and
//! leaves the sound alone, or brings the next send where a channel has
//! more than two. The carousel shows three banks, the current one centred
//! and solid, a chevron either side: a tap on a bank, a chevron or a
//! sideways wheel turns it. The wheel wraps.

use confu_session::Session;
use confu_song::BlockId;
use confu_surface::Policy;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Colours, Rgba, Tokens};
use egui::accesskit::{self, Role};
use egui::epaint::CornerRadius;
use egui::{
    Color32, FontFamily, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2, WidgetInfo,
    pos2, vec2,
};

use crate::action::Action;
use crate::asks::near;
use crate::asks::{Asks, pressed, steer};
use crate::banks::{self, Bank, BankId, Shape};
use crate::control::{Control, Held, Locks, Param, Sideways, Target};
use crate::play::Modes;
use crate::pull;
use crate::seq::light;

pub(crate) mod draw;

pub(crate) use draw::{reach, slider};

/// The columns: how wide each is and the gap between; the rule left of
/// them stands this far off.
const COLUMN: f32 = 74.0;
const COLUMN_GAP: f32 = 12.0;
const PAD: f32 = 7.5;
const RIM: f32 = 0.14;
/// Down a column, from the glass's top: the middle of a name, a well's
/// top, the foot of a tall slider's and of a short one's, and their
/// values' middles.
const NAME: f32 = 26.0;
const WELL: f32 = 42.0;
const TALL: f32 = 298.0;
const SHORT: f32 = 173.0;
const TALL_VALUE: f32 = 314.0;
const SHORT_VALUE: f32 = 189.0;
/// A knob's name over a slider's foot; from the knob's edge to its name
/// and to its value.
const FOOT: f32 = 218.0;
const TO_WORD: f32 = 11.0;
/// A knob is as wide as a slider's well. The EQ's three are larger: the
/// middle one's name, and how far it goes past its column.
const KNOB: f32 = COLUMN;
const LARGE: f32 = 92.0;
const MIDDLE: f32 = 113.0;
const PAST: f32 = 4.0;
/// Points of drag that turn a knob from end to end.
const TURN: f32 = 200.0;
/// The glass's height by design, which its foot is measured from.
const GLASS: f32 = 381.0;
/// The carousel's middle, a finger's reach round it, a tab's face and the
/// gap between two; the chevrons' middles, this far in from its ends.
const RAIL: f32 = 353.0;
const WHEEL: f32 = 48.0;
const TAB: [f32; 2] = [67.0, 28.0];
const TAB_GAP: f32 = 4.5;
const TAB_TYPE: f32 = 10.5;
const TAB_SIDE: f32 = 2.0;
const ARROW: f32 = 6.0;
/// How far past the rule the left one's reach goes.
const ARROW_OUT: f32 = 2.0;
/// Of a bank's width, how far a drag along the rail goes to turn it.
const STRIDE: f32 = 0.65;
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

/// How far the wheel reaches in from the glass's right edge.
pub const WIDE: f32 = 16.0 + 3.0 * COLUMN + 2.0 * COLUMN_GAP + PAD;

/// Draws the wheel over `rect` for the selected track; `mixer` while the
/// mixer shows. While a step is `held`, the instrument's sliders lock it,
/// and while a `scene` is, every one locks into that.
/// What a finger turns, `touched`, stands out.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    session: &Session,
    (wheel, modes, mixer, held, scene, touched): (
        Wheel,
        &Modes,
        bool,
        Option<usize>,
        Option<usize>,
        Option<&Control>,
    ),
    tokens: &Tokens,
    asks: &mut Asks,
) {
    let project = session.project();
    let Some(track) = (session.selection().track()).and_then(|seq| banks::track(project, seq))
    else {
        return;
    };
    let track = &*modes.sounding(track);
    let held = held.and_then(|step| Held::of(session, step));
    let all = banks::of(project, track, mixer, held);
    let Some(bank) = all.get(banks::place(&all, wheel.bank)) else {
        return;
    };
    let led = light(track, tokens)[1];
    let c = &tokens.colours;
    let edge = 12.0;
    ui.painter().vline(
        rect.left(),
        rect.top() + edge..=rect.bottom() - edge,
        Stroke::new(1.0, colour(c.milk_100).gamma_multiply(RIM)),
    );
    let inner = rect.with_min_x(rect.left() + PAD);
    let label = Text::ScreenSliders.with(bank.name.name());
    let mut group = node(ui, inner, "screen sliders", (Role::Group, &label));
    // A sideways wheel anywhere here turns the bank; over the rail, any.
    let turned = crate::wheel::banks(&group, (group.scope_id(), inner), false);
    if turned != 0 {
        let to = banks::pushed(&all, wheel.bank, turned);
        asks.actions.extend(to.map(Action::Bank));
    }
    let middle = rect.bottom() - (GLASS - RAIL);
    let carousel = Rect::from_x_y_ranges(
        inner.x_range(),
        middle - WHEEL / 2.0..=(middle + WHEEL / 2.0).min(rect.bottom()),
    );
    let well = inner.with_max_y(carousel.top());
    // The pan stays where it is while the sends beside it go by.
    let on = banks::pushed(&all, wheel.bank, if wheel.swipe < 0.0 { 1 } else { -1 });
    let on = on.map(|to| banks::place(&all, to));
    let rests = on.is_some_and(|to| {
        bank.name == Text::BankSends
            && to != banks::place(&all, wheel.bank)
            && all[to].name == bank.name
    });
    let on = Columns {
        project,
        bank,
        swipe: wheel.swipe,
        rests,
        held: held.map(|h| (h, track.target)),
        scene,
        touched,
    };
    sliders(&mut group, well, &on, led, tokens, asks);
    rail(&mut group, carousel, (&all, wheel), led, tokens, asks);
}

/// What the columns show.
struct Columns<'a> {
    project: &'a confu_song::Project,
    bank: &'a Bank,
    /// How far a sideways drag carries them, and whether the last rests.
    swipe: f32,
    rests: bool,
    /// The step held and the instrument whose params it locks.
    held: Option<(Held, BlockId)>,
    /// The scene held, which every setting locks into.
    scene: Option<usize>,
    /// What a finger turns.
    touched: Option<&'a Control>,
}

/// Asks for the bank `by` turns past `at`.
fn turn(all: &[Bank], at: BankId, by: i32, asks: &mut Asks) {
    if by != 0
        && let Some(to) = banks::turned(all, at, by)
    {
        asks.actions.push(Action::Bank(to));
    }
}

/// Where a setting's parts stand in its column: the middles of its name
/// and its value, and the well or knob between. On a taller screen the
/// sliders are longer, with more segments, and the knobs stand further
/// apart.
fn parts(column: Rect, shape: Shape) -> (Pos2, Rect, Pos2) {
    let more = column.height() - (RAIL - WHEEL / 2.0);
    let at = |y: f32| pos2(column.center().x, column.top() + y);
    let well =
        |to: f32| Rect::from_x_y_ranges(column.x_range(), column.top() + WELL..=column.top() + to);
    let knob = |name: f32, wide: f32, aside: f32| {
        let at = |y: f32| at(name + y) + vec2(aside, 0.0);
        let to = wide / 2.0 + TO_WORD;
        let round = Rect::from_center_size(at(to), Vec2::splat(wide));
        (at(0.0), round, at(2.0 * to))
    };
    let aside = (LARGE - COLUMN) / 2.0;
    let last = TALL_VALUE + more;
    match shape {
        Shape::Tall => (at(NAME), well(TALL + more), at(TALL_VALUE + more)),
        Shape::Short => (at(NAME), well(SHORT + more), at(SHORT_VALUE + more)),
        Shape::KnobFoot => knob(FOOT + more, KNOB, 0.0),
        Shape::High => knob(NAME, LARGE, aside),
        Shape::Mid => knob(MIDDLE + more / 2.0, LARGE, PAST - aside),
        Shape::Low => knob(last - LARGE - 2.0 * TO_WORD, LARGE, aside),
    }
}

/// The colour of `bank`'s `i`th setting: an EQ band's own, else `led`.
fn hue(bank: &Bank, i: usize, led: Rgba, c: &Colours) -> Rgba {
    match (bank.name, i) {
        (Text::BankEqGain, 0) => c.band_low,
        (Text::BankEqGain, 1) => c.band_mid,
        (Text::BankEqGain, 2) => c.band_high,
        _ => led,
    }
}

/// The bank's settings in their columns across `area`, carried by a
/// sideways drag; while a step is held, the instrument's lock it.
fn sliders(ui: &mut Ui, area: Rect, on: &Columns<'_>, led: Rgba, tokens: &Tokens, asks: &mut Asks) {
    let (project, bank) = (on.project, on.bank);
    let faded = (1.0 - on.swipe.abs() / FADE_OVER).max(FADE_FLOOR);
    for (i, slider) in bank.sliders.iter().enumerate() {
        let lock = on.held.filter(|&(_, instrument)| {
            (slider.target.param()).is_some_and(|p| p.block == instrument)
        });
        let param = match (slider.target, lock) {
            (Target::Param(p), Some((h, _))) => Target::Param(Param {
                lock: Some(Locks::Step(h)),
                ..p
            }),
            (target, _) => target,
        }
        .within(on.scene);
        let scene = param.param().is_some_and(|p| p.in_scene(project));
        let said = param.param().and_then(|p| p.lock_said(project));
        let mut label = slider.label.to_uppercase();
        if said.is_some() {
            label = Text::SlLocked.with(label);
        }
        let name = match lock {
            Some(_) if on.scene.is_none() => Text::StepLockOf.with(&slider.name),
            _ => slider.name.clone(),
        };
        let (column, shape) = bank.place(i);
        let stays = on.rests && i + 1 == bank.sliders.len();
        let (swipe, fade) = if stays { (0.0, 1.0) } else { (on.swipe, faded) };
        let x = area.left() + column as f32 * (COLUMN + COLUMN_GAP) + swipe;
        let column = Rect::from_min_size(pos2(x, area.top()), vec2(COLUMN, area.height()));
        let (name_at, body, value_at) = parts(column, shape);
        let value = param.value(project);
        let (reads, stands) = asks.curves.shown(&param, project);
        let hue = hue(bank, i, led, &tokens.colours);
        let ink = colour(hue).gamma_multiply(fade);
        let painter = ui.painter_at(area);
        let held = (on.touched).is_some_and(|t| t.moves(&param));
        let words = |at, words, solid| {
            let on = colour(tokens.colours.screen);
            draw::words(&painter, (at, COLUMN), words, (ink, on), solid);
        };
        words(name_at, label, held);
        words(value_at, param.reads(project, reads), scene);
        let id = Id::unique(("screen slider", i));
        // A large knob's corners keep out of its neighbour's.
        let round = (body.width() - COLUMN) / 4.0;
        let hit = body.expand2(vec2(COLUMN_GAP / 2.0 - 3.0 * round, -round));
        let r = ui.interact(hit, id, Sense::focusable_noninteractive());
        let travel = param.travel(project);
        r.widget_info(|| WidgetInfo::slider(true, value, &name));
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_orientation(accesskit::Orientation::Vertical);
            node.set_value(param.reads(project, value));
            if let Some(said) = said {
                node.set_description(said);
            }
        });
        steer(ui, &r, param, travel, Sideways::Banks, asks);
        let stands = (stands as f32, param.bipolar());
        let slides = matches!(shape, Shape::Tall | Shape::Short);
        let scale = [hue, tokens.colours.led];
        let reach = if slides {
            draw::slider(&painter, body, stands, (scale, fade), tokens);
            draw::reach(body)
        } else {
            draw::knob(&painter, body, stands, (scale, fade), tokens);
            TURN
        };
        asks.curves.mark(&painter, body, 1.0, ink, &param);
        if r.has_focus() {
            let round = if slides {
                4
            } else {
                (body.width() / 2.0) as u8
            };
            draw::focus(&painter, body, CornerRadius::same(round), ink);
        }
        asks.controls.push(Control {
            owner: r.id.value(),
            rect: hit,
            policy: Policy::Newest,
            per_point: [0.0, -1.0 / f64::from(reach.max(1.0))],
            target: param,
            also: None,
            sideways: Sideways::Banks,
            resets: true,
            layer: r.layer_id,
        });
    }
}

/// The carousel: a chevron either side of the banks, three showing, the
/// current one centred and solid.
fn rail(
    ui: &mut Ui,
    carousel: Rect,
    (all, wheel): (&[Bank], Wheel),
    led: Rgba,
    tokens: &Tokens,
    asks: &mut Asks,
) {
    let (c, at) = (&tokens.colours, wheel.bank);
    // Each key takes the carousel's whole height for a finger.
    let width = TAB[0] + TAB_GAP;
    let columns = Rect::from_min_size(
        carousel.min,
        vec2(3.0 * COLUMN + 2.0 * COLUMN_GAP, carousel.height()),
    );
    let strip = Rect::from_center_size(columns.center(), vec2(3.0 * width, columns.height()));
    // The chevrons' reach takes the outer tabs' far ends, which turn the
    // same way.
    let from = carousel.left() - PAD - ARROW_OUT;
    let ends = [
        Rect::from_x_y_ranges(from..=from + WHEEL, carousel.y_range()),
        carousel.with_min_x(carousel.right() - WHEEL),
    ];
    let led = colour(led);
    let list = node(
        ui,
        strip,
        "slider banks",
        (Role::TabList, Text::SliderBanks.name()),
    );
    let turned = crate::wheel::banks(&list, (list.scope_id(), strip), true);
    turn(all, at, turned, asks);
    turn(all, at, rotate(&list, strip, width), asks);
    let current = banks::tab(all, banks::place(all, at));
    let tabs: Vec<usize> = (0..all.len()).filter(|&i| !all[i].slid).collect();
    let shown = tabs.iter().position(|&i| i == current).unwrap_or(0);
    // One either side, round the wheel, where there are enough.
    for by in [-1i32, 0, 1] {
        let n = tabs.len() as i32;
        let to = shown as i32 + by;
        if n < 3 && !(0..n).contains(&to) {
            continue;
        }
        let i = tabs[to.rem_euclid(n) as usize];
        let (bank, on) = (&all[i], by == 0);
        let x = strip.center().x + by as f32 * width;
        let tab = Rect::from_center_size(pos2(x, strip.center().y), vec2(width, strip.height()));
        let name = Text::BankOf.with(bank.name.name());
        let hit = tab.with_min_x(tab.left().max(ends[0].right()));
        let hit = hit.with_max_x(tab.right().min(ends[1].left()));
        let r = list.interact(hit, Id::unique(("bank tab", i)), Sense::click());
        near(&list, &r);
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
        let face = Rect::from_center_size(tab.center(), vec2(TAB[0], TAB[1]));
        let (fill, ink) = if on {
            (led, colour(c.screen))
        } else {
            (colour(c.screen_tile_shade), led)
        };
        let painter = list.painter();
        painter.rect_filled(face, draw::PILL, fill);
        let font = FontId::new(TAB_TYPE, FontFamily::Proportional);
        let text = bank.name.name().to_uppercase();
        let text = draw::spaced(painter, text, (font, ink), face.width() - 2.0 * TAB_SIDE);
        painter.galley(face.center() - text.size() / 2.0, text, ink);
        if r.has_focus() {
            draw::focus(painter, face, draw::PILL, colour(c.led));
        }
    }
    let [left, right] = ends;
    for (rect, by, text) in [(left, -1, Text::PreviousBank), (right, 1, Text::NextBank)] {
        let end = if by < 0 {
            columns.left() + ARROW
        } else {
            columns.right() - ARROW
        };
        let turns = arrow(ui, (rect, end), (by, text), led, all.len() > 1);
        turn(all, at, turns, asks);
    }
}

/// Banks a drag along the rail turns this frame: one each time the
/// finger goes most of a bank's width, on as it goes left, while it goes.
fn rotate(ui: &Ui, strip: Rect, width: f32) -> i32 {
    let r = ui.interact(strip, Id::unique("bank rail"), Sense::DRAG);
    let Some(pull) = pull::of(ui, &r) else {
        return 0;
    };
    let key = r.id.with("turned");
    let turned: Option<i32> = ui.data(|d| d.get_temp(key)).filter(|_| !pull.began);
    let to = (-pull.gone.x / (width * STRIDE)).trunc() as i32;
    ui.data_mut(|d| d.insert_temp(key, to));
    to - turned.unwrap_or(0)
}

/// The key of a chevron at `end`: turns one bank on a press, and on while
/// held. Returns the banks it turns this frame.
fn arrow(
    ui: &Ui,
    (rect, end): (Rect, f32),
    (by, text): (i32, Text),
    led: Color32,
    live: bool,
) -> i32 {
    let id = Id::unique(("bank arrow", by));
    let sense = if live { Sense::click() } else { Sense::hover() };
    let r = ui.interact(rect, id, sense);
    near(ui, &r);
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
    draw::chevron(ui.painter(), pos2(end, rect.center().y), by as f32, ink);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The EQ's three knobs are larger than a column and touch neither each
    /// other, nor a word, nor the slider beside them.
    #[test]
    fn the_eqs_knobs_are_large_and_touch_nothing() {
        for more in [0.0, 60.0] {
            let tall = RAIL - WHEEL / 2.0 + more;
            let column = |n: f32| {
                let x = n * (COLUMN + COLUMN_GAP);
                Rect::from_min_size(pos2(x, 0.0), vec2(COLUMN, tall))
            };
            let knobs = [(0.0, Shape::High), (1.0, Shape::Mid), (0.0, Shape::Low)]
                .map(|(n, shape)| parts(column(n), shape));
            for (i, (_, round, _)) in knobs.iter().enumerate() {
                assert!(round.width() >= 90.0, "{round:?}");
                assert!(round.left() >= 0.0 && round.right() <= column(2.0).left() - 6.0);
                for (j, (name, other, value)) in knobs.iter().enumerate() {
                    let apart = round.center().distance(other.center());
                    assert!(
                        i == j || apart > round.width() + 6.0,
                        "{i} and {j}: {apart}"
                    );
                    // The longest value, "-12.0 dB", and a name's height.
                    for word in [name, value] {
                        let word = Rect::from_center_size(*word, vec2(58.0, 12.0));
                        let off = word.distance_to_pos(round.center()) - round.width() / 2.0;
                        assert!(off > 3.0, "{i} and a word of {j}: {off}");
                    }
                }
            }
        }
    }
}
