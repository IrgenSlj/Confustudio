//! The bench the device sits on. The device has one design size and is
//! scaled, never reflowed, but a window taller than it lets it grow up to
//! its reach in the bands its chassis names: at rest it fits the window; the zoom
//! keys, a ctrl-wheel or a pinch on the bench move in; a drag on the bench
//! pans; a double tap on the bench fits it again ([touch](../../docs/TOUCH.md)).
//!
//! Every product shows at the scale the widest fits, so a narrower one, a
//! mixer with fewer channels, is narrower on screen, never closer.
//!
//! The scale goes into the points egui lays out in, not into a transform of
//! finished shapes, so text and lines are drawn crisp at every zoom.

use egui::{Pos2, Rect, Vec2, pos2, vec2};

/// The device's design size, in its own points.
pub const DEVICE: Vec2 = vec2(980.0, 1340.0);
/// How far a thumb takes what stands out past its right edge: the side
/// keys and the settings gear.
pub const OUTBOARD: f32 = 46.0;
/// How far its tabs stand out, the same on the three sides that have
/// them: the set's bar on top, the track pad tab and the side keys.
pub const TABS: f32 = crate::chassis::SIDE_WIDTH;
/// The bench kept round the fitted device and its tabs, the same on
/// every side, in window pixels.
const EDGE: f32 = 8.0;
/// The bench a zoomed-in device may be panned to show past its edge, in
/// window pixels.
const MARGIN: f32 = 16.0;
/// How far past fit the view zooms.
pub const MAX_ZOOM: f32 = 4.0;
/// One press of a zoom key.
pub const STEP: f32 = 1.25;
/// A window with a side shorter than this, in pixels, is a phone's.
const PHONE: f32 = 500.0;
/// A narrow window keeps this band of bench under the device for the zoom
/// keys, so they never cover the keys along its bottom edge: a key's
/// touch height, its gap below and the bench above, in window pixels.
const RESERVE: f32 = 68.0;
/// The bench ZOOM IN takes at the window's right, with its margin, in
/// window pixels: a device that leaves this beside it needs no band.
const KEYS: f32 = 128.0;
/// And with the key of the other view beside it, over two consoles that
/// share a window neither fills alone.
const BOTH_KEYS: f32 = 200.0;
/// Four equal growth steps between the design height and full reach.
const GROWTH_STEPS: f32 = 4.0;
/// How far a pinch spreads, or closes, before it leaves the zoom that
/// shows one console of several whole: fingers that scroll never hold
/// quite the same distance.
const HOLD: f32 = 1.12;
/// How near that zoom counts as at it, as a part.
const HELD: f32 = 1e-3;
/// Window pixels a side may be longer than its room and still count as
/// fitting it: what rounding leaves.
const HAIR: f32 = 0.5;

/// Whether `window` is a phone's, standing or on its side.
pub fn phone(window: Vec2) -> bool {
    window.min_elem() < PHONE
}

/// Whether `window` is narrow: too tall or too small to set the side gear
/// beside the device, so it opens in drawers and the zoom keys show.
pub fn narrow(window: Vec2) -> bool {
    window.x / window.y.max(1.0) <= 1.15 || window.x < 900.0
}

/// Which consoles the bench shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    /// The one in hand.
    One,
    /// It and another of its kind, side by side.
    Pair,
    /// The whole set.
    All,
}

/// Where the view is: how far past fit, and how far panned from centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stage {
    zoom: f32,
    pan: Vec2,
    /// The device's design size, in its own points.
    size: Vec2,
    /// How much taller it grows to fill a tall window, in its points.
    reach: f32,
    shows: Shows,
}

impl Default for Stage {
    fn default() -> Self {
        Self::FIT
    }
}

impl Stage {
    /// The whole of GB-1, centred.
    pub const FIT: Self = Self::fit(DEVICE, crate::chassis::REACH);

