//! The set's bar: a paper tape on the room above the console for each kind
//! in the set, and the questions they ask.

use std::sync::Arc;

use egui::epaint::{Mesh, PathShape, TextShape};
use egui::{
    Color32, CornerRadius, EventFilter, Id, Key, Modifiers, Order, Painter, PointerButton, Pos2,
    Rect, Response, Role, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};

use super::{Change, DECKS, Kind, Product, Set};
use crate::app::{Action, DOUBLE_TAP_MS};
use crate::chassis::PAD;
use crate::order;
use crate::pull::{self, State};
use crate::side;
use crate::stage::{DEVICE, Stage, TABS};
use crate::view::{Asks, pressed, tip};
use crate::wheel;

/// A tape's height, the room it leaves above the console and between two,
/// in points of a console at rest, as are the measures below.
const TALL: f32 = 29.0;
const LIFT: f32 = 4.5;
const GAP: f32 = 15.5;
/// A tape is never lower than this many window pixels while there is room.
const LEAST: f32 = 24.0;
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
const NAME: f32 = 15.5;
/// From the name to the cross's middle and from there to the end, or to
/// the end of a tape without a cross.
const CROSS: [f32; 2] = [20.0, 18.0];
const END: f32 = 14.5;
/// The plus's width.
const PLUS: f32 = 40.0;

