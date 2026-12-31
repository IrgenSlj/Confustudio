//! PL-1's screen: the keys down its left and the page each brings up,
//! DECK, again for both decks, BROWSE and CUES. A page shows the take that
//! is loaded and where its deck is ([`Seen`]), and nothing it does not
//! know. A page is laid out on a screen of [`HIGH`]; a taller one stretches
//! it under its head.

use std::cell::RefCell;

use confu_assets::parts::{APART, Auto, WAYS, Way};
use confu_sdk::track::CUES;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};
use confu_widgets::vector::Icons;
use egui::epaint::{CornerRadius, StrokeKind};
use egui::{
    Align2, Color32, Context, FontFamily, FontId, Id, Painter, Pos2, Rect, Sense, Shape, Stroke,
    TextureId, Ui, WidgetInfo, vec2,
};

use crate::action::{Action, Ask};
use crate::asks::{Asks, pressed};
use crate::chassis::Chassis;
use crate::faces::{Aim, Part, Shown, State};
use crate::product::DECKS;
use crate::transport::{Button, Tone, tile, transport_key};

mod browse;
mod take;
mod wave;

pub(crate) use take::{Place, Seen, Take};
use wave::Stands;

/// The height a page is laid out on, and its foot and sides there.
const HIGH: f32 = 381.0;
const FOOT: f32 = 369.0;
const LEFT: f32 = 136.0;
const RIGHT: f32 = 912.0;
/// Type: a page's title, its tempo, a deck's line, a row and a caption.
const TITLE: f32 = 20.0;
const TEMPO: f32 = 18.0;
const LINE: f32 = 15.0;
const ROW: f32 = 13.0;
const CAPTION: f32 = 11.0;
/// The playhead close up, and points a second there for a column a point.
const PLAYHEAD: f32 = 524.0;
const COLUMNS: f32 = 96.0;
/// Seconds that a deck waits for its sound before the screen says so.
const SOON: f32 = 0.3;
/// The hot cues' letters.
const LETTERS: [&str; CUES - 1] = ["A", "B", "C", "D", "E", "F", "G", "H"];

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

/// Where the screen of the player in `slot` keeps its page.
fn page_of(slot: usize) -> Id {
    Id::unique(("deck page", slot))
}

/// Brings up the CUES page of the player in `slot`.
pub(crate) fn show_cues(ctx: &Context, slot: usize) {
    ctx.data_mut(|d| d.insert_temp(page_of(slot), Page::Cues));
    ctx.request_repaint();
}

