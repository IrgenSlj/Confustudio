//! A dial: a value on a small screen under its caption, turned by a push
//! and a drag up or down, the wheel, the arrows and assistive tools.

use confu_song::Command;
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::accesskit::{self, ActionData};
use egui::{
    CornerRadius, EventFilter, FontFamily, Id, InputState, Key, Modifiers, Painter, Rect, Response,
    Sense, Ui, Vec2, WidgetInfo, vec2,
};
use std::ops::RangeInclusive;

use crate::action::Action;
use crate::asks;
use crate::asks::Asks;
use crate::bar::{self, Look};
use crate::fonts;
use crate::pull::{self, State};
use crate::{keys, locks, wheel};

/// The height of the caption, and its size.
const CAPTION: f32 = 13.0;
const CAPTION_SIZE: f32 = 10.0;
/// The caption under the top, the figures from the sides.
const INSIDE: Vec2 = vec2(5.0, 4.0);
/// The least space there is, where a point is a point.
const SPACE_1: f32 = 4.0;

/// How long a point is: more in a panel that draws at the window's own
/// size, by its tokens.
fn long(look: &Look<'_>) -> f32 {
    look.tokens.sizes.space_1 / SPACE_1
}

/// What a dial shows and how it turns.
pub(crate) struct Dial<'a> {
    /// Its name and the word over its figures.
    pub name: Text,
    pub caption: Text,
    /// Where it stands; none is faded and shows dashes.
    pub value: Option<i32>,
    pub range: RangeInclusive<i32>,
    /// Where two quick taps put it back to.
    pub rest: Option<i32>,
    /// Points of drag that turn it one, and how far Shift with an arrow
    /// does.
    pub unit: f32,
    pub stride: i32,
    /// A value as its screen shows it and as it is read out.
    pub shown: &'a dyn Fn(i32) -> (String, String),
    /// It is faint, and still turns.
    pub dim: bool,
}

/// Draws `dial` and asks for what `turn` makes of where it is turned: a
/// drag is one gesture, the rest an edit at a time.
pub(crate) fn show(
    ui: &Ui,
    at: (Rect, Id),
    dial: &Dial<'_>,
    to: &dyn Fn(i32) -> Option<Command>,
    look: &Look<'_>,
    asks: &mut Asks,
) {
    let r = turn(ui, at, dial, to, long(look), asks);
    let mut painter = ui.painter().clone();
    if dial.value.is_none() || dial.dim {
        painter.multiply_opacity(bar::IDLE);
    }
    let shown = dial.value.map(|v| (dial.shown)(v));
    let text = shown.map_or_else(|| "--".to_owned(), |(text, _)| text);
    face(&painter, at.0, (dial.caption, &text), look);
    bar::ring(ui, &r, corners(look), look);
}

