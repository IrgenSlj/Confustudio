//! A list that drops from a key: a tap or Enter chooses one of its rows and
//! shuts it; a tap elsewhere or Escape shuts it with no choice. A finger or
//! the wheel scrolls a list longer than its room. A row that is the player's
//! own ends with two keys: one renames it, one deletes it once it is sure.

use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::{HasPopup, Role};
use egui::{Align2, FontId, Id, Key, Order, Rect, Response, Sense, Shape, Stroke, Ui, WidgetInfo};
use egui::{pos2, vec2};

use crate::asks::Asks;
use crate::fittings::knob::ring;
use crate::room::Roll;

/// The window's gap from its key.
const GAP: f32 = 4.0;
/// The mark of the row that is on, and half as long as the signs on the keys
/// of a row, in row heights.
const MARK: f32 = 0.07;
const SIGN: f32 = 0.14;
/// The width of a sign's lines, in signs.
const LINE: f32 = 0.25;

/// A row of the list.
pub(crate) struct Row<'a> {
    pub words: &'a str,
    /// Whether it is what holds now.
    pub on: bool,
    /// Whether a line parts it from the row before.
    pub apart: bool,
    /// Whether it is the player's own, to rename and to delete.
    pub own: bool,
}

/// The list of one key, while it is open.
#[derive(Default)]
pub(crate) struct Menu {
    roll: Roll,
    /// Whether it has been drawn: its first frame gives a row the focus.
    drawn: bool,
    /// The row that asks whether to delete it.
    asks: Option<usize>,
}

/// What came of a frame of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Came {
    /// It stays open.
    Open,
    /// It shuts, with this row chosen or none.
    Shut(Option<usize>),
    /// This row is to have another name.
    Rename(usize),
    /// This row is to go; the list stays.
    Delete(usize),
}

/// Tells assistive tools that `key` drops a list, and whether it is `open`.
pub(crate) fn drops(ui: &Ui, key: &Response, open: bool) {
    ui.ctx().accesskit_node_builder(key.id, |node| {
        node.set_has_popup(HasPopup::Listbox);
        node.set_expanded(open);
    });
}

