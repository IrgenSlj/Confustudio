//! The products on the bench: GB-1, the groovebox; PL-1, the player;
//! MX-1, the mixer with one to four channels, narrower for each one fewer.
//! A set holds them: GB-1s and PL-1s as decks, each on a channel of MX-1.
//! The bar's tabs on the device's top edge put one on the bench, and add
//! and take away decks.

use std::cell::RefCell;
use std::sync::Arc;

use egui::epaint::Shape;
use egui::{
    Align2, Color32, CornerRadius, FontFamily, Id, Order, Painter, PointerButton, Pos2, Rangef,
    Rect, Response, Role, Sense, TextureHandle, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use confu_widgets::board::{Board, Faces};
use confu_widgets::stretch::{self, Stretch};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{STAGE, STUDIO, Tokens};

use crate::app::{Action, DOUBLE_TAP_MS};
use crate::chassis::PAD;
use crate::faces::{self, Live};
use crate::pull;
use crate::side;
use crate::stage::{DEVICE, TABS, TOP};
use crate::view::pressed;

/// One product, as the bench shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Product {
    /// GB-1, the groovebox.
    #[default]
    Gb1,
    /// PL-1, the player.
    Pl1,
    /// MX-1, the mixer, with this many channels, 1 to [`CHANNELS`].
    Mx1(u8),
}

/// The mixer's most channels.
pub const CHANNELS: u8 = 4;
/// The set's tabs' names: as large as the side tabs', and never smaller
/// than this many window pixels while they fit.
const NAME: f32 = 11.0;
/// One mixer channel's width, in points.
const CHANNEL: f32 = 131.88;
/// The mixer's width outside its channels: mic and headphones on the
/// left, master and effects on the right.
const MIXER_SIDES: f32 = DEVICE.x - CHANNEL * CHANNELS as f32;

impl Product {
    /// The design size, in points. Every product stands as tall as GB-1,
    /// so any of them line up side by side.
    pub fn size(self) -> Vec2 {
        match self {
            Self::Gb1 | Self::Pl1 => DEVICE,
            Self::Mx1(n) => vec2(MIXER_SIDES + CHANNEL * f32::from(n), DEVICE.y),
        }
    }

    /// How much taller than its design it grows in a tall window, in
    /// points, as its [zones](crate::zones) say.
    pub fn reach(self) -> f32 {
        stretch::reach(&crate::zones::of(self))
    }

    /// What people call it: its name on the bar.
    pub fn name(self) -> &'static str {
        match self {
            Self::Gb1 => "GROOVER",
            Self::Pl1 => "PLAYER",
            Self::Mx1(_) => "MIXER",
        }
    }
}

/// The most decks a set holds: one for each of the mixer's channels.
pub const DECKS: u8 = CHANNELS;

/// A deck: a GB-1 or a PL-1 on one of the mixer's channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deck {
    /// What it is.
    pub product: Product,
    /// Its own place for its controls' states while it stays in the set,
    /// below [`DECKS`].
    pub id: u8,
}

/// The devices of a set: up to [`DECKS`] decks in channel order, MX-1
/// with a channel for each, and the one on the bench. View state, never
/// song data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Set {
    decks: [Deck; DECKS as usize],
    len: u8,
    /// The device on the bench: a deck's place, or `len` for the mixer.
    on: u8,
}

/// A change to the set, from its bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Put the deck at this place, or the mixer past the last, on the bench.
    Show(u8),
    /// Add a deck of this product on a new last channel, and show it.
    Add(Product),
    /// Take away the deck at this place, while another stays.
    Remove(u8),
}

impl Default for Set {
    /// GB-1 on the first channel and PL-1 on the second, GB-1 shown.
    fn default() -> Self {
        let deck = |product, id| Deck { product, id };
        let free = deck(Product::Gb1, 0);
        Self {
            decks: [deck(Product::Gb1, 0), deck(Product::Pl1, 1), free, free],
            len: 2,
            on: 0,
        }
    }
}

impl Set {
    /// The decks, in channel order.
    pub fn decks(&self) -> &[Deck] {
        &self.decks[..usize::from(self.len)]
    }