/// The set's bar: a tape for each kind of console the set has, centred on
/// the console as a row, then a plus while there is room. A tape names the
/// console of its kind on show, or the last that was, and shows it; its
/// band is red while that is on the bench. A grip at its left end takes it
/// to another place in the row, and a cross at its right end takes its
/// deck away while another stays, asking to be pressed again first. Over
/// a pair (`setup`), two of a kind side by side, their tape names both.
///
/// The row is never wider than a console: past that it is cropped at both
/// sides and slides under a finger or the wheel. Which console is on the
/// bench never moves it.
pub fn bar(
    ui: &Ui,
    tokens: &Tokens,
    (device, scale): (Rect, f32),
    (set, setup): (&Set, Option<bool>),
    asks: &mut Asks,
) {
    let s = &tokens.sizes;
    let point = 1.0 / scale;
    // Not the room the bench took: that is as wide as all it shows.
    let screen = ui.ctx().content_rect();
    // A console's points in the window's, the middle of the row's foot, and
    // the room above it: over several, all as over one alone at rest.
    let (unit, foot, above) = if setup.is_some() {
        let window = screen.size() / point;
        let unit = point * Stage::FIT.scale(window);
        let y = device.top().max(screen.top() + TABS * unit);
        let above = point * Stage::FIT.device(window).top();
        (unit, pos2(screen.center().x, y), above)
    } else {
        let unit = device.width() / set.product().size().x;
        (unit, device.center_top(), device.top() - screen.top())
    };
    let tapes = tapes(set, setup == Some(true));
    let widths: Vec<f32> = (tapes.iter())
        .map(|t| width(ui.painter(), t, point))
        .collect();
    let across = widths.iter().sum::<f32>() + GAP * (tapes.len() - 1) as f32;
    // As wide as the widest console, whichever is on the bench.
    let most = (DEVICE.x * unit).min(screen.width() - 2.0 * s.space_2 * point);
    // Larger on a phone, as far as the room above goes.
    let least = (LEAST * point / (TALL * unit)).max(1.0);
    let above = (above / (TABS * unit)).max(1.0);
    let unit = unit * least.min(above);
    let wide = (across * unit).min(most);
    let half = wide / 2.0 + s.space_2 * point;
    let x = (foot.x).clamp(
        screen.left() + half,
        (screen.right() - half).max(screen.left() + half),
    );
    let row = Rect::from_min_size(
        pos2(x - wide / 2.0, foot.y - (LIFT + TALL) * unit),
        vec2(wide, TALL * unit),
    );
    let id = Id::unique("set bar");
    let look = Look {
        tokens,
        point,
        unit,
    };
    let asking: Asking = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let mut kept = Rect::NOTHING;
    let mut next = None;
    let mut picked = None;
    // An area takes clicks over its whole size from its corner: it starts
    // where the fingers' reach does, or it would hang down over the head.
    // Its first frame has no size yet, and egui would guess a large one.
    let taken = look.reach(ui, row);
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(taken.min)
        .default_size(taken.size())
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.expand_to_include_rect(taken);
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
            for (at, (tape, &rect)) in tapes.iter().zip(&places).enumerate() {
                ui.set_clip_rect(crop);
                let Some((kind, change)) = tape.shows else {
                    if plus(ui, rect, asking, look) {
                        next = Some(if asking == Asking::Add {
                            Asking::Nothing
                        } else {
                            Asking::Add
                        });
                    }
                    ui.set_clip_rect(Rect::EVERYTHING);
                    if asking == Asking::Add {
                        kept = look.reach(ui, rect);
                        for (product, at) in [Product::Gb1, Product::Pl1]
                            .into_iter()
                            .zip(drop(ui, rect, look))
                        {
                            kept = kept.union(at);
                            ui.expand_to_include_rect(at);
                            if adding(ui, at, product, look) {
                                picked = Some(Change::Add(product));
                            }
                        }
                    }
                    continue;
                };
                let shown = show(ui, rect, tape, (kind, asking), look);
                if shown.pressed {
                    picked = Some(change);
                }
                let places = &places[..tapes.iter().filter(|t| t.shows.is_some()).count()];
                if let Some(to) = grip(ui, (at, places), (tape, kind), shown.at, look) {
                    picked = Some(Change::Tape(kind, to));
                }
                let (Some((end, x)), Some((id, deck))) = (shown.cross, tape.cross) else {
                    continue;
                };
                let armed = asking.deleting(id);
                if armed.is_some() {
                    kept = look.reach(ui, end);
                }
                if x.clicked() {
                    let now = ui.input(|i| i.time);
                    match armed {
                        // A finger's second tap of a double tap does not
                        // confirm; a keyboard or assistive press does.
                        Some(at)
                            if !x.clicked_by(PointerButton::Primary)
                                || (now - at) * 1000.0 >= DOUBLE_TAP_MS =>
                        {
                            picked = Some(Change::Remove(deck));
                        }
                        Some(_) => {}
                        None => next = Some(Asking::Delete(id, now)),
                    }
                }
            }
            if past > 0.0 {
                bring(ui, (&tapes, &places), row, (past / unit, look));
            }
        });
    // A question stands until it is answered or a finger lands elsewhere.
    let elsewhere = ui.input(|i| {
        i.pointer.any_pressed()
            && i.pointer
                .press_origin()
                .is_some_and(|at| !kept.contains(at))
    });
    let next = next.unwrap_or(if picked.is_some() || elsewhere {
        Asking::Nothing
    } else {
        asking
    });
    ui.data_mut(|d| d.insert_temp(id, next));
    asks.actions.extend(picked.map(Action::Set));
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
/// the keyboard has just come to is in it whole.
fn bring(ui: &Ui, (tapes, places): (&[Tape], &[Rect]), row: Rect, (past, look): (f32, Look)) {
    let now = |id: Id| (ui.ctx().read_response(id)).is_some_and(|r| r.gained_focus());
    let came = |tape: &Tape| match tape.shows {
        Some((kind, _)) => ["tab", "grip", "cross"]
            .iter()
            .any(|name| now(part(name, kind))),
        None => now(Id::unique("set plus")),
    };
    let Some(at) = tapes.iter().position(came) else {
        return;
    };
    let place = places[at];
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
    /// To press the cross of the deck with this id again; since when, in
    /// seconds on egui's clock.
    Delete(u8, f64),
    /// Which kind of deck to add.
    Add,
}

impl Asking {
    /// Since when the cross of the deck with this id has asked, if it has.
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
        let pad = LIFT * self.unit + rect.height() * PAD[0] / TALL;
        let down = if rect.top() >= screen {
            (more - up).min(pad)
        } else {
            0.0
        };
        Rect::from_min_max(rect.min - vec2(0.0, up), rect.max + vec2(0.0, down))
    }

    /// `words` in ink, as tall as a tape's name.
    fn words(&self, painter: &Painter, words: String) -> Arc<egui::Galley> {
        let ink = colour(self.tokens.colours.ink_900);
        painter.layout_job(side::name(words, NAME * self.unit, ink))
    }
}

