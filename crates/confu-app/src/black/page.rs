//! What the pages in the middle share of the black keys: the column beside
//! their pads, and on the ribbon over them the places, the small screen
//! with a name, a field to type one, and Undo and Redo.

use egui::accesskit::Role;
use egui::{Align2, FontId, Key as Press, TextEdit, pos2};

use super::*;
use crate::action::Action;
use crate::asks::{Asks, tip};
use crate::mode::Cx;
use crate::{black, dial, fonts};

/// A ribbon's width that its parts' places are measured on.
const WIDE: f32 = 916.1;
pub(crate) const ENDS: [(f32, f32); 2] = [(735.5, 90.3), (825.8, 90.3)];
/// The caption over a name, both from the left; and their sizes.
const IN: f32 = 10.0;
const CAPTION: (f32, f32) = (12.0, 10.0);
const VALUE: (f32, f32) = (34.0, 16.0);

/// One of them: its first half key of the eight and how many it takes, its
/// name for the keyboard, a screen reader and a tip, and what stands on it.
pub(crate) struct Key<'a> {
    pub at: (usize, usize),
    pub text: Text,
    pub label: String,
    pub words: (&'a str, Option<&'a str>),
    pub enabled: bool,
    /// Whether it is on, if it stays so.
    pub on: Option<bool>,
    /// It asks to be pressed again.
    pub asks: bool,
}

/// The column key `text`'s id.
fn id(text: Text) -> Id {
    Id::unique("page keys").with(text)
}

/// Draws `key` over `tray`: whether it was pressed.
pub(crate) fn key(ui: &Ui, tray: Rect, key: &Key<'_>, tokens: &Tokens) -> bool {
    press(ui, tray, key, tokens).clicked() && key.enabled
}

/// The same: its response, for what hangs on the key.
pub(crate) fn press(ui: &Ui, tray: Rect, key: &Key<'_>, tokens: &Tokens) -> Response {
    let rect = black::slot(tray, key.at.0, key.at.1);
    let id = id(key.text);
    let sense = if key.enabled {
        Sense::click()
    } else {
        Sense::CLICK
    };
    let r = tip(ui.interact(rect, id, sense), key.text);
    r.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Button, key.enabled, &key.label);
        info.selected = key.on;
        info
    });
    let pressed = key.enabled && r.clicked();
    // A key that stays neither on nor in question shows that it worked.
    if pressed && key.on.is_none() && !key.asks {
        black::does(ui, id);
    }
    let on = key.on == Some(true) || black::done(ui, id);
    let face = if key.asks {
        Face::Ask
    } else {
        Face::of(&r, key.enabled, on)
    };
    black::standing(ui.painter(), rect, key.words, (face, r.has_focus()), tokens);
    r
}

/// The half keys of `halves` over `tray` that carry nothing.
pub(crate) fn blank(ui: &Ui, tray: Rect, halves: &[usize], tokens: &Tokens) {
    for &half in halves {
        let (rect, look) = (black::slot(tray, half, 1), (Face::Off, false));
        black::standing(ui.painter(), rect, ("", None), look, tokens);
    }
}

/// Where the part from `left`, `wide`, lies on `ribbon`.
pub(crate) fn part(ribbon: Rect, (left, wide): (f32, f32)) -> Rect {
    let unit = ribbon.width() / WIDE;
    let left = ribbon.left() + left * unit;
    Rect::from_x_y_ranges(left..=left + wide * unit, ribbon.y_range())
}

/// The small screen that a part of the ribbon holds.
pub(crate) fn inlay(ribbon: Rect, at: (f32, f32)) -> Rect {
    part(ribbon, at).shrink2(vec2(0.0, 3.0))
}

/// Undo and Redo at `ends` of the ribbon, each while there is something for
/// it to do: the places of those on show.
pub(crate) fn history(
    cx: &Cx,
    ui: &Ui,
    ends: [(f32, f32); 2],
    look: &Look<'_>,
    asks: &mut Asks,
) -> Vec<Rect> {
    let history = cx.session.history();
    let mut shown = Vec::with_capacity(2);
    // The dot display has an Undo and a Redo of its own for assistive
    // tools, so these are named apart.
    for (end, (text, says, any, action)) in ends.into_iter().zip([
        (Text::UndoEdit, "UNDO", history.can_undo(), Action::Undo),
        (Text::RedoEdit, "REDO", history.can_redo(), Action::Redo),
    ]) {
        if !any {
            continue;
        }
        let rect = part(look.ribbon, end);
        let at = (rect, Id::unique("page").with(text));
        if black::key(ui, at, (text, says), true, look).clicked() {
            asks.actions.push(action);
        }
        shown.push(rect);
    }
    shown
}