impl Menu {
    /// The list `name` of `rows` under `key`, or over it where there is more
    /// of `room`.
    pub(crate) fn show(
        &mut self,
        ui: &Ui,
        (key, room): (&Response, Rect),
        (name, rows): (Text, &[Row<'_>]),
        tokens: &Tokens,
        asks: &mut Asks,
    ) -> Came {
        let s = &tokens.sizes;
        let row = s.touch_min;
        let tall = rows.len() as f32 * row;
        let (under, over) = (
            room.bottom() - key.rect.bottom() - GAP,
            key.rect.top() - GAP - room.top(),
        );
        let below = tall <= under || under >= over;
        let high = tall.min(if below { under } else { over }).max(row);
        let top = match below {
            true => key.rect.bottom() + GAP,
            false => key.rect.top() - GAP - high,
        };
        // As wide as its key, or as its longest row in what room there is.
        let font = FontId::monospace(tokens.styles.ui_13.size);
        let words = |r: &Row<'_>| {
            let ink = colour(tokens.colours.screen_ink);
            let text = ui
                .painter()
                .layout_no_wrap(r.words.to_owned(), font.clone(), ink);
            text.size().x + if r.own { 2.0 * row } else { 0.0 }
        };
        let wide = rows.iter().map(words).fold(0.0, f32::max) + 2.0 * s.space_3;
        let wide = wide.max(key.rect.width()).min(room.width());
        let left = key.rect.left().min(room.right() - wide).max(room.left());
        let window = Rect::from_min_size(pos2(left, top), vec2(wide, high));
        let (left, outside) = ui.input(|i| {
            let at = i.pointer.interact_pos();
            let elsewhere = at.is_some_and(|p| !window.contains(p) && !key.rect.contains(p));
            (
                i.key_pressed(Key::Escape),
                i.pointer.any_pressed() && elsewhere,
            )
        });
        if left || outside {
            if left {
                ui.memory_mut(|m| m.request_focus(key.id));
            }
            return Came::Shut(None);
        }
        let came = egui::Area::new(key.id.with("list"))
            .order(Order::Foreground)
            .fixed_pos(window.min)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                asks.over.push((ui.layer_id(), window, None));
                let ui = &mut crate::node::node(ui, window, "list", (Role::ListBox, name.name()));
                self.rows(ui, window, (key.id, rows), tokens, asks)
            })
            .inner;
        self.drawn = true;
        match came {
            Came::Shut(_) => ui.memory_mut(|m| m.request_focus(key.id)),
            // The next row comes up to where this one was.
            Came::Delete(n) => ui.memory_mut(|m| m.request_focus(key.id.with(("row", n)))),
            Came::Open | Came::Rename(_) => {}
        }
        came
    }

    /// The rows through `window`, and what came of them.
    fn rows(
        &mut self,
        ui: &mut Ui,
        window: Rect,
        (id, rows): (Id, &[Row<'_>]),
        tokens: &Tokens,
        asks: &mut Asks,
    ) -> Came {
        let (c, s) = (&tokens.colours, &tokens.sizes);
        let row = s.touch_min;
        ui.painter()
            .rect_filled(window.expand(1.0), s.radius_sm, colour(c.shade));
        ui.painter()
            .rect_filled(window, s.radius_sm, colour(c.screen));
        ui.shrink_clip_rect(window);
        if !self.drawn {
            // The one that is on shows at once, with a row before it.
            let on = rows.iter().position(|r| r.on).unwrap_or(0);
            self.roll.to(on.saturating_sub(1) as f32 * row);
            ui.memory_mut(|m| m.request_focus(id.with(("row", on))));
        }
        let scrolled = (self.roll).roll(ui, window, (rows.len() as f32 * row, 1.0), asks);
        let font = FontId::monospace(tokens.styles.ui_13.size);
        let mut came = Came::Open;
        for (n, line) in rows.iter().enumerate() {
            let top = window.top() + n as f32 * row - scrolled;
            let rect = Rect::from_min_size(pos2(window.left(), top), vec2(window.width(), row));
            if self.asks == Some(n) {
                if let Some(sure) = question(ui, rect, (id, n, line.words), tokens) {
                    self.asks = None;
                    came = if sure { Came::Delete(n) } else { came };
                }
                continue;
            }
            // A row out of sight is still one the keyboard can reach.
            let r = ui.interact(rect, id.with(("row", n)), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::ListBoxOption, true, line.on, line.words));
            if r.clicked() {
                came = Came::Shut(Some(n));
            }
            let mut focused = r.gained_focus();
            let mut words = rect.shrink2(vec2(s.space_3, 0.0));
            let keys = line.own.then(|| {
                let (rename, delete) = own(ui, rect, (id, n, line.words));
                if rename.clicked() {
                    came = Came::Rename(n);
                } else if delete.clicked() {
                    self.asks = Some(n);
                }
                focused |= rename.gained_focus() || delete.gained_focus();
                words.max.x = rename.rect.left();
                (rename, delete)
            });
            if focused && !window.contains_rect(rect) {
                let last = (n + 1) as f32 * row - window.height();
                self.roll.to((n as f32 * row).min(scrolled.max(last)));
                ui.ctx().request_repaint();
            }
            if !window.intersects(rect) {
                continue;
            }
            let painter = ui.painter();
            if r.hovered() || r.has_focus() {
                painter.rect_filled(rect, 0.0, colour(c.screen_ink).gamma_multiply(0.12));
            }
            if line.apart {
                let edge = Stroke::new(1.0, colour(c.screen_ink).gamma_multiply(0.4));
                painter.hline(rect.x_range(), rect.top(), edge);
            }
            if line.on {
                let mark = rect.with_max_x(rect.left() + MARK * row);
                painter.rect_filled(mark, 0.0, colour(c.led));
            }
            let ink = colour(c.screen_ink);
            let seen = painter.with_clip_rect(words.intersect(ui.clip_rect()));
            let at = words.left_center();
            seen.text(at, Align2::LEFT_CENTER, line.words, font.clone(), ink);
            ring(ui, &r, tokens);
            if let Some((rename, delete)) = keys {
                pencil(ui, &rename, tokens);
                cross(ui, &delete, tokens);
            }
        }
        self.roll.settle(ui);
        came
    }
}

/// The keys at the end of the `n`th row, in `rect`, that rename and delete
/// what it `words`.
fn own(ui: &Ui, rect: Rect, (id, n, words): (Id, usize, &str)) -> (Response, Response) {
    let key = |back: f32, id: Id, text: Text| {
        let at = pos2(rect.right() - back * rect.height(), rect.top());
        let size = vec2(rect.height(), rect.height());
        let r = ui.interact(Rect::from_min_size(at, size), id, Sense::click());
        let label = text.with(words);
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        r
    };
    (
        key(2.0, id.with(("rename", n)), Text::RenameNamed),
        key(1.0, id.with(("delete", n)), Text::DeleteNamed),
    )
}

