//! The set's bar: a paper tape on the console's top edge for each kind in
//! the set, or on each console where all of them show, and the questions
//! they ask.

use std::sync::Arc;

use egui::epaint::{Mesh, PathShape, TextShape};
use egui::{
    Color32, CornerRadius, EventFilter, Id, Key, Modifiers, Order, Painter, PointerButton, Pos2,
    Rangef, Rect, Response, Role, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};

use crate::action::Action;
use crate::asks::DOUBLE_TAP_MS;
use crate::asks::{Asks, pressed, tip};
use crate::chassis::PAD;
use crate::order;
use crate::pull::{self, Pull, State};
use crate::set::{Change, DECKS, Kind, Product, Set};
use crate::setup::{Console, Setup};
use crate::side;
use crate::stage::{DEVICE, TAPE as TALL, larger};
use crate::view::Bench;
use crate::wheel;

/// The room between two tapes, in points of the console they stand on, as
/// are the measures below.
const GAP: f32 = 15.5;
/// From a tape's left end: its grip's middle, its band, its icon's middle
/// and its name.
const GRIP: f32 = 14.5;
const BAND: f32 = 30.0;
const ICON: f32 = 53.0;
const WORDS: f32 = 70.0;
/// The band's size, the icon's and the grip's sides, and the name's.
const BAND_SIZE: Vec2 = vec2(6.0, 17.0);
const ICON_SIZE: f32 = 14.0;
const GRIP_SIZE: f32 = 19.0;
pub(crate) const NAME: f32 = 15.5;
/// From the name to the cross's middle and from there to the end, or to
/// the end of a tape without a cross.
const CROSS: [f32; 2] = [20.0, 18.0];
const END: f32 = 14.5;
/// The plus's width, and a cropped row's fading end.
const PLUS: f32 = 40.0;
const FADE: f32 = 26.0;
/// How far a tape goes on behind the console, in the row's points: past
/// what its tilt lifts.
const TUCK: f32 = 6.0;
/// How much of the paper covers what is under it.
const SHEER: f32 = 0.84;

/// The first key of the consoles' own tapes, past those of the kinds.
const OWN: u8 = 8;

/// The key of the own tape of the console in `tab`.
fn own(set: &Set, tab: u8) -> u8 {
    OWN + set.id_at(tab)
}

/// The finger on the tape of `key`, by its paper or its grip.
fn pulled(ui: &Ui, key: u8) -> Option<Pull> {
    ["tab", "grip"]
        .iter()
        .find_map(|name| pull::on(ui, part(name, key)))
}

/// `bench` while a finger carries a console along the row by its tape.
pub(crate) fn carried(ui: &Ui, bench: Bench) -> Bench {
    let Some(setup) = bench.setup.filter(|s| !s.is_pair()) else {
        return bench;
    };
    let held = setup.consoles().iter().find_map(|c| {
        let pull = pulled(ui, own(&bench.set, c.tab))?;
        (pull.slides && pull.state != State::Cancelled).then_some((c.tab, pull.gone.x))
    });
    let Some((tab, gone)) = held else {
        return bench;
    };
    let setup = setup.carry(tab, gone);
    Bench {
        setup: Some(setup),
        device: setup.picked(bench.set.on()).rect(bench.room),
        ..bench
    }
}

/// The set's bar: a tape for each kind of console the set has, centred on
/// the console as a row, and a plus at its right end while there is room. A tape names the
/// console of its kind on show, or the last that was, and shows it; its
/// band is red while that is on the bench. A grip at its left end takes it
/// to another place in the row, and a cross at its right end takes its
/// deck away while another stays, once it is asked and answers. Over a
/// pair, two of a kind side by side, their tape names both.
///
/// The row is never wider than a console: past that it is cropped, fades
/// out where it goes on and slides under a finger or the wheel. Which
/// console is on the bench never moves it.
///
/// Where the whole set shows, each console has its own tape in its middle
/// and a plus beside it, and the tape takes its console along the row.
pub fn bar(ui: &Ui, tokens: &Tokens, bench: Bench, asks: &mut Asks) {
    let id = Id::unique("set bar");
    let look = Look {
        tokens,
        point: 1.0 / bench.scale,
        unit: larger(bench.scale),
    };
    let asking: Asking = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let mut told = Told::default();
    match bench.setup {
        Some(setup) if !setup.is_pair() => {
            for console in setup.drawn() {
                over(
                    ui,
                    (&bench.set, setup),
                    *console,
                    bench.room,
                    (asking, look),
                    &mut told,
                );
            }
        }
        setup => row(
            ui,
            id,
            bench,
            (setup.is_some(), asking),
            look,
            (asks, &mut told),
        ),
    }
    // A question stands until it is answered or a finger lands elsewhere.
    let elsewhere = ui.input(|i| {
        i.pointer.any_pressed()
            && (i.pointer.press_origin()).is_some_and(|at| !told.kept.contains(at))
    });
    let next = told.next.unwrap_or(if told.picked.is_some() || elsewhere {
        Asking::Nothing
    } else {
        asking
    });
    ui.data_mut(|d| d.insert_temp(id, next));
    asks.actions.extend(told.picked.map(Action::Set));
}