/// The small screen with `name` under `caption`, `text` to a screen reader.
pub(crate) fn named(ui: &Ui, rect: Rect, (text, caption, name): (Text, &str, &str), look: &Look) {
    let tokens = look.tokens;
    let c = &tokens.colours;
    let shadow = &tokens.shadows.screen;
    paint::rounded_box(ui.painter(), rect, dial::corners(look), c.screen, shadow);
    crate::screen::label(ui, rect, text, name);
    let painter = ui.painter_at(rect.shrink2(vec2(IN, 0.0)));
    let tall = rect.height() / 50.0;
    let display = FontFamily::Name(fonts::DISPLAY.into());
    let caption = caption.to_uppercase();
    let ink = colour(c.screen_ink);
    let lines = [
        (caption.as_str(), display, CAPTION),
        (name, FontFamily::Monospace, VALUE),
    ];
    for (words, family, (middle, size)) in lines {
        let galley = painter.layout_job(word(words, family, size, 0.0, ink));
        let at = pos2(rect.left() + IN, rect.top() + middle * tall);
        painter.galley(at - vec2(0.0, galley.size().y / 2.0), galley, ink);
    }
}

/// Starts to type in the ribbon's field.
pub(crate) fn begin(ui: &Ui) {
    ui.memory_mut(|m| m.request_focus(Id::unique("page name")));
}

/// The whole ribbon as a field for the name `draft`, up to `limit` long,
/// `label` to a screen reader, with Save and Cancel. Enter or Save keeps
/// it, Escape, Cancel or nothing typed leaves the old: none until then,
/// then the name to keep, if one.
pub(crate) fn typed(
    ui: &mut Ui,
    draft: &mut String,
    (limit, label): (usize, String),
    look: &Look<'_>,
) -> Option<Option<String>> {
    let (ribbon, tokens) = (look.ribbon, look.tokens);
    let [save, cancel] = ENDS.map(|end| part(ribbon, end));
    let field = ribbon.with_max_x(save.left()).shrink2(vec2(8.0, 0.0));
    let edit = TextEdit::singleline(draft)
        .id(Id::unique("page name"))
        .char_limit(limit)
        .font(FontId::proportional(tokens.styles.ui_13.size))
        .text_color(colour(tokens.colours.ink))
        .align(Align2::LEFT_CENTER);
    let r = crate::actions::field(ui, field, edit, tokens);
    ui.ctx()
        .accesskit_node_builder(r.id, |node| node.set_label(label));
    let ended = |key| r.lost_focus() && ui.input(|i| i.key_pressed(key));
    let (entered, escaped) = (ended(Press::Enter), ended(Press::Escape));
    let keys = [(save, Text::KeepPreset), (cancel, Text::Cancel)];
    let [saved, cancelled] = keys.map(|(rect, text)| {
        let at = (rect, Id::unique("page name").with(text));
        black::key(ui, at, (text, &text.name().to_uppercase()), true, look).clicked()
    });
    black::parted(ui.painter(), &[cancel], tokens);
    let name = draft.trim().to_owned();
    let keeps = (entered || saved) && !name.is_empty();
    (saved || cancelled || entered || escaped).then(|| keeps.then_some(name))
}

/// How long a key that takes something away asks to be pressed again.
pub(crate) const ASKS_S: f64 = 2.6;

/// What a key asks to be pressed again for, and since when: the first
/// press asks, the second is sure, any other ends the question.
pub(crate) struct Sure<T> {
    asked: Option<(T, f64)>,
    /// Whether it began in this frame.
    fresh: bool,
}

impl<T> Default for Sure<T> {
    fn default() -> Self {
        Self {
            asked: None,
            fresh: false,
        }
    }
}

impl<T: Copy + PartialEq> Sure<T> {
    /// Whether it asks for `what`.
    pub fn asks(&self, what: T) -> bool {
        self.of() == Some(what)
    }

    /// What it asks for.
    pub fn of(&self) -> Option<T> {
        self.asked.map(|(asked, _)| asked)
    }

    /// A press for `what`: whether it is sure.
    pub fn press(&mut self, ui: &Ui, what: T) -> bool {
        let sure = self.asks(what);
        self.fresh = !sure;
        self.asked = (!sure).then(|| (what, ui.input(|i| i.time)));
        sure
    }

    /// Takes the question back.
    pub fn end(&mut self) {
        self.asked = None;
    }

    /// Once all is drawn: ends the question at any other press, and in time.
    pub fn settle(&mut self, ui: &Ui) {
        let fresh = core::mem::take(&mut self.fresh);
        let Some((_, since)) = self.asked else {
            return;
        };
        let left = since + ASKS_S - ui.input(|i| i.time);
        let pressed = ui.input(|i| {
            i.pointer.any_click() || i.key_pressed(Press::Enter) || i.key_pressed(Press::Space)
        });
        if left <= 0.0 || (pressed && !fresh) {
            self.asked = None;
            return;
        }
        (ui.ctx()).request_repaint_after(Duration::from_secs_f64(left));
    }
}
