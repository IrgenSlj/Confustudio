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

use egui::{Pos2, Rect, Vec2, vec2};

/// The device's design size, in its own points.
pub const DEVICE: Vec2 = vec2(980.0, 1340.0);
/// How far a thumb takes what stands out past its right edge: the side
/// keys and the settings gear.
pub const OUTBOARD: f32 = 46.0;
/// How far its tabs stand out, the same on the three sides that have
/// them: the set's bar on top, the track pad tab and the side keys.
pub const TABS: f32 = crate::chassis::SIDE_WIDTH;
/// The bench kept under the device at rest for its keys, as tall as its
/// tapes, and the room round them, in window pixels.
const FOOT: f32 = 56.0;
/// The same for a phone on its side, in the device's points.
const FOOT_ASIDE: f32 = TABS + 8.0;
/// A tape's height on the console's top edge, in its points. It is no
/// lower than [`LEAST`] window pixels, up to [`MOST`] times that size: so
/// it holds one size against the console over every zoom but those where
/// it can be read as it is.
pub(crate) const TAPE: f32 = 29.0;
const LEAST: f32 = 24.0;
/// The height of the joystick and of the bench keys beside it, in window
/// pixels.
pub(crate) const STICK: f32 = 36.0;
const MOST: f32 = 1.8;
/// The bench kept round the fitted device and its tabs, the same on
/// every side, in window pixels.
pub(crate) const EDGE: f32 = 8.0;
/// How much of it the side tabs of a console alone take: almost all, for
/// a thumb at the window's edge.
pub(crate) const EDGE_TABS: f32 = 6.0;
/// The bench a zoomed-in device may be panned to show past its edge, in
/// window pixels.
const MARGIN: f32 = 16.0;
/// How far past fit the view zooms.
pub const MAX_ZOOM: f32 = 4.0;
/// One press of a zoom key.
pub const STEP: f32 = 1.25;
/// A window with a side shorter than this, in pixels, is a phone's.
const PHONE: f32 = 500.0;
/// Equal growth steps between the design height and full reach.
const GROWTH_STEPS: f32 = 8.0;
/// How far a pinch spreads, or closes, before it leaves the zoom that
/// shows one console of several whole: fingers that scroll never hold
/// quite the same distance.
const HOLD: f32 = 1.12;
/// How near that zoom counts as at it, as a part.
const HELD: f32 = 1e-3;
/// Window pixels a side may be longer than its room and still count as
/// fitting it: what rounding leaves.
const HAIR: f32 = 0.5;

/// How much larger than its size on a console a tape is, at `scale` window
/// pixels a point.
pub(crate) fn larger(scale: f32) -> f32 {
    (LEAST / (TAPE * scale)).clamp(1.0, MOST)
}

/// How much wider than [`TABS`] the side tabs of a console alone are, in
/// its points, where it rests at `scale` window pixels a point.
pub(crate) fn wider(scale: f32) -> f32 {
    EDGE_TABS / scale
}

/// Whether `window` is a phone's, standing or on its side.
pub fn phone(window: Vec2) -> bool {
    window.min_elem() < PHONE
}

