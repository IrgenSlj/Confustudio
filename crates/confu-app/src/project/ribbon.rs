//! The ribbon over the pads: what they hold, the song's name and length,
//! the sixteens there are of it, and undo and redo.

use egui::{FontFamily, pos2, vec2};

use super::*;
use crate::bar::word;
use crate::{dial, fonts};

/// The parts' left edges and widths on a ribbon this wide.
const WIDE: f32 = 916.1;
const TABS: [(f32, f32); 3] = [(0.0, 102.1), (102.1, 72.0), (174.1, 65.3)];
const NAME: (f32, f32) = (242.8, 154.4);
const BARS: (f32, f32) = (400.4, 62.8);
const LEAVES: (f32, f32) = (466.5, 67.2);
const ENDS: [(f32, f32); 2] = [(735.5, 90.3), (825.8, 90.3)];
/// The caption over the song's name, both from the left; and their sizes.
const IN: f32 = 10.0;
const CAPTION: (f32, f32) = (12.0, 10.0);
const VALUE: (f32, f32) = (34.0, 16.0);

/// Where a part lies on `ribbon`.
fn part(ribbon: Rect, (left, wide): (f32, f32)) -> Rect {
    let unit = ribbon.width() / WIDE;
    let left = ribbon.left() + left * unit;
    Rect::from_x_y_ranges(left..=left + wide * unit, ribbon.y_range())
}

/// Its two keys at the right.
pub(super) fn ends(ribbon: Rect) -> [Rect; 2] {
    ENDS.map(|end| part(ribbon, end))
}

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
        let screen = |at| part(ribbon, at).shrink2(vec2(0.0, 3.0));
        named(ui, screen(NAME), song.map_or("", |s| &s.name), &look);
        let length: u32 = rows.iter().map(|r| r.bars).sum();
        let rect = screen(BARS);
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
        // The dot display has an Undo and a Redo of its own for assistive
        // tools, so these are named apart.
        let history = session.history();
        for (rect, (text, says, enabled, action)) in ends(ribbon).into_iter().zip([
            (Text::UndoEdit, "UNDO", history.can_undo(), Action::Undo),
            (Text::RedoEdit, "REDO", history.can_redo(), Action::Redo),
        ]) {
            let at = (rect, Id::unique("project").with(text));
            if black::key(ui, at, (text, says), enabled, &look).clicked() {
                asks.actions.push(action);
            }
            lined.extend((any || text == Text::RedoEdit).then_some(rect));
        }
        black::parted(ui.painter(), &lined, tokens);
    }
}

/// The small screen with the song's `name`.
fn named(ui: &Ui, rect: Rect, name: &str, look: &Look<'_>) {
    let tokens = look.tokens;
    let c = &tokens.colours;
    let shadow = &tokens.shadows.screen;
    paint::rounded_box(ui.painter(), rect, dial::corners(look), c.screen, shadow);
    crate::screen::label(ui, rect, Text::SongPicked, name);
    let painter = ui.painter_at(rect.shrink2(vec2(IN, 0.0)));
    let tall = rect.height() / 50.0;
    let display = FontFamily::Name(fonts::DISPLAY.into());
    let caption = Text::SongTab.name().to_uppercase();
    let ink = colour(c.screen_ink);
    let lines = [
        (caption.as_str(), display, CAPTION),
        (name, FontFamily::Monospace, VALUE),
    ];
    for (words, family, (middle, size)) in lines {
        let galley = painter.layout_job(word(words, family, size, 0.0, ink));
        let at = pos2(rect.left() + IN, rect.top() + middle * tall);
        painter.galley(at - vec2(0.0, galley.size().y / 2.0), galley, ink);
    }
}