/// What the bar was told this frame.
struct Told {
    /// Where a finger leaves the question standing.
    kept: Rect,
    next: Option<Asking>,
    picked: Option<Change>,
}

impl Default for Told {
    fn default() -> Self {
        Self {
            kept: Rect::NOTHING,
            next: None,
            picked: None,
        }
    }
}

/// An area of the bar's over the room it takes a finger in. It takes clicks
/// over its whole size from its corner: it starts where the fingers' reach
/// does, or it would hang down over the head. Its first frame has no size
/// yet, and egui would guess a large one.
fn area(ui: &Ui, id: Id, taken: Rect, add: impl FnOnce(&mut Ui)) {
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(taken.min)
        .default_size(taken.size())
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.expand_to_include_rect(taken);
            add(ui);
        });
}

/// The tape of one `console` of several, in its middle on its top edge,
/// and the plus beside it.
fn over(
    ui: &Ui,
    (set, setup): (&Set, Setup),
    console: Console,
    room: Rect,
    (asking, look): (Asking, Look),
    told: &mut Told,
) {
    let tab = console.tab;
    let tape = Tape::of(set, tab, own(set, tab), Change::Show(tab));
    let foot = console.rect(room).center_top();
    let size = vec2(width(ui.painter(), &tape, look.point), TALL) * look.unit;
    let place = Rect::from_min_size(foot - vec2(size.x / 2.0, size.y), size);
    let plus = (set.decks().len() < usize::from(DECKS)).then(|| {
        let left = place.right() + GAP / 2.0 * look.unit;
        Rect::from_min_size(pos2(left, place.top()), vec2(PLUS * look.unit, size.y))
    });
    let taken = look.reach(ui, plus.map_or(place, |plus| place.union(plus)));
    area(ui, Id::unique(("set bar", tape.key)), taken, |ui| {
        let by = hold(ui, place, &tape, (asking, look), told);
        let to = pulled(ui, tape.key).filter(|p| p.slides && p.state == State::Dropped);
        // Carried, the row stands in its new order already.
        let at = (setup.consoles().iter()).position(|c| c.tab == tab);
        let at = at.unwrap_or_default();
        let to = to.map(|_| at).or_else(|| {
            let last = setup.consoles().len() - 1;
            by.and_then(|by| arrow(at, by, last))
        });
        if let Some(to) = to {
            told.picked = Some(Change::Move(tab, to as u8));
        }
        if let Some(rect) = plus {
            let name = Text::AddBeside.with(&tape.name);
            let add = |product| Change::Beside(product, tab);
            adds(ui, rect, (&name, tape.key), (asking, look), add, told);
        }
    });
}

/// The place `by` one on from `at`, up to `last`.
fn arrow(at: usize, by: i32, last: usize) -> Option<usize> {
    let to = at.saturating_add_signed(by as isize).min(last);
    (to != at).then_some(to)
}

