//! BROWSE: the library's takes, the newest first. A tap picks one and LOAD
//! puts it on the deck, so a stray finger never takes away a take that
//! plays; OPEN FILE brings in another. The picked one's cross asks, and then
//! DELETE takes it from the list.

use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::containers::scroll_area::ScrollSource;
use egui::{Align2, Id, Rect, Role, ScrollArea, Sense, Stroke, Ui, UiBuilder, WidgetInfo, vec2};

use super::{CAPTION, FOOT, LEFT, LINE, Pen, RIGHT, ROW, Stands, TITLE, Take, corner, tempo, wave};
use crate::action::{Action, Ask};
use crate::asks::pressed;

/// Where the list ends and the keys begin.
const LIST: f32 = 696.0;
const KEYS: f32 = 712.0;
/// The list's top, a row's height and the way to the next, and how much
/// larger its words get at most.
const TOP: f32 = 80.0;
const TALL: f32 = 32.0;
const PITCH: f32 = 38.0;
const WORDS: f32 = 1.35;
/// The columns: a take's wave, its name, tempo and length, and the cross of
/// the picked one: how wide its place is, and its lines.
const WAVE: f32 = 10.0;
const NAME: f32 = 110.0;
const BPM: f32 = 364.0;
const TIME: f32 = 452.0;
const CROSS: f32 = 44.0;
const CROSS_LINES: (f32, f32) = (9.0, 2.0);

