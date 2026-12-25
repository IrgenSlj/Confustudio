//! The track's actions in the instrument panel, as the first version had
//! them: its name to type, its colour key ([`Picker`]) and Delete track,
//! which asks once more before it goes. Each is one undo step, and undo
//! gives a deleted track back as it was: its place, its steps in every
//! pattern, its voice.

use confu_song::{BlockId, Command, Project, TRACK_NAME, Track};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};
use egui::epaint::StrokeKind;
use egui::text_edit::TextEditState;
use egui::text_selection::CCursorRange;
use egui::{Align2, FontId, Id, Key, Rect, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2};

use crate::action::Action;
use crate::action::{Press, Sheet};
use crate::asks::Asks;
use crate::clear::Target;
use crate::colour::Picker;
use crate::panel::INSIDE;

/// The name field's and the colour key's widths, and the gap between, in a
/// row [`INSIDE`] wide.
const NAME: f32 = 100.0;
const KEY: f32 = 92.0;
const GAP: f32 = 8.0;

/// The track's actions, and what they hold between frames.
#[derive(Default)]
pub struct Actions {
    /// The name field.
    name: Field,
    /// The track Delete track asks to confirm.
    deleting: Option<BlockId>,
    /// The action a key command pressed, and the track it is for.
    pressed: Option<(BlockId, Press)>,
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
    pub fn press(&mut self, track: BlockId, press: Press, seen: bool) {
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
            self.name.take(ui, name_id(), (track.seq, &track.name));
        }
        let u = row.width() / INSIDE;
        let name = Rect::from_min_size(row.min, vec2(NAME * u, row.height()));
        self.name(ui, name, track, tokens, asks);
        let key = Rect::from_min_size(
            pos2(name.right() + GAP * u, row.top()),
            vec2(KEY * u, row.height()),
        );
        self.colour.show(ui, (key, room), track, tokens, asks);
        let delete = Rect::from_min_max(pos2(key.right() + GAP * u, row.top()), row.max);
        let pressed = pressed == Some(Press::Delete);
        self.delete(ui, (delete, pressed), (project, track), tokens, asks);
    }

    /// The name field: what is typed there renames the track.
    fn name(&mut self, ui: &mut Ui, rect: Rect, track: &Track, tokens: &Tokens, asks: &mut Asks) {
        let field = (name_id(), Text::TrackName, TRACK_NAME);
        let typed = (self.name).show(ui, rect, field, (track.seq, &track.name), tokens);
        if let Some(name) = typed {
            asks.actions.push(Action::Edit(Command::SetTrackName {
                track: track.seq,
                name,
            }));
        }
    }

    /// Delete track, `pressed` by its key command or here: the first press
    /// asks, the second deletes the track and, when no other track plays
    /// it, its voice. A recording only it plays has a sheet ask instead.
    /// The last track stays.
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
        let target = Target::Track(track.seq);
        if !asking {
            if target.recordings(project).is_empty() {
                self.deleting = Some(track.seq);
            } else {
                asks.actions
                    .push(Action::Sheet(Some(Sheet::Delete(target))));
            }
            return;
        }
        self.deleting = None;
        asks.actions
            .extend(target.command(project).map(Action::Edit));
    }
}

/// Puts the text field `edit` in `rect` less its margins, as high as the
/// keys beside it.
pub fn field(ui: &mut Ui, rect: Rect, edit: TextEdit<'_>, tokens: &Tokens) -> egui::Response {
    let rect = rect.shrink2(vec2(0.0, tokens.sizes.space_2));
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = rect.height();
        ui.put(rect, edit)
    })
    .inner
}

/// A field for the name of a track or a group: the name being typed, and
/// what it names.
#[derive(Default)]
pub struct Field(Option<(BlockId, String)>);

impl Field {
    /// Puts the keyboard in the field `id` with the whole `name` picked, so
    /// that typing replaces it.
    fn take(&mut self, ui: &Ui, id: Id, (of, name): (BlockId, &str)) {
        let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
        let all = CCursorRange::select_all_str(name);
        state.cursor.set_char_range(Some(all));
        state.store(ui.ctx(), id);
        self.0 = Some((of, name.to_owned()));
        ui.memory_mut(|m| m.request_focus(id));
    }

    /// The field `id`, read as `label`, for up to `limit` letters of the
    /// `name` of `of`: Enter or a tap away gives the new name; Escape, or a
    /// name left empty, keeps the one it had.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        (id, label, limit): (Id, Text, usize),
        (of, name): (BlockId, &str),
        tokens: &Tokens,
    ) -> Option<String> {
        self.0 = self.0.take().filter(|(was, _)| *was == of);
        let (_, draft) = self.0.get_or_insert_with(|| (of, name.to_owned()));
        let edit = TextEdit::singleline(draft)
            .id(id)
            .char_limit(limit)
            .font(FontId::proportional(tokens.styles.ui_13.size))
            .text_color(colour(tokens.colours.ink))
            .align(egui::Align2::LEFT_CENTER);
        let r = field(ui, rect, edit, tokens);
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_label(label.name());
        });
        if !r.lost_focus() {
            // Untouched, it follows the name.
            self.0 = self.0.take().filter(|_| r.has_focus());
            return None;
        }
        let kept = ui.input(|i| i.key_pressed(Key::Escape));
        let typed = self.0.take().map(|(_, draft)| draft.trim().to_owned())?;
        (!kept && !typed.is_empty() && typed != name).then_some(typed)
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
    look: (bool, bool),
    tokens: &Tokens,
) -> egui::Response {
    sign(ui, rect, (Id::unique(id), words, words), look, tokens)
}

/// A [`key`] that shows `words` and reads out as `name`.
pub fn sign(
    ui: &Ui,
    rect: Rect,
    (id, words, name): (Id, &str, &str),
    (enabled, asking): (bool, bool),
    tokens: &Tokens,
) -> egui::Response {
    let c = &tokens.colours;
    let r = ui.interact(rect, id, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, name));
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

/// A key that shows `words`, reads out as `name` and is ringed while `on`.
/// Its response.
pub fn switch(
    ui: &Ui,
    rect: Rect,
    (id, words, name): (Id, &str, &str),
    (enabled, on): (bool, bool),
    tokens: &Tokens,
) -> egui::Response {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let r = ui.interact(rect, id, Sense::click());
    r.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, enabled, on, name));
    let edge = if on {
        (s.stroke_bold, c.focus)
    } else {
        (1.0, c.edge)
    };
    let ink = if enabled { c.ink } else { c.ink_muted };
    pill(ui, (&r, words), (c.raised, ink), edge, tokens);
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