/// The tapes of the kinds as a row on the top edge of the console, or of
/// two of a kind, and at the console's right end a plus while there is
/// room, which stays while the tapes slide past it.
fn row(
    ui: &Ui,
    id: Id,
    bench: Bench,
    (pair, asking): (bool, Asking),
    look: Look,
    (asks, told): (&mut Asks, &mut Told),
) {
    let (set, unit) = (&bench.set, look.unit);
    let space = look.tokens.sizes.space_2 * look.point;
    let screen = ui.ctx().content_rect();
    let tapes = tapes(set, pair);
    let plus = set.decks().len() < usize::from(DECKS);
    let widths: Vec<f32> = (tapes.iter())
        .map(|t| width(ui.painter(), t, look.point))
        .collect();
    let across = widths.iter().sum::<f32>() + GAP * (widths.len() - 1) as f32;
    // As wide as the widest console, whichever is on the bench.
    let whole = DEVICE.x.min(screen.width() - 2.0 * space);
    let foot = bench.room.center_top();
    let half = whole / 2.0 + space;
    let x = (foot.x).clamp(
        screen.left() + half,
        (screen.right() - half).max(screen.left() + half),
    );
    let tall = TALL * unit;
    let whole = Rect::from_min_size(pos2(x - whole / 2.0, foot.y - tall), vec2(whole, tall));
    let end = plus.then(|| whole.with_min_x(whole.right() - PLUS * unit));
    let most = end.map_or(whole, |end| whole.with_max_x(end.left() - GAP * unit));
    // In the console's middle, or as near as the plus lets them.
    let wide = (across * unit).min(most.width());
    let left = (x - wide / 2.0).min(most.right() - wide);
    let row = Rect::from_min_size(pos2(left, most.top()), vec2(wide, tall));
    let taken = look.reach(ui, row);
    area(ui, id, taken.union(end.unwrap_or(row)), |ui| {
        let past = across * unit - wide;
        let slid = if past > 0.0 {
            slid(ui, taken, past / unit, look, asks)
        } else {
            0.0
        };
        let mut left = row.left() - past / 2.0 - slid * unit;
        let places: Vec<Rect> = (widths.iter())
            .map(|w| {
                let size = vec2(w * unit, row.height());
                let place = Rect::from_min_size(pos2(left, row.top()), size);
                left = place.right() + GAP * unit;
                place
            })
            .collect();
        // Cropped at the sides alone: a tape is stuck on aslant.
        let crop = if past > 0.0 {
            Rect::everything_right_of(row.left()).with_max_x(row.right())
        } else {
            Rect::EVERYTHING
        };
        ui.set_clip_rect(crop);
        for (at, (tape, &rect)) in tapes.iter().zip(&places).enumerate() {
            let to = hold(ui, rect, tape, (asking, look), told)
                .and_then(|by| arrow(at, by, tapes.len() - 1))
                .or_else(|| dropped(ui, tape.key, (at, &places)));
            if let Some(to) = to {
                told.picked = Some(Change::Tape(tape.kind, to as u8));
            }
        }
        if past > 0.0 {
            fade(ui, row, (past / unit, slid), look);
            ui.set_clip_rect(Rect::EVERYTHING);
            let keys = tapes.iter().map(|t| t.key);
            bring(ui, keys.zip(&places), row, (past / unit, look));
        }
        if let Some(rect) = end {
            let name = Text::AddDeck.name();
            adds(ui, rect, (name, NONE), (asking, look), Change::Add, told);
        }
    });
}

/// Where in the row the tape of `key`, at place `at` of `places`, was put
/// down, if a finger just did and not where it was.
fn dropped(ui: &Ui, key: u8, (at, places): (usize, &[Rect])) -> Option<usize> {
    let pull = pull::on(ui, part("grip", key)).filter(|p| p.state == State::Dropped)?;
    let middle = places[at].center().x + pull.gone.x;
    let to = (places.iter().enumerate())
        .filter(|&(i, p)| i != at && p.center().x < middle)
        .count();
    (to != at).then_some(to)
}

/// Fades the ends of a row `past` points longer than its room where it goes
/// on, `slid` from its middle: it is seen to slide.
fn fade(ui: &Ui, row: Rect, (past, slid): (f32, f32), look: Look) {
    let bench = colour(look.tokens.colours.surface);
    let wide = FADE * look.unit;
    let rows = Rangef::new(row.top() - 3.0 * look.unit, row.bottom());
    let left = (slid > 0.5 - past / 2.0).then_some([row.left(), row.left() + wide]);
    let right = (slid < past / 2.0 - 0.5).then_some([row.right(), row.right() - wide]);
    for [end, inner] in [left, right].into_iter().flatten() {
        let mut mesh = Mesh::default();
        for (x, tint) in [(end, bench), (inner, bench.gamma_multiply(0.0))] {
            mesh.colored_vertex(pos2(x, rows.min), tint);
            mesh.colored_vertex(pos2(x, rows.max), tint);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 2, 3);
        ui.painter().add(Shape::mesh(mesh));
    }
}

/// Draws `tape` at `rect`, moved along with its grip in the row of kinds,
/// and hears its presses: returns which way an arrow moves it, if one did.
fn hold(
    ui: &Ui,
    rect: Rect,
    tape: &Tape,
    (asking, look): (Asking, Look),
    told: &mut Told,
) -> Option<i32> {
    let now = ui.input(|i| i.time);
    let asked = (tape.cross).and_then(|id| asking.deleting(id).map(|at| (id, at)));
    if let Some((_, since)) = asked {
        told.kept = look.reach(ui, rect);
        // A finger's second tap of a double tap answers nothing; a
        // keyboard or assistive press does.
        let meant = |r: &Response| {
            r.clicked()
                && (!r.clicked_by(PointerButton::Primary)
                    || (now - since) * 1000.0 >= DOUBLE_TAP_MS)
        };
        let [delete, cancel] = question(ui, rect, tape, look);
        if meant(&delete) {
            told.picked = tape.tab().map(Change::Remove);
        } else if meant(&cancel) {
            told.next = Some(Asking::Nothing);
        }
        return None;
    }
    let (rect, shown, cross) = show(ui, rect, tape, look);
    if shown {
        told.picked = Some(tape.shows);
    }
    if let (Some(id), true) = (tape.cross, cross) {
        told.next = Some(Asking::Delete(id, now));
    }
    grip(ui, tape, rect, look)
}

