//! The row on the bench under the consoles, at its own size in window
//! pixels whatever the zoom: at the left a joystick that moves the view, at
//! the right the keys for the decks, the whole device and closer. Zoom in
//! is always the last, so it stays where it is as Fit comes and goes.

use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::Tokens;
use egui::epaint::{CornerRadius, RectShape};
use egui::{EventFilter, Key, Order, Rect, Role, Sense, Ui, Vec2, WidgetInfo, pos2, vec2};

use crate::action::Action;
use crate::app::glide;
use crate::asks::{Asks, pressed, tip};
use crate::product;
use crate::stage::{KEY, Shows, Stage, TAPE};
use crate::view::{Bench, ZOOM_IN};

/// Between two of them; on both sides of a word, as a part of the key's
/// height, and the least where there is no room for that. In pixels, as all
/// here.
const GAP: f32 = 8.0;
const SIDES: f32 = 1.1 * 0.8;
const LEAST: f32 = 7.0;
/// How much of a key's height over a tape's its word takes on, and the
/// smallest and the largest word.
const GROWS: f32 = 0.22;
const WORD: [f32; 2] = [9.0, 20.0];
/// The joystick's ball in its base, a key wide, and the lip on its lower
/// edge.
const BALL: f32 = 27.0;
const LIP: f32 = 2.0;
/// How far an arrow key moves the view.
const ARROW: f32 = 80.0;

pub(crate) fn show(ui: &Ui, tokens: &Tokens, bench: Bench, asks: &mut Asks) {
    asks.glide = None;
    if !bench.keys && bench.stick.is_none() {
        return;
    }
    let c = &tokens.colours;
    let point = 1.0 / bench.scale;
    let screen = ui.ctx().content_rect();
    let window = screen.size() * bench.scale;
    let (row, tape) = Stage::keys(window);
    // All as wide as the longest word any of them ever shows.
    let word = |text: Text, size: f32, ink| {
        let word = text.name().to_uppercase();
        let job = crate::side::name(word, size * point, colour(ink));
        ui.painter().layout_job(job)
    };
    let grown = 1.0 + GROWS * (row.height() / tape - 1.0);
    let size = (product::NAME / TAPE * tape * grown).clamp(WORD[0], WORD[1]);
    let longest = [Text::DecksView, Text::ConsoleView, Text::Fit, Text::ZoomIn]
        .map(|text| word(text, size, c.milk_50).size().x * bench.scale)
        .into_iter()
        .fold(0.0, f32::max);
    let most = (row.width() - KEY - GAP) / 3.0 - GAP;
    let wide = (longest + SIDES * row.height()).min(most);
    let size = size * ((wide - 2.0 * LEAST) / longest).min(1.0);

    // A finger takes each down to the window's edge and halfway to its
    // neighbours.
    let points = |r: Rect| {
        let at = |p: egui::Pos2| screen.min + p.to_vec2() * point;
        Rect::from_min_max(at(r.min), at(r.max))
    };
    let takes = |face: Rect| {
        let across = face.x_range().expand(GAP / 2.0);
        points(Rect::from_x_y_ranges(
            across,
            row.top() - GAP / 2.0..=window.y,
        ))
    };
    // It names where it goes.
    let whole = bench.setup.is_some_and(|s| !s.is_pair());
    let view = if whole {
        Text::ConsoleView
    } else {
        Text::DecksView
    };
    let decks = (view, Action::SwitchBench(Shows::All), true);
    let fit = bench.fit.then_some((Text::Fit, Action::Fit, true));
    let closer = (Text::ZoomIn, Action::Zoom(ZOOM_IN), bench.nears);
    let keys = [Some(decks), fit, Some(closer)].into_iter().flatten();
    let keys: Vec<_> = keys.filter(|_| bench.keys).collect();
    let face = |back: usize| {
        let right = row.right() - back as f32 * (wide + GAP);
        Rect::from_x_y_ranges(right - wide..=right, row.y_range())
    };
    let base = Rect::from_min_size(row.min, Vec2::splat(KEY));
    let mut taken = Rect::NOTHING;
    for back in 0..keys.len() {
        taken |= takes(face(back));
    }
    if bench.stick.is_some() {
        taken |= takes(base);
    }
    egui::Area::new(egui::Id::unique("bench keys"))
        .order(Order::Foreground)
        .fixed_pos(taken.min)
        .default_size(taken.size())
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.expand_to_include_rect(taken);
            if let Some(stick) = bench.stick {
                let rects = (points(base), takes(base));
                joystick(ui, rects, stick, (point, tokens), asks);
            }
            let last = keys.len();
            for (i, (text, action, on)) in keys.into_iter().enumerate() {
                let face = face(last - 1 - i);
                let sense = if on { Sense::click() } else { Sense::hover() };
                let id = egui::Id::unique(("bench key", text.name()));
                let r = ui.interact(takes(face), id, sense);
                r.widget_info(|| WidgetInfo::labeled(Role::Button, on, text.name()));
                let r = tip(r, text);
                let (face, corner) = (points(face), CornerRadius::same(round(1000.0)));
                let held = on && r.is_pointer_button_down_on();
                let fill = if held { c.ink_700 } else { c.ink_900 };
                // Not cut to whole pixels: as tall as it says to a hair.
                let shape = RectShape::filled(face, corner, colour(fill));
                ui.painter().add(shape.with_round_to_pixels(false));
                let ink = if on { c.milk_50 } else { c.grey_500 };
                let word = word(text, size, ink);
                let at = face.center() - word.size() / 2.0;
                ui.painter().galley(at, word, colour(ink));
                crate::side::ring(ui, &r, (face, corner), tokens);
                if on && pressed(ui, &r) {
                    asks.actions.push(action);
                }
            }
        });
}

/// The joystick on its `base`, leaning, which takes a finger in `takes`;
/// the arrow keys move the view while it has the focus.
fn joystick(
    ui: &Ui,
    (base, takes): (Rect, Rect),
    (lean, held): (Vec2, bool),
    (point, tokens): (f32, &Tokens),
    asks: &mut Asks,
) {
    let c = &tokens.colours;
    asks.glide = Some(takes);
    let r = ui.interact(takes, glide::id(), Sense::focusable_noninteractive());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, Text::MoveView.name()));
    let r = tip(r, Text::MoveView);
    if r.has_focus() {
        let filter = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        let by = ui.input(|i| {
            let n = |key| i.num_presses(key) as f32;
            vec2(
                n(Key::ArrowLeft) - n(Key::ArrowRight),
                n(Key::ArrowUp) - n(Key::ArrowDown),
            )
        });
        if by != Vec2::ZERO {
            asks.actions.push(Action::Pan(by * ARROW));
        }
    }
    let painter = ui.painter();
    let round_base = CornerRadius::same(round(1000.0));
    painter.circle_filled(base.center(), base.width() / 2.0, colour(c.ink_900));
    let (at, ball) = (base.center() + lean * point, BALL / 2.0 * point);
    let lip = LIP / 2.0 * point;
    let top = pos2(at.x, at.y - lip);
    painter.circle_filled(at, ball, colour(c.grey_200));
    let ink = if held { c.led } else { c.milk_50 };
    painter.circle_filled(top, ball - lip, colour(ink));
    crate::side::ring(ui, &r, (base, round_base), tokens);
}
