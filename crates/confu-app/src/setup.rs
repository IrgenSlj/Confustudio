//! Side-by-side placement on the studio bench, in device points.

use egui::{Rangef, Rect, Vec2, vec2};

use crate::product::{DECKS, Product, Set};
use crate::stage::{DEVICE, OUTBOARD, Stage};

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
}

impl Setup {
    pub(crate) fn new(set: Set) -> Self {
        let decks = set.decks();
        let middle = decks.len().div_ceil(2);
        let mut consoles = [Console::default(); DECKS as usize + 1];
        let mut left = 0.0;
        for (i, tab) in (0..middle)
            .chain([decks.len()])
            .chain(middle..decks.len())
            .enumerate()
        {
            let product = decks
                .get(tab)
                .map_or_else(|| set.mixer(), |deck| deck.product);
            consoles[i] = Console {
                product,
                tab: tab as u8,
                left,
            };
            left += product.size().x + GAP;
        }
        Self {
            consoles,
            len: decks.len() + 1,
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
        let reach = self
            .consoles()
            .iter()
            .map(|c| c.product.reach())
            .fold(f32::INFINITY, f32::min);
        Stage::setup(size, reach)
    }

    pub(crate) fn zoom(&self, stage: &mut Stage, tab: u8, window: Vec2) {
        let i = self.index(tab);
        let console = self.consoles[i];
        let before = i.checked_sub(1).map(|p| self.consoles[p]);
        let after = self.consoles().get(i + 1).copied();
        let half_gap = |c: Console| c.width() / 2.0 + GAP;
        let left = before.map_or_else(
            || console.left - after.map_or(0.0, half_gap),
            Console::centre,
        );
        let right = after.map_or_else(
            || console.right() + before.map_or(0.0, half_gap),
            Console::centre,
        );
        stage.zoom_to(Rangef::new(left, right), window);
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
    fn studio_views_zoom_to_a_console_and_half_of_each_neighbour() {
        let mut set = Set::default();
        set.change(Change::Show(2));
        let setup = Setup::new(set);
        let window = vec2(1000.0, 900.0);
        let mut stage = setup.fit();
        let whole = stage.device(window);
        let visible = Rect::from_min_size(egui::Pos2::ZERO, window);
        assert!(visible.contains_rect(whole));

        let [left, mixer, right] = setup.consoles() else {
            panic!("three consoles")
        };
        assert_eq!(
            (left.product, mixer.product, right.product),
            (Product::Gb1, Product::Mx1(2), Product::Pl1)
        );
        setup.zoom(&mut stage, set.on(), window);
        let room = stage.device(window) / stage.scale(window);
        let physical = |c: &Console| c.rect(room) * stage.scale(window);
        assert!(physical(mixer).x_range().min > 0.0);
        assert!(physical(mixer).right() < window.x);
        assert!(physical(left).center().x.abs() < 0.001);
        assert!((physical(right).center().x - window.x).abs() < 0.001);
        let scale = stage.scale(window);
        setup.scroll(&mut stage, right.tab, window);
        let room = stage.device(window) / scale;
        assert!((right.rect(room).center().x * scale - window.x / 2.0).abs() < 0.001);
        assert_eq!(stage.scale(window), scale);
        assert_eq!(stage.refit().device(window), whole);
    }
}