/// The plus called `name` at `rect`, of the tape of `key`, and under it
/// while it asks the kinds of deck it can `add`.
fn adds(
    ui: &mut Ui,
    rect: Rect,
    (name, key): (&str, u8),
    (asking, look): (Asking, Look),
    add: impl Fn(Product) -> Change,
    told: &mut Told,
) {
    let open = asking == Asking::Add(key);
    if plus(ui, rect, (name, key, open), look) {
        told.next = Some(if open {
            Asking::Nothing
        } else {
            Asking::Add(key)
        });
    }
    if !open {
        return;
    }
    let crop = ui.clip_rect();
    ui.set_clip_rect(Rect::EVERYTHING);
    told.kept = look.reach(ui, rect);
    for (product, at) in [Product::Gb1, Product::Pl1]
        .into_iter()
        .zip(drop(ui, rect, look))
    {
        told.kept = told.kept.union(at);
        ui.expand_to_include_rect(at);
        if adding(ui, at, product, look) {
            told.picked = Some(add(product));
        }
    }
    ui.set_clip_rect(crop);
}

/// How far on the row is from its middle, in its points, and where it was
/// when a finger took it.
#[derive(Clone, Copy, Debug, Default)]
struct Slide {
    now: f32,
    held: f32,
}

/// Where the row's [`Slide`] is kept, and the ground a finger slides.
fn slide() -> Id {
    Id::unique("set slide")
}

/// How far a row that is `past` points longer than its room is slid on from
/// its middle: a finger on `room`, or on a tape in it, carries it, and the
/// wheel slides it. Kept between frames and never saved.
fn slid(ui: &Ui, room: Rect, past: f32, look: Look, asks: &mut Asks) -> f32 {
    let board = ui.interact(room, slide(), Sense::DRAG);
    (asks.over).push((board.layer_id, board.interact_rect, Some(board.id)));
    let Slide { now: was, mut held } = ui.data(|d| d.get_temp(slide())).unwrap_or_default();
    let half = past / 2.0;
    let was = was.clamp(-half, half);
    // From its start, as the wheel counts.
    let range = ((was + half) * look.unit, past * look.unit);
    let mut now = was + wheel::slide(ui, &board, range, 1.0 / look.point, true) / look.unit;
    if let Some(pull) = pull::of(ui, &board) {
        if pull.began {
            held = was;
        }
        if pull.slides {
            now = held - pull.gone.x / look.unit;
        }
    }
    let now = now.clamp(-half, half);
    ui.data_mut(|d| d.insert_temp(slide(), Slide { now, held }));
    now
}

/// Slides the row, `past` points longer than its room `row`, until the tape
/// the keyboard has just come to is in it whole: each place by its tape's
/// key.
fn bring<'a>(
    ui: &Ui,
    places: impl Iterator<Item = (u8, &'a Rect)>,
    row: Rect,
    (past, look): (f32, Look),
) {
    let now = |id: Id| (ui.ctx().read_response(id)).is_some_and(|r| r.gained_focus());
    let came = |key: u8| (["tab", "grip", "cross"].iter()).any(|name| now(part(name, key)));
    let Some(place) = places
        .into_iter()
        .find_map(|(key, at)| came(key).then_some(at))
    else {
        return;
    };
    let by = (place.right() - row.right()).max(0.0) - (row.left() - place.left()).max(0.0);
    if by != 0.0 {
        ui.data_mut(|d| {
            let slid: &mut Slide = d.get_temp_mut_or_default(slide());
            slid.now = (slid.now + by / look.unit).clamp(-past / 2.0, past / 2.0);
        });
        ui.ctx().request_repaint();
    }
}

/// What the bar asks before it acts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Asking {
    /// Nothing.
    #[default]
    Nothing,
    /// Whether to delete the deck with this id; since when, in seconds on
    /// egui's clock.
    Delete(u8, f64),
    /// Which kind of deck to add, from the plus of the tape of this key.
    Add(u8),
}

impl Asking {
    /// Since when the tape of the deck with this id has asked, if it has.
    fn deleting(self, id: u8) -> Option<f64> {
        match self {
            Self::Delete(asked, at) if asked == id => Some(at),
            _ => None,
        }
    }
}

/// How the row is drawn: the tokens, a window pixel, and a point of the
/// console at the row's size, both in the window's points.
#[derive(Clone, Copy)]
struct Look<'a> {
    tokens: &'a Tokens,
    point: f32,
    unit: f32,
}