/// Draws the screen of the player `number`, its page kept by its `slot`; what
/// a finger picks is `larger` where the console is small.
pub fn show(
    ui: &mut Ui,
    chassis: &Chassis,
    (tokens, icons): (&Tokens, &Icons),
    (slot, number, larger): (usize, usize, f32),
    seen: &Seen,
    faces: &mut State,
    asks: &mut Asks,
) {
    let id = page_of(slot);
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
    if !seen.listed {
        asks.actions.push(Action::Page(Ask::Library));
    }
    let own = &seen.takes[slot];
    if (seen.takes.iter().flatten()).any(|(_, place)| place.playing) {
        ui.ctx().request_repaint();
    }
    let glass = chassis.glass();
    if !ui.is_rect_visible(chassis.screen) {
        return;
    }
    let last = keys.len() - 1;
    let ink = tile(
        ui.painter(),
        keys[last],
        last,
        (Tone::Red, false, false),
        tokens,
    );
    let sans = FontId::new(66.0, FontFamily::Proportional);
    (ui.painter()).text(
        keys[last].center(),
        Align2::CENTER_CENTER,
        number,
        sans,
        ink,
    );
    let pen = Pen {
        painter: ui.painter().with_clip_rect(glass.intersect(ui.clip_rect())),
        corner: chassis.screen.min,
        stretch: (chassis.screen.height() - HIGH + FOOT) / FOOT,
        colours: wave::lookup(ui, tokens),
        tokens,
        seen,
        second: faces.second(slot),
        aims: core::array::from_fn(|deck| faces.aims(slot, deck)),
        now_ms: ui.input(|i| i.time) * 1000.0,
        shown: RefCell::default(),
        waits: core::array::from_fn(|deck| {
            let waits = (seen.takes[deck].as_ref()).is_some_and(|(_, place)| place.waits);
            let id = id.with(("waits", deck));
            ui.ctx().animate_bool_with_time(id, waits, SOON) == 1.0
        }),
    };
    let mut said = match own {
        Some((take, _)) => take.sample.name.clone(),
        None => Text::NoTake.name().to_owned(),
    };
    match own {
        Some((_, place)) if page == Page::Cues => {
            for (letter, at, _) in pen.hot(place) {
                said.extend([" · ", letter, " ", &time(at)]);
            }
        }
        Some((take, _)) => {
            if let Some(length) = take.seconds() {
                said.extend([" · ", &time(length)]);
            }
        }
        None => {}
    }
    if pen.waits[slot] {
        said.extend([" · ", Text::Loading.name()]);
    }
    crate::screen::label(ui, glass, Text::DeckScreen, &said);
    if page == Page::Browse {
        let take = own.as_ref().map(|(take, _)| *take);
        pen.browse(ui, (id, slot, larger), take, &mut asks.actions);
        return;
    }
    let load = match (page, own) {
        (Page::Deck, Some((take, place))) => {
            pen.deck(slot, take, place);
            false
        }
        (Page::Both, _) => {
            pen.both(number);
            false
        }
        (Page::Cues, Some((take, place))) => {
            pen.cues(slot, take, place);
            pen.auto(ui, (id, slot), place.auto, &mut asks.actions);
            false
        }
        _ => {
            let at = pen.at((LEFT + RIGHT) / 2.0, 140.0);
            let ink = tokens.colours.screen_ink;
            pen.text(at, Align2::CENTER_CENTER, Text::NoTake.name(), LINE, ink);
            true
        }
    };
    let shown = pen.shown.take();
    pen.nearer(ui, id.with("near"), &shown, faces.nearness(slot));
    faces.waves(slot, &shown, asks);
    if load {
        let middle = pen.at((LEFT + RIGHT) / 2.0, 200.0);
        let rect = Rect::from_center_size(middle, vec2(220.0, 48.0));
        let r = ui.interact(rect, id.with("load"), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, Text::LoadTake.name()));
        let c = &tokens.colours;
        let word = Text::LoadTake.name().to_uppercase();
        pen.plate(rect, c.screen_key_on, (&word, LINE, c.screen_key_on_ink));
        if pressed(ui, &r) {
            asks.actions.push(Action::LoadTake(slot, Ask::Take));
        }
    }
}

/// `seconds` as minutes, seconds and tenths.
fn time(seconds: f64) -> String {
    let tenths = (10.0 * seconds.max(0.0)) as u32;
    let (minutes, tenths) = (tenths / 600, tenths % 600);
    format!("{minutes:02}:{:02}.{}", tenths / 10, tenths % 10)
}

fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// Draws a page in its own points, from the screen's corner.
struct Pen<'a> {
    painter: Painter,
    corner: Pos2,
    /// How much taller than laid out a page is drawn.
    stretch: f32,
    colours: TextureId,
    tokens: &'a Tokens,
    seen: &'a Seen<'a>,
    /// Points a second close up.
    second: f32,
    /// Where fingers are about to jump on the decks' whole waves.
    aims: [Option<Aim>; DECKS as usize],
    now_ms: f64,
    /// The waves it drew.
    shown: RefCell<Vec<Shown>>,
    /// The decks that wait for their sound.
    waits: [bool; DECKS as usize],
}

