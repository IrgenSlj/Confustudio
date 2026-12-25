//! BROWSE: the library's takes, the newest first. A tap picks one and LOAD
//! puts it on the deck, so a stray finger never takes away a take that
//! plays; OPEN FILE brings in another.

use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::containers::scroll_area::ScrollSource;
use egui::{Align2, Id, Rect, Role, ScrollArea, Sense, Ui, UiBuilder, WidgetInfo, vec2};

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
/// The columns: a take's wave, its name, tempo and length.
const WAVE: f32 = 10.0;
const NAME: f32 = 110.0;
const BPM: f32 = 364.0;
const TIME: f32 = 504.0;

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
                    if r.clicked() {
                        picked = Some(hash.clone());
                        ui.data_mut(|d| d.insert_temp(id, hash.clone()));
                    }
                    let on = picked.as_ref() == Some(hash);
                    let name = &take.sample.name;
                    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
                    self.row(ui, (rect, larger.min(WORDS)), take, on);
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
        if let Some(seconds) = take.seconds() {
            words(BPM, &tempo(take.beat(0.0), 1.0, 1));
            let seconds = seconds.round() as u32;
            words(TIME, &format!("{}:{:02}", seconds / 60, seconds % 60));
        }
    }
}
