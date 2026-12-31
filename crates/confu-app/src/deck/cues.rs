//! CUES: the take close up, where its eight hot cues stand and how AUTO CUE
//! lays them. A cue the hand set has a cross, which takes it away.

use confu_assets::parts::{APART, Auto, WAYS, Way};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::{Align2, Id, Rect, Sense, Ui, WidgetInfo, vec2};

use super::{
    CAPTION, CROSS, FOOT, LEFT, LETTERS, LINE, Pen, Place, ROW, TITLE, Take, corner, time,
};
use crate::action::Action;
use crate::asks::pressed;

/// Where a cell's time ends.
const TIMES: f32 = 118.0;

impl Pen<'_> {
    /// Draws the page of the player `slot`: its take close up, where its hot
    /// cues stand, and how AUTO CUE lays the pads of `laid`, A the lowest bit.
    pub(super) fn cues(
        &self,
        ui: &Ui,
        (id, slot, larger): (Id, usize, f32),
        (take, place): (&Take, &Place),
        laid: u8,
        actions: &mut Vec<Action>,
    ) {
        let c = &self.tokens.colours;
        let (ink, grey) = (c.screen_ink, c.grey_500);
        let room = self.left(slot, 29.0, (take, place), TITLE);
        self.title([LEFT, room], 29.0, take, TITLE, ink);
        self.close(slot, [58.0, 146.0], take, place);
        for (i, letter) in LETTERS.into_iter().enumerate() {
            let x = LEFT + 196.0 * (i % 4) as f32;
            let top = 176.0 + 49.75 * (i / 4) as f32;
            let cell = self.rect([x, x + 188.0], [top, top + 43.75]);
            (self.painter).rect_filled(cell, corner(8), colour(c.ink_800));
            let middle = cell.left_center();
            let chip = Rect::from_center_size(middle + vec2(22.0, 0.0), [30.0; 2].into());
            let left = Align2::LEFT_CENTER;
            let (face, on, words, size) = match self.hot(place).find(|h| h.0 == letter) {
                Some((_, at, _)) if place.away[i + 1] => (c.ink_600, grey, time(at), LINE),
                Some((_, at, own)) => (own, c.screen, time(at), LINE),
                None => (c.ink_600, grey, Text::NotSet.name().to_owned(), ROW),
            };
            self.plate(chip, face, (letter, LINE, on));
            let said = if on == grey { grey } else { ink };
            self.text(middle + vec2(49.0, 0.0), left, &words, size, said);
            // AUTO CUE takes its own away itself.
            if place.cues[i + 1].is_some() && laid >> i & 1 == 0 {
                // On a small console a finger has all the room by the time.
                let wide = CROSS * larger;
                let end = cell.with_min_x((cell.right() - wide).max(cell.left() + TIMES));
                let says = Text::RemoveDeck.with(Text::HotCue.with(letter));
                if self.cross(ui, (end, id.with(("cue", i))), &says, grey) {
                    actions.push(Action::DropCue(slot, i + 1));
                }
            }
        }
        self.auto(ui, (id, slot), place.auto, actions);
    }

    /// How AUTO CUE lays cues: what they stand on, then how far apart. A tap
    /// on a choice lays them so.
    fn auto(&self, ui: &Ui, (id, slot): (Id, usize), now: Auto, actions: &mut Vec<Action>) {
        let c = &self.tokens.colours;
        let words = Text::AutoCue.name().to_uppercase();
        self.say(LEFT, 304.0, &words, CAPTION, c.grey_500);
        for i in 0..2 * WAYS.len() {
            let (n, apart) = (i % WAYS.len(), i >= WAYS.len());
            let (how, name) = if apart {
                let far = match now.way {
                    Way::Hits => Text::BeatsIs,
                    _ => Text::BarsIs,
                };
                (Auto { apart: n, ..now }, far.with(APART[n]))
            } else {
                let text = [Text::CueParts, Text::Bars, Text::CueHits][n];
                (
                    Auto {
                        way: WAYS[n],
                        ..now
                    },
                    text.name().to_owned(),
                )
            };
            let x = LEFT + 392.0 * f32::from(u8::from(apart)) + 130.67 * n as f32;
            let rect = self.rect([x, x + 122.67], [325.25, FOOT]);
            let r = ui.interact(rect, id.with(("auto", i)), Sense::click());
            let on = how == now;
            r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, &name));
            let (face, ink) = match on {
                true => (c.screen_key_on, c.screen_key_on_ink),
                false => (c.ink_800, c.screen_ink),
            };
            self.plate(rect, face, (&name.to_uppercase(), LINE, ink));
            if pressed(ui, &r) {
                actions.push(Action::AutoCue(slot, how));
            }
        }
    }
}