impl Look<'_> {
    /// Where a tape at `rect` takes a finger: as tall as the least touch
    /// target, up past its top to the screen's edge, then down over the
    /// console's padding, never on the wordmark and the speaker below it.
    fn reach(&self, ui: &Ui, rect: Rect) -> Rect {
        let screen = ui.ctx().content_rect().top();
        let more = (self.tokens.sizes.touch_min * self.point - rect.height()).max(0.0);
        let up = more.min((rect.top() - screen).max(0.0));
        let pad = rect.height() * PAD[0] / TALL / self.unit;
        let down = if rect.top() >= screen {
            (more - up).min(pad)
        } else {
            0.0
        };
        Rect::from_min_max(rect.min - vec2(0.0, up), rect.max + vec2(0.0, down))
    }

    /// `words` in `ink`, as tall as a tape's name.
    fn words(&self, painter: &Painter, words: String, ink: Rgba) -> Arc<egui::Galley> {
        painter.layout_job(side::name(words, NAME * self.unit, colour(ink)))
    }
}

/// One of the bar's tapes.
#[derive(Debug, PartialEq, Eq)]
struct Tape {
    /// Its name, which a screen reader reads too.
    name: String,
    /// The kind of console it is of, and what tells its parts apart.
    kind: Kind,
    key: u8,
    /// What a press asks for.
    shows: Change,
    /// Every name it can have: it is as wide as the longest, so showing
    /// another console moves no tape.
    names: Vec<String>,
    /// Whether its console is on the bench.
    lit: bool,
    /// The id of the deck its cross takes away.
    cross: Option<u8>,
}

impl Tape {
    /// The tape of the console in `tab`, its parts told apart by `key`.
    fn of(set: &Set, tab: u8, key: u8, shows: Change) -> Self {
        let decks = set.decks();
        let deck = decks.get(usize::from(tab)).filter(|_| decks.len() > 1);
        let name = set.name_at(tab);
        Self {
            names: vec![name.clone()],
            name,
            kind: Kind::of(set.product_at(tab)),
            key,
            shows,
            lit: tab == set.on(),
            cross: deck.map(|deck| deck.id),
        }
    }

    /// The tab of its console.
    fn tab(&self) -> Option<u8> {
        match self.shows {
            Change::Show(tab) => Some(tab),
            _ => None,
        }
    }
}

/// The key of the plus of a row of kinds, which no tape has.
const NONE: u8 = u8::MAX;

/// A tape for each kind in the set, in the row's order. Over a `pair` the
/// one on the bench names both.
fn tapes(set: &Set, pair: bool) -> Vec<Tape> {
    (set.tapes().into_iter())
        .map(|(kind, at)| {
            let mut tape = Tape::of(set, at, kind as u8, Change::Show(at));
            tape.names = set.names_of(kind);
            if let Some(both) = set.pair_name().filter(|_| pair && tape.lit) {
                tape.name = both;
            }
            tape
        })
        .collect()
}

/// How wide `tape` is, in points of the console it stands on, where a
/// window pixel is `point` of the window's.
fn width(painter: &Painter, tape: &Tape, point: f32) -> f32 {
    // Laid out large, in window pixels, so the width holds at every zoom.
    let large = 64.0 * point / NAME;
    let wide = |name: &String| {
        let job = side::name(name.clone(), NAME * large, Color32::BLACK);
        painter.layout_job(job).size().x / large - side::TRACKING * NAME
    };
    let name = tape.names.iter().map(wide).fold(0.0, f32::max);
    let end = if tape.cross.is_some() {
        CROSS[0] + CROSS[1]
    } else {
        END
    };
    WORDS + name + end
}

/// A piece of paper tape at `rect`, stuck on by hand: turned by `tilt`
/// radians about its middle, and cut so that each end's top leans right of
/// its foot by `cut` points. `behind`, it comes out from behind the console,
/// whose top edge is the foot of `rect`: stuck on the bench, not on it.
#[derive(Clone, Copy)]
struct Paper {
    rect: Rect,
    tilt: f32,
    cut: [f32; 2],
    behind: bool,
}

impl Paper {
    /// The tape of `kind`, or the plus's, at `rect` over the console.
    fn of(kind: Option<Kind>, rect: Rect) -> Self {
        let (tilt, cut) = match kind {
            Some(Kind::Groover) => (-0.0095, [2.6, -1.4]),
            Some(Kind::Player) => (0.008, [-1.6, 2.2]),
            Some(Kind::Mixer) => (-0.003, [1.2, 2.8]),
            None => (0.012, [-1.8, -2.4]),
        };
        Self {
            rect,
            tilt,
            cut,
            behind: true,
        }
    }

    /// The point `x` along the tape and `y` below its middle line.
    fn at(self, x: f32, y: f32) -> Pos2 {
        let centre = self.rect.center();
        let from = vec2(self.rect.left() + x - centre.x, y);
        // Under a hundredth of a radian a turn is a slant.
        centre + vec2(from.x - self.tilt * from.y, from.y + self.tilt * from.x)
    }

