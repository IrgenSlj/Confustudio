//! Side-by-side placement on the studio bench, in device points.

use egui::{Rect, Vec2, vec2};

use crate::chassis::{REACH, SIDE_WIDTH};
use crate::product::{DECKS, Product, Set};
use crate::stage::{DEVICE, OUTBOARD, Shows, Stage};

/// Space for a console's side controls before the next chassis.
const GAP: f32 = OUTBOARD + 12.0;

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
}

impl Setup {
    /// The whole set, the mixer in the middle.
    pub(crate) fn new(set: Set) -> Self {
        let decks = set.decks().len();
        let middle = decks.div_ceil(2);
        let mut tabs: Vec<usize> = (0..decks).collect();
        tabs.insert(middle, decks);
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
        let decks = set.decks();
        let mut consoles = [Console::default(); DECKS as usize + 1];
        let mut left = 0.0;
        for (i, &tab) in tabs.iter().enumerate() {
            let product = decks
                .get(tab)
                .map_or_else(|| set.mixer(), |deck| deck.product);
            // GB-1 has a key out past its left edge too.
            if i > 0 && product == Product::Gb1 {
                left += SIDE_WIDTH;
            }
            consoles[i] = Console {
                product,
                tab: tab as u8,
                left,
            };
            left += product.size().x + GAP;
        }
        Self {
            consoles,
            len: tabs.len(),
            shows,
        }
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
        let size = vec2(self.consoles[self.len - 1].right(), DEVICE.y);
        Stage::setup(size, REACH, self.shows)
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
