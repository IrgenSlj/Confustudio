//! The device's chassis (D4): its five bands top to bottom, on design
//! round 3's margins, and where its screws, transport keys and side tabs
//! sit. Pure geometry in points, from the device's rect.

use egui::{Pos2, Rect, Vec2, pos2, vec2};

use confu_widgets::stretch::{Stretch, Zone};

use crate::stage::DEVICE;
use crate::strip;

/// The chassis padding: top, sides, bottom, one outer margin.
pub(crate) const PAD: [f32; 3] = [28.0; 3];
/// The bands' heights but the middle's, which takes what is left.
const HEAD: f32 = 92.0;
const SCREEN: f32 = 381.0;
const UNDER: f32 = 104.0;
const STRIP: f32 = 93.0;
/// Between bands.
const GAP: f32 = 13.0;
/// Above the strip: twice the gap, so the tracks stand apart from the
/// pads.
const STRIP_GAP: f32 = 2.0 * GAP;

/// The bands' tops at the design height.
const SCREEN_TOP: f32 = PAD[0] + HEAD + GAP;
const UNDER_TOP: f32 = SCREEN_TOP + SCREEN + GAP;
/// The foot of the performance strip at the design height.
pub const UNDER_FOOT: f32 = UNDER_TOP + UNDER;
const MIDDLE_TOP: f32 = UNDER_FOOT + GAP;
const STRIP_TOP: f32 = DEVICE.y - PAD[2] - STRIP;
/// The middle at the design height.
pub(crate) const MIDDLE: Vec2 = vec2(DEVICE.x - 2.0 * PAD[1], STRIP_TOP - STRIP_GAP - MIDDLE_TOP);
/// How much taller than its design a device grows, at most: the height that
/// squares every key of the groovebox, of which the pads take what the strip
/// leaves.
pub const REACH: f32 = GAP_GROWS + STRIP_SQUARES + SCREEN_SQUARES + PADS_SQUARE;
/// How much taller the screen grows for its transport keys to come out
/// square.
const SCREEN_SQUARES: f32 = {
    let n = KEYS as f32;
    n * (TRANSPORT - 1.0 - 2.0 * KEYS_GAP) + (n + 1.0) * KEYS_GAP - SCREEN
};
/// How much taller the strip would be with square track keys. It grows half
/// of that: more would weigh on the device's foot.
const STRIP_SQUARES: f32 = strip::width(MIDDLE.x) + 2.0 * SPACE - STRIP;
const STRIP_GROWS: f32 = STRIP_SQUARES / 2.0;
/// How much taller the middle grows for its pads to come out square.
const PADS_SQUARE: f32 = crate::pads::squares(MIDDLE.x) - MIDDLE.y;
/// The gap above the strip grows only to the margin beside it.
const GAP_GROWS: f32 = PAD[1] - STRIP_GAP;

/// How the height a device has grown is shared out, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shares {
    /// The screen, up to square transport keys.
    pub screen: f32,
    /// The pads, all that is left.
    pub pads: f32,
    /// The gap above the strip.
    pub gap: f32,
    /// The strip, half the way to square track keys.
    pub strip: f32,
}

/// Shares out the `grown` points a device is taller than its design: once
/// the gap above the strip is as wide as the margins, in equal parts to
/// the screen, the pads and the strip. The strip stops first, half the way to
/// square keys, then the screen at its square ones, and the pads go on.
pub fn shares(grown: f32) -> Shares {
    let gap = grown.clamp(0.0, GAP_GROWS);
    let left = (grown - gap).max(0.0);
    let strip = (left / 3.0).min(STRIP_GROWS);
    let screen = ((left - strip) / 2.0).min(SCREEN_SQUARES);
    Shares {
        screen,
        pads: left - strip - screen,
        gap,
        strip,
    }
}

/// The screen of a device `grown` points taller than its design: the same
/// on every product.
pub fn screen(grown: f32) -> Zone {
    Zone::band(SCREEN_TOP, SCREEN_TOP + SCREEN, shares(grown).screen)
}

/// Where GB-1 grows when `grown` points taller than its design.
pub fn zones(grown: f32) -> [Zone; 4] {
    let part = shares(grown);
    [
        screen(grown),
        Zone::band(MIDDLE_TOP, MIDDLE_TOP + MIDDLE.y, part.pads),
        Zone::gap(STRIP_TOP - GAP, part.gap),
        Zone::band(STRIP_TOP, STRIP_TOP + STRIP, part.strip),
    ]
}

/// The transport column's width.
const TRANSPORT: f32 = 124.0;
/// The one small margin of the middle and the strip, whatever the mode: from
/// the band's edge to its parts and between them, both ways.
pub const SPACE: f32 = 4.0;
/// Around the keys and between them only a hairline: one segmented column.
const KEYS_GAP: f32 = 1.0;
/// The transport keys, top to bottom: play, stop, record, instrument.
pub const KEYS: usize = 4;