    /// The paper: a shadow, and a plain sheet lit from the top, its ends
    /// cut by hand. The bench shows through it a little, never through
    /// what is printed on it.
    fn paint(self, painter: &Painter, look: Look) {
        let (c, unit) = (&look.tokens.colours, look.unit);
        let mut painter = painter.clone();
        if self.behind {
            let bench = Rect::everything_above(self.rect.bottom());
            painter.set_clip_rect(painter.clip_rect().intersect(bench));
        }
        let shadow = colour(Rgba::hex(0x39_37_36_4d));
        let under = self.rect.translate(vec2(0.0, 1.5 * unit));
        let blurred = egui::epaint::RectShape::filled(under, 2.0 * unit, shadow)
            .with_blur_width(4.0 * unit)
            .with_angle(self.tilt);
        painter.add(blurred);
        // The outline goes over the edge by half its width.
        let hair = look.point * 0.8;
        let (wide, half) = (self.rect.width(), (self.rect.height() - hair) / 2.0);
        let foot = if self.behind {
            half + TUCK * unit
        } else {
            half
        };
        // The scissors' one bend is a little off the middle.
        let [left, right] = self.cut.map(|slant| slant * unit);
        let rows = [(-half, 0.5), (half * 0.2, 0.1), (foot, -0.5)];
        let edge = rows.map(|(y, lean)| {
            let ends = [lean * left, wide + lean * right];
            ends.map(|x| self.at(x, y))
        });
        let mut sheet = Mesh::default();
        for (ends, paper) in edge.iter().zip([c.milk_50, c.milk_50, c.milk_100]) {
            for &at in ends {
                sheet.colored_vertex(at, colour(paper).gamma_multiply(SHEER));
            }
        }
        for n in [0, 2] {
            sheet.add_triangle(n, n + 1, n + 2);
            sheet.add_triangle(n + 1, n + 2, n + 3);
        }
        painter.add(Shape::mesh(sheet));
        // A hairline in the paper's own colour smooths its edges.
        let line = Stroke::new(hair, colour(c.milk_50).gamma_multiply(SHEER));
        let around = (edge.iter().map(|e| e[0])).chain(edge.iter().rev().map(|e| e[1]));
        painter.add(PathShape::closed_line(around.collect(), line));
    }

    /// `galley` with its left end `x` along the tape, on its middle line.
    fn print(self, painter: &Painter, galley: Arc<egui::Galley>, x: f32) {
        let corner = self.at(x, -galley.size().y / 2.0);
        let ink = Color32::PLACEHOLDER;
        painter.add(TextShape::new(corner, galley, ink).with_angle(self.tilt));
    }

    /// A box of `size` points round the point `x` points along the tape.
    fn sized(self, x: f32, size: Vec2, look: Look) -> Rect {
        Rect::from_center_size(self.at(x * look.unit, 0.0), size * look.unit)
    }
}

/// Which console a tape is of: pads, a platter or faders, in `rect`.
fn icon(painter: &Painter, rect: Rect, kind: Kind, look: Look) {
    let c = &look.tokens.colours;
    let (ink, one) = (colour(c.ink_900), rect.width() / ICON_SIZE);
    let part = |x: f32, y: f32, wide: f32, tall: f32| {
        Rect::from_center_size(rect.center() + vec2(x, y) * one, vec2(wide, tall) * one)
    };
    match kind {
        Kind::Groover => {
            for (x, y) in [(-3.7, -3.7), (3.7, -3.7), (-3.7, 3.7), (3.7, 3.7)] {
                painter.rect_filled(part(x, y, 6.0, 6.0), 1.6 * one, ink);
            }
        }
        Kind::Player => {
            painter.circle_filled(rect.center(), 7.0 * one, ink);
            painter.circle_filled(rect.center(), 2.2 * one, colour(c.milk_100));
        }
        Kind::Mixer => {
            for (x, y) in [(-4.8, 2.6), (0.0, -2.6), (4.8, 0.8)] {
                painter.rect_filled(part(x, 0.0, 1.5, 13.0), 0.0, ink);
                painter.rect_filled(part(x, y, 4.2, 2.6), 0.6 * one, ink);
            }
        }
    }
}

/// The own id for the part named `part` of the tape of `key`: its place and
/// name change.
fn part(part: &str, key: u8) -> Id {
    Id::unique(("set", part, key))
}

