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

use egui::{Pos2, Rangef, Rect, Vec2, pos2, vec2};

/// The device's design size, in its own points.
pub const DEVICE: Vec2 = vec2(980.0, 1340.0);
/// How far its parts stand out past its right edge: the side keys, and
/// the settings gear with the room it slides out into under a pointer.
pub const OUTBOARD: f32 = 46.0;
/// The track pad mode tab on the left.
const TRACK_TAB: f32 = crate::chassis::SIDE_WIDTH;
/// The bench kept above the device for the set's bar, in window
/// pixels.
pub const TOP: f32 = 44.0;
/// The bench kept between the window's edge and what stands out from the
/// fitted device, in window pixels.
const EDGE: f32 = 6.0;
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
/// Four equal growth steps between the design height and full reach.
const GROWTH_STEPS: f32 = 4.0;

/// Whether `window` is a phone's, standing or on its side.
pub fn phone(window: Vec2) -> bool {
    window.min_elem() < PHONE
}

/// Whether `window` is narrow: too tall or too small to set the side gear
/// beside the device, so it opens in drawers and the zoom keys show.
pub fn narrow(window: Vec2) -> bool {
    window.x / window.y.max(1.0) <= 1.15 || window.x < 900.0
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
    setup: bool,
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
            setup: false,
        }
    }

    /// Fits a whole setup using the same clock-independent view as a device.
    pub(crate) fn setup(size: Vec2, reach: f32) -> Self {
        Self {
            setup: true,
            ..Self::fit(size, reach)
        }
    }

    pub(crate) fn is_setup(self) -> bool {
        self.setup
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
    pub fn height(&self, window: Vec2) -> f32 {
        let room = room(window).max(Vec2::splat(1.0));
        layout_height(self.size.y, self.reach, room.y / room.x * self.across())
    }

    /// The width the scale fits, in points: the widest product's and what
    /// stands out past it, so the view never jumps between products.
    fn across(&self) -> f32 {
        self.size.x.max(DEVICE.x) + OUTBOARD + TRACK_TAB
    }

    /// The device and what stands out from it: what centres and pans.
    fn frame(&self, window: Vec2) -> Vec2 {
        vec2(self.size.x + OUTBOARD + TRACK_TAB, self.height(window))
    }

    /// Whether the whole device is in view at rest.
    pub fn fitted(&self) -> bool {
        *self == self.refit()
    }

    /// How far past fit, from 1 to [`MAX_ZOOM`].
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Window pixels per device point.
    pub fn scale(&self, window: Vec2) -> f32 {
        fit(vec2(self.across(), self.height(window)), window) * self.zoom
    }

    /// Where the device sits in the window, in window pixels: its frame
    /// centred, then panned, never further than shows the bench past it.
    pub fn device(&self, window: Vec2) -> Rect {
        let scale = self.scale(window);
        let frame = self.frame(window);
        let size = frame * scale;
        let limit = self.pan_limit(size, window);
        let pan = self.pan.clamp(-limit, limit);
        let device = vec2(self.size.x, frame.y) * scale;
        Rect::from_min_size(self.rest(scale, window) + pan, device)
    }

    /// Where the device's corner rests at `scale`, unpanned: where the
    /// widest product would, centred on its middle, so a narrower one
    /// takes its place and the set's bar never moves.
    fn rest(&self, scale: f32, window: Vec2) -> Pos2 {
        let out = OUTBOARD * scale;
        let left = TRACK_TAB * scale;
        let widest = vec2(self.across(), self.height(window)) * scale;
        let at = placed(widest, out - left, window);
        at + vec2((widest.x - out + left - self.size.x * scale) / 2.0, 0.0)
    }

    /// Zoom to `zoom` past fit, keeping the device point under `at` still.
    pub fn zoom_at(&mut self, zoom: f32, at: Pos2, window: Vec2) {
        let zoom = zoom.clamp(1.0, MAX_ZOOM);
        if zoom.is_nan() || zoom <= 1.0 {
            *self = self.refit();
            return;
        }
        let before = self.device(window);
        let point = (at - before.min) / before.width() * self.size.x;
        let frame = self.frame(window);
        let fit = fit(vec2(self.across(), frame.y), window);
        let size = frame * fit * zoom;
        let pan = at - point * fit * zoom - self.rest(fit * zoom, window);
        self.zoom = zoom;
        let limit = self.pan_limit(size, window);
        self.pan = pan.clamp(-limit, limit);
    }

    /// Move the view by `by` window pixels while zoomed in.
    pub fn pan_by(&mut self, by: Vec2, window: Vec2) {
        if self.zoom > 1.0 {
            let size = self.frame(window) * self.scale(window);
            let limit = self.pan_limit(size, window);
            self.pan = (self.pan + by).clamp(-limit, limit);
        }
    }

    /// Fills the window horizontally with the selected console and its neighbours.
    pub(crate) fn zoom_to(&mut self, span: Rangef, window: Vec2) {
        let at = (window / 2.0).to_pos2();
        let zoom = window.x / span.span() / self.scale(window);
        self.zoom_at(zoom * self.zoom, at, window);
        self.scroll_to(span.center(), window);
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
        let mut limit = limit(size, window);
        if self.setup {
            // End consoles can sit at the centre, with empty bench on one side.
            limit.x = size.x / 2.0;
        }
        limit
    }
}

