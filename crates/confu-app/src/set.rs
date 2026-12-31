//! The set on the bench, data alone: GB-1, the groovebox; PL-1, the player;
//! MX-1, the mixer with one to four channels, narrower for each one fewer.
//! GB-1s and PL-1s are its decks, each on a channel of MX-1.

use egui::{Vec2, vec2};

use crate::stage::DEVICE;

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

    /// What people call it: its name on the bar.
    pub fn name(self) -> &'static str {
        match self {
            Self::Gb1 => "GROOVER",
            Self::Pl1 => "PLAYER",
            Self::Mx1(_) => "MIXER",
        }
    }
}

/// A kind of console, a tape on the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// GB-1s.
    Groover,
    /// PL-1s.
    Player,
    /// MX-1.
    Mixer,
}

impl Kind {
    /// What `product` is one of.
    pub fn of(product: Product) -> Self {
        match product {
            Product::Gb1 => Self::Groover,
            Product::Pl1 => Self::Player,
            Product::Mx1(_) => Self::Mixer,
        }
    }
}

/// The most decks a set holds: one for each of the mixer's channels.
pub const DECKS: u8 = CHANNELS;

/// The mixer's id in a set's row, past every deck's.
const MIXER: u8 = DECKS;

/// A deck: a GB-1 or a PL-1 on one of the mixer's channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deck {
    /// What it is.
    pub product: Product,
    /// Its own place for its controls' states while it stays in the set,
    /// below [`DECKS`].
    pub id: u8,
    /// Its colours, its own among its kind: see [`crate::look::Look`].
    pub skin: u8,
}

/// The devices of a set: up to [`DECKS`] decks in channel order, MX-1
/// with a channel for each, and the one on the bench. View state the page
/// keeps apart, never song data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Set {
    decks: [Deck; DECKS as usize],
    len: u8,
    /// The device on the bench: a deck's place, or `len` for the mixer.
    on: u8,
    /// The bench's order, left to right, which the channels never follow:
    /// each deck by its id, and the mixer as [`MIXER`].
    row: [u8; DECKS as usize + 1],
    /// The deck last on the bench of each kind of deck, by its id.
    last: [u8; 2],
}

impl Default for Set {
    /// GB-1 on the first channel and PL-1 on the second, the mixer between
    /// them, GB-1 shown.
    fn default() -> Self {
        let deck = |product, id| Deck {
            product,
            id,
            skin: 0,
        };
        let free = deck(Product::Gb1, 0);
        Self {
            decks: [deck(Product::Gb1, 0), deck(Product::Pl1, 1), free, free],
            len: 2,
            on: 0,
            row: [0, MIXER, 1, 0, 0],
            last: [0, 1],
        }
    }
}

impl Set {
    /// The decks, in channel order.
    pub fn decks(&self) -> &[Deck] {
        &self.decks[..usize::from(self.len)]
    }

    /// The mixer's channel the song plays on, from 0: the first GB-1's.
    pub(crate) fn groover(&self) -> Option<usize> {
        let mut decks = self.decks().iter();
        decks.position(|deck| deck.product == Product::Gb1)
    }

    /// The players: the mixer's channel each is on, from 0, and its id.
    pub(crate) fn players(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        (self.decks().iter().enumerate())
            .filter(|(_, deck)| deck.product == Product::Pl1)
            .map(|(strip, deck)| (strip, usize::from(deck.id)))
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

    /// The skin of the console in tab `at`: the mixer has the first.
    pub(crate) fn skin_at(&self, at: u8) -> u8 {
        (self.decks().get(usize::from(at))).map_or(0, |deck| deck.skin)
    }

    /// What the settings keep the console in tab `at` as: its kind and,
    /// past the first of it, its skin's place.
    pub(crate) fn key_at(&self, at: u8) -> String {
        let kind = match Kind::of(self.product_at(at)) {
            Kind::Groover => "gb1",
            Kind::Player => "pl1",
            Kind::Mixer => "mx1",
        };
        match self.skin_at(at) {
            0 => kind.to_owned(),
            skin => format!("{kind}-{}", skin + 1),
        }
    }

    /// The number of the player whose controls stand in `slot`, from 1.
    pub(crate) fn number_of(&self, slot: usize) -> usize {
        let players = self.decks().iter().filter(|d| d.product == Product::Pl1);
        1 + players.take_while(|d| usize::from(d.id) != slot).count()
    }

    /// The consoles' tabs in the bench's order.
    pub(crate) fn row(&self) -> impl DoubleEndedIterator<Item = u8> + '_ {
        (self.row[..=usize::from(self.len)].iter()).map(|&id| {
            let deck = self.decks().iter().position(|deck| deck.id == id);
            deck.map_or(self.len, |at| at as u8)
        })
    }

