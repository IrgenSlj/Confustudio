//! The track's actions in the instrument panel, as the first version had
//! them: its name to type, its colour key ([`Picker`]) and Delete track,
//! which asks once more before it goes. Each is one undo step, and undo
//! gives a deleted track back as it was: its place, its steps in every
//! pattern, its voice.

use confu_song::{Command, Project, TRACK_NAME, Track};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};
use egui::epaint::StrokeKind;
use egui::text_edit::TextEditState;
use egui::text_selection::CCursorRange;
use egui::{Align2, FontId, Id, Key, Rect, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2};

use crate::app::Action;
use crate::colour::Picker;
use crate::view::Asks;

/// The name field's and the colour key's widths, and the gap between.
const NAME: f32 = 112.0;
const KEY: f32 = 104.0;
const GAP: f32 = 8.0;

/// An action of the track that a key command presses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Type its name over.
    Rename,
    /// Delete track: asks, and pressed again deletes it.
    Delete,
}

/// The track's actions, and what they hold between frames.
#[derive(Default)]
pub struct Actions {
    /// The name being typed, and the track it names.
    typing: Option<(confu_song::BlockId, String)>,
    /// The track Delete track asks to confirm.
    deleting: Option<confu_song::BlockId>,
    /// The action a key command pressed, and the track it is for.
    pressed: Option<(confu_song::BlockId, Press)>,
    /// The colour key and its window.
    colour: Picker,
}

impl Actions {
    /// Whether Escape is theirs: the colour window open, or a delete
    /// asked. Then it shuts or takes back that, not the panel.
    pub fn hold_escape(&self) -> bool {
        self.colour.is_open() || self.deleting.is_some()
    }

    /// Escape: shuts the colour window, or takes back a delete asked.
    /// Whether it did either.
    pub fn escape(&mut self) -> bool {
        if self.colour.is_open() {
            self.colour.shut();
            true
        } else {
            self.deleting.take().is_some()
        }
    }

    /// Presses an action of `track`, as the row next shows. A delete asked
    /// that was not `seen` asks again.
    pub fn press(&mut self, track: confu_song::BlockId, press: Press, seen: bool) {
        if !seen {
            self.deleting = None;
        }
        self.pressed = Some((track, press));
    }

    /// The actions for `track` in the row `row`, the window's room `room`.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        (row, room): (Rect, Rect),
        (project, track): (&Project, &Track),
        tokens: &Tokens,
        asks: &mut Asks,
    ) {
        // The pass that only measures a panel as it opens is hidden, and
        // nothing hidden keeps the keyboard: the press waits for the next.
        let pressed = (self.pressed.take_if(|_| !ui.is_sizing_pass()))
            .filter(|&(seq, _)| seq == track.seq)
            .map(|(_, press)| press);
        if pressed == Some(Press::Rename) {
            self.rename(ui, track);
        }
        let name = Rect::from_min_size(row.min, vec2(NAME, row.height()));
        self.name(ui, name, track, tokens, asks);
        let key = Rect::from_min_size(pos2(name.right() + GAP, row.top()), vec2(KEY, row.height()));
        self.colour.show(ui, (key, room), track, tokens, asks);
        let delete = Rect::from_min_max(pos2(key.right() + GAP, row.top()), row.max);
        let pressed = pressed == Some(Press::Delete);
        self.delete(ui, (delete, pressed), (project, track), tokens, asks);
    }

    /// Puts the keyboard in the name field with the whole name picked, so
    /// that typing replaces it.
    fn rename(&mut self, ui: &Ui, track: &Track) {
        let id = name_id();
        let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
        let all = CCursorRange::select_all_str(&track.name);
        state.cursor.set_char_range(Some(all));
        state.store(ui.ctx(), id);
        self.typing = Some((track.seq, track.name.clone()));
        ui.memory_mut(|m| m.request_focus(id));
    }

    /// The name field: Enter or a tap away renames the track; Escape, or
    /// a name left empty, keeps the name it had.
    fn name(&mut self, ui: &mut Ui, rect: Rect, track: &Track, tokens: &Tokens, asks: &mut Asks) {
        let c = &tokens.colours;
        if self
            .typing
            .as_ref()
            .is_none_or(|(seq, _)| *seq != track.seq)
        {
            self.typing = Some((track.seq, track.name.clone()));
        }
        let Some((_, draft)) = self.typing.as_mut() else {
            return;
        };
        let edit = TextEdit::singleline(draft)
            .id(name_id())
            .char_limit(TRACK_NAME)
            .font(FontId::proportional(tokens.styles.ui_13.size))
            .text_color(colour(c.ink))
            .align(egui::Align2::LEFT_CENTER);
        let r = ui.put(rect.shrink2(vec2(0.0, tokens.sizes.space_2)), edit);
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_label(Text::TrackName.name());
        });
        if !r.lost_focus() {
            return;
        }
        let kept = ui.input(|i| i.key_pressed(Key::Escape));
        let name = draft.trim().to_owned();
        if !kept && !name.is_empty() && name != track.name {
            asks.actions.push(Action::Edit(Command::SetTrackName {
                track: track.seq,
                name,
            }));
        }
        self.typing = None;
    }

    /// Delete track, `pressed` by its key command or here: the first press
    /// asks, the second deletes the track and, when no other track plays
    /// it, its voice. The last track stays.
    fn delete(
        &mut self,
        ui: &Ui,
        (rect, pressed): (Rect, bool),
        (project, track): (&Project, &Track),
        tokens: &Tokens,
        asks: &mut Asks,
    ) {
        if self.deleting.is_some_and(|seq| seq != track.seq) {
            self.deleting = None;
        }
        let asking = self.deleting.is_some();
        let text = if asking {
            Text::ConfirmDelete
        } else {
            Text::DeleteTrack
        };
        let enabled = project.tracks().len() > 1;
        let r = key(
            ui,
            rect,
            ("delete track", text.name()),
            (enabled, asking),
            tokens,
        );
        if !enabled || !(pressed || r.clicked()) {
            return;
        }
        if !asking {
            self.deleting = Some(track.seq);
            return;
        }
        self.deleting = None;
        let command = Command::Batch(crate::clear::remove(project, &[track]));
        asks.actions.push(Action::Edit(command));
    }
}