    /// The whole of a device of design `size`, centred, growing up to
    /// `reach` taller in a tall window.
    pub const fn fit(size: Vec2, reach: f32) -> Self {
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
            size,
            reach,
            shows: Shows::One,
        }
    }

    /// Fits several consoles using the same clock-independent view as a device.
    pub(crate) fn setup(size: Vec2, reach: f32, shows: Shows) -> Self {
        Self {
            shows,
            ..Self::fit(size, reach)
        }
    }

    pub(crate) fn shows(self) -> Shows {
        self.shows
    }

    /// Whether more than one console shows.
    pub(crate) fn is_setup(self) -> bool {
        self.shows != Shows::One
    }

    /// This device, whole and centred again.
    pub const fn refit(&self) -> Self {
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
            ..*self
        }
    }

    /// The device's height in `window`, in its points: its design height,
    /// grown to the tallest layout that fits at full width. Zoom leaves it.
    /// Several are each as tall as alone, so zooming in to one shows it as
    /// it shows alone.
    pub fn height(&self, window: Vec2) -> f32 {
        if self.is_setup() {
            return Self::FIT.height(window);
        }
        let room = self.room(window).size().max(Vec2::splat(1.0));
        let tall = room.y / room.x * self.across() - self.bar();
        layout_height(self.size.y, self.reach, tall)
    }

    /// How tall the set's bar stands on the device, in its points: over
    /// several it is as tall as over one, whatever their size ([`Self::lead`]).
    fn bar(&self) -> f32 {
        if self.is_setup() { 0.0 } else { TABS }
    }

    /// The room the set's bar takes above several consoles, in window
    /// pixels: what it takes on one alone.
    fn lead(&self, window: Vec2) -> f32 {
        if self.is_setup() {
            TABS * Self::FIT.scale(window)
        } else {
            0.0
        }
    }

    /// The part of `window` the device and its tabs rest in: all of it but
    /// the edge, a setup's bar above and the band a narrow one keeps for
    /// the zoom keys below.
    fn room(&self, window: Vec2) -> Rect {
        Rect::from_min_max(
            pos2(EDGE, EDGE + self.lead(window)),
            pos2(window.x - EDGE, window.y - self.below(window)),
        )
    }

    /// The bench kept under what shows, in window pixels: two consoles keep
    /// the zoom keys' band too where they leave the keys no room beside them.
    fn below(&self, window: Vec2) -> f32 {
        let alone = below(window);
        if self.shows != Shows::Pair || alone == RESERVE {
            return alone;
        }
        let (across, tall) = (self.across(), self.frame(window).y);
        let wide = across * (window.y - 2.0 * EDGE - self.lead(window)).max(1.0) / tall;
        if (window.x - wide) / 2.0 >= BOTH_KEYS {
            EDGE
        } else {
            RESERVE
        }
    }

    /// The room round what shows `tall` pixels high. Closer than two
    /// consoles rest, they pass under the zoom keys as a whole setup does.
    fn around(&self, tall: f32, window: Vec2) -> Rect {
        let room = self.room(window);
        if tall <= room.height() + HAIR {
            room
        } else {
            room.with_max_y(window.y - below(window))
        }
    }

    /// The width the scale fits, in points: the widest product's and what
    /// stands out past it, so the view never jumps between products.
    fn across(&self) -> f32 {
        self.size.x.max(DEVICE.x) + 2.0 * TABS
    }

    /// The device and its tabs: what centres and pans.
    fn frame(&self, window: Vec2) -> Vec2 {
        vec2(self.size.x + 2.0 * TABS, self.bar() + self.height(window))
    }

    /// Whether the whole device is in view at rest.
    pub fn fitted(&self) -> bool {
        *self == self.refit()
    }

    /// How far past fit, from 1 to [`closest`](Self::closest).
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// How far past fit it zooms: a setup as close to a console as one
    /// alone.
    pub fn closest(&self) -> f32 {
        MAX_ZOOM * (self.size.x / DEVICE.x).max(1.0)
    }

    /// Window pixels per device point.
    pub fn scale(&self, window: Vec2) -> f32 {
        let room = self.room(window).size().max(Vec2::splat(1.0));
        (room.x / self.across()).min(room.y / self.frame(window).y) * self.zoom
    }

    /// Where the device sits in the window, in window pixels: its frame
    /// centred, then panned, never further than shows the bench past it.
    pub fn device(&self, window: Vec2) -> Rect {
        let scale = self.scale(window);
        let frame = self.frame(window);
        let size = frame * scale;
        let limit = self.pan_limit(size, window);
        let pan = self.pan.clamp(-limit, limit);
        let device = vec2(self.size.x, self.height(window)) * scale;
        Rect::from_min_size(self.rest(scale, window) + pan, device)
    }

    /// Where the device's corner rests at `scale`, unpanned: its frame
    /// centred in the window, moved down or up just enough to keep a
    /// setup's bar and the zoom keys' band clear. Past the room it centres
    /// there, to pan. A narrower product centres where the widest does, so
    /// the set's bar never moves.
    fn rest(&self, scale: f32, window: Vec2) -> Pos2 {
        let frame = self.frame(window) * scale;
        let room = self.around(frame.y, window);
        let y = if frame.y <= room.height() + HAIR {
            // Its bar centres with it, as over one console.
            let lead = self.lead(window);
            let lowest = (room.bottom() - frame.y).max(room.top());
            ((window.y - frame.y + lead) / 2.0).clamp(room.top(), lowest)
        } else {
            room.center().y - frame.y / 2.0
        };
        pos2((window.x - frame.x) / 2.0, y) + vec2(TABS, self.bar()) * scale
    }

    /// Zoom to `zoom` past fit, keeping the device point under `at` still.
    pub fn zoom_at(&mut self, zoom: f32, at: Pos2, window: Vec2) {
        let zoom = zoom.clamp(1.0, self.closest());
        if zoom.is_nan() || zoom <= 1.0 {
            *self = self.refit();
            return;
        }
        let before = self.device(window);
        let point = (at - before.min) / before.width() * self.size.x;
        let frame = self.frame(window);
        let fit = self.refit().scale(window);
        let size = frame * fit * zoom;
        let pan = at - point * fit * zoom - self.rest(fit * zoom, window);
        self.zoom = zoom;
        let limit = self.pan_limit(size, window);
        self.pan = pan.clamp(-limit, limit);
    }

    /// The zoom at which a console of several is as large as alone, where
    /// that is closer than the whole of them.
    fn console_zoom(&self, window: Vec2) -> Option<f32> {
        let one = Self::FIT.scale(window) / self.refit().scale(window);
        (self.is_setup() && one > 1.01).then_some(one)
    }

    /// Zooms by `by` about `at`, as a pinch does. Several consoles come to
    /// rest where each is as large as alone, and stay there until the
    /// pinch has gone [`HOLD`] on; `spare` keeps how far it has.
    pub(crate) fn pinch(&mut self, by: f32, spare: &mut f32, at: Pos2, window: Vec2) {
        let mut to = self.zoom * by;
        if let Some(one) = self.console_zoom(window) {
            if (self.zoom / one - 1.0).abs() < HELD {
                *spare *= by;
                if (1.0 / HOLD..HOLD).contains(spare) {
                    return;
                }
                // Clear of the hold, however slow the pinch.
                let clear = if *spare > 1.0 {
                    2.0 * HELD
                } else {
                    -2.0 * HELD
                };
                to = one * (1.0 + clear) * by;
                *spare = 1.0;
            } else if (self.zoom < one) != (to < one) {
                *spare = 1.0;
                to = one;
            }
        }
        self.zoom_at(to, at, window);
    }

    /// Move the view by `by` window pixels while zoomed in.
    pub fn pan_by(&mut self, by: Vec2, window: Vec2) {
        if self.zoom > 1.0 {
            let size = self.frame(window) * self.scale(window);
            let limit = self.pan_limit(size, window);
            self.pan = (self.pan + by).clamp(-limit, limit);
        }
    }

    /// Brings a point on the setup to the window's centre without changing scale.
    pub(crate) fn scroll_to(&mut self, x: f32, window: Vec2) {
        let scale = self.scale(window);
        self.pan_by(
            vec2(window.x / 2.0 - self.device(window).left() - x * scale, 0.0),
            window,
        );
    }

    fn pan_limit(&self, size: Vec2, window: Vec2) -> Vec2 {
        let mut limit = limit(size, self.around(size.y, window).size(), window);
        if self.is_setup() {
            // End consoles can sit at the centre, with empty bench on one side.
            limit.x = size.x / 2.0;
        }
        limit
    }
}