/// Draws `tape` in its place `rect`, moved along with its grip in the row
/// of kinds: where it is, whether it was pressed and its console is not on
/// the bench, and whether its cross was.
fn show(ui: &Ui, rect: Rect, tape: &Tape, look: Look) -> (Rect, bool, bool) {
    let (tokens, unit) = (look.tokens, look.unit);
    let c = &tokens.colours;
    // A console's own tape stands on it, and goes with it.
    let alone = tape.key >= OWN;
    let held = pull::on(ui, part("grip", tape.key)).filter(|p| !alone && p.state == State::Held);
    let rect = rect.translate(vec2(held.map_or(0.0, |p| p.gone.x), 0.0));
    let sense = if alone {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let r = ui.interact(look.reach(ui, rect), part("tab", tape.key), sense);
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, tape.lit, &tape.name));
    let cross = tape.cross.map(|_| {
        let end = rect.with_min_x(rect.right() - (CROSS[1] * 2.0) * unit);
        let x = ui.interact(look.reach(ui, end), part("cross", tape.key), Sense::click());
        x.widget_info(|| {
            WidgetInfo::labeled(Role::Button, true, Text::RemoveDeck.with(&tape.name))
        });
        (end, x)
    });
    let paper = Paper::of(Some(tape.kind), rect);
    let painter = ui.painter();
    paper.paint(painter, look);
    let band = if tape.lit { c.red } else { c.grey_200 };
    let at = paper.sized(BAND + BAND_SIZE.x / 2.0, BAND_SIZE, look);
    painter.rect_filled(at, 0.0, colour(band));
    let at = paper.sized(ICON, Vec2::splat(ICON_SIZE), look);
    icon(painter, at, tape.kind, look);
    let words = look.words(painter, tape.name.clone(), c.ink_900);
    paper.print(painter, words, WORDS * unit);
    if let Some((end, x)) = &cross {
        let strong = if x.hovered() { 1.0 } else { 0.6 };
        let line = Stroke::new(1.8 * unit, colour(c.ink_900).gamma_multiply(strong));
        let at = paper.sized((rect.width() / unit) - CROSS[1], Vec2::splat(6.0), look);
        painter.line_segment([at.left_top(), at.right_bottom()], line);
        painter.line_segment([at.right_top(), at.left_bottom()], line);
        side::ring(ui, x, (*end, CornerRadius::ZERO), tokens);
    }
    side::ring(ui, &r, (rect, CornerRadius::ZERO), tokens);
    let crossed = cross.is_some_and(|(_, x)| x.clicked());
    // What a drag can take is pressed once it lets go.
    let taken = if alone { r.clicked() } else { pressed(ui, &r) };
    (rect, taken && !tape.lit, crossed)
}

/// `tape` while it asks whether to delete its deck: the paper and its two
/// answers, a half each, DELETE and CANCEL.
fn question(ui: &Ui, rect: Rect, tape: &Tape, look: Look) -> [Response; 2] {
    let c = &look.tokens.colours;
    let paper = Paper::of(Some(tape.kind), rect);
    paper.paint(ui.painter(), look);
    let (left, right) = rect.split_left_right_at_fraction(0.5);
    // The keyboard stands on the cross that asked: CANCEL takes its place.
    let answers = [
        ("delete", left, Text::DeleteDeck, c.red),
        ("cross", right, Text::Cancel, c.ink_900),
    ];
    answers.map(|(name, half, text, ink)| {
        let r = ui.interact(look.reach(ui, half), part(name, tape.key), Sense::click());
        let says = if text == Text::DeleteDeck {
            format!("{}: {}", Text::ConfirmDelete.name(), tape.name)
        } else {
            text.name().to_owned()
        };
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &says));
        let words = look.words(ui.painter(), text.name().to_uppercase(), ink);
        let x = half.center().x - rect.left() - words.size().x / 2.0;
        paper.print(ui.painter(), words, x);
        side::ring(ui, &r, (half, CornerRadius::ZERO), look.tokens);
        r
    })
}

/// The grip of `tape`, drawn on it at `rect`, dotted as a pedal's: a finger
/// takes the tape along the row, and an arrow a place: -1 or 1.
fn grip(ui: &Ui, tape: &Tape, rect: Rect, look: Look) -> Option<i32> {
    let (tokens, unit) = (look.tokens, look.unit);
    let own = rect.with_max_x(rect.left() + (BAND - 1.0) * unit);
    let sense = Sense::DRAG | Sense::focusable_noninteractive();
    let r = ui.interact(look.reach(ui, own), part("grip", tape.key), sense);
    let name = Text::MoveTape.with(&tape.name);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
    let r = tip(r, Text::MoveTape);
    let paper = Paper::of(Some(tape.kind), rect);
    let ink = colour(tokens.colours.ink_900);
    let strong = r.hovered() || pull::of(ui, &r).is_some();
    let ink = ink.gamma_multiply(if strong { 1.0 } else { 0.6 });
    let dots = paper.sized(GRIP, Vec2::splat(GRIP_SIZE), look);
    order::dots(ui.painter(), dots, ink);
    side::ring(ui, &r, (own, CornerRadius::ZERO), tokens);
    if !r.has_focus() {
        return None;
    }
    let filter = EventFilter {
        horizontal_arrows: true,
        ..EventFilter::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
    ui.input_mut(|i| {
        if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
            Some(-1)
        } else {
            i.consume_key(Modifiers::NONE, Key::ArrowRight).then_some(1)
        }
    })
}