    /// The id of the console in `tab`: its deck's, or the mixer's.
    pub(crate) fn id_at(&self, tab: u8) -> u8 {
        (self.decks().get(usize::from(tab))).map_or(MIXER, |deck| deck.id)
    }

    /// What the console in `tab` is.
    pub(crate) fn product_at(&self, tab: u8) -> Product {
        (self.decks().get(usize::from(tab))).map_or(self.mixer(), |deck| deck.product)
    }

    /// The row's ids, in order.
    fn ids(&self) -> Vec<u8> {
        self.row[..=usize::from(self.len)].to_vec()
    }

    /// Lays the row out in this order of ids.
    fn lay(&mut self, row: &[u8]) {
        self.row[..row.len()].copy_from_slice(row);
        self.row[row.len()..].fill(0);
    }

    /// The tapes on the bar in order: each kind the set has, and the tab
    /// its tape brings up, the one on the bench or the last that was.
    pub(crate) fn tapes(&self) -> Vec<(Kind, u8)> {
        let tab = |kind| {
            if kind == Kind::Mixer {
                return Some(self.len);
            }
            let of = |&at: &u8| Kind::of(self.decks[usize::from(at)].product) == kind;
            let last = |&at: &u8| self.last[kind as usize] == self.decks[usize::from(at)].id;
            let mut decks = (0..self.len).filter(of);
            let first = decks.clone().next();
            (Some(self.on).filter(|on| *on < self.len && of(on)))
                .or_else(|| decks.find(last))
                .or(first)
        };
        let mut kinds: Vec<Kind> = Vec::new();
        for at in self.row() {
            let kind = Kind::of(self.product_at(at));
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        (kinds.into_iter())
            .filter_map(|kind| Some((kind, tab(kind)?)))
            .collect()
    }

    /// What the tape of the kind on the bench says while two of it show:
    /// GROOVER A + B.
    pub(crate) fn pair_name(&self) -> Option<String> {
        let [first, second] = self.pair()?;
        Some(self.joined(first as u8, second as u8))
    }

    /// The names of the decks of a kind in tabs `first` and `second` as one.
    fn joined(&self, first: u8, second: u8) -> String {
        let (first, second) = (self.name_at(first), self.name_at(second));
        let second = second.rsplit(' ').next().unwrap_or_default();
        format!("{first} + {second}")
    }

    /// Every name the tape of `kind` can say: each of its consoles', and
    /// each two's that can stand side by side.
    pub(crate) fn names_of(&self, kind: Kind) -> Vec<String> {
        if kind == Kind::Mixer {
            return vec![self.mixer().name().to_owned()];
        }
        let of = |&at: &u8| Kind::of(self.decks[usize::from(at)].product) == kind;
        let own: Vec<u8> = (0..self.len).filter(of).collect();
        let pairs = own.windows(2).map(|two| self.joined(two[0], two[1]));
        own.iter()
            .map(|&at| self.name_at(at))
            .chain(pairs)
            .collect()
    }

    /// The decks of the kind on the bench, in the bar's order, and where
    /// among them the one on it is, if there are two or more.
    fn alike(&self) -> Option<(Vec<usize>, usize)> {
        let on = usize::from(self.on);
        let kind = self.decks().get(on)?.product;
        let mut alike: Vec<usize> = (0..self.decks().len()).collect();
        alike.retain(|&at| self.decks[at].product == kind);
        let at = alike.iter().position(|&at| at == on)?;
        (alike.len() > 1).then_some((alike, at))
    }

    /// The decks of the kind on the bench, their places and names: none for
    /// the mixer.
    pub(crate) fn alike_names(&self) -> Vec<(u8, String)> {
        let decks = self.alike().map(|(decks, _)| decks).unwrap_or_default();
        (decks.into_iter())
            .map(|at| (at as u8, self.name_at(at as u8)))
            .collect()
    }

    /// The next deck of the same kind as the one on the bench, after the
    /// last the first again: none for a deck alone or the mixer.
    pub(crate) fn next_of_kind(&self) -> Option<u8> {
        let (alike, at) = self.alike()?;
        Some(alike[(at + 1) % alike.len()] as u8)
    }

    /// The deck on the bench and another of its kind, in the bar's order:
    /// the first two make a pair, then the next two, and an odd last one
    /// goes with the one before it.
    pub(crate) fn pair(&self) -> Option<[usize; 2]> {
        let (alike, at) = self.alike()?;
        let first = (at & !1).min(alike.len() - 2);
        Some([alike[first], alike[first + 1]])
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
                ..
            }) => Some(usize::from(*id)),
            Some(_) => None,
            None => Some(usize::from(DECKS + self.len - 1)),
        }
    }

    /// The row's ids, then each deck's kind (1 for a player), id and skin, as
    /// the page keeps them: nothing for the set a studio starts with. Which one
    /// is on the bench is not kept.
    pub(crate) fn kept(&self) -> Vec<f64> {
        let numbers = |set: &Self| {
            let mut numbers = set.ids();
            for deck in set.decks() {
                let player = u8::from(deck.product == Product::Pl1);
                numbers.extend([player, deck.id, deck.skin]);
            }
            numbers
        };
        let mut own = numbers(self);
        if own == numbers(&Self::default()) {
            own.clear();
        }
        own.into_iter().map(f64::from).collect()
    }

    /// The set of [`kept`](Self::kept)'s numbers, none unless it is whole.
    pub(crate) fn read(numbers: &[f64]) -> Option<Self> {
        let len = numbers.len() / 4;
        if !(1..=usize::from(DECKS)).contains(&len) || numbers.len() != 4 * len + 1 {
            return None;
        }
        let mut set = Self {
            len: len as u8,
            ..Self::default()
        };
        let id = |n: f64| (n as u8).min(MIXER);
        let (row, decks) = numbers.split_at(len + 1);
        let mut ids = 1 << MIXER;
        for (at, deck) in decks.chunks_exact(3).enumerate() {
            let product = if deck[0] == 1.0 {
                Product::Pl1
            } else {
                Product::Gb1
            };
            set.decks[at] = Deck {
                product,
                id: id(deck[1]),
                skin: id(deck[2]),
            };
            ids |= 1 << id(deck[1]);
        }
        // Each console once in the row, and no other.
        let row: Vec<u8> = row.iter().map(|&n| id(n)).collect();
        let stand = row.iter().fold(0u8, |all, id| all | 1 << id);
        if ids != stand || ids.count_ones() as usize != len + 1 {
            return None;
        }
        set.lay(&row);
        set.on = set.groover().unwrap_or(0) as u8;
        for deck in set.decks[..len].iter().rev() {
            set.last[Kind::of(deck.product) as usize] = deck.id;
        }
        Some(set)
    }

    /// Makes `change`: whether the set or the device on the bench changed.
    pub fn change(&mut self, change: Change) -> bool {
        let before = *self;
        match change {
            Change::Show(at) => self.on = at.min(self.len),
            Change::Add(product) => {
                let last = self.row().next_back().unwrap_or_default();
                return self.change(Change::Beside(product, last));
            }
            Change::Beside(product, by) if self.len < DECKS && product != self.mixer() => {
                let free = |taken: &dyn Fn(&Deck, u8) -> bool| {
                    let any = |n| self.decks().iter().any(|d| taken(d, n));
                    (0..DECKS).find(|&n| !any(n)).unwrap_or(0)
                };
                let id = free(&|deck, id| deck.id == id);
                let skin = free(&|deck, skin| deck.product == product && deck.skin == skin);
                let (mut row, by) = (self.ids(), self.id_at(by));
                let after = row
                    .iter()
                    .position(|&n| n == by)
                    .map_or(row.len(), |n| n + 1);
                row.insert(after, id);
                self.lay(&row);
                self.decks[usize::from(self.len)] = Deck { product, id, skin };
                self.on = self.len;
                self.len += 1;
            }
            Change::Remove(at) if self.len > 1 && at < self.len => {
                let (mut row, gone) = (self.ids(), self.id_at(at));
                row.retain(|&id| id != gone);
                self.lay(&row);
                self.decks[usize::from(at)..usize::from(self.len)].rotate_left(1);
                self.len -= 1;
                // The bench keeps its device, or takes the one before.
                if self.on > at || self.on == self.len {
                    self.on = self.on.saturating_sub(1).min(self.len);
                }
            }
            Change::Tape(kind, to) => {
                let of = |&id: &u8| {
                    let deck = self.decks().iter().find(|deck| deck.id == id);
                    Kind::of(deck.map_or(self.mixer(), |deck| deck.product))
                };
                let mut others = self.tapes();
                others.retain(|&(other, _)| other != kind);
                let next = others.get(usize::from(to)).map(|&(kind, _)| kind);
                let (own, mut row): (Vec<u8>, Vec<u8>) =
                    self.ids().iter().partition(|id| of(id) == kind);
                let before = (row.iter()).position(|id| Some(of(id)) == next);
                let before = before.unwrap_or(row.len());
                row.splice(before..before, own);
                self.lay(&row);
            }
            Change::Move(tab, to) => {
                let (mut row, id) = (self.ids(), self.id_at(tab));
                row.retain(|&other| other != id);
                row.insert(usize::from(to).min(row.len()), id);
                self.lay(&row);
            }
            _ => {}
        }
        if let Some(&Deck { product, id, .. }) = self.decks().get(usize::from(self.on)) {
            self.last[Kind::of(product) as usize] = id;
        }
        *self != before
    }
}

