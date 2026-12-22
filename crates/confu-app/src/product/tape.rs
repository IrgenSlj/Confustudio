//! The set's bar: the tape of tabs above the device, its grip and the
//! questions it asks.

use egui::{
    Color32, CornerRadius, EventFilter, Id, Key, Modifiers, Order, Painter, PointerButton, Rect,
    Response, Role, Sense, Ui, WidgetInfo, pos2, vec2,
};

use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};

use super::{Change, DECKS, Product, Set};
use crate::app::{Action, DOUBLE_TAP_MS};
use crate::chassis::PAD;
use crate::order;
use crate::pull::{self, State};
use crate::side;
use crate::stage::{DEVICE, TABS, TOP};
use crate::view::{pressed, tip};

/// The set's tabs' names: as large as the side tabs', and never smaller
/// than this many window pixels while they fit.
const NAME: f32 = 11.0;

/// The set's bar: a tape on the background along the device's top edge,
/// as tall as the side tabs are wide and as wide as the widest product, or
/// as the window holds over a whole setup. It rests centred on the console,
/// past both sides of a narrower one, and its grip at the left end drags
/// it along until the console or the zoom changes. Then a tab for each
/// deck, square, side by side with no gap and as wide as each other,
/// named as [`Set::name_at`] says, with a cross at its end while another
/// deck stays; the mixer's; then a plus while there is room, which drops
/// the kinds of deck to add. The grip and the plus are a third as wide.
/// Black, and red for the one on the bench. A cross asks to be pressed
/// again before it takes its deck away.
pub fn bar(
    ui: &Ui,
    tokens: &Tokens,
    (device, scale): (Rect, f32),
    set: &Set,
    setup: bool,
) -> Option<Action> {
    let s = &tokens.sizes;
    let point = 1.0 / scale;
    let screen = ui.max_rect();
    let zoom = device.width() / set.product().size().x;
    // At rest: its size and the middle of its foot.
    let (size, foot) = if setup {
        let size = vec2(
            (screen.width() - 2.0 * s.space_2 * point).min(DEVICE.x * point),
            (TOP - s.space_2) * point,
        );
        let y = device.top().max(screen.top() + size.y);
        (size, pos2(screen.center().x, y))
    } else {
        (vec2(DEVICE.x, TABS) * zoom, device.center_top())
    };
    let rest = Rect::from_min_size(foot - vec2(size.x / 2.0, size.y), size);
    let tabs = tabs(set);
    let id = Id::unique("set bar");
    let look = (tokens, point);
    let mut tape: Tape = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let asking = tape.asking;
    let place = (set.on(), size.x / point);
    if tape.place != place {
        (tape.place, tape.moved) = (place, 0.0);
    }
    // Neither end leaves the window that need not.
    let ends = [screen.left() - rest.left(), screen.right() - rest.right()];
    let ends = (ends[0].min(ends[1]).min(0.0), ends[0].max(ends[1]).max(0.0));
    let mut kept = Rect::NOTHING;
    let mut next = None;
    let mut picked = None;
    // An area takes clicks over its whole size from its corner: it starts
    // where the fingers' reach does, or it would hang down over the head.
    let taken = reach(ui, rest.translate(vec2(tape.moved, 0.0)), look);
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(taken.min)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.expand_to_include_rect(taken);
            ui.set_clip_rect(Rect::EVERYTHING);
            slide(ui, grip_of(rest, &tabs), &mut tape, ends, look);
            let row = rest.translate(vec2(tape.moved, 0.0));
            for (tab, rect) in tabs.iter().zip(split(row, &tabs)) {
                let (pressed, cross) = show_tab(ui, rect, tab, asking, look);
                match tab.change {
                    Some(change) if pressed => picked = Some(change),
                    None if pressed && asking == Asking::Add => next = Some(Asking::Nothing),
                    None if pressed => next = Some(Asking::Add),
                    _ => {}
                }
                if let (Some((end, x)), Some(id), Some(Change::Show(deck))) =
                    (cross, tab.cross, tab.change)
                {
                    let armed = asking.deleting(id);
                    if armed.is_some() {
                        kept = reach(ui, end, look);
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
                if asking == Asking::Add && tab.change.is_none() {
                    kept = reach(ui, rect, look);
                    for (product, at) in [Product::Gb1, Product::Pl1]
                        .into_iter()
                        .zip(drop(rect, look))
                    {
                        kept = kept.union(at);
                        ui.expand_to_include_rect(at);
                        if adding(ui, at, product, look) {
                            picked = Some(Change::Add(product));
                        }
                    }
                }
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
    tape.asking = next;
    ui.data_mut(|d| d.insert_temp(id, tape));
    picked.map(Action::Set)
}

/// What the bar remembers between frames.
#[derive(Clone, Copy, Default)]
struct Tape {
    asking: Asking,
    /// How far right of its rest it stands, and stood when a finger took
    /// its grip.
    moved: f32,
    from: f32,
    /// The console it was moved over, and its width in pixels: over
    /// another it rests again.
    place: (u8, f32),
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

/// One of the bar's tabs.
#[derive(Debug, PartialEq, Eq)]
struct Tab {
    /// Its own key while its name and place may change: its deck's id,
    /// [`DECKS`] for the mixer and one more for the plus.
    key: u8,
    /// Its name, which a screen reader reads too.
    name: String,
    /// What a press asks for; none for the plus, which drops the kinds of
    /// deck to add.
    change: Option<Change>,
    /// Whether its product is on the bench.
    lit: bool,
    /// Its deck's id while it has a cross to take the deck away.
    cross: Option<u8>,
}

/// The bar's tabs in order: each deck's, the mixer's, then the plus while
/// there is room.
fn tabs(set: &Set) -> Vec<Tab> {
    let (on, channels) = (set.on(), set.decks().len() as u8);
    let decks = (0..).zip(set.decks()).map(|(at, deck)| Tab {
        key: deck.id,
        name: set.name_at(at),
        change: Some(Change::Show(at)),
        lit: at == on,
        cross: (channels > 1).then_some(deck.id),
    });
    let mixer = Tab {
        key: DECKS,
        name: set.name_at(channels),
        change: Some(Change::Show(channels)),
        lit: on == channels,
        cross: None,
    };
    let add = (channels < DECKS).then(|| Tab {
        key: DECKS + 1,
        name: Text::AddDeck.name().to_owned(),
        change: None,
        lit: false,
        cross: None,
    });
    decks.chain([mixer]).chain(add).collect()
}

/// The grip's and the plus's width, as a part of another tab's.
const END: f32 = 1.0 / 3.0;

/// How wide a tab is in a `row` of the grip and `tabs`: all alike, but
/// for the ends.
fn each(row: Rect, tabs: &[Tab]) -> f32 {
    let part = |t: &Tab| if t.change.is_none() { END } else { 1.0 };
    row.width() / (END + tabs.iter().map(part).sum::<f32>())
}

/// The grip's place at the left end of `row`.
fn grip_of(row: Rect, tabs: &[Tab]) -> Rect {
    row.with_max_x(row.left() + END * each(row, tabs))
}

/// `row` past its grip cut into the places of `tabs`, side by side.
fn split(row: Rect, tabs: &[Tab]) -> impl Iterator<Item = Rect> {
    let each = each(row, tabs);
    let mut left = grip_of(row, tabs).right();
    tabs.iter().map(move |t| {
        let part = if t.change.is_none() { END } else { 1.0 };
        let right = left + each * part;
        let place = Rect::from_x_y_ranges(left..=right, row.y_range());
        left = right;
        place
    })
}

/// The tape's grip, at `rest` before `tape` moves, dotted as a pedal's. A
/// finger moves the tape within `ends`, and an arrow by the grip's width.
fn slide(ui: &Ui, rest: Rect, tape: &mut Tape, ends: (f32, f32), look: (&Tokens, f32)) {
    let (tokens, _) = look;
    let sense = Sense::DRAG | Sense::focusable_noninteractive();
    let at = |moved| rest.translate(vec2(moved, 0.0));
    let r = ui.interact(
        reach(ui, at(tape.moved), look),
        Id::unique("set grip"),
        sense,
    );
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, Text::DragTabs.name()));
    let r = tip(r, Text::DragTabs);
    let pull = pull::of(ui, &r);
    if let Some(pull) = &pull {
        if pull.began {
            tape.from = tape.moved;
        }
        let kept = pull.state != State::Cancelled;
        tape.moved = tape.from + if kept { pull.gone.x } else { 0.0 };
    }
    if r.has_focus() {
        let filter = EventFilter {
            horizontal_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        ui.input_mut(|i| {
            for (key, by) in [(Key::ArrowLeft, -1.0), (Key::ArrowRight, 1.0)] {
                if i.consume_key(Modifiers::NONE, key) {
                    tape.moved += by * rest.width();
                }
            }
        });
    }
    tape.moved = tape.moved.clamp(ends.0, ends.1);
    let place = at(tape.moved);
    let (painter, ink) = face(ui, place, tokens.colours.key_bar, tokens);
    let strong = r.hovered() || pull.is_some();
    let ink = ink.gamma_multiply(if strong { 1.0 } else { 0.6 });
    order::dots(&painter, place.shrink(rest.height() * 0.2), ink);
    side::ring(ui, &r, (place, CornerRadius::ZERO), tokens);
}

/// Paints a square piece of the tape at `rect`, nothing of it on the
/// device below: what to draw on it with, and in which ink.
fn face(ui: &Ui, rect: Rect, fill: Rgba, tokens: &Tokens) -> (Painter, Color32) {
    let above = Rect::everything_above(rect.bottom());
    let painter = ui.painter().with_clip_rect(above);
    side::paint_face(&painter, (rect, CornerRadius::ZERO), fill, tokens);
    (painter, colour(side::ink(fill, tokens)))
}

/// Where a tab at `rect` takes a finger: as tall as the least touch
/// target, up past its top to the screen's edge, then down over the
/// device's padding, never on the wordmark and the speaker below it.
fn reach(ui: &Ui, rect: Rect, (tokens, point): (&Tokens, f32)) -> Rect {
    let screen = ui.ctx().content_rect().top();
    let more = (tokens.sizes.touch_min * point - rect.height()).max(0.0);
    let up = more.min((rect.top() - screen).max(0.0));
    let pad = rect.height() * PAD[0] / TABS;
    let down = if rect.top() >= screen {
        (more - up).min(pad)
    } else {
        0.0
    };
    Rect::from_min_max(rect.min - vec2(0.0, up), rect.max + vec2(0.0, down))
}

/// Draws `tab` at `rect`: says whether it was pressed, on its release
/// while the row `scrolls`, and where its cross is and how it was pressed.
fn show_tab(
    ui: &Ui,
    rect: Rect,
    tab: &Tab,
    asking: Asking,
    look: (&Tokens, f32),
) -> (bool, Option<(Rect, Response)>) {
    let (tokens, point) = look;
    let c = &tokens.colours;
    let r = ui.interact(
        reach(ui, rect, look),
        Id::unique(("set tab", tab.key)),
        Sense::click(),
    );
    r.widget_info(|| match tab.change {
        Some(_) => WidgetInfo::selected(Role::Button, true, tab.lit, &tab.name),
        None => WidgetInfo::labeled(Role::Button, true, &tab.name),
    });
    let pressed = pressed(ui, &r) && !tab.lit;
    // The cross: the tab's end, as wide as a third of the tab.
    let (body, cross) = if tab.cross.is_some() {
        let (body, end) = rect.split_left_right_at_x(rect.max.x - rect.width() / 3.0);
        (body, Some(end))
    } else {
        (rect, None)
    };
    let deleting = tab.cross.and_then(|id| asking.deleting(id)).is_some();
    let cross = cross.map(|end| {
        let x = ui.interact(
            reach(ui, end, look),
            Id::unique(("set cross", tab.key)),
            Sense::click(),
        );
        x.widget_info(|| {
            let name = if deleting {
                format!("{}: {}", Text::ConfirmDelete.name(), tab.name)
            } else {
                Text::RemoveDeck.with(&tab.name)
            };
            WidgetInfo::labeled(Role::Button, true, name)
        });
        (end, x)
    });
    if ui.is_rect_visible(rect) {
        let fill = if tab.lit { c.red } else { c.key_bar };
        let (painter, ink) = face(ui, rect, fill, tokens);
        let words = match tab.change {
            _ if deleting => Text::ConfirmDelete.name().to_uppercase(),
            None => "+".to_owned(),
            Some(_) => tab.name.clone(),
        };
        label(
            &painter,
            body.shrink2(vec2(tokens.sizes.space_1 * point, 0.0)),
            words,
            (ink, point),
        );
        if let Some((end, _)) = &cross {
            label(&painter, *end, "×".to_owned(), (ink, point));
        }
        side::ring(ui, &r, (rect, CornerRadius::ZERO), tokens);
        if let Some((end, x)) = &cross {
            side::ring(ui, x, (*end, CornerRadius::ZERO), tokens);
        }
    }
    (pressed, cross)
}

/// `words` in `ink`, centred in `rect` and as large as a tab's name while
/// they fit.
fn label(painter: &Painter, rect: Rect, words: String, (ink, point): (Color32, f32)) {
    let mut size = (NAME * point).max(side::NAME);
    let mut galley = painter.layout_job(side::name(words.clone(), size, ink));
    let fits = (rect.width() / galley.size().x).min(rect.height() / galley.size().y);
    if fits < 1.0 {
        size *= fits;
        galley = painter.layout_job(side::name(words, size, ink));
    }
    // The spacing after each line's last letter does not count.
    let at = rect.center() - (galley.size() - vec2(side::TRACKING * size, 0.0)) / 2.0;
    painter.galley(at, galley, ink);
}

/// The plus's kinds of deck, one under the other below `rect`, each as
/// tall as the least touch target.
fn drop(rect: Rect, (tokens, point): (&Tokens, f32)) -> [Rect; 2] {
    let tall = rect.height().max(tokens.sizes.touch_min * point);
    let first = Rect::from_min_size(rect.left_bottom(), vec2(rect.width(), tall));
    [0.0, 1.0].map(|n| first.translate(vec2(0.0, n * tall)))
}

/// A kind of deck the plus drops, at `rect`: says whether it was pressed.
fn adding(ui: &Ui, rect: Rect, product: Product, look: (&Tokens, f32)) -> bool {
    let (tokens, point) = look;
    let name = format!("+ {}", product.name());
    let r = ui.interact(
        rect,
        Id::unique(("set add", product.name())),
        Sense::click(),
    );
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
    let painter = ui.painter();
    let corners = CornerRadius::ZERO;
    side::paint_face(painter, (rect, corners), tokens.colours.key_bar, tokens);
    let ink = colour(side::ink(tokens.colours.key_bar, tokens));
    let words = rect.shrink2(vec2(tokens.sizes.space_1 * point, 0.0));
    label(painter, words, product.name().to_owned(), (ink, point));
    side::ring(ui, &r, (rect, corners), tokens);
    pressed(ui, &r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_has_a_tab_for_each_deck_the_mixer_and_a_plus_while_there_is_room() {
        let mut set = Set::default();
        let names = |set: &Set| tabs(set).into_iter().map(|t| t.name).collect::<Vec<_>>();
        assert_eq!(names(&set), ["GROOVER", "PLAYER", "MIXER", "Add a deck"]);
        let bar = tabs(&set);
        assert!(bar[0].lit && bar[..2].iter().all(|t| t.cross.is_some()));
        assert!(bar[2..].iter().all(|t| t.cross.is_none() && !t.lit));
        set.change(Change::Add(Product::Pl1));
        set.change(Change::Add(Product::Gb1));
        assert_eq!(
            names(&set),
            ["GROOVER A", "PLAYER 1", "PLAYER 2", "GROOVER B", "MIXER"],
            "two of a kind are told apart, and there is no room for a plus"
        );
        for _ in 0..3 {
            set.change(Change::Remove(0));
        }
        assert!(
            tabs(&set).iter().all(|t| t.cross.is_none()),
            "the last deck stays"
        );
    }

    #[test]
    fn the_bar_s_tabs_share_its_width_and_its_ends_take_a_third() {
        let row = Rect::from_min_size(pos2(10.0, 0.0), vec2(980.0, 36.0));
        let tabs = tabs(&Set::default());
        let places: Vec<Rect> = split(row, &tabs).collect();
        let width = places[0].width();
        assert!(places[..3].iter().all(|t| (t.width() - width).abs() < 1e-3));
        let grip = grip_of(row, &tabs);
        assert_eq!((grip.left(), grip.right()), (row.left(), places[0].left()));
        assert!((grip.width() - width / 3.0).abs() < 1e-3);
        assert!((places[3].width() - width / 3.0).abs() < 1e-3);
        assert!(places.windows(2).all(|w| w[1].left() == w[0].right()));
        assert!((places[3].right() - row.right()).abs() < 1e-3);
    }
}