impl Pen<'_> {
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
        self.painter
            .text(at, stands, words, mono(size), colour(ink))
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

    /// The hot cues that are set: their letters, places and colours.
    fn hot(&self, place: &Place) -> impl Iterator<Item = (&'static str, f64, Rgba)> {
        let d = &self.tokens.deck;
        let inks = [
            d.cue_a, d.cue_b, d.cue_c, d.cue_d, d.cue_e, d.cue_f, d.cue_g, d.cue_h,
        ];
        let cues = place.cues;
        (LETTERS.into_iter().zip(inks).enumerate())
            .filter_map(move |(i, (letter, ink))| Some((letter, cues[i + 1]?, ink)))
    }

    /// A wave of the player `deck` is in `rect`, for fingers.
    fn shows(&self, deck: usize, part: Part, rect: Rect) {
        self.shown.borrow_mut().push(Shown { deck, part, rect });
    }

    /// The take of the player `deck` close up, on the playhead: its loop, its
    /// wave and its cues.
    fn close(&self, deck: usize, y: [f32; 2], take: &Take, place: &Place) {
        let second = self.second;
        let at = |x: f32| place.at + f64::from((x - PLAYHEAD) / second);
        let x = |seconds: f64| PLAYHEAD + (seconds - place.at) as f32 * second;
        let green = self.tokens.deck.cue_c;
        let looped = place.round.map(|[from, length]| {
            let ends = [x(from), x(from + length)];
            let bed = self.rect(ends.map(|x| x.clamp(LEFT, RIGHT)), y);
            let face = colour(green).gamma_multiply(0.16);
            self.painter.rect_filled(bed, 0.0, face);
            (ends, bed, length)
        });
        let wide = (self.rect([LEFT, RIGHT], y), Stands::Mirrored);
        self.shows(deck, Part::Close, wide.0);
        let few = (COLUMNS / second).max(1.0) as usize;
        wave::draw(&self.painter, self.colours, wide, &|along| {
            take.at(at(LEFT + along), few)
        });
        let shows = |x: &f32| (LEFT..=RIGHT).contains(x);
        let grey = self.tokens.colours.grey_500;
        for (beat, bar) in take.beats(at(LEFT), at(RIGHT)) {
            let x = x(beat);
            let up = if bar.is_some() { 6.0 } else { 4.0 };
            self.down(x, [y[1] - up, y[1]], 1.0, colour(grey));
            if let Some(bar) = bar {
                self.down(x, y, 1.0, colour(grey).gamma_multiply(0.4));
                self.say(x + 5.0, y[0] + 6.0, &bar.to_string(), CAPTION, grey);
            }
        }
        if let Some((ends, bed, length)) = looped {
            for x in ends.into_iter().filter(shows) {
                self.down(x, y, 2.0, colour(green));
            }
            let beats = length / place.beat.unwrap_or(self.seen.beat);
            let words = match (beats - beats.round()).abs() < 0.02 {
                true => format!("{} {}", Text::Loop.name().to_uppercase(), beats.round()),
                false => Text::Loop.name().to_uppercase(),
            };
            let name = Rect::from_min_size(bed.left_bottom() - vec2(0.0, 16.0), vec2(58.0, 16.0));
            self.plate(name, green, (&words, CAPTION, self.tokens.colours.screen));
        }
        for (letter, cue, ink) in self.hot(place) {
            let x = x(cue);
            if shows(&x) {
                self.down(x, y, 2.0, colour(ink));
                let flag = self.chip(x, y[0] + 18.0, [13.0, 12.0]);
                self.plate(flag, ink, (letter, CAPTION, self.tokens.colours.screen));
            }
        }
        self.playhead(y);
    }

    /// The whole take of the player `deck` across `x`: its wave, what has
    /// played of it veiled, its hot cues and where a finger is to jump.
    fn whole(
        &self,
        deck: usize,
        x: [f32; 2],
        y: [f32; 2],
        stands: Stands,
        (take, place): (&Take, &Place),
    ) {
        let wide = x[1] - x[0];
        let box_ = (self.rect(x, y), stands);
        wave::draw(&self.painter, self.colours, box_, &|along| {
            take.along(along / wide)
        });
        let Some(length) = take.seconds() else {
            return;
        };
        let at = |seconds: f64| x[0] + (seconds / length) as f32 * wide;
        let head = at(place.at);
        let veil = self.rect([x[0], head], y);
        (self.painter).rect_filled(veil, 0.0, colour(self.tokens.deck.veil));
        for (_, cue, ink) in self.hot(place) {
            self.down(at(cue), y, 1.5, colour(ink));
            let flag = Rect::from_min_size(self.at(at(cue), y[0]), vec2(8.0, 8.0));
            self.painter.rect_filled(flag, corner(3), colour(ink));
        }
        let red = colour(self.tokens.speaker.led);
        self.down(head, [y[0] - 2.0, y[1] + 1.0], 2.0, red);
        let (frames, air) = (take.frames(), place.playing && place.air);
        let rect = self.rect(x, y);
        if let Some(aim) = self.aims[deck] {
            // On a dark bed, as the wave is as light as the mark.
            let c = &self.tokens.colours;
            let to = x[0] + aim.along(rect) * wide;
            let up = y[1] - aim.grown(air, self.now_ms) * (y[1] - y[0]);
            self.down(to, y, 9.0, colour(c.screen));
            self.down(to, [up, y[1]], 3.0, colour(c.screen_ink));
        }
        self.shows(deck, Part::Whole { frames, air }, rect);
    }

    /// The keys, the mouse's wheel and assistive tools bring the waves `shown`
    /// close up nearer, `near` being the step they are on and how many there
    /// are.
    fn nearer(&self, ui: &Ui, id: Id, shown: &[Shown], (near, steps): (&mut usize, usize)) {
        let close = shown.iter().filter(|s| s.part == Part::Close);
        let Some(rect) = close.map(|s| s.rect).reduce(Rect::union) else {
            return;
        };
        let across = ((RIGHT - LEFT) / self.second).round();
        let said = Text::SecondsAcross.with(across);
        let name = Text::WavesNear.name();
        if let Some(to) = crate::faces::stepped(ui, (id, rect), (name, &said), (*near, steps)) {
            *near = to;
            ui.ctx().request_repaint();
        }
        if ui.memory(|m| m.has_focus(id)) {
            let ink = colour(self.tokens.colours.focus_led);
            let stroke = Stroke::new(self.tokens.sizes.stroke_bold, ink);
            (self.painter).rect_stroke(rect, 4, stroke, StrokeKind::Inside);
        }
    }

    /// A take's name from `x`, as much as fits before `to`.
    fn title(&self, x: [f32; 2], y: f32, take: &Take, size: f32, ink: Rgba) {
        let mut painter = self.painter.clone();
        let room =
            Rect::from_x_y_ranges(self.at(x[0], y).x..=self.at(x[1], y).x, f32::MIN..=f32::MAX);
        painter.set_clip_rect(painter.clip_rect().intersect(room));
        let font = mono(size);
        let left = Align2::LEFT_CENTER;
        painter.text(self.at(x[0], y), left, &take.sample.name, font, colour(ink));
    }

    /// The time left up to the right edge of the player `id`, and a triangle
    /// while it plays, or that it waits; where they start.
    fn left(&self, id: usize, y: f32, (take, place): (&Take, &Place), size: f32) -> f32 {
        let ink = self.tokens.colours.screen_ink;
        let left =
            (take.seconds()).map_or_else(String::new, |s| format!("−{}", time(s - place.at)));
        let from = self.say_to(RIGHT, y, &left, size, ink).left() - self.corner.x - 30.0;
        if self.waits[id] {
            let words = Text::Loading.name().to_uppercase();
            let led = self.tokens.colours.led;
            let said = self.say_to(from + 14.0, y, &words, CAPTION, led);
            return said.left() - self.corner.x - 10.0;
        }
        if place.playing {
            self.playing(from, y);
        }
        from - 10.0
    }

    /// The deck's take: what it is, close up on the playhead, and whole.
    fn deck(&self, id: usize, take: &Take, place: &Place) {
        let c = &self.tokens.colours;
        let (ink, grey) = (c.screen_ink, c.grey_500);
        let room = self.left(id, 29.0, (take, place), TITLE);
        self.title([LEFT, room], 29.0, take, TITLE, ink);
        let bpm = tempo(place.beat, place.speed.into(), 2);
        let bpm = self.say(LEFT, 63.0, &bpm, TEMPO, c.led).right() - self.corner.x;
        self.say(bpm + 12.0, 65.0, "BPM", CAPTION, grey);
        let by = self.say(299.0, 64.0, &change(place.speed), LINE, ink);
        self.say(
            by.right() - self.corner.x + 12.0,
            65.0,
            place.range,
            CAPTION,
            grey,
        );
        self.say_to(RIGHT, 64.0, &time(place.at), LINE, grey);
        self.close(id, [86.0, 288.0], take, place);
        let whole = Stands::Mirrored;
        self.whole(id, [LEFT, RIGHT], [302.0, FOOT], whole, (take, place));
    }

    /// Both decks, each on its playhead and whole. A take plays on one
    /// player so far, `number`.
    fn both(&self, number: usize) {
        let c = &self.tokens.colours;
        // Players 1 and 2, or 3 and 4.
        let first = (number - 1) & !1;
        for i in 0..2 {
            let (top, name) = (16.0 + 146.0 * i as f32, (first + i + 1).to_string());
            let line = top + 12.0;
            let chip = self.chip(LEFT, line, [26.0, 24.0]);
            self.plate(chip, c.screen_key_fixed, (&name, LINE, c.milk_50));
            let half = LEFT + 394.0 * i as f32;
            let small = Rect::from_min_size(self.at(half, 314.0), vec2(18.0, 18.0));
            self.plate(small, c.screen_key_fixed, (&name, CAPTION, c.milk_50));
            let own = (self.seen.order[first + i])
                .and_then(|id| Some((id, self.seen.takes[id].as_ref()?)));
            let Some((id, (take, place))) = own else {
                self.say(174.0, line, Text::NoTake.name(), LINE, c.grey_500);
                continue;
            };
            let room = self.left(id, line, (take, place), LINE);
            let words = change(place.speed);
            let by = self.say_to(room - 12.0, line, &words, LINE, c.screen_ink);
            let by = by.left() - self.corner.x - 20.0;
            let unit = self.say_to(by, line + 1.0, "BPM", CAPTION, c.grey_500);
            let bpm = tempo(place.beat, place.speed.into(), 2);
            let bpm = self.say_to(unit.left() - self.corner.x - 8.0, line, &bpm, LINE, c.led);
            let room = bpm.left() - self.corner.x - 12.0;
            self.title([174.0, room], line, take, LINE, c.screen_ink);
            self.close(id, [top + 30.0, top + 142.0], take, place);
            let x = [half + 24.0, half + 382.0];
            self.whole(id, x, [324.0, FOOT], Stands::OnFloor, (take, place));
        }
    }

    /// The take close up, and where its hot cues stand.
    fn cues(&self, id: usize, take: &Take, place: &Place) {
        let c = &self.tokens.colours;
        let (ink, grey) = (c.screen_ink, c.grey_500);
        let room = self.left(id, 29.0, (take, place), TITLE);
        self.title([LEFT, room], 29.0, take, TITLE, ink);
        self.close(id, [58.0, 146.0], take, place);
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
        }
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