/// A change to the set, from its bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Put the deck at this place, or the mixer past the last, on the bench.
    Show(u8),
    /// Add a deck of this product on a new last channel at the end of the
    /// row, and show it.
    Add(Product),
    /// The same, right of the console in this tab.
    Beside(Product, u8),
    /// Take away the deck at this place, while another stays.
    Remove(u8),
    /// Move this kind's tape, and its consoles with it, to this place among
    /// the tapes on the bar.
    Tape(Kind, u8),
    /// Move the console in this tab to this place in the row.
    Move(u8, u8),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_of_a_kind_pair_in_the_bar_s_order() {
        let mut set = Set::default();
        let mut pairs = |changes: &[Change]| {
            for &change in changes {
                set.change(change);
            }
            [0, 1, 2, 3].map(|at| {
                set.change(Change::Show(at));
                set.pair()
            })
        };
        assert_eq!(pairs(&[]), [None; 4], "one of each, and the mixer");
        // GB-1, then three PL-1s: the odd last one goes with the second.
        let more = [Change::Add(Product::Pl1); 2];
        assert_eq!(
            pairs(&more),
            [None, Some([1, 2]), Some([1, 2]), Some([2, 3])]
        );
        // PL-1s alone, four of them.
        let four = [Change::Remove(0), Change::Add(Product::Pl1)];
        assert_eq!(
            pairs(&four),
            [Some([0, 1]), Some([0, 1]), Some([2, 3]), Some([2, 3])]
        );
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

    /// A console moves along the row and takes no channel with it; a deck
    /// comes in right of the one it was asked beside.
    #[test]
    fn the_row_moves_and_the_channels_stay() {
        let mut set = Set::default();
        let row = |set: &Set| set.row().collect::<Vec<_>>();
        assert_eq!(row(&set), [0, 2, 1], "the mixer in the middle");
        let decks = set.decks().to_vec();
        assert!(set.change(Change::Move(1, 0)));
        assert_eq!(row(&set), [1, 0, 2]);
        assert!(!set.change(Change::Move(2, 9)), "it is the last already");
        assert_eq!(set.decks(), decks);
        assert!(set.change(Change::Beside(Product::Pl1, 1)));
        assert_eq!((row(&set), set.on()), (vec![1, 2, 0, 3], 2));
        assert!(set.change(Change::Add(Product::Gb1)));
        assert_eq!(row(&set), [1, 2, 0, 4, 3]);
        // A kind's tape takes all of its consoles along.
        assert!(set.change(Change::Tape(Kind::Groover, 0)));
        assert_eq!(row(&set), [0, 3, 1, 2, 4]);
        assert!(set.change(Change::Remove(0)));
        assert_eq!(row(&set), [2, 0, 1, 3]);
    }

    /// A deck added wears the first skin none of its kind has, and keeps it
    /// while it stays, whatever leaves.
    #[test]
    fn each_deck_added_wears_a_skin_of_its_own_among_its_kind() {
        let mut set = Set::default();
        let skins = |set: &Set, kind| -> Vec<u8> {
            let of = set.decks().iter().filter(|d| d.product == kind);
            of.map(|d| d.skin).collect()
        };
        set.change(Change::Add(Product::Gb1));
        set.change(Change::Add(Product::Pl1));
        assert_eq!(skins(&set, Product::Gb1), [0, 1]);
        assert_eq!(skins(&set, Product::Pl1), [0, 1]);
        assert_eq!(set.skin_at(4), 0, "the mixer");
        set.change(Change::Remove(0));
        assert_eq!(skins(&set, Product::Gb1), [1], "it stays as it was");
        set.change(Change::Add(Product::Gb1));
        assert_eq!(skins(&set, Product::Gb1), [1, 0]);
    }
}