/// The side tabs and the FX key, top to bottom.
pub const SIDE: usize = 6;
/// A side key's width, and between the side keys.
pub(crate) const SIDE_WIDTH: f32 = 36.0;
const SIDE_GAP: f32 = 4.0;

/// Screws: their insets from each corner, and their slots' turns in
/// degrees. The lower right one stands clear of the round corner.
const SCREWS: [(f32, f32); 4] = [(10.0, 18.0), (10.0, 72.0), (10.0, 105.0), (18.0, 40.0)];
/// A screw's diameter.
const SCREW: f32 = 12.0;

/// Around the speaker's grille inside its housing, the same on every side.
const SPEAKER_PAD: Vec2 = vec2(11.0, 10.0);
/// The head's room the wordmark keeps, left of the speaker's housing.
const WORDMARK_ROOM: f32 = 358.0;
/// The fewest holes across a speaker has: eight letters of five dots and
/// a gap. A head with less room has no speaker.
const GRILLE_MIN_COLS: usize = 8 * 6;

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
    /// How much wider than [`SIDE_WIDTH`] the side keys are, for a thumb at
    /// the window's edge.
    pub(crate) wider: f32,
}

impl Chassis {
    /// The bands of the device at `device`. One taller than its design
    /// grows as [`zones`] say: the head and the under band keep their
    /// heights.
    pub fn of(device: Rect) -> Self {
        let side = PAD[1];
        let (left, right) = (device.left() + side, device.right() - side);
        let zones = zones(device.height() - DEVICE.y);
        let grow = Stretch::new(&zones);
        let at = |y: f32| device.top() + y + grow.down(pos2(left, y));
        let span = |top: f32, bottom: f32| {
            Rect::from_min_max(pos2(left, at(top)), pos2(right, at(bottom)))
        };
        let head = span(PAD[0], PAD[0] + HEAD);
        let screen = span(SCREEN_TOP, SCREEN_TOP + SCREEN);
        let under = span(UNDER_TOP, UNDER_TOP + UNDER);
        let middle = span(MIDDLE_TOP, MIDDLE_TOP + MIDDLE.y);
        let strip = span(STRIP_TOP, STRIP_TOP + STRIP);
        Self {
            device,
            head,
            screen,
            under,
            middle,
            strip,
            wider: 0.0,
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

    /// How many holes across, `pitch` apart, the speaker's grille has: as
    /// many as the head holds beside the wordmark, so every product's
    /// speaker ends at the same margin, however wide the device; none when
    /// that is too few to read a word.
    pub fn grille_cols(&self, pitch: f32) -> Option<usize> {
        let room = self.head.width() - WORDMARK_ROOM - 2.0 * SPEAKER_PAD.x;
        let cols = (room / pitch).floor().max(0.0) as usize;
        (cols >= GRILLE_MIN_COLS).then_some(cols)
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
            .shrink(KEYS_GAP);
        let n = KEYS as f32;
        let height = (inner.height() - (n - 1.0) * KEYS_GAP) / n;
        std::array::from_fn(|i| {
            let y = inner.top() + i as f32 * (height + KEYS_GAP);
            Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), height))
        })
    }

    /// From the device's side to the window's edge, or as far as its side
    /// keys go where it is not alone.
    pub(crate) fn reach(&self) -> f32 {
        SIDE_WIDTH + self.wider * crate::stage::EDGE / crate::stage::EDGE_TABS
    }

    /// The side keys out past the device's right edge, top to bottom:
    /// the first beside the screen, the rest one height from the under
    /// band's top to the middle's bottom.
    pub fn side(&self) -> [Rect; SIDE] {
        let x = self.device.right();
        let out = x + SIDE_WIDTH + self.wider;
        let key = |top: f32, bottom: f32| Rect::from_min_max(pos2(x, top), pos2(out, bottom));
        let (top, bottom) = (self.middle.top(), self.middle.bottom());
        let n = (SIDE - 1) as f32;
        let height = (bottom - top - (n - 1.0) * SIDE_GAP) / n;
        std::array::from_fn(|i| match i {
            0 => key(self.screen.top(), self.screen.bottom()),
            i => {
                let y = top + (i - 1) as f32 * (height + SIDE_GAP);
                key(y, y + height)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bands_tile_the_device_top_to_bottom() {
        let device = Rect::from_min_size(pos2(40.0, -30.0), DEVICE);
        let c = Chassis::of(device);
        let bands = [c.head, c.screen, c.under, c.middle, c.strip];
        for pair in bands[..4].windows(2) {
            assert_eq!(pair[1].top() - pair[0].bottom(), GAP, "{pair:?}");
        }
        assert_eq!(
            c.strip.top() - c.middle.bottom(),
            STRIP_GAP,
            "twice the gap"
        );
        for band in bands {
            assert!(device.contains_rect(band), "{band:?}");
            assert_eq!(band.width(), DEVICE.x - 2.0 * PAD[1]);
        }
        assert_eq!(c.head.top() - device.top(), PAD[0]);
        assert_eq!(device.bottom() - c.strip.bottom(), PAD[2]);
        assert_eq!(c.middle.height(), 549.0, "the design's pads panel");
        assert_eq!(c.middle.size(), MIDDLE);
    }

    #[test]
    fn a_taller_device_shares_its_height_until_the_keys_are_square() {
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        let of = |grown: f32| {
            let size = DEVICE + vec2(0.0, grown);
            Chassis::of(Rect::from_min_size(pos2(40.0, -30.0), size))
        };
        let design = of(0.0);
        // How much wider than tall a pad, a transport key and a track key
        // are.
        let flat = |c: &Chassis| {
            let track = strip::Rail::of(c.strip);
            let pads = crate::pads::Grid::of(c.middle).pads;
            // A pad's face, without its side under it.
            let next = pads[crate::pads::COLUMNS + 1].min - pads[0].min;
            [
                next - Vec2::splat(SPACE),
                c.keys()[0].size(),
                vec2(track.width, track.view.height()),
            ]
            .map(|size| size.x - size.y)
        };
        let rest = flat(&design);
        assert!(rest.iter().all(|&by| by > 13.0), "wider at rest");
        for quarter in 1..=4 {
            let grown = REACH / 4.0 * quarter as f32;
            let c = of(grown);
            let part = shares(grown);
            let sum = part.screen + part.pads + part.gap + part.strip;
            assert!(near(sum, grown), "all of it: {part:?}");
            let bands =
                |c: &Chassis| [c.head, c.screen, c.under, c.middle, c.strip].map(|b| b.height());
            let grows = [0.0, part.screen, 0.0, part.pads, part.strip];
            for (i, by) in grows.into_iter().enumerate() {
                assert!(near(bands(&c)[i], bands(&design)[i] + by), "band {i}");
            }
            assert!(near(c.under.top() - c.screen.bottom(), GAP));
            assert!(near(c.middle.top() - c.under.bottom(), GAP));
            assert!(
                near(c.strip.top() - c.middle.bottom(), PAD[1]),
                "the margin"
            );
            assert!(near(c.device.bottom() - c.strip.bottom(), PAD[2]));
            // The track keys stop first, half the way to square; the pads
            // and the screen share alike until the transport's are square,
            // and the pads about are at the end, with what the strip left.
            let [pad, transport, track] = flat(&c);
            assert!(near(track, rest[2] / 2.0), "{track}");
            let over = (STRIP_SQUARES - STRIP_GROWS) / crate::pads::ROWS as f32;
            assert_eq!(near(pad, -over), quarter == 4, "{pad}");
            assert!(over < 2.0 && pad > -over - 0.01, "{pad}");
            if transport > 0.01 {
                assert!(near(part.screen, part.pads));
            }
            assert!(quarter < 4 || near(transport, 0.0), "{transport}");
        }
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
        assert!((keys[KEYS - 1].bottom() - (column.bottom() - KEYS_GAP)).abs() < 1e-3);
    }

    #[test]
    fn the_speaker_stands_at_the_heads_right_over_its_edges() {
        let c = Chassis::of(Rect::from_min_size(Pos2::ZERO, DEVICE));
        let (housing, grille) = c.speaker(vec2(544.0, 72.0));
        assert_eq!(housing.size(), vec2(566.0, 92.0), "a rim all round");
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
        let keys = c.side();
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert_eq!(keys[0].top(), c.screen.top(), "beside the screen");
        assert_eq!(keys[0].bottom(), c.screen.bottom());
        assert_eq!(keys[1].top(), c.middle.top(), "beside the pads");
        assert!(near(keys[SIDE - 1].bottom(), c.middle.bottom()), "{keys:?}");
        for pair in keys[1..].windows(2) {
            assert!(near(pair[0].height(), pair[1].height()), "{pair:?}");
            assert!(near(pair[1].top() - pair[0].bottom(), SIDE_GAP), "{pair:?}");
        }
        assert_eq!(keys[0].left(), c.device.right(), "out past the edge");
    }

    #[test]
    fn the_panels_sit_on_the_designs_margins() {
        // Design round 3, LAY-01, on a device at the origin.
        let c = Chassis::of(Rect::from_min_size(Pos2::ZERO, DEVICE));
        let span = |r: Rect| [r.top(), r.bottom()];
        assert_eq!(span(c.head), [28.0, 120.0]);
        assert_eq!(span(c.screen), [133.0, 514.0]);
        assert_eq!(span(c.under), [527.0, 631.0]);
        assert_eq!(span(c.middle), [644.0, 1193.0]);
        assert_eq!(span(c.strip), [1219.0, 1312.0]);
        assert_eq!([c.screen.left(), c.screen.right()], [28.0, 952.0]);
        let tabs = c.side().map(span);
        assert!((tabs[2][0] - 754.6).abs() < 1e-3, "{tabs:?}");
    }
}
