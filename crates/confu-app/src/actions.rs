//! The track's actions in the instrument panel, as the first version had
//! them: its name to type, its colour key ([`Picker`]) and Delete track,
//! which asks once more before it goes. Each is one undo step, and undo
//! gives a deleted track back as it was: its place, its steps in every
//! pattern, its voice.

use confu_song::{Command, Project, TRACK_NAME, TopologyEdit, Track};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::epaint::StrokeKind;
use egui::{Align2, FontId, Id, Key, Rect, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2};

use crate::app::Action;
use crate::colour::Picker;
use crate::view::Asks;

/// The name field's and the colour key's widths, and the gap between.
const NAME: f32 = 112.0;
const KEY: f32 = 104.0;
const GAP: f32 = 8.0;

/// The track's actions, and what they hold between frames.
#[derive(Default)]
pub struct Actions {
    /// The name being typed, and the track it names.
    typing: Option<(confu_song::BlockId, String)>,
    /// The track Delete track asks to confirm.
    deleting: Option<confu_song::BlockId>,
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

    /// The actions for `track` in the row `row`, the window's room `room`.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        (row, room): (Rect, Rect),
        (project, track): (&Project, &Track),
        tokens: &Tokens,
        asks: &mut Asks,
    ) {
        let name = Rect::from_min_size(row.min, vec2(NAME, row.height()));
        self.name(ui, name, track, tokens, asks);
        let key = Rect::from_min_size(pos2(name.right() + GAP, row.top()), vec2(KEY, row.height()));
        self.colour.show(ui, (key, room), track, tokens, asks);
        let delete = Rect::from_min_max(pos2(key.right() + GAP, row.top()), row.max);
        self.delete(ui, delete, (project, track), tokens, asks);
    }

    /// The name field: Enter or a tap away renames the track; Escape, or
    /// a name left empty, keeps the name it had.
    fn name(&mut self, ui: &mut Ui, rect: Rect, track: &Track, tokens: &Tokens, asks: &mut Asks) {
        let c = &tokens.colours;
        let id = Id::unique("track name");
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
            .id(id)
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

    /// Delete track: the first press asks, the second deletes the track
    /// and, when no other track plays it, its voice. The last track stays.
    fn delete(
        &mut self,
        ui: &Ui,
        rect: Rect,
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
        if !enabled || !r.clicked() {
            return;
        }
        if !asking {
            self.deleting = Some(track.seq);
            return;
        }
        self.deleting = None;
        let lane = Command::Topology(TopologyEdit::RemoveTrack(track.seq));
        let shared =
            (project.tracks().iter()).any(|t| t.seq != track.seq && t.target == track.target);
        let voiced = project.topology().voice(track.target).is_some();
        let command = if shared || !voiced {
            lane
        } else {
            Command::Batch(vec![
                lane,
                Command::Topology(TopologyEdit::RemoveVoice(track.target)),
            ])
        };
        asks.actions.push(Action::Edit(command));
    }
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
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let r = ui.interact(rect, Id::unique(id), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, words));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let face = rect.shrink2(vec2(0.0, s.space_2));
        let (fill, ink) = if asking {
            (c.led_red, c.milk_50)
        } else {
            (c.raised, if enabled { c.ink } else { c.ink_muted })
        };
        let edge = Stroke::new(1.0, colour(c.edge));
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
    r
}