    /// The two-source blend has GB-1 on strip one and PL-1 on strip two.
    pub(crate) fn blend_slots(&self) -> Option<[usize; 2]> {
        match self.decks() {
            [outgoing, incoming]
                if outgoing.product == Product::Gb1 && incoming.product == Product::Pl1 =>
            {
                Some([usize::from(incoming.id), usize::from(DECKS + 1)])
            }
            _ => None,
        }
    }

    /// What the deck or mixer in tab `at` is called: its product's name,
    /// then its place among its own kind while the set has another, a
    /// letter for a groover and a number for a player.
    pub(crate) fn name_at(&self, at: u8) -> String {
        let at = usize::from(at);
        let Some(deck) = self.decks().get(at) else {
            return self.mixer().name().to_owned();
        };
        let kin = |decks: &[Deck]| decks.iter().filter(|d| d.product == deck.product).count();
        let (name, place) = (deck.product.name(), kin(&self.decks()[..at]));
        match deck.product {
            _ if kin(self.decks()) == 1 => name.to_owned(),
            Product::Gb1 => format!("{name} {}", char::from(b'A' + place as u8)),
            _ => format!("{name} {}", place + 1),
        }
    }

    /// The mixer, a channel for each deck.
    pub fn mixer(&self) -> Product {
        Product::Mx1(self.len)
    }

    /// The device on the bench: a deck's place, or past the last for the
    /// mixer.
    pub fn on(&self) -> u8 {
        self.on
    }

    /// The product on the bench.
    pub fn product(&self) -> Product {
        self.decks()
            .get(usize::from(self.on))
            .map_or(self.mixer(), |d| d.product)
    }

    /// Where the controls of the board-drawn device on the bench keep their
    /// states: a PL-1 deck's own place, or the mixer's for its width.
    /// None for GB-1, which keeps its own.
    pub fn slot(&self) -> Option<usize> {
        self.slot_at(self.on)
    }

    /// Where the controls of the deck or mixer in tab `at` keep their states.
    pub(crate) fn slot_at(&self, at: u8) -> Option<usize> {
        match self.decks().get(usize::from(at)) {
            Some(Deck {
                product: Product::Pl1,
                id,
            }) => Some(usize::from(*id)),
            Some(_) => None,
            None => Some(usize::from(DECKS + self.len - 1)),
        }
    }

    /// Makes `change`: whether the set or the device on the bench changed.
    pub fn change(&mut self, change: Change) -> bool {
        let before = *self;
        match change {
            Change::Show(at) => self.on = at.min(self.len),
            Change::Add(product) if self.len < DECKS && product != self.mixer() => {
                let taken = |id| self.decks().iter().any(|d| d.id == id);
                let id = (0..DECKS).find(|&id| !taken(id)).unwrap_or(0);
                self.decks[usize::from(self.len)] = Deck { product, id };
                self.on = self.len;
                self.len += 1;
            }
            Change::Remove(at) if self.len > 1 && at < self.len => {
                self.decks[usize::from(at)..usize::from(self.len)].rotate_left(1);
                self.len -= 1;
                // The bench keeps its device, or takes the one before.
                if self.on > at || self.on == self.len {
                    self.on = self.on.saturating_sub(1).min(self.len);
                }
            }
            _ => {}
        }
        *self != before
    }
}

