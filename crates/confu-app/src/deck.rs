//! PL-1's screen: the keys down its left and the page each brings up,
//! DECK, again for both decks, BROWSE and CUES. The deck does not play
//! yet, so the pages show an example track and only the keys work; the
//! words on a page join the table of strings as each comes to life. A
//! page is laid out on a screen of [`HIGH`]; a taller one stretches it
//! under its head.

use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};
use confu_widgets::vector::Icons;
use egui::epaint::CornerRadius;
use egui::{
    Align2, Color32, FontFamily, FontId, Id, Painter, Pos2, Rect, Shape, Stroke, TextureId, Ui,
    WidgetInfo, vec2,
};

use crate::asks::pressed;
use crate::chassis::Chassis;
use crate::transport::{Button, Tone, tile, transport_key};

mod wave;

use wave::Stands;

/// The height a page is laid out on, and its foot and sides there.
const HIGH: f32 = 381.0;
const FOOT: f32 = 369.0;
const LEFT: f32 = 136.0;
const RIGHT: f32 = 912.0;
/// Type: a page's title, its tempo, a deck's line, a row, a value and a
/// caption.
const TITLE: f32 = 20.0;
const TEMPO: f32 = 18.0;
const LINE: f32 = 15.0;
const ROW: f32 = 13.0;
const VALUE: f32 = 12.0;
const CAPTION: f32 = 11.0;
/// A beat close up, where a bar starts, and the playhead.
const BEAT: f32 = 47.5;
const BAR_AT: f32 = 259.5;
const PLAYHEAD: f32 = 524.0;
/// Where the example tracks' hot cues stand, and how much has played.
const CUES: [f32; 5] = [0.06, 0.25, 0.33, 0.45, 0.66];
const OTHER_CUES: [f32; 3] = [0.12, 0.5, 0.78];
const PLAYED: [f32; 2] = [0.38, 0.72];

/// What the screen shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Page {
    /// The deck's own track.
    #[default]
    Deck,
    /// Both decks' tracks on one playhead.
    Both,
    /// The tracks to load.
    Browse,
    /// The hot cues.
    Cues,
}

impl Page {
    /// The page the key for `to` brings up: DECK pressed again shows both
    /// decks, and once more its own.
    fn on_key(self, to: Self) -> Self {
        match (self, to) {
            (Self::Deck, Self::Deck) => Self::Both,
            _ => to,
        }
    }
}

/// How bright a page is while its track is only an example.
const EXAMPLE: f32 = 0.35;

/// Draws the screen of the player `number`, its page kept by its `slot`.
pub fn show(
    ui: &mut Ui,
    chassis: &Chassis,
    (tokens, icons): (&Tokens, &Icons),
    (slot, number): (usize, usize),
) {
    let id = Id::unique(("deck page", slot));
    let mut page: Page = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let keys = chassis.keys();
    for (i, (icon, text, to)) in [
        (&icons.wave, Text::DeckPage, Page::Deck),
        (&icons.list, Text::BrowsePage, Page::Browse),
        (&icons.flag, Text::CuesPage, Page::Cues),
    ]
    .into_iter()
    .enumerate()
    {
        let on = page == to || (to, page) == (Page::Deck, Page::Both);
        let key = Button {
            icon,
            text,
            on,
            tone: Tone::Glass,
        };
        let r = transport_key(ui, keys[i], i, &key, tokens);
        r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, text.name()));
        if pressed(ui, &r) {
            page = page.on_key(to);
            ui.data_mut(|d| d.insert_temp(id, page));
        }
    }
    let glass = chassis.glass();
    if !ui.is_rect_visible(chassis.screen) {
        return;
    }
    let last = keys.len() - 1;
    let [_, ink] = tile(ui.painter(), keys[last], last, (Tone::Red, false), tokens);
    let sans = FontId::new(66.0, FontFamily::Proportional);
    (ui.painter()).text(
        keys[last].center(),
        Align2::CENTER_CENTER,
        number,
        sans,
        ink,
    );
    crate::screen::label(ui, glass, Text::DeckScreen, Text::ExampleTrack.name());
    let bright = ui.painter().with_clip_rect(glass.intersect(ui.clip_rect()));
    let mut painter = bright.clone();
    painter.multiply_opacity(EXAMPLE);
    let mut pen = Pen {
        painter,
        corner: chassis.screen.min,
        stretch: (chassis.screen.height() - HIGH + FOOT) / FOOT,
        colours: wave::lookup(ui, tokens),
        tokens,
        number,
    };
    match page {
        Page::Deck => pen.deck(),
        Page::Both => pen.both(),
        Page::Browse => pen.browse(),
        Page::Cues => pen.cues(),
    }
    pen.painter = bright;
    pen.example();
}