/// One of the bar's tapes.
#[derive(Debug, PartialEq, Eq)]
struct Tape {
    /// Its name, which a screen reader reads too.
    name: String,
    /// Its kind and what a press asks for; none for the plus, which drops
    /// the kinds of deck to add.
    shows: Option<(Kind, Change)>,
    /// Every name it can have: it is as wide as the longest, so showing
    /// another console moves no tape.
    names: Vec<String>,
    /// Whether its console is on the bench.
    lit: bool,
    /// The id and place of the deck its cross takes away.
    cross: Option<(u8, u8)>,
}

/// The bar's tapes in order, then the plus while there is room. Over a
/// `pair` the one on the bench names both.
fn tapes(set: &Set, pair: bool) -> Vec<Tape> {
    let decks = set.decks();
    let mut tapes: Vec<Tape> = (set.tapes().into_iter())
        .map(|(kind, at)| {
            let lit = at == set.on();
            let both = set.pair_name().filter(|_| pair && lit);
            let deck = decks.get(usize::from(at)).filter(|_| decks.len() > 1);
            Tape {
                name: both.unwrap_or_else(|| set.name_at(at)),
                shows: Some((kind, Change::Show(at))),
                names: set.names_of(kind),
                lit,
                cross: deck.map(|deck| (deck.id, at)),
            }
        })
        .collect();
    if decks.len() < usize::from(DECKS) {
        tapes.push(Tape {
            name: Text::AddDeck.name().to_owned(),
            shows: None,
            names: Vec::new(),
            lit: false,
            cross: None,
        });
    }
    tapes
}

