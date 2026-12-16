//! The device's chassis (D4): its five bands top to bottom, as the first
//! version laid them, and where its screws and transport keys sit. Pure
//! geometry in points, from the device's rect.

use egui::{Pos2, Rect, Vec2, pos2, vec2};

use crate::stage::OUTBOARD;

/// The chassis padding: top, sides, bottom.
const PAD: [f32; 3] = [20.0, 26.0, 24.0];
/// The bands' heights but the middle's, which takes what is left.
const HEAD: f32 = 84.0;
const SCREEN: f32 = 380.0;
const UNDER: f32 = 82.0;
const STRIP: f32 = 92.0;
/// Between bands.
const GAP: f32 = 10.0;
/// Above the strip: as wide as the sides, so the tracks stand apart from
/// the pads.
const STRIP_GAP: f32 = PAD[1];

/// The transport column's width.
const TRANSPORT: f32 = 124.0;
/// Around the keys; between them only a hairline, one segmented column.
const KEYS_PAD: f32 = 4.0;
const KEYS_GAP: f32 = 1.0;
/// The transport keys, top to bottom: play, stop, record, instrument.
pub const KEYS: usize = 4;

/// Between the side keys.
const SIDE_GAP: f32 = 3.0;

/// Screws: their insets from each corner, and their slots' turns in
/// degrees. The lower right one stands clear of the round corner.
const SCREWS: [(f32, f32); 4] = [(10.0, 18.0), (10.0, 72.0), (10.0, 105.0), (18.0, 40.0)];
/// A screw's diameter.
const SCREW: f32 = 12.0;

/// Around the speaker's grille inside its housing, the same on every side.
const SPEAKER_PAD: Vec2 = vec2(10.0, 10.0);

/// The device's bands, top to bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chassis {
    /// The whole device.
    pub device: Rect,
    /// The wordmark and the speaker.
    pub head: Rect,
    /// The touchscreen: the transport keys and the page.
    pub screen: Rect,
    /// The performance controls under the screen.
    pub under: Rect,
    /// The area the view tabs pick.
    pub middle: Rect,
    /// The tracks.
    pub strip: Rect,
}

impl Chassis {
    /// The bands of the device at `device`.
    pub fn of(device: Rect) -> Self {
        let [top, side, bottom] = PAD;
        let (left, right) = (device.left() + side, device.right() - side);
        let band = |y: f32, h: f32| Rect::from_min_max(pos2(left, y), pos2(right, y + h));
        let head = band(device.top() + top, HEAD);
        let screen = band(head.bottom() + GAP, SCREEN);
        let under = band(screen.bottom() + GAP, UNDER);
        let strip = band(device.bottom() - bottom - STRIP, STRIP);
        let middle = Rect::from_min_max(
            pos2(left, under.bottom() + GAP),
            pos2(right, strip.top() - STRIP_GAP),
        );
        Self {
            device,
            head,
            screen,
            under,
            middle,
            strip,
        }
    }

    /// The screws' centres, upper left, upper right, lower left, lower
    /// right, with their slots' turns.
    pub fn screws(&self) -> [(Pos2, f32); 4] {
        let d = self.device;
        let corners = [
            (d.left_top(), vec2(1.0, 1.0)),
            (d.right_top(), vec2(-1.0, 1.0)),
            (d.left_bottom(), vec2(1.0, -1.0)),
            (d.right_bottom(), vec2(-1.0, -1.0)),
        ];
        let mut out = [(Pos2::ZERO, 0.0); 4];
        for (slot, ((corner, inwards), (inset, turn))) in
            out.iter_mut().zip(corners.into_iter().zip(SCREWS))
        {
            *slot = (corner + inwards * (inset + SCREW / 2.0), turn);
        }
        out
    }

    /// The transport column at the screen's left, ruled off on its right.
    pub fn transport(&self) -> Rect {
        let s = self.screen;
        Rect::from_min_max(s.min, pos2(s.left() + TRANSPORT, s.bottom()))
    }

    /// The screen's glass right of the transport column.
    pub fn glass(&self) -> Rect {
        let s = self.screen;
        Rect::from_min_max(pos2(s.left() + TRANSPORT, s.top()), s.max)
    }

    /// The speaker's housing at the head's right for a grille `grille`
    /// big, and the grille in it. Taller than the head, it stands over the
    /// band's edges as much above as below.
    pub fn speaker(&self, grille: Vec2) -> (Rect, Rect) {
        let size = grille + 2.0 * SPEAKER_PAD;
        let head = self.head;
        let corner = pos2(head.right() - size.x, head.center().y - size.y / 2.0);
        let housing = Rect::from_min_size(corner, size);
        (housing, Rect::from_min_size(corner + SPEAKER_PAD, grille))
    }

