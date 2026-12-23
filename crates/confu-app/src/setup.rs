//! Side-by-side placement on the studio bench, in device points.

use egui::{Rect, Vec2, vec2};

use crate::chassis::{REACH, SIDE_WIDTH};
use crate::product::{DECKS, Product, Set};
use crate::stage::{DEVICE, OUTBOARD, Shows, Stage};

/// Space for a console's side controls, and those out past the next one's
/// left edge: the same between any two, so a console that moves along the
/// row leaves the row as wide as it was.
const GAP: f32 = OUTBOARD + 12.0 + SIDE_WIDTH;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Console {
    pub product: Product,
    pub tab: u8,
    left: f32,
}

impl Console {
    pub(crate) fn rect(self, room: Rect) -> Rect {
        Rect::from_min_size(
            room.min + vec2(self.left, 0.0),
            vec2(self.product.size().x, room.height()),
        )
    }

    fn width(self) -> f32 {
        self.product.size().x
    }

    fn centre(self) -> f32 {
        self.left + self.width() / 2.0
    }

    fn right(self) -> f32 {
        self.left + self.width()
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Setup {
    consoles: [Console; DECKS as usize + 1],
    len: usize,
    shows: Shows,
    /// The tab a finger carries along the row: drawn over the others.
    carried: Option<u8>,
}

impl Setup {
    /// The whole set, in the order of its row.
    pub(crate) fn new(set: Set) -> Self {
        let tabs: Vec<usize> = set.row().map(usize::from).collect();
        Self::of(set, &tabs, Shows::All)
    }

    /// What `shows` asks for: none for one console, or for a pair where the
    /// one in hand has no other of its kind.
    pub(crate) fn showing(set: Set, shows: Shows) -> Option<Self> {
        match shows {
            Shows::One => None,
            Shows::Pair => Some(Self::of(set, &set.pair()?, shows)),
            Shows::All => Some(Self::new(set)),
        }
    }

    pub(crate) fn is_pair(&self) -> bool {
        self.shows == Shows::Pair
    }

    fn of(set: Set, tabs: &[usize], shows: Shows) -> Self {
        let mut consoles = [Console::default(); DECKS as usize + 1];
        for (console, &tab) in consoles.iter_mut().zip(tabs) {
            console.tab = tab as u8;
            console.product = set.product_at(tab as u8);
        }
        let mut setup = Self {
            consoles,
            len: tabs.len(),
            shows,
            carried: None,
        };
        setup.stand();
        setup
    }

    /// Stands the consoles side by side in their order.
    fn stand(&mut self) {
        let mut left = 0.0;
        for console in &mut self.consoles[..self.len] {
            console.left = left;
            left = console.right() + GAP;
        }
    }

    /// The place in the row the console in `tab` takes, `gone` points from
    /// its own: it pushes past each one whose middle its edge has reached.
    pub(crate) fn place(&self, tab: u8, gone: f32) -> usize {
        let at = self.index(tab);
        let own = self.consoles[at];
        let (left, right) = (own.left + gone, own.right() + gone);
        let (before, after) = (&self.consoles()[..at], &self.consoles()[at + 1..]);
        at + after.iter().filter(|c| c.centre() < right).count()
            - before.iter().filter(|c| c.centre() > left).count()
    }

    /// The row while a finger has the console in `tab`, `gone` points from
    /// its place: it goes with the finger, and the others make room.
    pub(crate) fn carry(mut self, tab: u8, gone: f32) -> Self {
        let (at, to) = (self.index(tab), self.place(tab, gone));
        let left = self.consoles[at].left + gone;
        if at < to {
            self.consoles[at..=to].rotate_left(1);
        } else {
            self.consoles[to..=at].rotate_right(1);
        }
        self.stand();
        self.consoles[to].left = left;
        self.carried = Some(tab);
        self
    }

    /// The consoles in the order they are drawn, one a finger carries last.
    pub(crate) fn drawn(&self) -> impl Iterator<Item = &Console> + Clone {
        let held = |c: &&Console| Some(c.tab) == self.carried;
        let rest = self.consoles().iter().filter(move |c| !held(c));
        rest.chain(self.consoles().iter().filter(held))
    }

    pub(crate) fn consoles(&self) -> &[Console] {
        &self.consoles[..self.len]
    }

    fn index(&self, tab: u8) -> usize {
        self.consoles()
            .iter()
            .position(|c| c.tab == tab)
            .expect("a tab for each console")
    }

    pub(crate) fn picked(&self, tab: u8) -> Console {
        self.consoles[self.index(tab)]
    }

    pub(crate) fn fit(&self) -> Stage {
        let [first, last] = [0, self.len - 1].map(|at| self.consoles[at]);
        let ends = [first, last].map(|c| c.width() / 2.0);
        Stage::setup(vec2(last.right(), DEVICE.y), REACH, (self.shows, ends))
    }

    /// One zoom in from the whole of it: to the size a console has alone,
    /// on the one in hand, or `by` where it is as large already.
    pub(crate) fn zoom(&self, stage: &mut Stage, by: f32, tab: u8, window: Vec2) {
        let alone = Stage::FIT.scale(window) / stage.scale(window);
        let by = if alone > 1.01 { alone } else { by };
        stage.zoom_at(stage.zoom() * by, (window / 2.0).to_pos2(), window);
        self.scroll(stage, tab, window);
    }

    pub(crate) fn scroll(&self, stage: &mut Stage, tab: u8, window: Vec2) {
        stage.scroll_to(self.picked(tab).centre(), window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::product::Change;

    #[test]
    fn studio_views_zoom_to_a_console_as_large_as_alone() {
        let mut set = Set::default();
        set.change(Change::Show(2));
        let setup = Setup::new(set);
        // A phone standing up, a laptop.
        for window in [vec2(490.0, 899.0), vec2(1440.0, 900.0)] {
            let mut stage = setup.fit();
            let whole = stage.device(window);
            let visible = Rect::from_min_size(egui::Pos2::ZERO, window);
            assert!(visible.contains_rect(whole), "all of it at once");
            let [left, mixer, right] = setup.consoles() else {
                panic!("three consoles")
            };
            assert_eq!(
                (left.product, mixer.product, right.product),
                (Product::Gb1, Product::Mx1(2), Product::Pl1)
            );
            setup.zoom(&mut stage, 1.5, set.on(), window);
            let near = |a: f32, b: f32| (a - b).abs() < 0.01;
            let scale = stage.scale(window);
            assert!(near(scale, Stage::FIT.scale(window)), "as large as alone");
            assert_eq!(stage.height(window), Stage::FIT.height(window));
            let middle = |c: &Console, stage: &Stage| {
                c.rect(stage.device(window) / scale).center().x * scale
            };
            assert!(near(middle(mixer, &stage), window.x / 2.0));
            // It scrolls freely: two consoles share the window evenly.
            let by = (mixer.right() + right.left) / 2.0 * scale + stage.device(window).left();
            stage.pan_by(vec2(window.x / 2.0 - by, 0.0), window);
            let room = stage.device(window) / scale;
            let edges = [mixer.rect(room).right(), right.rect(room).left()].map(|x| x * scale);
            assert!(near(edges[0] + edges[1], window.x), "{edges:?}");
            setup.scroll(&mut stage, right.tab, window);
            assert!(near(middle(right, &stage), window.x / 2.0));
            assert_eq!(stage.scale(window), scale);
            assert_eq!(stage.refit().device(window), whole);
        }
    }
}