/// The part of `window` the device and what stands out from it rest in:
/// all of it but the bar's band above, the band a narrow one keeps for the
/// zoom keys below, and the edge.
fn room(window: Vec2) -> Vec2 {
    window - vec2(2.0 * EDGE, TOP + below(window))
}

/// The bench kept under the device: the zoom keys' band in a narrow
/// window, else the edge. A wide one, a phone on its side, rests the
/// widest device clear of the keys without it, and keeps that height.
fn below(window: Vec2) -> f32 {
    if !narrow(window) {
        return EDGE;
    }
    let room = window - vec2(2.0 * EDGE, TOP + EDGE);
    let across = DEVICE.x + OUTBOARD + TRACK_TAB;
    let tall = layout_height(
        DEVICE.y,
        crate::chassis::REACH,
        room.y / room.x.max(1.0) * across,
    );
    let frame = vec2(across, tall) * (room.x / across).min(room.y / tall);
    let left = ((window.x - frame.x + (OUTBOARD - TRACK_TAB) * frame.x / across) / 2.0)
        .min(window.x - EDGE - frame.x);
    if window.x - left - frame.x >= KEYS {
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

/// The scale at which a `frame`, the widest device with what stands out,
/// fits `window`.
fn fit(frame: Vec2, window: Vec2) -> f32 {
    let room = room(window).max(Vec2::splat(1.0));
    (room.x / frame.x).min(room.y / frame.y)
}

/// Where a `frame` rests, unpanned, with `out` the right extension less
/// the left extension. The device is centred in the window, then
/// moved just enough to keep the bar, the side keys and the zoom keys'
/// band on screen. Past the room it centres there, to pan.
fn placed(frame: Vec2, out: f32, window: Vec2) -> Pos2 {
    let room = room(window);
    let device = frame.x - out;
    let x = if frame.x <= room.x {
        ((window.x - device) / 2.0).min(window.x - EDGE - frame.x)
    } else {
        EDGE + (room.x - frame.x) / 2.0
    };
    let y = if frame.y <= room.y {
        ((window.y - frame.y) / 2.0).clamp(TOP, TOP + room.y - frame.y)
    } else {
        TOP + (room.y - frame.y) / 2.0
    };
    pos2(x, y)
}

/// How far a frame of `size` may move off its rest: none along a side
/// that fits the room, and past that no further than shows the margin of
/// bench beyond its edge.
fn limit(size: Vec2, window: Vec2) -> Vec2 {
    let room = room(window);
    let bounds = vec2(window.x, room.y);
    let past = |size: f32, room: f32, bounds: f32| {
        if size > room {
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

    /// The device and what stands out past its sides.
    fn frame(device: Rect) -> Rect {
        let outboard = OUTBOARD * device.width() / DEVICE.x;
        let left = TRACK_TAB * device.width() / DEVICE.x;
        Rect::from_min_max(
            device.min - vec2(left, 0.0),
            device.max + vec2(outboard, 0.0),
        )
    }

    /// At rest the device is as big as fits with what stands out kept on
    /// screen, centred across and down unless that would push the bar, the
    /// side keys or the zoom keys' band off it, and ZOOM IN beside it when
    /// it keeps no band.
    #[test]
    fn at_rest_the_device_fits_centred() {
        let mut rng = Rng(0x5eed);
        for _ in 0..500 {
            let window = rng.window();
            let device = Stage::FIT.device(window);
            let outer = frame(device);
            let room = room(window);
            let band = room.y < window.y - TOP - EDGE;
            assert!(!band || narrow(window), "a band only when narrow");
            assert!(
                band || !narrow(window) || window.x - outer.max.x >= KEYS - 0.01,
                "ZOOM IN clears {outer:?} in {window:?}"
            );
            let room_rect = Rect::from_min_size(pos2(EDGE, TOP), room);
            assert!(
                room_rect.expand(0.01).contains_rect(outer),
                "{outer:?} in {window:?}"
            );
            let centred = window / 2.0 - device.center().to_vec2();
            assert!(
                centred.x.abs() < 0.01 || (outer.right() - room_rect.right()).abs() < 0.01,
                "centred across, or the side keys at the edge"
            );
            assert!(
                centred.y.abs() < 0.01
                    || (device.top() - TOP).abs() < 0.01
                    || (device.bottom() - room_rect.bottom()).abs() < 0.01,
                "centred down, or the bar or the zoom keys' band at the edge"
            );
            let touches =
                (outer.width() - room.x).abs() < 0.01 || (outer.height() - room.y).abs() < 0.01;
            assert!(touches, "as big as fits");
            let tall = Stage::FIT.height(window);
            assert!((DEVICE.y..=DEVICE.y + REACH).contains(&tall));
            let wide = DEVICE.x + OUTBOARD + TRACK_TAB;
            assert!((outer.width() / outer.height() - wide / tall).abs() < 1e-4);
            let available = room.y / room.x * wide;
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
        let phone = vec2(414.0, 718.0);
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
                let room = limit(s.frame(window) * s.scale(window), window);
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
                let room = room(window);
                if device.height() > room.y {
                    assert!(
                        device.min.y <= TOP + MARGIN + 0.01
                            && device.max.y >= TOP + room.y - MARGIN - 0.01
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