/// The name field's id.
fn name_id() -> Id {
    Id::unique("track name")
}

/// A key with words on it, `id` and `words`, filling `rect` less its
/// margins; red while it asks to confirm. Its response.
pub fn key(
    ui: &Ui,
    rect: Rect,
    (id, words): (&str, &str),
    (enabled, asking): (bool, bool),
    tokens: &Tokens,
) -> egui::Response {
    let c = &tokens.colours;
    let r = ui.interact(rect, Id::unique(id), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, words));
    let look = if asking {
        (c.led_red, c.milk_50)
    } else {
        (c.raised, if enabled { c.ink } else { c.ink_muted })
    };
    pill(ui, (&r, words), look, (1.0, c.edge), tokens);
    r
}

/// One key of a row of which one is `on`, ringed. Its response.
pub fn tab(
    ui: &Ui,
    rect: Rect,
    (id, words): (Id, &str),
    on: bool,
    tokens: &Tokens,
) -> egui::Response {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let r = ui.interact(rect, id, Sense::click());
    r.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, true, on, words));
    let edge = if on {
        (s.stroke_bold, c.focus)
    } else {
        (1.0, c.edge)
    };
    pill(ui, (&r, words), (c.raised, c.ink), edge, tokens);
    r
}

/// A text key's face and words, and the ring while it has the focus.
fn pill(
    ui: &Ui,
    (r, words): (&egui::Response, &str),
    (fill, ink): (Rgba, Rgba),
    (width, edge): (f32, Rgba),
    tokens: &Tokens,
) {
    if !ui.is_rect_visible(r.rect) {
        return;
    }
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let painter = ui.painter();
    let face = r.rect.shrink2(vec2(0.0, s.space_2));
    let edge = Stroke::new(width, colour(edge));
    painter.rect(face, s.radius_round, colour(fill), edge, StrokeKind::Inside);
    let font = FontId::proportional(tokens.styles.ui_13.size);
    painter.text(
        face.center(),
        Align2::CENTER_CENTER,
        words,
        font,
        colour(ink),
    );
    if r.has_focus() {
        let ring = Stroke::new(s.stroke_bold, colour(c.focus_led));
        painter.rect_stroke(face.expand(2.0), s.radius_round, ring, StrokeKind::Outside);
    }
}