/// The set's bar: one stripe of tabs on the device's top edge, square and
/// side by side with no gap, as tall as the side tabs are wide, each as
/// wide as the others and together as wide as the widest product, so they
/// keep their size between products.
/// Over a narrower device the row shows as wide as the device and
/// scrolls under a sideways drag: then a tab acts on its release, so a
/// drag never picks one. Each tab keeps its place over any product, the
/// row centred on the device until a drag moves it. A tab for each deck,
/// named as [`Set::name_at`] says, with a cross at its end while
/// another deck stays; the mixer's; then a plus a third as wide while
/// there is room, which drops the kinds of deck to add. Black, and red for the one on the
/// bench. A cross asks to be pressed again before it takes its deck away.
pub fn bar(
    ui: &Ui,
    tokens: &Tokens,
    (mut device, scale): (Rect, f32),
    set: &Set,
    setup: bool,
) -> Option<Action> {
    let s = &tokens.sizes;
    let point = 1.0 / scale;
    let zoom = device.width() / set.product().size().x;
    let tall = if setup {
        let screen = ui.max_rect();
        device.min.x = screen.left() + s.space_2 * point;
        device.max.x = screen.right() - s.space_2 * point;
        let tall = (TOP - s.space_2) * point;
        device.min.y = device.top().max(screen.top() + tall);
        tall
    } else {
        TABS * zoom
    };
    let wide = if setup {
        device.width()
    } else {
        DEVICE.x * zoom
    };
    let spare = (wide - device.width()).max(0.0);
    let tabs = tabs(set);
    let id = Id::unique("set bar");
    let asking: Asking = ui
        .data(|d| d.get_temp(id.with("asking")))
        .unwrap_or_default();
    let look = (tokens, point);
    // How far the row has scrolled, and which tab was on the bench.
    let (mut offset, was): (f32, Option<u8>) = ui
        .data(|d| d.get_temp(id.with("scroll")))
        .unwrap_or_default();
    let row_at = |offset: f32| {
        Rect::from_min_size(
            pos2(device.left() - offset, device.top() - tall),
            vec2(wide, tall),
        )
    };
    if was != Some(set.on()) {
        // Centred, as over the widest product, so no tab moves.
        offset = spare / 2.0;
    }
    let mut kept = Rect::NOTHING;
    let mut next = None;
    let mut picked = None;
    let view = Rect::from_min_size(
        pos2(device.left(), device.top() - tall),
        vec2(device.width(), tall),
    );
    // An area takes clicks over its whole size from its corner: it starts
    // where the fingers' reach does, or it would hang down over the head.
    let taken = reach(ui, view, look);
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(taken.min)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.expand_to_include_rect(taken);
            ui.set_clip_rect(Rect::from_x_y_ranges(device.x_range(), Rangef::EVERYTHING));
            let scrolls = spare > 0.0;
            if scrolls {
                let drag = ui.interact(taken, id.with("drag"), Sense::drag());
                if let Some(pull) = pull::of(ui, &drag) {
                    if pull.began {
                        ui.data_mut(|d| d.insert_temp(drag.id, offset));
                    }
                    let held = ui.data(|d| d.get_temp(drag.id)).unwrap_or(offset);
                    if pull.slides {
                        offset = held - pull.gone.x;
                    }
                }
            }
            offset = offset.clamp(0.0, spare);
            let row = row_at(offset);
            for (tab, rect) in tabs.iter().zip(split(row, &tabs)) {
                let (pressed, cross) = show_tab(ui, rect, tab, (asking, scrolls), look);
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
    ui.data_mut(|d| {
        d.insert_temp(id.with("asking"), next);
        d.insert_temp(id.with("scroll"), (offset, Some(set.on())));
    });
    picked.map(Action::Set)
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

/// The plus's width, as a part of another tab's.
const PLUS: f32 = 1.0 / 3.0;

/// `row` cut into the places of `tabs`, side by side: the plus a third
/// as wide as the others, which share the rest alike.
fn split(row: Rect, tabs: &[Tab]) -> impl Iterator<Item = Rect> {
    let part = |t: &Tab| if t.change.is_none() { PLUS } else { 1.0 };
    let each = row.width() / tabs.iter().map(part).sum::<f32>();
    let mut left = row.left();
    tabs.iter().map(move |t| {
        let right = left + each * part(t);
        let place = Rect::from_x_y_ranges(left..=right, row.y_range());
        left = right;
        place
    })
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
    (asking, scrolls): (Asking, bool),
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
    let pressed = if scrolls {
        r.clicked()
    } else {
        pressed(ui, &r)
    } && !tab.lit;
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
        // Nothing of it falls on the device below.
        let painter = ui
            .painter()
            .with_clip_rect(Rect::everything_above(rect.bottom()));
        let corners = CornerRadius::ZERO;
        let fill = if tab.lit { c.red } else { c.key_bar };
        side::paint_face(&painter, (rect, corners), fill, tokens);
        let ink = colour(side::ink(fill, tokens));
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
        side::ring(ui, &r, (rect, corners), tokens);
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

/// The board-drawn faces' files, by the names the page fetches them under:
/// each product's paint list, then its control sheet.
pub const FILES: [&str; 6] = [
    "pl1",
    "pl1-controls",
    "mx1-1ch",
    "mx1-2ch",
    "mx1-4ch",
    "mx1-controls",
];

type ReadFace = Result<Arc<Board>, ()>;

#[derive(Default)]
struct Delivery {
    files: [Option<Box<str>>; FILES.len()],
    faces: [Option<ReadFace>; 10],
    /// The faces painted so far.
    painted: u64,
}

thread_local! {
    static DELIVERY: RefCell<Delivery> = RefCell::new(Delivery::default());
}

/// Takes a received board file. A later delivery can replace a bad file.
pub fn give(name: &str, text: &str) -> bool {
    let Some(at) = FILES.iter().position(|&f| f == name) else {
        return false;
    };
    DELIVERY.with_borrow_mut(|delivery| {
        if delivery.files[at].as_deref() != Some(text) {
            delivery.files[at] = Some(text.into());
            let affected = match at {
                0 | 1 => 0..2,
                2 => 2..4,
                3 => 4..6,
                4 => 6..10,
                _ => 2..10,
            };
            delivery.faces[affected].fill(None);
        }
    });
    true
}

/// The full face builds so far, excluding font updates.
pub fn painted() -> u64 {
    DELIVERY.with_borrow(|delivery| delivery.painted)
}

/// Whether any face already requested could not be read.
pub(crate) fn board_failed() -> bool {
    DELIVERY.with_borrow(|delivery| delivery.faces.iter().flatten().any(Result::is_err))
}

impl Delivery {
    fn file(&self, at: usize) -> Option<&str> {
        #[cfg(not(target_arch = "wasm32"))]
        const BUILT_IN: [&str; 6] = [
            include_str!("../../../assets/boards/pl1.json"),
            include_str!("../../../assets/boards/pl1-controls.json"),
            include_str!("../../../assets/boards/mx1-1ch.json"),
            include_str!("../../../assets/boards/mx1-2ch.json"),
            include_str!("../../../assets/boards/mx1-4ch.json"),
            include_str!("../../../assets/boards/mx1-controls.json"),
        ];
        let given = self.files[at].as_deref();
        #[cfg(not(target_arch = "wasm32"))]
        let given = given.or(Some(BUILT_IN[at]));
        given
    }

    fn face(&mut self, product: Product, stage: bool) -> Option<ReadFace> {
        let (at, json, sheet) = match product {
            Product::Pl1 => (0, 0, 1),
            Product::Mx1(1) => (2, 2, 5),
            Product::Mx1(2) => (4, 3, 5),
            Product::Mx1(3) => (6, 4, 5),
            Product::Mx1(4) => (8, 4, 5),
            _ => return None,
        };
        let at = at + usize::from(stage);
        if let Some(face) = &self.faces[at] {
            return Some(face.clone());
        }
        let board = if product == Product::Mx1(3) {
            self.face(Product::Mx1(4), stage)?
                .and_then(|four| four.without_channel(4).map(Arc::new).ok_or(()))
        } else {
            let (json, sheet) = (self.file(json)?, self.file(sheet)?);
            Tokens::built_in(if stage { STAGE } else { STUDIO })
                .map_err(|_| ())
                .and_then(|tokens| {
                    Board::parse_with(json, sheet, &tokens)
                        .map(Arc::new)
                        .map_err(|_| ())
                })
        };
        self.faces[at] = Some(board.clone());
        Some(board)
    }
}

#[cfg(test)]
pub(crate) fn board(product: Product, stage: bool) -> Option<Arc<Board>> {
    DELIVERY
        .with_borrow_mut(|delivery| delivery.face(product, stage))
        .and_then(Result::ok)
}

/// A face painted from the origin, and the ramps it reads.
#[derive(Clone)]
struct Painted {
    /// The look, explicit zoom and how far the device grew.
    key: (bool, f32, f32),
    /// The density at which the labels were rasterized.
    density: f32,
    /// How full the font atlas stood once its words were laid out: less
    /// now, and the atlas was cleared, its words pointing into nothing.
    fill: f32,
    shapes: Arc<Vec<Shape>>,
    live: Arc<Live>,
    board: Arc<Board>,
    /// Held while the shapes are drawn.
    _atlas: TextureHandle,
}

/// The face of a board-drawn product at `zoom` past fit, from the
/// origin, to be moved where its device stands: its board past the
/// chassis, which GB-1's own code draws, less the controls a finger
/// works, which it hands back to draw as they stand. Grown `grown` points
/// taller as its zones say. Resizing within a layout can change label
/// density without rebuilding the board geometry or its hit areas.
pub fn face(ui: &Ui, tokens: &Tokens, (zoom, grown): (f32, f32), product: Product) -> Arc<Live> {
    let stage = tokens.theme == STAGE;
    let face = DELIVERY.with_borrow_mut(|delivery| delivery.face(product, stage));
    let board = match face {
        Some(Ok(board)) => board,
        loading => {
            let ink = colour(tokens.colours.ink);
            let at = (product.size() / 2.0).to_pos2();
            ui.painter().text(
                at,
                Align2::CENTER_CENTER,
                product.name(),
                egui::FontId::proportional(48.0),
                ink,
            );
            let status = if loading.is_none() {
                Text::FaceLoading
            } else {
                Text::FaceUnavailable
            };
            ui.painter().text(
                at + vec2(0.0, 42.0),
                Align2::CENTER_CENTER,
                status.name(),
                egui::FontId::proportional(18.0),
                ink,
            );
            return Arc::default();
        }
    };
    let key = (stage, zoom, grown);
    let id = Id::unique(("board face", product));
    let density = ui.ctx().pixels_per_point();
    let fill = || ui.ctx().fonts(|f| f.font_atlas_fill_ratio());
    let kept = ui
        .data(|d| d.get_temp::<Painted>(id))
        .filter(|p| p.key == key && Arc::ptr_eq(&p.board, &board));
    let painted = if let Some(mut painted) = kept {
        // The font atlas may roll over while the board's ramps and meshes
        // are still valid. Re-lay only its words, even at the same density.
        if painted.density != density || painted.fill > fill() {
            ui.ctx().fonts_mut(|fonts| {
                for shape in Arc::make_mut(&mut painted.shapes) {
                    faces::relabel(shape, fonts);
                }
                Arc::make_mut(&mut painted.live).relabel(fonts);
            });
            painted.density = density;
            painted.fill = fill();
            ui.data_mut(|d| d.insert_temp(id, painted.clone()));
        }
        painted
    } else {
        let ctx = ui.ctx();
        let zones = crate::zones::of(product);
        let tall = board.grown(&Stretch::new(&zones, grown));
        let atlas = tall.atlas(ctx);
        let faces = Faces {
            sans: FontFamily::Proportional,
            mono: FontFamily::Monospace,
            display: FontFamily::Name(crate::view::DISPLAY.into()),
        };
        // Feathering is expressed in design points at the explicit zoom,
        // so resize history cannot change the geometry of a cached face.
        let at = (Pos2::ZERO, zoom, &atlas);
        let live = faces::live(ctx, &tall, &faces, at);
        let shapes = tall.shapes(ctx, &faces, at, |i, p| {
            p.item >= CHASSIS && p.state == 0 && !live.hides(i, p)
        });
        let painted = Painted {
            key,
            density,
            fill: fill(),
            shapes: Arc::new(shapes),
            live: Arc::new(live),
            board,
            _atlas: atlas,
        };
        ui.data_mut(|d| d.insert_temp(id, painted.clone()));
        DELIVERY.with_borrow_mut(|delivery| delivery.painted += 1);
        painted
    };
    ui.painter().extend(painted.shapes.iter().cloned());
    painted.live
}

/// The paint list's first items, the chassis every product shares: the
/// gear, the body, its screws, the wordmark and the speaker.
const CHASSIS: u16 = 14;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chassis::Chassis;
    use confu_widgets::dots::Grille;

    #[test]
    fn every_product_has_the_speaker_its_width_holds() {
        let cols = |product: Product| {
            let device = Rect::from_min_size(egui::Pos2::ZERO, product.size());
            Chassis::of(device).grille_cols(Grille::WIDE.pitch)
        };
        assert_eq!(cols(Product::Gb1), Some(Grille::WIDE.cols));
        assert_eq!(cols(Product::Pl1), Some(Grille::WIDE.cols));
        // Too short to read a word, the narrowest mixers have none.
        let mixers = [1, 2, 3, 4].map(|n| cols(Product::Mx1(n)));
        assert_eq!(mixers, [None, None, Some(59), Some(78)]);
    }

    #[test]
    fn a_bad_face_can_be_replaced_without_restarting_the_interface() {
        const FACE: &str = include_str!("../../../assets/boards/pl1.json");
        // Use the same hand-in and reader as the running interface.
        assert!(give("pl1", "{}"));
        assert!(board(Product::Pl1, false).is_none());
        assert!(board_failed());
        assert!(give("pl1", FACE));
        assert!(board(Product::Pl1, false).is_some());
        assert!(!board_failed());
    }

    #[test]
    fn the_page_fetches_every_face_file() {
        let page = include_str!("../../confu-web/js/ui.js");
        let list = page.split("export const FACES = [").nth(1).unwrap();
        let names: Vec<&str> = (list.split(']').next().unwrap().split(','))
            .map(|n| n.trim().trim_matches('\''))
            .collect();
        assert_eq!(names, FILES);
    }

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
    fn the_bar_s_tabs_share_its_width_and_the_plus_takes_a_third() {
        let row = Rect::from_min_size(pos2(10.0, 0.0), vec2(980.0, 36.0));
        let tabs = tabs(&Set::default());
        let places: Vec<Rect> = split(row, &tabs).collect();
        let width = places[0].width();
        assert!(places[..3].iter().all(|t| (t.width() - width).abs() < 1e-3));
        assert!((places[3].width() - width / 3.0).abs() < 1e-3);
        assert!(places.windows(2).all(|w| w[1].left() == w[0].right()));
        assert!((places[3].right() - row.right()).abs() < 1e-3);
        assert_eq!(places[0].left(), row.left());
    }

    #[test]
    fn the_set_starts_two_decks_and_a_mixer_and_keeps_one_deck() {
        let mut set = Set::default();
        assert_eq!(set.mixer(), Product::Mx1(2));
        assert_eq!(set.product(), Product::Gb1);
        assert_eq!(set.slot(), None);
        // The mixer sits past the last deck, its slot after the decks'.
        assert!(set.change(Change::Show(2)));
        assert_eq!((set.product(), set.slot()), (Product::Mx1(2), Some(5)));
        // Decks come up to four, each PL-1 with its own slot, and show.
        assert!(set.change(Change::Add(Product::Pl1)));
        assert!(set.change(Change::Add(Product::Gb1)));
        assert!(!set.change(Change::Add(Product::Pl1)));
        assert_eq!(set.mixer(), Product::Mx1(4));
        assert!(set.change(Change::Show(2)));
        assert_eq!((set.product(), set.slot()), (Product::Pl1, Some(2)));
        // Taking a deck before the one shown keeps it shown.
        assert!(set.change(Change::Remove(0)));
        assert_eq!((set.on(), set.slot()), (1, Some(2)));
        // The last deck stays.
        for _ in 0..3 {
            set.change(Change::Remove(0));
        }
        assert_eq!(set.decks().len(), 1);
        assert!(!set.change(Change::Remove(0)));
        assert_eq!(set.mixer(), Product::Mx1(1));
        assert!(set.on() <= 1);
        // A slot freed takes the next PL-1.
        set.change(Change::Add(Product::Pl1));
        assert!(
            set.decks()
                .iter()
                .map(|d| d.id)
                .collect::<Vec<_>>()
                .windows(2)
                .all(|w| w[0] != w[1])
        );
    }
}
