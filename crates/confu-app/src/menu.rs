//! A list that drops from a key: a tap or Enter chooses one of its rows and
//! shuts it; a tap elsewhere or Escape shuts it with no choice. A finger or
//! the wheel scrolls a list longer than its room.

use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::{HasPopup, Role};
use egui::{Align2, FontId, Id, Key, Order, Rect, Response, Sense, Stroke, Ui, WidgetInfo};
use egui::{pos2, vec2};

use crate::asks::Asks;
use crate::fittings::knob::ring;
use crate::room::Roll;

/// The window's gap from its key.
const GAP: f32 = 4.0;
/// The mark of the row that is on.
const MARK: f32 = 3.0;

/// A row of the list.
pub(crate) struct Row<'a> {
    pub words: &'a str,
    /// Whether it is what holds now.
    pub on: bool,
    /// Whether a line parts it from the row before.
    pub apart: bool,
}

/// The list of one key, while it is open.
#[derive(Default)]
pub(crate) struct Menu {
    roll: Roll,
    /// Whether it has been drawn: its first frame gives a row the focus.
    drawn: bool,
}

/// What came of a frame of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Came {
    /// It stays open.
    Open,
    /// It shuts, with this row chosen or none.
    Shut(Option<usize>),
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
            text.size().x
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
        let chosen = egui::Area::new(key.id.with("list"))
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
        if chosen.is_some() {
            ui.memory_mut(|m| m.request_focus(key.id));
            return Came::Shut(chosen);
        }
        Came::Open
    }

    /// The rows through `window`: the one chosen, if one was.
    fn rows(
        &mut self,
        ui: &mut Ui,
        window: Rect,
        (id, rows): (Id, &[Row<'_>]),
        tokens: &Tokens,
        asks: &mut Asks,
    ) -> Option<usize> {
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
        let mut chosen = None;
        for (n, line) in rows.iter().enumerate() {
            let top = window.top() + n as f32 * row - scrolled;
            let rect = Rect::from_min_size(pos2(window.left(), top), vec2(window.width(), row));
            // A row out of sight is still one the keyboard can reach.
            let r = ui.interact(rect, id.with(("row", n)), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::ListBoxOption, true, line.on, line.words));
            if r.gained_focus() && !window.contains_rect(rect) {
                let last = (n + 1) as f32 * row - window.height();
                self.roll.to((n as f32 * row).min(scrolled.max(last)));
                ui.ctx().request_repaint();
            }
            if r.clicked() {
                chosen = Some(n);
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
                let mark = rect.with_max_x(rect.left() + MARK);
                painter.rect_filled(mark, 0.0, colour(c.led));
            }
            let at = pos2(rect.left() + s.space_3, rect.center().y);
            let ink = colour(c.screen_ink);
            painter.text(at, Align2::LEFT_CENTER, line.words, font.clone(), ink);
            ring(ui, &r, tokens);
        }
        self.roll.settle(ui);
        chosen
    }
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
            let (on, apart) = (false, false);
            let rows = [Row { words, on, apart }];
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