/// Draws a page in its own points, from the screen's corner.
struct Pen<'a> {
    painter: Painter,
    corner: Pos2,
    /// How much taller than laid out a page is drawn.
    stretch: f32,
    colours: TextureId,
    tokens: &'a Tokens,
    number: usize,
}

impl Pen<'_> {
    /// Says over the page that nothing is loaded.
    fn example(&self) {
        let c = &self.tokens.colours;
        let words = Text::ExampleTrack.name();
        let middle = self.at((LEFT + RIGHT) / 2.0, FOOT / 2.0);
        let plate = Rect::from_center_size(middle, vec2(660.0, 48.0));
        self.plate(plate, c.screen_key_on, (words, TITLE, c.screen_key_on_ink));
    }

    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.corner + vec2(x, y * self.stretch)
    }

    fn rect(&self, x: [f32; 2], y: [f32; 2]) -> Rect {
        Rect::from_min_max(self.at(x[0], y[0]), self.at(x[1], y[1]))
    }

    /// A box of `size` with its left at `x` and its middle at `y`.
    fn chip(&self, x: f32, y: f32, size: [f32; 2]) -> Rect {
        let left = self.at(x, y);
        Rect::from_min_size(left - vec2(0.0, size[1] / 2.0), size.into())
    }

    fn text(&self, at: Pos2, stands: Align2, words: &str, size: f32, ink: Rgba) -> Rect {
        let font = FontId::new(size, FontFamily::Monospace);
        self.painter.text(at, stands, words, font, colour(ink))
    }

    /// Words from `x`, their middle at `y`.
    fn say(&self, x: f32, y: f32, words: &str, size: f32, ink: Rgba) -> Rect {
        self.text(self.at(x, y), Align2::LEFT_CENTER, words, size, ink)
    }

    /// Words up to `x`, their middle at `y`.
    fn say_to(&self, x: f32, y: f32, words: &str, size: f32, ink: Rgba) -> Rect {
        self.text(self.at(x, y), Align2::RIGHT_CENTER, words, size, ink)
    }

    /// A small dark, lit or coloured plate, its words in the middle.
    fn plate(&self, rect: Rect, face: Rgba, (words, size, ink): (&str, f32, Rgba)) {
        let fillet = (rect.height() / 3.6).min(8.0) as u8;
        self.painter.rect_filled(rect, corner(fillet), colour(face));
        self.text(rect.center(), Align2::CENTER_CENTER, words, size, ink);
    }

    /// A line down from `y[0]` to `y[1]`, `wide` across.
    fn down(&self, x: f32, y: [f32; 2], wide: f32, ink: Color32) {
        let line = [self.at(x, y[0]), self.at(x, y[1])];
        self.painter.line_segment(line, Stroke::new(wide, ink));
    }

    /// A white triangle pointing right: the deck plays.
    fn playing(&self, x: f32, y: f32) {
        let at = self.at(x, y);
        let points = vec![
            at + vec2(0.0, -6.5),
            at + vec2(10.0, 0.0),
            at + vec2(0.0, 6.5),
        ];
        let ink = colour(self.tokens.colours.screen_ink);
        (self.painter).add(Shape::convex_polygon(points, ink, Stroke::NONE));
    }

    /// The beats under a close wave, the first bar line called `bar`.
    fn grid(&self, y: [f32; 2], from: f32, bar: Option<u32>) {
        let ink = self.tokens.colours.milk_50;
        let (faint, tick) = (0.22, 0.6);
        let first = ((LEFT - from) / BEAT).ceil() as i32;
        for beat in first.. {
            let x = from + BEAT * beat as f32;
            if x > RIGHT {
                break;
            }
            let on_bar = beat % 4 == 0;
            if on_bar {
                self.down(x, y, 1.0, colour(ink).gamma_multiply(faint));
                if let Some(bar) = bar {
                    let name = (bar as i32 + beat / 4).to_string();
                    let grey = self.tokens.colours.grey_500;
                    self.say(x + 4.0, y[0] + 6.0, &name, CAPTION, grey);
                }
            }
            let foot = self.at(x, y[1]);
            let high = vec2(0.0, if on_bar { 6.0 } else { 4.0 });
            let ink = colour(ink).gamma_multiply(tick);
            (self.painter).line_segment([foot - high, foot], Stroke::new(1.0, ink));
        }
    }

    /// The fixed playhead of a close wave.
    fn playhead(&self, y: [f32; 2]) {
        let red = colour(self.tokens.speaker.led);
        self.down(PLAYHEAD, y, 2.0, red);
        for (y, by) in [(y[0], 6.0), (y[1], -6.0)] {
            let at = self.at(PLAYHEAD, y) - vec2(0.0, by / 2.0);
            let points = vec![
                at + vec2(-6.0, 0.0),
                at + vec2(6.0, 0.0),
                at + vec2(0.0, by),
            ];
            (self.painter).add(Shape::convex_polygon(points, red, Stroke::NONE));
        }
    }

    /// Hot cue B on a close wave.
    fn cue(&self, x: f32, y: [f32; 2], flag: f32) {
        let blue = self.tokens.deck.cue_b;
        self.down(x, y, 2.0, colour(blue));
        let ink = self.tokens.colours.screen;
        let rect = self.chip(x, flag, [13.0, 12.0]);
        self.plate(rect, blue, ("B", CAPTION, ink));
    }

    /// A close wave across `x`, its bar line at `from`.
    fn close(&self, x: [f32; 2], y: [f32; 2], from: f32, stabs: f32) {
        let place = (self.rect(x, y), Stands::Mirrored);
        wave::draw(&self.painter, self.colours, place, &|along| {
            wave::close((x[0] + along - from) / BEAT, stabs)
        });
    }

    /// A whole track across `x`: its wave, `played` of it veiled, and its
    /// hot cues, their flags at `flags`.
    fn whole(&self, x: [f32; 2], y: [f32; 2], stands: Stands, (which, flags): (usize, f32)) {
        let wide = x[1] - x[0];
        let place = (self.rect(x, y), stands);
        wave::draw(&self.painter, self.colours, place, &|along| {
            wave::whole(along / wide)
        });
        let head = x[0] + PLAYED[which] * wide;
        let veil = self.rect([x[0], head], y);
        (self.painter).rect_filled(veil, 0.0, colour(self.tokens.deck.veil));
        let cues: &[f32] = if which == 0 { &CUES } else { &OTHER_CUES };
        for (&t, ink) in cues.iter().zip(self.cue_inks()) {
            let at = x[0] + t * wide;
            self.down(at, [flags, y[1]], 1.5, colour(ink));
            let flag = Rect::from_min_size(self.at(at, flags), vec2(8.0, 8.0));
            self.painter.rect_filled(flag, corner(3), colour(ink));
        }
        let red = colour(self.tokens.speaker.led);
        self.down(head, [flags - 2.0, y[1] + 1.0], 2.0, red);
    }

    fn cue_inks(&self) -> [Rgba; 5] {
        let d = &self.tokens.deck;
        [d.cue_a, d.cue_b, d.cue_c, d.cue_d, d.cue_e]
    }

    /// The deck's own track: what it is, the other deck in step over it,
    /// close up on the playhead, and whole.
    fn deck(&self) {
        let c = &self.tokens.colours;
        let (ink, grey) = (c.screen_ink, c.grey_500);
        self.say(LEFT, 29.0, "Track Title · Artist", TITLE, ink);
        let time = self.say_to(RIGHT, 29.0, "−03:12.4", TITLE, ink);
        self.playing(time.left() - self.corner.x - 30.0, 29.0);
        self.say(LEFT, 63.0, "124.00", TEMPO, c.led);
        self.say(231.0, 65.0, "BPM", CAPTION, grey);
        self.say(299.0, 64.0, "+1.92%", LINE, ink);
        self.say(377.0, 65.0, "±8", CAPTION, grey);
        self.say(438.0, 64.0, "8A", LINE, ink);
        self.say(471.0, 65.0, "+0", CAPTION, grey);
        let lit = (c.screen_key_on, c.screen_key_on_ink);
        let lock = self.chip(532.0, 63.0, [81.0, 19.0]);
        self.plate(lock, lit.0, ("KEY LOCK", CAPTION, lit.1));
        self.say(658.0, 65.0, "B IN", CAPTION, grey);
        self.say(700.0, 64.0, "12", LINE, ink);

        let other = if self.number == 1 { "2" } else { "1" };
        self.say(LEFT, 106.0, other, LINE, c.milk_50);
        self.say(151.0, 107.0, "−1:48", CAPTION, grey);
        self.close([200.0, RIGHT], [86.0, 126.0], BAR_AT, 0.55);

        let y = [136.0, 288.0];
        let green = colour(self.tokens.deck.cue_c);
        let ends = [426.0, 616.0];
        let bed = self.rect(ends, y);
        (self.painter).rect_filled(bed, 0.0, green.gamma_multiply(0.16));
        self.grid(y, BAR_AT, Some(75));
        self.close([LEFT, RIGHT], y, BAR_AT, 1.0);
        for x in ends {
            self.down(x, y, 2.0, green);
        }
        let name = Rect::from_min_size(bed.left_bottom() - vec2(0.0, 16.0), vec2(58.0, 16.0));
        let cue_c = self.tokens.deck.cue_c;
        self.plate(name, cue_c, ("LOOP 4", CAPTION, c.screen));
        self.cue(758.5, y, 154.0);
        self.playhead(y);
        let whole = [LEFT, RIGHT];
        self.whole(whole, [302.0, FOOT], Stands::Mirrored, (0, 302.0));
    }

    /// Both decks on one playhead, their beats in line, and each whole.
    fn both(&self) {
        let c = &self.tokens.colours;
        let (ink, grey) = (c.screen_ink, c.grey_500);
        let lanes = [
            ("Track Title · Artist", "+1.92%", "8A", "−03:12.4", 75, 1.0),
            (
                "Other Track · Artist",
                "−0.64%",
                "9A",
                "−01:48.0",
                111,
                0.55,
            ),
        ];
        for (i, (title, tempo, key, left, bar, stabs)) in lanes.into_iter().enumerate() {
            let (top, name) = (16.0 + 146.0 * i as f32, (i + 1).to_string());
            let line = top + 12.0;
            let number = self.chip(LEFT, line, [26.0, 24.0]);
            self.plate(number, c.screen_key_fixed, (&name, LINE, c.milk_50));
            self.say(174.0, line, title, LINE, ink);
            self.say(507.0, line, "124.00", LINE, c.led);
            self.say(585.0, line + 1.0, "BPM", CAPTION, grey);
            self.say(641.0, line, tempo, LINE, ink);
            self.say(742.0, line, key, LINE, ink);
            let time = self.say_to(RIGHT, line, left, LINE, ink);
            self.playing(time.left() - self.corner.x - 20.0, line);

            let y = [top + 30.0, top + 142.0];
            self.grid(y, BAR_AT, Some(bar));
            self.close([LEFT, RIGHT], y, BAR_AT, stabs);
            if i == 0 {
                self.cue(758.5, y, y[0] + 18.0);
            }
            self.playhead(y);

            let half = LEFT + 394.0 * i as f32;
            let small = Rect::from_min_size(self.at(half, 314.0), vec2(18.0, 18.0));
            self.plate(small, c.screen_key_fixed, (&name, CAPTION, c.milk_50));
            let x = [half + 24.0, half + 382.0];
            self.whole(x, [324.0, FOOT], Stands::OnFloor, (i, 314.0));
        }
    }

    /// The tracks to load, and where they come from.
    fn browse(&self) {
        let c = &self.tokens.colours;
        let (ink, grey) = (c.screen_ink, c.grey_500);
        let lit = (colour(c.screen_key_on), c.screen_key_on_ink);
        self.say(LEFT, 29.0, "Collection", TITLE, ink);
        let search = self.chip(712.0, 31.0, [200.0, 30.0]);
        (self.painter).rect_filled(search, corner(8), colour(c.ink_800));
        let (glass, line) = (search.left_center() + vec2(16.0, -1.5), colour(grey));
        (self.painter).circle_stroke(glass, 5.0, Stroke::new(2.0, line));
        let handle = [glass + vec2(3.8, 3.8), glass + vec2(9.0, 9.0)];
        (self.painter).line_segment(handle, Stroke::new(2.5, line));
        self.say(746.0, 31.0, "search", ROW, grey);
        for (x, name) in [
            (246.0, "TITLE · ARTIST"),
            (500.0, "BPM"),
            (578.0, "KEY"),
            (640.0, "TIME"),
            (722.0, "SOURCES"),
        ] {
            self.say(x, 70.0, name, CAPTION, grey);
        }
        let tracks = [
            ("Track One · Artist", "124.0", "8A", "6:12", true),
            ("Second Song · Someone", "122.5", "9A", "5:48", true),
            ("Third Thing · Band", "128.0", "3B", "7:01", false),
            ("Fourth Tune · Duo", "124.0", "8B", "6:30", true),
            ("Fifth Track · DJ", "118.0", "1A", "4:55", false),
            ("Sixth Song · Crew", "126.0", "7A", "6:05", true),
            ("Seventh · Someone Else", "124.0", "5B", "5:40", false),
        ];
        let row = |i: usize| 96.0 + 38.0 * i as f32;
        for (i, (title, tempo, key, time, fits)) in tracks.into_iter().enumerate() {
            let (y, picked) = (row(i), i == 1);
            let words = if picked { lit.1 } else { ink };
            if picked {
                let bar = self.chip(LEFT, y, [560.0, 32.0]);
                self.painter.rect_filled(bar, corner(8), lit.0);
                let well = self.chip(142.0, y, [96.0, 26.0]);
                (self.painter).rect_filled(well, corner(6), colour(c.screen));
            }
            let strip = self.chip(146.0, y, [88.0, 18.0]);
            let from = 0.14 * i as f32;
            wave::draw(
                &self.painter,
                self.colours,
                (strip, Stands::Mirrored),
                &|along| wave::whole((from + along / strip.width()).fract()),
            );
            self.say(246.0, y, title, ROW, words);
            self.say(500.0, y, tempo, ROW, words);
            if fits {
                let dot = if picked { lit.1 } else { c.green_led };
                self.painter
                    .circle_filled(self.at(582.0, y), 4.0, colour(dot));
            }
            self.say(592.0, y, key, ROW, words);
            self.say(640.0, y, time, ROW, words);
        }
        let sources = [
            "COLLECTION",
            "PLAYLISTS ›",
            "USB 1",
            "FOLDERS",
            "HISTORY",
            "STREAMING",
        ];
        for (i, name) in sources.into_iter().enumerate() {
            let words = if i == 0 {
                let bar = self.chip(712.0, row(i), [200.0, 32.0]);
                self.painter.rect_filled(bar, corner(8), lit.0);
                lit.1
            } else {
                c.milk_200
            };
            self.say(724.0, row(i), name, VALUE, words);
        }
    }

    /// The hot cues, the wave round the one picked, and the keys that
    /// edit it.
    fn cues(&self) {
        let c = &self.tokens.colours;
        let (ink, grey) = (c.screen_ink, c.grey_500);
        let lit = (c.screen_key_on, c.screen_key_on_ink);
        self.say(LEFT, 29.0, "Cues · Track Title", TITLE, ink);
        let quant = self.chip(856.0, 30.5, [56.0, 19.0]);
        self.plate(quant, lit.0, ("QUANT", CAPTION, lit.1));
        let y = [58.0, 146.0];
        self.grid(y, 152.5, None);
        self.close([LEFT, RIGHT], y, 152.5, 1.0);
        self.cue(PLAYHEAD, y, 70.0);
        self.say(LEFT, 166.0, "HOT CUES A–H", CAPTION, grey);
        self.say(766.0, 166.0, "EDIT", CAPTION, grey);
        let set = [
            ("Intro", "0:16.0 · 9.1"),
            ("Drop", "0:48.3 · 25.1"),
            ("Break", "1:20.6 · 41.1"),
            ("Vocal", "2:09.1 · 65.1"),
            ("Outro", "3:14.5 · 97.1"),
        ];
        let row = |i: usize| {
            let top = 176.0 + 49.75 * i as f32;
            [top, top + 43.75]
        };
        let inks = self.cue_inks();
        for (i, letter) in ["A", "B", "C", "D", "E", "F", "G", "H"]
            .into_iter()
            .enumerate()
        {
            let x = LEFT + 310.0 * (i % 2) as f32;
            let cell = self.rect([x, x + 302.0], row(i / 2));
            let picked = i == 1;
            let face = if picked { lit.0 } else { c.ink_800 };
            (self.painter).rect_filled(cell, corner(8), colour(face));
            let chip =
                Rect::from_center_size(cell.left_center() + vec2(22.0, 0.0), [30.0; 2].into());
            let name_at = cell.left_center() + vec2(49.0, 0.0);
            let left = Align2::LEFT_CENTER;
            if let (Some((name, place)), Some(&own)) = (set.get(i), inks.get(i)) {
                self.plate(chip, own, (letter, LINE, c.screen));
                let words = if picked { lit.1 } else { ink };
                self.text(name_at, left, name, LINE, words);
                let end = cell.right_center() - vec2(12.0, -1.0);
                let place_ink = if picked { c.ink_600 } else { grey };
                self.text(end, Align2::RIGHT_CENTER, place, VALUE, place_ink);
            } else {
                self.plate(chip, c.ink_600, (letter, LINE, grey));
                self.text(name_at, left, "tap to set", ROW, grey);
            }
        }
        let edits = [
            "‹ BEAT", "BEAT ›", "‹ FINE", "FINE ›", "COLOUR", "NAME", "LOOP 4", "DELETE",
        ];
        for (i, name) in edits.into_iter().enumerate() {
            let x = 766.0 + 76.0 * (i % 2) as f32;
            let key = self.rect([x, x + 70.0], row(i / 2));
            self.plate(key, c.ink_800, (name, CAPTION, c.milk_200));
        }
    }
}

/// A plate's corners: small, and one round at the lower right.
fn corner(fillet: u8) -> CornerRadius {
    CornerRadius {
        nw: 2,
        ne: 2,
        sw: 2,
        se: fillet,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_deck_key_pressed_again_shows_both_decks() {
        let both = Page::Deck.on_key(Page::Deck);
        assert_eq!(both, Page::Both);
        assert_eq!(both.on_key(Page::Deck), Page::Deck);
        for page in [Page::Both, Page::Browse, Page::Cues] {
            assert_eq!(page.on_key(Page::Deck), Page::Deck);
            assert_eq!(page.on_key(Page::Browse), Page::Browse);
        }
    }
}
