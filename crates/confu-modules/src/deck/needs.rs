//! Which pages of its take a deck needs, and which it can spare.

use confu_assets::pages::{PAGE, Pages, SLOTS};
use confu_sdk::track::Point;

use super::playhead::{Playhead, whole};

/// As much on either side of a place that it is heard at for a while.
const NEAR: u32 = PAGE as u32 / 2;

/// As many pages as are there at once, the most needed first.
pub(super) struct Needs {
    pages: [u32; SLOTS],
    count: usize,
}

impl Needs {
    pub fn pages(&self) -> &[u32] {
        &self.pages[..self.count]
    }

    // Out of line, as many places call them: they are no part of the render.

    /// The page of a place, and the one next to it that is nearer.
    #[inline(never)]
    fn near(&mut self, pages: &Pages, at: u32) {
        for at in [at, at.saturating_add(NEAR), at.saturating_sub(NEAR)] {
            self.add(pages.page(at));
        }
    }

    /// The pages of one side of a place, up to `count` of them.
    #[inline(never)]
    fn beyond(&mut self, pages: &Pages, at: u32, back: bool, count: u32) {
        let (first, last) = (pages.page(at), pages.page(u32::MAX));
        for by in 1..=count {
            let page = first.wrapping_add_signed(if back { -(by as i32) } else { by as i32 });
            if page <= last {
                self.add(page);
            }
        }
    }

    #[inline(never)]
    fn add(&mut self, page: u32) {
        if self.count < SLOTS && !self.pages().contains(&page) {
            self.pages[self.count] = page;
            self.count += 1;
        }
    }
}

impl Playhead {
    /// What it plays, or will after the jump that waits, and the next pages;
    /// then where it may be told to go at any time; then all that lies ahead.
    pub fn needs(&self, pages: &Pages) -> Needs {
        let mut needs = Needs {
            pages: [0; SLOTS],
            count: 0,
        };
        let out = |point: Point| point.at.saturating_add(point.length);
        let here = whole(self.here());
        needs.near(pages, here);
        needs.near(pages, whole(self.head));

        needs.beyond(pages, here, self.back, 2);
        if let Some(round) = self.turning() {
            needs.near(pages, round.at);
            needs.near(pages, out(round));
        }
        if let Some(shadow) = self.shadow() {
            needs.near(pages, whole(shadow));
        }
        for cue in self.cues() {
            needs.near(pages, cue.at);
        }
        for cue in self.cues() {
            needs.near(pages, out(cue));
        }
        needs.beyond(pages, here, self.back, SLOTS as u32);
        needs.beyond(pages, here, !self.back, SLOTS as u32);
        needs
    }

    /// The page that `page` can go over, when no slot is free and it is
    /// needed: the farthest one that is neither needed nor being read.
    pub fn spare(&self, pages: &Pages, page: u32) -> Option<u32> {
        if pages.room() {
            return None;
        }
        let needs = self.needs(pages);
        let left = self.fade.as_ref().map(|fade| pages.page(whole(fade.head)));
        let here = pages.page(whole(self.here()));
        let held = pages.held().iter().copied();
        needs.pages().contains(&page).then_some(())?;
        held.filter(|held| !needs.pages().contains(held) && Some(*held) != left)
            .max_by_key(|held| held.abs_diff(here))
    }
}