/// The `n`th row, in `rect`, while it asks whether to delete what it
/// `words`: Delete and Cancel, a half each. Whether it is sure, once it is
/// answered. The keyboard and the finger stand on the key that asked, and
/// Cancel takes its place.
fn question(
    ui: &Ui,
    rect: Rect,
    (of, n, words): (Id, usize, &str),
    tokens: &Tokens,
) -> Option<bool> {
    let c = &tokens.colours;
    let (left, right) = rect.split_left_right_at_fraction(0.5);
    let sure = Text::ConfirmDeleting.with(words);
    let mut answer = None;
    for (rect, id, (text, label), face, yes) in [
        (left, "sure", (Text::DeleteKey, &*sure), c.red, true),
        (
            right,
            "delete",
            (Text::Cancel, Text::Cancel.name()),
            c.screen,
            false,
        ),
    ] {
        let r = ui.interact(rect, of.with((id, n)), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        let font = FontId::monospace(tokens.styles.ui_13.size);
        let (painter, ink) = (ui.painter(), colour(c.screen_ink));
        painter.rect_filled(rect, 0.0, colour(face));
        painter.text(rect.center(), Align2::CENTER_CENTER, text.name(), font, ink);
        ring(ui, &r, tokens);
        if r.clicked() {
            answer = Some(yes);
        }
    }
    answer
}

/// A pencil on the key `r`.
fn pencil(ui: &Ui, r: &Response, tokens: &Tokens) {
    let sign = SIGN * r.rect.height();
    let line = Stroke::new(LINE * sign, colour(tokens.colours.screen_ink));
    let at = |along: f32, across: f32| {
        let (along, across) = (along * sign, across * sign);
        r.rect.center() + vec2(along + across, across - along)
    };
    let (top, foot) = (
        [at(0.9, -0.3), at(0.9, 0.3)],
        [at(-0.5, -0.3), at(-0.5, 0.3)],
    );
    let around = vec![at(-1.0, 0.0), foot[0], top[0], top[1], foot[1]];
    let painter = ui.painter();
    painter.add(Shape::closed_line(around, line));
    painter.line_segment(foot, line);
    ring(ui, r, tokens);
}

/// A cross on the key `r`.
fn cross(ui: &Ui, r: &Response, tokens: &Tokens) {
    let sign = SIGN * r.rect.height();
    let line = Stroke::new(LINE * sign, colour(tokens.colours.screen_ink));
    let at = r.rect.center();
    for arm in [vec2(1.0, 1.0), vec2(1.0, -1.0)].map(|arm| arm * 0.8 * sign) {
        ui.painter().line_segment([at - arm, at + arm], line);
    }
    ring(ui, r, tokens);
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_widgets::tokens::STUDIO;

    /// The window of a list with one row of `words`, under a key 40 wide at
    /// `left`, in a room 300 wide.
    fn window(words: &str, left: f32) -> Rect {
        let ctx = egui::Context::default();
        let tokens = Tokens::built_in(STUDIO).expect("the built-in tokens read");
        crate::fonts::dress(&ctx, &tokens, true);
        let mut asks = Asks::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let key = Rect::from_min_size(pos2(left, 10.0), vec2(40.0, 32.0));
            let key = ui.interact(key, Id::unique("key"), Sense::click());
            let room = Rect::from_min_size(egui::Pos2::ZERO, vec2(300.0, 400.0));
            let rows = [Row {
                words,
                on: false,
                apart: false,
                own: false,
            }];
            let list = (Text::PresetList, &rows[..]);
            Menu::default().show(ui, (&key, room), list, &tokens, &mut asks);
        });
        output.textures_delta.clear();
        asks.over.last().expect("a window over the device").1
    }

    /// A list is as wide as its key, wider for a longer row, and never out
    /// of its room.
    #[test]
    fn a_list_is_as_wide_as_its_longest_row() {
        assert_eq!(window("A", 10.0).width(), 40.0);
        let long = window("Save as preset…", 10.0);
        assert!(long.width() > 100.0 && long.left() == 10.0, "{long}");
        let beside = window("Save as preset…", 250.0);
        assert_eq!((beside.right(), beside.width()), (300.0, long.width()));
        let all = window(&"long ".repeat(30), 100.0);
        assert_eq!((all.left(), all.right()), (0.0, 300.0));
    }
}