/// How wide `tape` is, in points of a console at rest, where a window
/// pixel is `point` of the window's.
fn width(painter: &Painter, tape: &Tape, point: f32) -> f32 {
    if tape.shows.is_none() {
        return PLUS;
    }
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
/// its foot by `cut` points.
#[derive(Clone, Copy)]
struct Paper {
    rect: Rect,
    tilt: f32,
    cut: [f32; 2],
}

impl Paper {
    /// The tape of `kind`, or the plus's, at `rect`.
    fn of(kind: Option<Kind>, rect: Rect) -> Self {
        let (tilt, cut) = match kind {
            Some(Kind::Groover) => (-0.0095, [2.6, -1.4]),
            Some(Kind::Player) => (0.008, [-1.6, 2.2]),
            Some(Kind::Mixer) => (-0.003, [1.2, 2.8]),
            None => (0.012, [-1.8, -2.4]),
        };
        Self { rect, tilt, cut }
    }

    /// The point `x` along the tape and `y` below its middle line.
    fn at(self, x: f32, y: f32) -> Pos2 {
        let centre = self.rect.center();
        let from = vec2(self.rect.left() + x - centre.x, y);
        // Under a hundredth of a radian a turn is a slant.
        centre + vec2(from.x - self.tilt * from.y, from.y + self.tilt * from.x)
    }

    /// The paper: a shadow, and a plain sheet lit from the top, its ends
    /// cut by hand.
    fn paint(self, painter: &Painter, look: Look) {
        let (c, unit) = (&look.tokens.colours, look.unit);
        let shadow = colour(Rgba::hex(0x39_37_36_4d));
        let under = self.rect.translate(vec2(0.0, 1.5 * unit));
        let blurred = egui::epaint::RectShape::filled(under, 2.0 * unit, shadow)
            .with_blur_width(4.0 * unit)
            .with_angle(self.tilt);
        painter.add(blurred);
        let (wide, half) = (self.rect.width(), self.rect.height() / 2.0);
        // The scissors' one bend is a little off the middle.
        let [left, right] = self.cut.map(|slant| slant * unit);
        let rows = [(-half, 0.5), (half * 0.2, 0.1), (half, -0.5)];
        let edge = rows.map(|(y, lean)| {
            let ends = [lean * left, wide + lean * right];
            ends.map(|x| self.at(x, y))
        });
        let mut sheet = Mesh::default();
        for (ends, paper) in edge.iter().zip([c.milk_50, c.milk_50, c.milk_100]) {
            for &at in ends {
                sheet.colored_vertex(at, colour(paper));
            }
        }
        for n in [0, 2] {
            sheet.add_triangle(n, n + 1, n + 2);
            sheet.add_triangle(n + 1, n + 2, n + 3);
        }
        painter.add(Shape::mesh(sheet));
        // A hairline in the paper's own colour smooths its edges.
        let line = Stroke::new(look.point * 0.8, colour(c.milk_50));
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

/// What a tape shown did.
struct Shown {
    /// Where it was drawn: under the finger that has its grip.
    at: Rect,
    /// Whether it was pressed and its console is not on the bench.
    pressed: bool,
    /// Where its cross is, and how that was pressed.
    cross: Option<(Rect, Response)>,
}

/// A tape's own id for its part named `part`: its place and name change.
fn part(part: &str, kind: Kind) -> Id {
    Id::unique(("set", part, kind as u8))
}

/// Draws `tape` in its place `rect`, moved along with its grip.
fn show(ui: &Ui, rect: Rect, tape: &Tape, (kind, asking): (Kind, Asking), look: Look) -> Shown {
    let (tokens, unit) = (look.tokens, look.unit);
    let c = &tokens.colours;
    let gone: f32 = ui.data(|d| d.get_temp(part("pull", kind))).unwrap_or(0.0);
    let rect = rect.translate(vec2(gone, 0.0));
    let r = ui.interact(look.reach(ui, rect), part("tab", kind), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, tape.lit, &tape.name));
    let deleting = tape.cross.and_then(|(id, _)| asking.deleting(id)).is_some();
    let cross = tape.cross.map(|_| {
        let end = rect.with_min_x(rect.right() - (CROSS[1] * 2.0) * unit);
        let x = ui.interact(look.reach(ui, end), part("cross", kind), Sense::click());
        x.widget_info(|| {
            let name = if deleting {
                format!("{}: {}", Text::ConfirmDelete.name(), tape.name)
            } else {
                Text::RemoveDeck.with(&tape.name)
            };
            WidgetInfo::labeled(Role::Button, true, name)
        });
        (end, x)
    });
    let paper = Paper::of(Some(kind), rect);
    let painter = ui.painter();
    paper.paint(painter, look);
    let band = if tape.lit { c.red } else { c.grey_200 };
    let at = paper.sized(BAND + BAND_SIZE.x / 2.0, BAND_SIZE, look);
    painter.rect_filled(at, 0.0, colour(band));
    icon(
        painter,
        paper.sized(ICON, Vec2::splat(ICON_SIZE), look),
        kind,
        look,
    );
    let words = if deleting {
        Text::DeleteThis.name().to_owned()
    } else {
        tape.name.clone()
    };
    paper.print(painter, look.words(painter, words), WORDS * unit);
    if let Some((end, x)) = &cross {
        let ink = colour(if deleting { c.red } else { c.ink_900 });
        let strong = if deleting || x.hovered() { 1.0 } else { 0.6 };
        let line = Stroke::new(1.8 * unit, ink.gamma_multiply(strong));
        let at = paper.sized((rect.width() / unit) - CROSS[1], Vec2::splat(6.0), look);
        painter.line_segment([at.left_top(), at.right_bottom()], line);
        painter.line_segment([at.right_top(), at.left_bottom()], line);
        side::ring(ui, x, (*end, CornerRadius::ZERO), tokens);
    }
    side::ring(ui, &r, (rect, CornerRadius::ZERO), tokens);
    Shown {
        at: rect,
        pressed: pressed(ui, &r) && !tape.lit,
        cross,
    }
}

/// The grip of the tape at place `at` of `places`, drawn on it at `rect`,
/// dotted as a pedal's: a finger takes the tape along the row, and an
/// arrow a place. Says where it was put down, if not where it was.
fn grip(
    ui: &Ui,
    (at, places): (usize, &[Rect]),
    (tape, kind): (&Tape, Kind),
    rect: Rect,
    look: Look,
) -> Option<u8> {
    let (tokens, unit) = (look.tokens, look.unit);
    let own = rect.with_max_x(rect.left() + (BAND - 1.0) * unit);
    let sense = Sense::DRAG | Sense::focusable_noninteractive();
    let r = ui.interact(look.reach(ui, own), part("grip", kind), sense);
    let name = Text::MoveTape.with(&tape.name);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
    let r = tip(r, Text::MoveTape);
    let paper = Paper::of(Some(kind), rect);
    let pull = pull::of(ui, &r);
    let ink = colour(tokens.colours.ink_900);
    let strong = r.hovered() || pull.is_some();
    let ink = ink.gamma_multiply(if strong { 1.0 } else { 0.6 });
    let dots = paper.sized(GRIP, Vec2::splat(GRIP_SIZE), look);
    order::dots(ui.painter(), dots, ink);
    side::ring(ui, &r, (own, CornerRadius::ZERO), tokens);
    let held = (pull.as_ref())
        .filter(|p| p.state == State::Held)
        .map_or(0.0, |p| p.gone.x);
    ui.data_mut(|d| d.insert_temp(part("pull", kind), held));
    let mut to = at;
    if let Some(pull) = pull.filter(|p| p.state == State::Dropped) {
        let middle = places[at].center().x + pull.gone.x;
        to = (places.iter().enumerate())
            .filter(|&(i, p)| i != at && p.center().x < middle)
            .count();
    }
    if r.has_focus() {
        let filter = EventFilter {
            horizontal_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        ui.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                to = at.saturating_sub(1);
            } else if i.consume_key(Modifiers::NONE, Key::ArrowRight) {
                to = (at + 1).min(places.len() - 1);
            }
        });
    }
    (to != at).then_some(to as u8)
}

