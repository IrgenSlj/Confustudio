//! The track's actions at the foot of the instrument panel, folded under
//! their heading until a tap on it: its name to type and its colour key
//! ([`Picker`]), another instrument, export, the sound's reset and the fine
//! tuning, and last, a row to itself, Delete track, which asks once more
//! before it goes. Each is one undo step, and undo gives a deleted
//! track back as it was: its place, its steps in every pattern, its voice.

use confu_song::{BlockId, Command, Project, TRACK_NAME, Track};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};
use egui::accesskit::Role;
use egui::epaint::StrokeKind;
use egui::text_edit::TextEditState;
use egui::text_selection::CCursorRange;
use egui::{Align2, FontId, Id, Key, Rect, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2};

use crate::action::Action;
use crate::action::Target;
use crate::action::{Ask, Press, Sheet};
use crate::asks::Asks;
use crate::colour::Picker;
use crate::node::node;
use crate::plain;
use crate::room::INSIDE;

/// The gap between two keys of a row, in a row [`INSIDE`] wide.
const GAP: f32 = 8.0;
/// The heading's height, in rows, and the rows of keys under it.
pub(crate) const HEAD: f32 = 0.65;
const ROWS: f32 = 4.0;
/// Half the width of the arrow that says the rows drop, and its inset.
const DROP: f32 = 4.5;
const DROP_IN: f32 = 10.0;

/// What the actions are for.
pub struct Of<'a> {
    pub project: &'a Project,
    pub track: &'a Track,
    /// What takes its sound back, where it is not as it started.
    pub reset: Option<Command>,
}

/// What the panel has to do for a frame of the actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Came {
    /// Replace instrument was pressed.
    Replace,
    /// The keyboard's focus went to one that is not in sight.
    Unseen,
}

/// The track's actions, and what they hold between frames.
#[derive(Default)]
pub struct Actions {
    /// Whether the rows under the heading show.
    open: bool,
    /// The name field.
    name: Field,
    /// The track Delete track asks to confirm.
    deleting: Option<BlockId>,
    /// The action a key command pressed, and the track it is for.
    pressed: Option<(BlockId, Press)>,
    /// The colour key and its window.
    colour: Picker,
    /// Whether the whole block was in sight when it was last drawn.
    in_sight: bool,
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

    /// Presses an action of `track`, as the block next shows. A delete asked
    /// that was not `seen` asks again.
    pub fn press(&mut self, track: BlockId, press: Press, seen: bool) {
        if !seen || !self.in_sight {
            self.deleting = None;
        }
        self.open = true;
        self.pressed = Some((track, press));
    }

    /// Whether a press waits for the block, which has to come in sight.
    pub fn waits(&self) -> bool {
        self.pressed.is_some()
    }

    /// How tall the block is.
    pub fn tall(&self, tokens: &Tokens) -> f32 {
        let rows = if self.open { HEAD + ROWS } else { 1.0 };
        rows * tokens.sizes.touch_min
    }

