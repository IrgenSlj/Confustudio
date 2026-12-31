//! The ribbon over the pads: what they hold, the song's name and length,
//! the sixteens there are of it, and undo and redo.

use super::*;
use crate::black::page::part;
use crate::dial;

/// The parts' left edges and widths.
const TABS: [(f32, f32); 3] = [(0.0, 102.1), (102.1, 72.0), (174.1, 65.3)];
const NAME: (f32, f32) = (242.8, 154.4);
const BARS: (f32, f32) = (400.4, 62.8);
const LEAVES: (f32, f32) = (466.5, 67.2);

/// "1–16": the numbers of the `leaf`th sixteen.
fn sixteen(leaf: usize) -> String {
    format!("{}\u{2013}{}", leaf * PAGE + 1, (leaf + 1) * PAGE)
}

/// A sixteen the pads can turn to: its words, how it is read out, and
/// whether there is anything on it.
type Leaf = (String, String, bool);

impl State {
    /// The sixteens there are of what the pads hold, and the one they show.
    fn leaves(&self, cx: &Cx, rows: usize) -> (Vec<Leaf>, usize) {
        let numbered = |count: usize, has: &dyn Fn(usize) -> bool| -> Vec<Leaf> {
            (0..count)
                .map(|leaf| (sixteen(leaf), sixteen(leaf), has(leaf)))
                .collect()
        };
        match (self.open, self.shows) {
            (Some(Open::Time), _) => {
                let of =
                    |beats: &str| (format!("\u{2026}{beats}"), format!("\u{2026}{beats}"), true);
                (vec![of("/4"), of("/8")], self.leaf)
            }
            (Some(Open::Tracks), _) => {
                let many = cx.session.project().tracks().len().div_ceil(PAGE).min(4);
                (numbered(many, &|_| true), self.leaf)
            }
            (None, Shows::Patterns) => {
                let bank = |b: usize| {
                    let (first, last) = (place(b * BANK), place(b * BANK + BANK - 1));
                    (
                        first[..1].to_owned(),
                        format!("{first}\u{2013}{last}"),
                        true,
                    )
                };
                ((0..BANKS).map(bank).collect(), self.bank)
            }
            // Up to the first free place.
            (None, Shows::Song) => (
                numbered(SONG_ROWS / PAGE, &|leaf| leaf * PAGE <= rows),
                self.turn,
            ),
            (None, Shows::File) => (Vec::new(), 0),
        }
    }

    /// Draws it in `ribbon`.
    pub(super) fn ribbon(&mut self, cx: &Cx, ui: &Ui, ribbon: Rect, asks: &mut Asks) {
        let (session, tokens) = (cx.session, cx.tokens);
        let song = session.project().song(session.selection().song());
        let rows = song.map_or(&[][..], |s| &s.rows);
        let look = Look {
            tokens,
            led: tokens.colours.led,
            ribbon,
        };
        let mut lined = Vec::new();
        for (i, (shows, text)) in [
            (Shows::Patterns, Text::PatternsTab),
            (Shows::Song, Text::SongTab),
            (Shows::File, Text::FileTab),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = part(ribbon, TABS[i]);
            let at = (rect, Id::unique("project tab").with(text));
            let on = self.shows == shows;
            let r = black::switch(
                ui,
                at,
                (text, &text.name().to_uppercase()),
                (true, on),
                &look,
            );
            r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, text.name()));
            if r.clicked() {
                self.turn_to(shows);
            }
            lined.extend((i > 0).then_some(rect));
        }
        let name = song.map_or("", |s| &s.name);
        let words = (Text::SongPicked, Text::SongTab.name(), name);
        column::named(ui, column::inlay(ribbon, NAME), words, &look);
        let length: u32 = rows.iter().map(|r| r.bars).sum();
        let rect = column::inlay(ribbon, BARS);
        dial::face(ui.painter(), rect, (Text::Bars, &length.to_string()), &look);
        crate::screen::label(ui, rect, Text::Bars, &length.to_string());
        let (leaves, shown) = self.leaves(cx, rows.len());
        let any = !leaves.is_empty();
        for (i, (words, heard, enabled)) in leaves.into_iter().enumerate() {
            let (left, wide) = LEAVES;
            let rect = part(ribbon, (left + i as f32 * wide, wide));
            let at = (rect, Id::unique(("project leaf", i)));
            let on = i == shown;
            let r = black::switch(ui, at, (Text::ShowPads, &words), (enabled, on), &look);
            let label = Text::ShowPads.with(heard);
            r.widget_info(|| WidgetInfo::selected(Role::Button, enabled, on, &label));
            if r.clicked() {
                match (self.open, self.shows) {
                    (Some(_), _) => self.leaf = i,
                    (None, Shows::Patterns) => self.bank = i,
                    (None, _) => self.turn = i,
                }
            }
            lined.extend((i > 0).then_some(rect));
        }
        let [undo, redo] = column::history(cx, ui, column::ENDS, &look, asks);
        lined.extend(any.then_some(undo));
        lined.push(redo);
        black::parted(ui.painter(), &lined, tokens);
    }
}