/// The plus at `rect`, which drops the kinds of deck to add: says whether
/// it was pressed.
fn plus(ui: &Ui, rect: Rect, asking: Asking, look: Look) -> bool {
    let r = ui.interact(look.reach(ui, rect), Id::unique("set plus"), Sense::click());
    let open = asking == Asking::Add;
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, open, Text::AddDeck.name()));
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
    let paper = Paper::of(Some(kind), Rect::from_center_size(slot.center(), size));
    let painter = ui.painter();
    paper.paint(painter, look);
    let at = paper.sized(BAND, Vec2::splat(ICON_SIZE), look);
    icon(painter, at, kind, look);
    let words = look.words(painter, product.name().to_owned());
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
    fn the_bar_has_a_tape_for_each_kind_and_a_plus_while_there_is_room() {
        let mut set = Set::default();
        assert_eq!(
            names(&set, false),
            ["GROOVER", "PLAYER", "MIXER", "Add a deck"]
        );
        let bar = tapes(&set, false);
        assert!(bar[0].lit && bar[..2].iter().all(|t| t.cross.is_some()));
        assert!(bar[2..].iter().all(|t| t.cross.is_none() && !t.lit));
        set.change(Change::Add(Product::Pl1));
        set.change(Change::Add(Product::Gb1));
        // The new groover is on show, and the player last on it named.
        let bar = ["GROOVER B", "PLAYER 2", "MIXER"];
        assert_eq!(names(&set, false), bar, "and no room for a plus");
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
        assert_eq!(names(&set, false), ["GROOVER", "MIXER", "Add a deck"]);
    }

    #[test]
    fn a_tape_moves_past_the_others_and_no_channel_with_it() {
        let mut set = Set::default();
        let decks = set.decks().to_vec();
        assert!(set.change(Change::Tape(Kind::Mixer, 0)));
        assert_eq!(names(&set, false)[..3], ["MIXER", "GROOVER", "PLAYER"]);
        assert!(set.change(Change::Tape(Kind::Mixer, 1)));
        assert_eq!(names(&set, false)[..3], ["GROOVER", "MIXER", "PLAYER"]);
        assert_eq!(set.decks(), decks);
        // Past a kind the set has none of.
        set.change(Change::Remove(1));
        set.change(Change::Tape(Kind::Groover, 1));
        assert_eq!(names(&set, false)[..2], ["MIXER", "GROOVER"]);
    }
}