/// The plus called `name` at `rect`, of the tape of `key`, which drops the
/// kinds of deck to add: says whether it was pressed.
fn plus(ui: &Ui, rect: Rect, (name, key, open): (&str, u8, bool), look: Look) -> bool {
    let r = ui.interact(look.reach(ui, rect), part("plus", key), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, open, name));
    let paper = Paper::of(None, rect);
    let painter = ui.painter();
    paper.paint(painter, look);
    let line = Stroke::new(2.6 * look.unit, colour(look.tokens.colours.ink_900));
    let at = paper.sized(PLUS / 2.0, Vec2::splat(9.0), look);
    painter.line_segment([at.left_center(), at.right_center()], line);
    painter.line_segment([at.center_top(), at.center_bottom()], line);
    side::ring(ui, &r, (rect, CornerRadius::ZERO), look.tokens);
    pressed(ui, &r)
}

/// The plus's kinds of deck, one under the other below `rect` and within
/// the window, each as tall as the least touch target.
fn drop(ui: &Ui, rect: Rect, look: Look) -> [Rect; 2] {
    let tall = (rect.height() + 4.0 * look.unit).max(look.tokens.sizes.touch_min * look.point);
    let wide = 160.0 * look.unit;
    let screen = ui.ctx().content_rect();
    let left = (rect.center().x - wide / 2.0).min(screen.right() - wide);
    let first = Rect::from_min_size(pos2(left, rect.bottom()), vec2(wide, tall));
    [0.0, 1.0].map(|n| first.translate(vec2(0.0, n * tall)))
}

/// A kind of deck the plus drops, a tape in its `slot`: says whether it was
/// pressed.
fn adding(ui: &Ui, slot: Rect, product: Product, look: Look) -> bool {
    let name = format!("+ {}", product.name());
    let id = Id::unique(("set add", product.name()));
    let r = ui.interact(slot, id, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
    let kind = Kind::of(product);
    let size = vec2(slot.width(), TALL * look.unit);
    let paper = Paper {
        behind: false,
        ..Paper::of(Some(kind), Rect::from_center_size(slot.center(), size))
    };
    let painter = ui.painter();
    paper.paint(painter, look);
    let at = paper.sized(BAND, Vec2::splat(ICON_SIZE), look);
    icon(painter, at, kind, look);
    let words = look.words(
        painter,
        product.name().to_owned(),
        look.tokens.colours.ink_900,
    );
    paper.print(painter, words, (BAND + WORDS - ICON) * look.unit);
    side::ring(ui, &r, (paper.rect, CornerRadius::ZERO), look.tokens);
    pressed(ui, &r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(set: &Set, pair: bool) -> Vec<String> {
        tapes(set, pair).into_iter().map(|t| t.name).collect()
    }

    #[test]
    fn the_bar_has_a_tape_for_each_kind_in_the_row_s_order() {
        let mut set = Set::default();
        assert_eq!(names(&set, false), ["GROOVER", "MIXER", "PLAYER"]);
        let bar = tapes(&set, false);
        assert!(bar[0].lit && bar[0].cross.is_some() && bar[2].cross.is_some());
        assert!(bar[1].cross.is_none() && !bar[1].lit && !bar[2].lit);
        set.change(Change::Add(Product::Pl1));
        set.change(Change::Add(Product::Gb1));
        // The new groover is on show, and the player last on it named.
        assert_eq!(names(&set, false), ["GROOVER B", "MIXER", "PLAYER 2"]);
        assert_eq!(names(&set, true)[0], "GROOVER A + B");
        set.change(Change::Show(0));
        assert_eq!(names(&set, false)[0], "GROOVER A");
        for _ in 0..3 {
            set.change(Change::Remove(0));
        }
        let left = tapes(&set, false);
        assert!(
            left.iter().all(|t| t.cross.is_none()),
            "the last deck stays"
        );
        assert_eq!(names(&set, false), ["MIXER", "GROOVER"]);
    }

    #[test]
    fn a_tape_moves_past_the_others_and_no_channel_with_it() {
        let mut set = Set::default();
        let decks = set.decks().to_vec();
        assert!(set.change(Change::Tape(Kind::Mixer, 0)));
        assert_eq!(names(&set, false), ["MIXER", "GROOVER", "PLAYER"]);
        assert!(set.change(Change::Tape(Kind::Mixer, 1)));
        assert_eq!(names(&set, false), ["GROOVER", "MIXER", "PLAYER"]);
        assert_eq!(set.decks(), decks);
        // Past a kind the set has none of.
        set.change(Change::Remove(1));
        set.change(Change::Tape(Kind::Groover, 1));
        assert_eq!(names(&set, false), ["MIXER", "GROOVER"]);
    }
}