/// [`show`] without its looks, a point `long`.
pub(crate) fn turn(
    ui: &Ui,
    (rect, id): (Rect, Id),
    dial: &Dial<'_>,
    turn: &dyn Fn(i32) -> Option<Command>,
    long: f32,
    asks: &mut Asks,
) -> Response {
    let sense = if dial.value.is_some() {
        Sense::drag()
    } else {
        Sense::hover()
    };
    let r = asks::tip(ui.interact(rect, id, sense), dial.name);
    let range = &dial.range;
    let within = |v: i32| v.clamp(*range.start(), *range.end());
    if let Some(value) = dial.value {
        asks.dials.push(r.id.value());
        let pull = pull::of(ui, &r);
        if let Some(pull) = pull {
            if pull.began {
                ui.data_mut(|d| d.insert_temp(id, value));
            }
            let from: i32 = ui.data(|d| d.get_temp(id)).unwrap_or(value);
            let by = locks::quickened(-pull.turned / long) / dial.unit;
            let key = r.id.value();
            let step = turn(within(from + by.round() as i32));
            asks.actions.extend(match pull.state {
                State::Cancelled => None,
                _ => step.map(|command| Action::Stroke { key, command }),
            });
            asks.actions.extend(match pull.state {
                State::Held => None,
                State::Dropped => Some(Action::StrokeEnd(key)),
                State::Cancelled => Some(Action::StrokeCancel(key)),
            });
            let back = dial.rest.filter(|&to| pull.twice && to != value);
            (asks.actions).extend(back.and_then(turn).map(Action::Edit));
        }
        let turned = wheel::steps(ui, &r);
        if turned != 0
            && pull.is_none()
            && let Some(command) = turn(within(value + turned))
        {
            asks.actions.push(Action::Turn {
                id: r.id.value(),
                command,
            });
        }
        let mut by = 0;
        if r.has_focus() {
            let filter = EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..EventFilter::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
            // Shift first: a plain key takes Shift with it.
            by += ui.input_mut(|i| {
                arrows(i, Modifiers::SHIFT) * dial.stride + arrows(i, Modifiers::NONE)
            });
        }
        let set = ui.input(|i| {
            let asked = |action| i.num_accesskit_action_requests(r.id, action);
            by += asks::count(
                asked(accesskit::Action::Increment),
                asked(accesskit::Action::Decrement),
            );
            (i.accesskit_action_requests(r.id, accesskit::Action::SetValue))
                .filter_map(|request| match request.data {
                    Some(ActionData::NumericValue(v)) => Some(v.round() as i32),
                    _ => None,
                })
                .last()
        });
        let to = set.or((by != 0).then_some(value + by)).map(within);
        if let Some(command) = to.and_then(turn) {
            asks.actions.push(Action::Edit(command));
        }
    }

    let shown = dial.value.map(|v| (dial.shown)(v));
    let info = f64::from(dial.value.unwrap_or(0));
    r.widget_info(|| WidgetInfo::slider(dial.value.is_some(), info, dial.name.name()));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_min_numeric_value(f64::from(*range.start()));
        node.set_max_numeric_value(f64::from(*range.end()));
        node.set_numeric_value_step(1.0);
        if let (Some(value), Some((_, spoken))) = (dial.value, &shown) {
            node.set_value(spoken.as_str());
            node.add_action(accesskit::Action::SetValue);
            if value < *range.end() {
                node.add_action(accesskit::Action::Increment);
            }
            if value > *range.start() {
                node.add_action(accesskit::Action::Decrement);
            }
        }
    });
    r
}

/// A screen's corners.
pub(crate) fn corners(look: &Look<'_>) -> CornerRadius {
    let s = &look.tokens.sizes;
    bar::screen_corners(s.radius_edge as u8, s.radius_step as u8)
}

/// A small screen: figures under their caption.
pub(crate) fn face(painter: &Painter, rect: Rect, (caption, text): (Text, &str), look: &Look<'_>) {
    let c = &look.tokens.colours;
    let shadow = &look.tokens.shadows.screen;
    paint::rounded_box(painter, rect, corners(look), c.screen, shadow);
    let family = FontFamily::Name(fonts::DISPLAY.into());
    let display = &look.tokens.styles.display_28;
    let ink = colour(c.screen_ink);
    let u = long(look);
    let top = rect.top() + INSIDE.y * u;
    let band = Rect::from_x_y_ranges(rect.x_range(), top..=top + CAPTION * u);
    let words = caption.name().to_uppercase();
    let job = bar::word(&words, family, CAPTION_SIZE * u, display.tracking, ink);
    bar::centred(painter, band, job, ink);
    let figure = Rect::from_x_y_ranges(rect.x_range(), band.bottom()..=rect.bottom());
    let figure = figure.shrink2(vec2(INSIDE.x * u, 0.0));
    bar::figures(painter, figure, text, look);
}

/// Units the arrows with `modifiers` turn a focused slider: up and right
/// one more, down and left one less.
pub(crate) fn arrows(i: &mut InputState, modifiers: Modifiers) -> i32 {
    let mut n = |key| i32::try_from(keys::take(i, modifiers, key)).unwrap_or(0);
    let up = n(Key::ArrowUp) + n(Key::ArrowRight);
    let down = n(Key::ArrowDown) + n(Key::ArrowLeft);
    up - down
}