    /// The block for a track in `under`, seen through `well`.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        (under, well): (Rect, Rect),
        of: Of<'_>,
        tokens: &Tokens,
        asks: &mut Asks,
    ) -> Option<Came> {
        let Of { project, track, .. } = of;
        // The pass that only measures a panel as it opens is hidden, and
        // nothing hidden keeps the keyboard: the press waits for the next.
        let pressed = (self.pressed.take_if(|_| !ui.is_sizing_pass()))
            .filter(|&(seq, _)| seq == track.seq)
            .map(|(_, press)| press);
        if pressed == Some(Press::Rename) {
            self.name.take(ui, name_id(), (track.seq, &track.name));
        }
        let title = Text::TrackActions.name();
        let ui = &mut node(ui, under, title, (Role::Group, title));
        ui.shrink_clip_rect(well);
        let (tall, u) = (tokens.sizes.touch_min, under.width() / INSIDE);
        if self.heading(ui, (under, u), title, tokens) {
            self.open = !self.open;
            self.deleting = None;
            self.colour.shut();
            ui.ctx().request_repaint();
            return self.open.then_some(Came::Unseen);
        }
        if !self.open {
            self.in_sight = false;
            let hides = !well.expand(1.0).contains_rect(under);
            return (hides && walked(ui, under)).then_some(Came::Unseen);
        }
        let row = |n: f32| {
            let top = under.top() + (HEAD + n) * tall;
            Rect::from_min_size(pos2(under.left(), top), vec2(under.width(), tall))
        };
        let halves = |n: f32| halves(row(n));

        let (left, right) = halves(0.0);
        self.name(ui, left, track, tokens, asks);
        let room = ui.ctx().content_rect();
        (self.colour).show(ui, (right, room), track, tokens, asks);

        let (left, right) = halves(1.0);
        let words = ("replace instrument", Text::ReplaceInstrument.name());
        let replace = key(ui, left, words, (true, false), tokens).clicked();
        let words = ("export track", Text::ExportTrack.name());
        if key(ui, right, words, (true, false), tokens).clicked() {
            let ask = Ask::SaveSong(Some(track.seq));
            asks.actions.push(Action::Page(ask));
        }

        let (mut left, right) = halves(2.0);
        if track.tunes() {
            let inside = right.shrink2(vec2(0.0, tokens.sizes.space_1));
            crate::tune::fine(ui, inside, track, tokens, asks);
        } else {
            left = row(2.0);
        }
        let words = ("reset sound", Text::ResetSound.name());
        let sounds = key(ui, left, words, (of.reset.is_some(), false), tokens);
        if sounds.clicked() {
            asks.actions.extend(of.reset.map(Action::Load));
        }

        let place = (row(3.0), pressed == Some(Press::Delete));
        self.delete(ui, place, (project, track), tokens, asks);
        self.in_sight = well.expand(1.0).contains_rect(under);
        if replace {
            return Some(Came::Replace);
        }
        (!self.in_sight && walked(ui, under)).then_some(Came::Unseen)
    }

    /// The heading over the rows, `title`, at the top of `under`, where a
    /// unit takes `u`: whether a tap folds or unfolds them.
    fn heading(&self, ui: &Ui, (under, u): (Rect, f32), title: &str, tokens: &Tokens) -> bool {
        let tall = tokens.sizes.touch_min;
        let tall = if self.open { HEAD * tall } else { tall };
        let bar = Rect::from_min_size(under.min, vec2(under.width(), tall));
        let r = ui.interact(bar, Id::unique("track actions"), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, Text::ShowTrackActions.name()));
        ui.ctx()
            .accesskit_node_builder(r.id, |node| node.set_expanded(self.open));
        let ink = colour(tokens.colours.ink);
        let right = under.right() - (DROP_IN + 2.0 * DROP) * u;
        plain::heading(ui.painter(), title, (bar.left_center(), right, u), ink);
        let (at, d) = (
            pos2(under.right() - (DROP_IN / 2.0 + DROP) * u, bar.center().y),
            DROP * u,
        );
        let way = if self.open { -0.5 * d } else { 0.5 * d };
        let drop = [vec2(-d, -way), vec2(0.0, way), vec2(d, -way)].map(|by| at + by);
        ui.painter().line(drop.to_vec(), Stroke::new(1.5 * u, ink));
        crate::fittings::knob::ring(ui, &r, tokens);
        r.clicked()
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
            (enabled, enabled),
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

/// Whether the keyboard has just walked to a control in `under`.
fn walked(ui: &Ui, under: Rect) -> bool {
    let focus = ui.memory(|m| m.focused());
    let focus = focus.and_then(|id| ui.ctx().read_response(id));
    focus.is_some_and(|r| r.gained_focus() && under.contains_rect(r.rect))
}

/// The places of two keys that share `row`.
pub(crate) fn halves(row: Rect) -> (Rect, Rect) {
    let gap = GAP * row.width() / INSIDE;
    let (left, right) = row.split_left_right_at_fraction(0.5);
    (
        left.with_max_x(left.right() - gap / 2.0),
        right.with_min_x(right.left() + gap / 2.0),
    )
}

/// The keys in `row` that save the player's presets, if there are `any`, as
/// one file and add those of such a file.
pub(crate) fn share_presets(ui: &Ui, row: Rect, any: bool, tokens: &Tokens, asks: &mut Asks) {
    let (left, right) = halves(row);
    for (rect, text, on, ask) in [
        (left, Text::ExportPresets, any, Ask::SavePresets),
        (right, Text::ImportPresets, true, Ask::LoadPresets),
    ] {
        let words = (ui.scope_id().with(text.name()), text.name(), text.name());
        if sign(ui, rect, words, (on, false), tokens).clicked() {
            asks.actions.push(Action::Page(ask));
        }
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

/// Puts the keyboard in the text field `id` with all its `words` picked, so
/// that typing replaces them.
pub fn pick(ui: &Ui, id: Id, words: &str) {
    let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
    let all = CCursorRange::select_all_str(words);
    state.cursor.set_char_range(Some(all));
    state.store(ui.ctx(), id);
    ui.memory_mut(|m| m.request_focus(id));
}

/// A field for the name of a track or a group: the name being typed, and
/// what it names.
#[derive(Default)]
pub struct Field(Option<(BlockId, String)>);

impl Field {
    /// Puts the keyboard in the field `id` with the whole `name` picked, so
    /// that typing replaces it.
    fn take(&mut self, ui: &Ui, id: Id, (of, name): (BlockId, &str)) {
        pick(ui, id, name);
        self.0 = Some((of, name.to_owned()));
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
/// margins; red where it deletes. Its response.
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
    (enabled, red): (bool, bool),
    tokens: &Tokens,
) -> egui::Response {
    let c = &tokens.colours;
    let r = ui.interact(rect, id, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, name));
    let look = if red {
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