impl Pen<'_> {
    /// Draws the page of the player `slot`, whose deck has `own`, its rows and
    /// keys so much `larger`.
    pub(super) fn browse(
        &self,
        ui: &mut Ui,
        (id, slot, larger): (Id, usize, f32),
        own: Option<&Take>,
        actions: &mut Vec<Action>,
    ) {
        let c = &self.tokens.colours;
        let (tall, pitch) = (TALL * larger, PITCH * larger);
        self.say(LEFT, 29.0, Text::Library.name(), TITLE, c.screen_ink);
        for (x, text) in [(NAME, Text::Title), (BPM, Text::Bpm), (TIME, Text::Time)] {
            let words = text.name().to_uppercase();
            self.say(LEFT + x, 69.5, &words, CAPTION, c.grey_500);
        }
        let takes = self.seen.library;
        let id = id.with("picked");
        let picked: Option<String> = ui.data(|d| d.get_temp(id));
        let mut picked = picked.or_else(|| own.map(|take| take.sample.hash.clone()));
        // The take whose cross asked.
        let question = id.with("remove");
        let asks: Option<String> = ui.data(|d| d.get_temp(question));
        let asks = asks.filter(|hash| picked.as_ref() == Some(hash));
        let list = self.rect([LEFT, LIST], [TOP, FOOT]);
        if takes.is_empty() {
            let (at, ink) = (list.left_top() + vec2(0.0, tall / 2.0), c.screen_ink);
            let words = Text::LibraryEmpty.name();
            self.text(at, Align2::LEFT_CENTER, words, LINE, ink);
        }
        ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, pitch - tall);
            let area = ScrollArea::vertical()
                .id_salt(id)
                .auto_shrink(false)
                .scroll_source(ScrollSource::ALL);
            area.show_rows(ui, tall, takes.len(), |ui, rows| {
                for take in &takes[rows] {
                    let size = vec2(list.width(), tall);
                    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
                    let hash = &take.sample.hash;
                    if asks.as_ref() == Some(hash) {
                        if let Some(yes) = self.question(ui, rect, take) {
                            ui.data_mut(|d| d.remove_temp::<String>(question));
                            let forget = confu_assets::parse_key(hash).map(Ask::Forget);
                            actions.extend(forget.filter(|_| yes).map(Action::Page));
                        }
                        continue;
                    }
                    if r.clicked() {
                        picked = Some(hash.clone());
                        ui.data_mut(|d| {
                            d.insert_temp(id, hash.clone());
                            d.remove_temp::<String>(question);
                        });
                    }
                    let on = picked.as_ref() == Some(hash);
                    let name = &take.sample.name;
                    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
                    self.row(ui, (rect, larger.min(WORDS)), take, on);
                    if on && self.cross(ui, rect, name) {
                        ui.data_mut(|d| d.insert_temp(question, hash.clone()));
                    }
                }
            });
        });
        let picked = picked.filter(|hash| takes.iter().any(|take| take.sample.hash == *hash));
        for (i, text) in [Text::LoadPicked, Text::OpenFile].into_iter().enumerate() {
            let top = self.at(KEYS, TOP) + vec2(0.0, pitch * i as f32);
            let rect = Rect::from_min_size(top, vec2(RIGHT - KEYS, tall));
            let on = i == 1 || picked.is_some();
            let sense = if on { Sense::click() } else { Sense::hover() };
            let r = ui.interact(rect, id.with(i), sense);
            r.widget_info(|| WidgetInfo::labeled(Role::Button, on, text.name()));
            let (face, ink) = match (i, on) {
                (0, true) => (c.screen_key_on, c.screen_key_on_ink),
                (_, true) => (c.ink_800, c.screen_ink),
                _ => (c.ink_800, c.grey_500),
            };
            self.plate(rect, face, (&text.name().to_uppercase(), LINE, ink));
            if on && pressed(ui, &r) {
                actions.extend(match (i, &picked) {
                    (0, Some(hash)) => Ask::take(hash).map(|ask| Action::LoadTake(slot, ask)),
                    _ => Some(Action::LoadTake(slot, Ask::Take)),
                });
            }
        }
    }

    /// The cross of the picked take called `name`, at the end of its row:
    /// whether it was pressed.
    fn cross(&self, ui: &Ui, row: Rect, name: &str) -> bool {
        let place = row.with_min_x(row.right() - CROSS);
        let r = ui.interact(place, Id::unique("remove a take"), Sense::click());
        let says = Text::RemoveDeck.with(name);
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &says));
        let (size, wide) = CROSS_LINES;
        let at = Rect::from_center_size(place.center(), vec2(size, size));
        let line = Stroke::new(wide, colour(self.tokens.colours.screen_key_on_ink));
        for ends in [
            [at.left_top(), at.right_bottom()],
            [at.right_top(), at.left_bottom()],
        ] {
            ui.painter().line_segment(ends, line);
        }
        r.clicked()
    }

    /// The row of `take` while it asks whether to go: DELETE and CANCEL, a
    /// half each. The one pressed.
    fn question(&self, ui: &Ui, row: Rect, take: &Take) -> Option<bool> {
        let c = &self.tokens.colours;
        let (left, right) = row.split_left_right_at_fraction(0.5);
        let delete = format!("{}: {}", Text::ConfirmDelete.name(), take.sample.name);
        // The keyboard stands on the cross that asked: CANCEL takes its place.
        let answers = [
            (
                "delete a take",
                left.with_max_x(left.right() - 3.0),
                Text::DeleteDeck,
                c.red,
                true,
            ),
            (
                "remove a take",
                right.with_min_x(right.left() + 3.0),
                Text::Cancel,
                c.ink_800,
                false,
            ),
        ];
        let mut answer = None;
        for (id, rect, text, face, yes) in answers {
            let r = ui.interact(rect, Id::unique(id), Sense::click());
            let says = if yes { &delete } else { text.name() };
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, says));
            let words = text.name().to_uppercase();
            let (painter, ink) = (ui.painter(), colour(c.screen_ink));
            painter.rect_filled(rect, corner(8), colour(face));
            let middle = rect.center();
            painter.text(middle, Align2::CENTER_CENTER, words, super::mono(LINE), ink);
            if r.clicked() {
                answer = Some(yes);
            }
        }
        answer
    }

    /// A take in the list, its words so much `larger`, light while it is
    /// picked.
    fn row(&self, ui: &Ui, (rect, larger): (Rect, f32), take: &Take, on: bool) {
        let c = &self.tokens.colours;
        let painter = ui.painter();
        let ink = colour(if on {
            c.screen_key_on_ink
        } else {
            c.screen_ink
        });
        let strip = Rect::from_center_size(rect.left_center(), vec2(88.0, 18.0))
            .translate(vec2(WAVE + 44.0, 0.0));
        if on {
            painter.rect_filled(rect, corner(8), colour(c.screen_key_on));
            painter.rect_filled(strip.expand(4.0), corner(6), colour(c.screen));
        }
        if take.seconds().is_some() {
            let place = (strip, Stands::Mirrored);
            wave::draw(painter, self.colours, place, &|along| {
                take.along(along / strip.width())
            });
        }
        let at = |x: f32| rect.left_center() + vec2(x, 0.0);
        let room = Rect::from_x_y_ranges(at(NAME).x..=at(BPM).x - 12.0, rect.y_range());
        let words = |x: f32, words: &str| {
            let room = if x == NAME { room } else { rect };
            let painter = painter.with_clip_rect(room.intersect(painter.clip_rect()));
            painter.text(
                at(x),
                Align2::LEFT_CENTER,
                words,
                super::mono(ROW * larger),
                ink,
            );
        };
        words(NAME, &take.sample.name);
        if let Some(clock) = take.clock() {
            words(BPM, &tempo(take.beat(0.0), 1.0, 1));
            words(TIME, &clock);
        }
    }
}