/// Whether `window` is a phone's on its side, with no height to spare.
pub(crate) fn sideways(window: Vec2) -> bool {
    phone(window) && window.x > window.y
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
    /// From the first console's left edge to its middle, and from the
    /// last's middle to its right edge: how far several scroll.
    ends: [f32; 2],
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
            ends: [0.0; 2],
        }
    }

    /// Fits several consoles using the same clock-independent view as a device.
    pub(crate) fn setup(size: Vec2, reach: f32, (shows, ends): (Shows, [f32; 2])) -> Self {
        Self {
            shows,
            ends,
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
        let room = room(window);
        let tall = room.y / room.x * self.across() - TABS - Self::foot(window);
        layout_height(self.size.y, self.reach, tall)
    }

    /// The width the scale fits, in points: the widest product's and what
    /// stands out past it, so the view never jumps between products.
    fn across(&self) -> f32 {
        self.size.x.max(DEVICE.x) + 2.0 * TABS
    }

    /// The device with its tabs and the bench keys' room: what fits,
    /// centres and pans.
    fn frame(&self, window: Vec2) -> Vec2 {
        vec2(
            self.size.x + 2.0 * TABS,
            TABS + self.height(window) + Self::foot(window),
        )
    }

    /// The bench under a console at rest for the keys there, in its points.
    fn foot(window: Vec2) -> f32 {
        if sideways(window) {
            return FOOT_ASIDE;
        }
        let room = room(window);
        let left = (room.y - FOOT).max(1.0);
        let across = room.x / Self::FIT.across();
        let tall = layout_height(Self::FIT.size.y, Self::FIT.reach, left / across - TABS);
        FOOT / across.min(left / (TABS + tall))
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
        let room = room(window);
        (room.x / self.across()).min(room.y / self.frame(window).y) * self.zoom
    }

    /// Where the device sits in the window, in window pixels: its frame
    /// centred, then panned, never further than shows the bench past it.
    pub fn device(&self, window: Vec2) -> Rect {
        let scale = self.scale(window);
        let frame = self.frame(window);
        let size = frame * scale;
        let (least, most) = self.pan_range(size, window);
        let pan = self.pan.clamp(least, most);
        let device = vec2(self.size.x, self.height(window)) * scale;
        Rect::from_min_size(self.rest(scale, window) + pan, device)
    }

    /// Where the device's corner rests at `scale`, unpanned: its frame
    /// centred in the window, then lifted. A narrower product centres where
    /// the widest does, so the set's bar never moves.
    fn rest(&self, scale: f32, window: Vec2) -> Pos2 {
        let corner = self.centred(scale, window);
        corner - vec2(0.0, Self::lift(window))
    }

    fn centred(&self, scale: f32, window: Vec2) -> Pos2 {
        let corner = (window - self.frame(window) * scale) / 2.0;
        (corner + Vec2::splat(TABS) * scale).to_pos2()
    }

    /// The height of the tapes on a console at rest and of the bench keys,
    /// and the bench over the tapes, in window pixels. As much lies between the
    /// console and the keys, and twice that under the keys: a phone's
    /// browser takes the taps along the page's foot for its own bar.
    fn bands(window: Vec2) -> ([f32; 2], f32) {
        let scale = Self::FIT.scale(window);
        let tall = TAPE * larger(scale) * scale;
        let keys = if sideways(window) { tall } else { STICK };
        let bench = window.y - Self::FIT.height(window) * scale;
        ([tall, keys], (bench - tall - keys) / 4.0)
    }

    /// How far over the middle a console rests, at every zoom, for the
    /// [`bands`](Self::bands) over it and under it.
    fn lift(window: Vec2) -> f32 {
        let ([tall, _], gap) = Self::bands(window);
        Self::FIT.centred(Self::FIT.scale(window), window).y - gap - tall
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
        let (least, most) = self.pan_range(size, window);
        self.pan = pan.clamp(least, most);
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
            let (least, most) = self.pan_range(size, window);
            self.pan = (self.pan + by).clamp(least, most);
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

    /// How far a frame of `size` pans, left and up, then right and down.
    /// Several consoles go on until the last at either end is centred, or
    /// to its edge where it is wider than the window.
    fn pan_range(&self, size: Vec2, window: Vec2) -> (Vec2, Vec2) {
        let limit = limit(size, window);
        let (mut least, mut most) = (-limit, limit);
        if limit.y > 0.0 {
            // As far past the window's top as past its foot.
            let lift = Self::lift(window);
            (least.y, most.y) = (least.y + lift, most.y + lift);
        }
        if self.is_setup() {
            let scale = size.x / (self.size.x + 2.0 * TABS);
            let [first, last] = self.ends.map(|half| {
                let half = (TABS + half) * scale;
                if 2.0 * half > room(window).x + HAIR {
                    limit.x
                } else {
                    size.x / 2.0 - half
                }
            });
            (least.x, most.x) = (-last, first);
        }
        (least, most)
    }

    /// How tall a tape is over one console at rest, in window pixels.
    pub(crate) fn tape(window: Vec2) -> f32 {
        Self::bands(window).0[0]
    }

    /// The bench keys' row, in window pixels: under one console at rest, as
    /// wide as it and as tall as the joystick, however close what shows is.
    pub fn keys(window: Vec2) -> Rect {
        let device = Self::FIT.device(window);
        let ([_, tall], gap) = Self::bands(window);
        let top = device.bottom() + gap;
        Rect::from_x_y_ranges(device.x_range(), top..=top + tall)
    }
}

/// The window but its edge: what a device and its tabs rest in.
fn room(window: Vec2) -> Vec2 {
    (window - Vec2::splat(2.0 * EDGE)).max(Vec2::splat(1.0))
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
fn limit(size: Vec2, window: Vec2) -> Vec2 {
    let room = room(window);
    let past = |size: f32, room: f32, window: f32| {
        if size > room + HAIR {
            ((size - window) / 2.0 + MARGIN).max(0.0)
        } else {
            0.0
        }
    };
    vec2(
        past(size.x, room.x, window.x),
        past(size.y, room.y, window.y),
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

    /// The device, its tabs past both sides and on its top edge, and the
    /// bench keys' room under it.
    fn frame(device: Rect, window: Vec2) -> Rect {
        let one = device.width() / DEVICE.x;
        Rect::from_min_max(
            device.min - Vec2::splat(TABS * one),
            device.max + vec2(TABS, Stage::foot(window)) * one,
        )
    }

    /// At rest the device with its tabs is as big as fits inside one small
    /// edge, centred across. As much bench lies over its tapes as over the
    /// keys under it, and twice that under the keys.
    #[test]
    fn at_rest_the_device_and_its_tabs_fit_centred() {
        let mut rng = Rng(0x5eed);
        for _ in 0..500 {
            let window = rng.window();
            let device = Stage::FIT.device(window);
            let outer = frame(device, window);
            let room = Rect::from_min_size(Pos2::ZERO, window).shrink(EDGE);
            assert!(
                room.x_range().expand(0.01).contains(outer.left())
                    && room.x_range().expand(0.01).contains(outer.right()),
                "{outer:?} in {window:?}"
            );
            let off = window.x / 2.0 - outer.center().x;
            assert!(off.abs() < 0.01, "centred");
            let spare = room.size() - outer.size();
            assert!(spare.min_elem().abs() < 0.01, "as big as fits");
            let keys = Stage::keys(window);
            let one = Stage::FIT.scale(window);
            let tall = TAPE * larger(one) * one;
            let stick = if sideways(window) { tall } else { STICK };
            let off = (keys.height() - stick).abs();
            assert!(off < 1e-3, "as tall as the joystick");
            let finger = window.y - keys.top();
            if !sideways(window) {
                assert!(finger > 40.0, "a finger has {finger} in {window:?}");
            }
            assert_eq!(keys.x_range(), device.x_range(), "as wide as the console");
            let [over, between, under] = [
                device.top() - tall,
                keys.top() - device.bottom(),
                window.y - keys.bottom(),
            ];
            assert!(over > 1.0, "{over} over the tapes in {window:?}");
            assert!((over - between).abs() < 0.01, "{over} and {between}");
            assert!((under - 2.0 * over).abs() < 0.01, "{under} and {over}");
            let tall = Stage::FIT.height(window);
            assert!((DEVICE.y..=DEVICE.y + REACH).contains(&tall));
            let wide = DEVICE.x + 2.0 * TABS;
            let foot = Stage::foot(window);
            let ratio = wide / (TABS + tall + foot);
            assert!((outer.width() / outer.height() - ratio).abs() < 1e-4);
            let available = room.height() / room.width() * wide - TABS - foot;
            if (DEVICE.y..DEVICE.y + REACH).contains(&available) {
                assert!(tall <= available + 0.01, "tallest full-width layout");
                assert!(available - tall <= REACH / GROWTH_STEPS + 0.01);
            }
        }
    }

    /// The owner's narrow window: the console grows until its pads are
    /// square and no further.
    #[test]
    fn a_narrow_window_grows_the_console_to_square_pads() {
        let window = vec2(493.0, 907.0);
        assert_eq!(Stage::FIT.height(window), DEVICE.y + REACH);
        let bench = window.y - Stage::FIT.device(window).bottom();
        assert!(bench < 95.0, "{bench}");
    }

    /// A window taller than the device grows it, up to its reach; a wide
    /// one leaves it at its design height.
    #[test]
    fn a_tall_window_grows_the_device() {
        let phone = vec2(414.0, 660.0);
        let grown = Stage::FIT.height(phone);
        assert!(
            grown > DEVICE.y + 0.25 * REACH && grown < DEVICE.y + REACH,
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
                let size = s.frame(window) * s.scale(window);
                let (least, most) = s.pan_range(size, window);
                (s.pan - least).min_elem() > 0.01 && (most - s.pan).min_elem() > 0.01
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
                let ends = [DEVICE.x / 2.0; 2];
                let mut stage = Stage::setup(vec2(wide, DEVICE.y), REACH, (shows, ends));
                let Some(one) = stage.console_zoom(window) else {
                    continue;
                };
                stage.zoom_at(one, (window / 2.0).to_pos2(), window);
                let rest = stage.device(window);
                assert!((rest.top() - Stage::FIT.device(window).top()).abs() < HAIR);
                stage.pan_by(vec2(-40.0, 70.0), window);
                let along = stage.device(window);
                assert_eq!(along.top(), rest.top());
                assert!((along.left() - rest.left() + 40.0).abs() < 0.01);
                stage.zoom_at(one * MAX_ZOOM, (window / 2.0).to_pos2(), window);
                let close = stage.device(window);
                assert!(close.height() > window.y);
                let ends = [1e5, -1e5].map(|by| {
                    stage.pan_by(vec2(0.0, by), window);
                    stage.device(window).top()
                });
                assert!(ends[0] > ends[1] + 1.0, "{ends:?}");
            }
        }
    }

    /// Several scroll until the last at either end is in the middle, and no
    /// further, whatever the ends' widths.
    #[test]
    fn several_consoles_scroll_until_the_last_is_centred() {
        let (first, last) = (490.0, 358.0);
        let size = vec2(2900.0, DEVICE.y);
        for window in [vec2(490.0, 899.0), vec2(1920.0, 906.0)] {
            let mut stage = Stage::setup(size, REACH, (Shows::All, [first, last]));
            let one = Stage::FIT.scale(window) / stage.scale(window);
            stage.zoom_at(one.max(1.2), (window / 2.0).to_pos2(), window);
            let scale = stage.scale(window);
            stage.pan_by(vec2(1e5, 0.0), window);
            let at = stage.device(window).left() + first * scale;
            assert!((at - window.x / 2.0).abs() < 0.1, "{at}");
            stage.pan_by(vec2(-1e5, 0.0), window);
            let at = stage.device(window).right() - last * scale;
            assert!((at - window.x / 2.0).abs() < 0.1, "{at}");
        }
    }

    /// A pinch comes to rest where a console is as large as alone, holds
    /// there while the fingers stray, and goes on once it means to.
    #[test]
    fn a_pinch_holds_at_a_consoles_size() {
        let window = vec2(490.0, 899.0);
        let at = (window / 2.0).to_pos2();
        let mut stage = Stage::setup(vec2(2900.0, DEVICE.y), REACH, (Shows::All, [490.0; 2]));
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
                let device = frame(stage.device(window), window);
                let screen = Rect::from_min_size(Pos2::ZERO, window);
                assert!(device.intersects(screen));
                if device.width() > window.x {
                    assert!(
                        device.min.x <= MARGIN + 0.01 && device.max.x >= window.x - MARGIN - 0.01
                    );
                }
                if device.height() > window.y {
                    assert!(
                        device.min.y <= MARGIN + 0.01 && device.max.y >= window.y - MARGIN - 0.01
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