/// The bench kept under the device: the zoom keys' band in a narrow
/// window, else the edge. A wide one, a phone on its side, rests the
/// widest device clear of the keys without it, and keeps that height.
fn below(window: Vec2) -> f32 {
    if !narrow(window) {
        return EDGE;
    }
    let room = (window - Vec2::splat(2.0 * EDGE)).max(Vec2::splat(1.0));
    let across = DEVICE.x + 2.0 * TABS;
    let reach = crate::chassis::REACH;
    let tall = TABS + layout_height(DEVICE.y, reach, room.y / room.x * across - TABS);
    let wide = across * (room.x / across).min(room.y / tall);
    if (window.x - wide) / 2.0 >= KEYS {
        EDGE
    } else {
        RESERVE
    }
}

fn layout_height(design: f32, reach: f32, room: f32) -> f32 {
    if reach == 0.0 || room <= design {
        return design;
    }
    let part = ((room - design) / reach).min(1.0);
    design + reach * ((part * GROWTH_STEPS).floor() / GROWTH_STEPS)
}

/// How far a frame of `size` may move off its rest: none along a side
/// that fits the room, and past that no further than shows the margin of
/// bench beyond its edge.
fn limit(size: Vec2, room: Vec2, window: Vec2) -> Vec2 {
    let bounds = vec2(window.x, room.y);
    let past = |size: f32, room: f32, bounds: f32| {
        if size > room + HAIR {
            ((size - bounds) / 2.0 + MARGIN).max(0.0)
        } else {
            0.0
        }
    };
    vec2(
        past(size.x, room.x, bounds.x),
        past(size.y, room.y, bounds.y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::chassis::REACH;
    use egui::pos2;

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 40) as f32 / (1u64 << 24) as f32
        }

        fn window(&mut self) -> Vec2 {
            vec2(320.0 + 2600.0 * self.next(), 480.0 + 1600.0 * self.next())
        }
    }

    /// The device and its tabs: past both sides and on its top edge.
    fn frame(device: Rect) -> Rect {
        let tab = TABS * device.width() / DEVICE.x;
        Rect::from_min_max(device.min - Vec2::splat(tab), device.max + vec2(tab, 0.0))
    }

    /// At rest the device with its tabs is as big as fits inside one small
    /// edge, centred across and down; only the zoom keys' band lifts it.
    /// ZOOM IN stands beside it when it keeps no band.
    #[test]
    fn at_rest_the_device_and_its_tabs_fit_centred() {
        let mut rng = Rng(0x5eed);
        for _ in 0..500 {
            let window = rng.window();
            let outer = frame(Stage::FIT.device(window));
            let room = Stage::FIT.room(window);
            let band = window.y - room.bottom() > EDGE;
            assert!(!band || narrow(window), "a band only when narrow");
            assert!(
                band || !narrow(window) || window.x - outer.max.x >= KEYS - 0.01,
                "ZOOM IN clears {outer:?} in {window:?}"
            );
            assert!(
                room.expand(0.01).contains_rect(outer),
                "{outer:?} in {window:?}"
            );
            let off = window / 2.0 - outer.center().to_vec2();
            assert!(off.x.abs() < 0.01, "centred across");
            assert!(
                off.y.abs() < 0.01 || (band && (outer.bottom() - room.bottom()).abs() < 0.01),
                "centred down, or on the zoom keys' band"
            );
            let spare = room.size() - outer.size();
            assert!(spare.min_elem().abs() < 0.01, "as big as fits");
            let tall = Stage::FIT.height(window);
            assert!((DEVICE.y..=DEVICE.y + REACH).contains(&tall));
            let wide = DEVICE.x + 2.0 * TABS;
            assert!((outer.width() / outer.height() - wide / (TABS + tall)).abs() < 1e-4);
            let available = room.height() / room.width() * wide - TABS;
            if (DEVICE.y..DEVICE.y + REACH).contains(&available) {
                assert!(tall <= available + 0.01, "tallest full-width layout");
                assert!(available - tall <= REACH / GROWTH_STEPS + 0.01);
            }
        }
    }

    /// A window taller than the device grows it, up to its reach; a wide
    /// one leaves it at its design height.
    #[test]
    fn a_tall_window_grows_the_device() {
        let phone = vec2(414.0, 700.0);
        let grown = Stage::FIT.height(phone);
        assert!(
            grown > DEVICE.y + 0.5 * REACH && grown < DEVICE.y + REACH,
            "{grown}"
        );
        assert_eq!(Stage::FIT.height(vec2(414.0, 2000.0)), DEVICE.y + REACH);
        assert_eq!(Stage::FIT.height(vec2(1280.0, 800.0)), DEVICE.y);
        let board = Stage::fit(DEVICE, 0.0);
        assert_eq!(board.height(phone), DEVICE.y, "a board keeps its height");
        let mut zoomed = Stage::FIT;
        zoomed.zoom_at(2.0, pos2(200.0, 300.0), phone);
        assert_eq!(zoomed.height(phone), grown, "zoom leaves it");
    }

    /// A narrower product, a mixer with fewer channels, shows at the
    /// widest one's scale with the same top and middle: switching to it
    /// never jumps.
    #[test]
    fn a_narrower_device_keeps_the_scale() {
        let mixer = Stage::fit(vec2(DEVICE.x - 3.0 * 131.88, DEVICE.y), REACH);
        let windows = [
            (414.0, 718.0),
            (718.0, 414.0),
            (912.0, 1368.0),
            (1440.0, 900.0),
        ];
        for window in windows.map(|(x, y)| vec2(x, y)) {
            assert_eq!(mixer.scale(window), Stage::FIT.scale(window), "{window:?}");
            let scale = mixer.scale(window);
            let (wide, narrow) = (Stage::FIT.device(window), mixer.device(window));
            assert!(narrow.width() < wide.width() - 300.0 * scale);
            assert!(
                (narrow.center().x - wide.center().x).abs() < 0.01,
                "{window:?}"
            );
            assert!((narrow.top() - wide.top()).abs() < 0.01, "{window:?}");
        }
    }

    /// Zooming keeps the point under the pointer still, unless that would
    /// take the device past its edge.
    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        let mut rng = Rng(0xc0ffee);
        for _ in 0..500 {
            let window = rng.window();
            let mut stage = Stage::FIT;
            let at = pos2(window.x * rng.next(), window.y * rng.next());
            stage.zoom_at(1.0 + 3.0 * rng.next(), at, window);
            let before = stage.device(window);
            let point = (at - before.min) / before.width();
            let free = |s: &Stage| {
                let room = s.pan_limit(s.frame(window) * s.scale(window), window);
                s.pan.x.abs() < room.x - 0.01 && s.pan.y.abs() < room.y - 0.01
            };
            stage.zoom_at(stage.zoom() * STEP, at, window);
            let after = stage.device(window);
            if free(&stage) {
                let moved =
                    before.min + point * before.width() - (after.min + point * after.width());
                assert!(moved.length() < 0.05, "{moved:?}");
            }
            assert!(after.width() >= before.width() - 0.01);
        }
    }

    /// Several consoles at the size of one alone fit the window's height
    /// and move only along the row; closer, they move both ways.
    #[test]
    fn several_consoles_move_up_and_down_only_past_a_consoles_size() {
        let mut rng = Rng(0xdec5);
        for _ in 0..500 {
            let window = rng.window();
            for (wide, shows) in [(2900.0, Shows::All), (2100.0, Shows::Pair)] {
                let mut stage = Stage::setup(vec2(wide, DEVICE.y), REACH, shows);
                let Some(one) = stage.console_zoom(window) else {
                    continue;
                };
                stage.zoom_at(one, (window / 2.0).to_pos2(), window);
                let rest = stage.device(window);
                let room = stage.around(rest.height(), window);
                assert!(rest.top() >= room.top() - HAIR && rest.bottom() <= room.bottom() + HAIR);
                stage.pan_by(vec2(-40.0, 70.0), window);
                let along = stage.device(window);
                assert_eq!(along.top(), rest.top());
                assert!((along.left() - rest.left() + 40.0).abs() < 0.01);
                stage.zoom_at(one * MAX_ZOOM, (window / 2.0).to_pos2(), window);
                let close = stage.device(window);
                assert!(close.height() > room.height());
                let ends = [1e5, -1e5].map(|by| {
                    stage.pan_by(vec2(0.0, by), window);
                    stage.device(window).top()
                });
                assert!(ends[0] > ends[1] + 1.0, "{ends:?}");
            }
        }
    }

    /// A pinch comes to rest where a console is as large as alone, holds
    /// there while the fingers stray, and goes on once it means to.
    #[test]
    fn a_pinch_holds_at_a_consoles_size() {
        let window = vec2(490.0, 899.0);
        let at = (window / 2.0).to_pos2();
        let mut stage = Stage::setup(vec2(2900.0, DEVICE.y), REACH, Shows::All);
        let one = stage.console_zoom(window).expect("closer than the row");
        let mut spare = 1.0;
        while stage.zoom() < one {
            stage.pinch(1.03, &mut spare, at, window);
        }
        assert_eq!(stage.zoom(), one);
        for by in [1.04, 0.95, 1.05, 0.93, 1.02] {
            stage.pinch(by, &mut spare, at, window);
            assert_eq!(stage.zoom(), one, "held");
        }
        for _ in 0..200 {
            stage.pinch(1.002, &mut spare, at, window);
        }
        assert!(stage.zoom() > one * 1.1, "a slow pinch leaves it too");
        while stage.zoom() > one {
            stage.pinch(0.97, &mut spare, at, window);
        }
        assert_eq!(stage.zoom(), one, "and it holds on the way back");
    }

    /// However far it pans or zooms, some of the device stays in view, and
    /// the bench shows no wider than the margin past its edge, above the
    /// band a narrow window keeps.
    #[test]
    fn the_device_never_leaves() {
        let mut rng = Rng(0xbe4c);
        for _ in 0..500 {
            let window = rng.window();
            let mut stage = Stage::FIT;
            for _ in 0..8 {
                let at = pos2(window.x * rng.next(), window.y * rng.next());
                stage.zoom_at(MAX_ZOOM * 1.5 * rng.next(), at, window);
                let by = vec2(rng.next() - 0.5, rng.next() - 0.5) * 6000.0;
                stage.pan_by(by, window);
                let device = frame(stage.device(window));
                let screen = Rect::from_min_size(Pos2::ZERO, window);
                assert!(device.intersects(screen));
                if device.width() > window.x {
                    assert!(
                        device.min.x <= MARGIN + 0.01 && device.max.x >= window.x - MARGIN - 0.01
                    );
                }
                let room = stage.room(window);
                if device.height() > room.height() {
                    assert!(
                        device.min.y <= room.top() + MARGIN + 0.01
                            && device.max.y >= room.bottom() - MARGIN - 0.01
                    );
                }
                assert!((1.0..=MAX_ZOOM).contains(&stage.zoom()));
            }
        }
    }

    /// Back to fit forgets the pan; at fit a drag does nothing.
    #[test]
    fn fit_forgets_the_pan() {
        let window = vec2(1280.0, 800.0);
        let mut stage = Stage::FIT;
        stage.pan_by(vec2(300.0, 300.0), window);
        assert!(stage.fitted(), "nothing to pan at fit");
        stage.zoom_at(2.0, pos2(100.0, 100.0), window);
        stage.pan_by(vec2(50.0, -20.0), window);
        assert!(!stage.fitted());
        stage.zoom_at(0.5, pos2(600.0, 400.0), window);
        assert_eq!(stage, Stage::FIT);
    }
}