/// The beats a minute at `speed` of a take whose own last `beat` seconds.
pub(crate) fn tempo(beat: Option<f64>, speed: f64, places: usize) -> String {
    match beat {
        Some(beat) => format!("{:.places$}", 60.0 / beat * speed),
        None => format!("---.{:-<places$}", ""),
    }
}

/// How far `speed` is from the take's own.
pub(crate) fn change(speed: f32) -> String {
    let percent = 100.0 * (speed - 1.0);
    let sign = if percent < -0.004 { "−" } else { "+" };
    format!("{sign}{:.2}%", percent.abs())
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
    fn pl1_screen_a_time_and_a_tempo_read_as_printed() {
        assert_eq!(
            [time(0.0), time(192.49), time(-1.0)],
            ["00:00.0", "03:12.4", "00:00.0"]
        );
        assert_eq!(
            [1.0, 1.0192, 0.92].map(change),
            ["+0.00%", "+1.92%", "−8.00%"]
        );
        assert_eq!(
            [tempo(Some(0.5), 1.0192, 2), tempo(Some(0.5), 1.0, 1)],
            ["122.30", "120.0"]
        );
        assert_eq!(
            [tempo(None, 1.0, 2), tempo(None, 1.0, 1)],
            ["---.--", "---.-"]
        );
    }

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