    /// The transport keys, top to bottom, filling the column's height:
    /// thumb targets on a touchscreen.
    pub fn keys(&self) -> [Rect; KEYS] {
        // The rule is the column's last point.
        let column = self.transport();
        let inner = Rect::from_min_max(column.min, pos2(column.right() - 1.0, column.bottom()))
            .shrink(KEYS_PAD);
        let n = KEYS as f32;
        let height = (inner.height() - (n - 1.0) * KEYS_GAP) / n;
        std::array::from_fn(|i| {
            let y = inner.top() + i as f32 * (height + KEYS_GAP);
            Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), height))
        })
    }

    /// `N` side keys out past the device's right edge, top to bottom, one
    /// height, from the under band's top to the middle's bottom.
    pub fn side<const N: usize>(&self) -> [Rect; N] {
        let (top, bottom) = (self.under.top(), self.middle.bottom());
        let n = N as f32;
        let height = (bottom - top - (n - 1.0) * SIDE_GAP) / n;
        std::array::from_fn(|i| {
            let y = top + i as f32 * (height + SIDE_GAP);
            Rect::from_min_size(pos2(self.device.right(), y), vec2(OUTBOARD, height))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::DEVICE;

    #[test]
    fn the_bands_tile_the_device_top_to_bottom() {
        let device = Rect::from_min_size(pos2(40.0, -30.0), DEVICE);
        let c = Chassis::of(device);
        let bands = [c.head, c.screen, c.under, c.middle, c.strip];
        for pair in bands[..4].windows(2) {
            assert_eq!(pair[1].top() - pair[0].bottom(), GAP, "{pair:?}");
        }
        assert_eq!(c.strip.top() - c.middle.bottom(), PAD[1], "as the sides");
        for band in bands {
            assert!(device.contains_rect(band), "{band:?}");
            assert_eq!(band.width(), DEVICE.x - 2.0 * PAD[1]);
        }
        assert_eq!(c.head.top() - device.top(), PAD[0]);
        assert_eq!(device.bottom() - c.strip.bottom(), PAD[2]);
        assert_eq!(c.middle.height(), 602.0, "the first version's middle");
    }

    #[test]
    fn the_screws_and_keys_sit_where_they_belong() {
        let c = Chassis::of(Rect::from_min_size(Pos2::ZERO, DEVICE));
        let [tl, tr, bl, br] = c.screws().map(|(at, _)| at);
        assert_eq!(tl, pos2(16.0, 16.0));
        assert_eq!(tr, pos2(DEVICE.x - 16.0, 16.0));
        assert_eq!(bl, pos2(16.0, DEVICE.y - 16.0));
        assert_eq!(br, DEVICE.to_pos2() - vec2(24.0, 24.0));
        // Clear of the screen, and the lower right one wholly inside the
        // device's round corner.
        for (at, _) in c.screws() {
            assert!(!c.screen.expand(SCREW / 2.0).contains(at));
        }
        let arc = DEVICE.to_pos2() - vec2(48.0, 48.0);
        assert!(br.distance(arc) <= 48.0 - SCREW / 2.0);
        let keys = c.keys();
        let column = c.transport();
        for pair in keys.windows(2) {
            assert!((pair[1].top() - pair[0].bottom() - KEYS_GAP).abs() < 1e-3);
        }
        for key in keys {
            assert!(column.contains_rect(key));
            assert!(key.height() >= 56.0, "a thumb target: {key:?}");
        }
        assert!((keys[KEYS - 1].bottom() - (column.bottom() - KEYS_PAD)).abs() < 1e-3);
    }

    #[test]
    fn the_speaker_stands_at_the_heads_right_over_its_edges() {
        let c = Chassis::of(Rect::from_min_size(Pos2::ZERO, DEVICE));
        let (housing, grille) = c.speaker(vec2(546.0, 77.0));
        assert_eq!(housing.size(), vec2(566.0, 97.0), "as wide a rim all round");
        assert_eq!(housing.right(), c.head.right());
        assert_eq!(housing.center().y, c.head.center().y);
        assert_eq!(grille.center(), housing.center());
        // Clear of the screws and the screen.
        for (at, _) in c.screws() {
            assert!(!housing.expand(SCREW / 2.0).contains(at));
        }
        assert!(housing.bottom() < c.screen.top());
    }

    #[test]
    fn the_fx_key_ends_with_the_middle_and_matches_the_tabs() {
        let c = Chassis::of(Rect::from_min_size(pos2(40.0, -30.0), DEVICE));
        let keys: [Rect; 3] = c.side();
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert_eq!(keys[0].top(), c.under.top());
        assert!(near(keys[2].bottom(), c.middle.bottom()), "{keys:?}");
        for pair in keys.windows(2) {
            assert!(near(pair[0].height(), pair[1].height()), "{pair:?}");
            assert!(near(pair[1].top() - pair[0].bottom(), SIDE_GAP), "{pair:?}");
        }
        assert_eq!(keys[0].left(), c.device.right(), "out past the edge");
    }
}
