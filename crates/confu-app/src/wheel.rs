//! The mouse wheel and the trackpad over the device. Over a knob, a slider
//! or a stepped key, each line, or each [`GLIDE`] pixels of glide ([`STEP`]
//! over a stepped key), is one of the control's own arrow steps: up and right raise, down and left lower.
//! Over a rail, the wheel slides it sideways, and at either end goes on.
//! What no control takes pans the device while it is zoomed in. Zoomed in
//! on several consoles, a sideways swipe is never a control's: it scrolls.
//!
//! A control takes the wheel only while the pointer is over it, and takes
//! it from the input, so nothing under it moves too. The wheel comes in
//! the page's pixels, a line a step's worth (see `App::land`): a step is
//! as far on any screen and at any zoom, and a rail follows the glide.

use egui::{Event, Id, InputState, MouseWheelUnit, Response, Ui, Vec2};

/// Pixels of wheel a step of a key or a list takes: a line's worth.
pub(crate) const STEP: f32 = 40.0;
/// Pixels of glide a step of a knob or a slider takes.
const GLIDE: f32 = 16.0;
/// Pixels of wheel a bank of screen sliders takes.
const BANK: f32 = 60.0;
/// A part of a step is forgotten once the wheel rests this long, or moves
/// to another control.
const SETTLE_S: f64 = 0.2;
/// Where egui keeps the wheel's [`Rest`].
const REST: &str = "wheel rest";
/// A turn ends once the wheel rests this long: its steps, closer than
/// this on one control, are one undo step.
pub const REST_MS: f64 = 800.0;

/// The part of a step the wheel has turned, and where and when.
#[derive(Clone, Copy, Debug)]
struct Rest {
    target: Id,
    travel: f32,
    at: f64,
}

/// How the wheel and a pinch move several consoles.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Scroll {
    /// When the wheel last turned, and whether that swipe goes along the
    /// consoles.
    swipe: Option<(f64, bool)>,
    /// When the view was last pinched, and how far that pinch has gone from
    /// the zoom that holds it, as a part.
    pinch: Option<(f64, f32)>,
}

impl Scroll {
    /// Whether a wheel event of `by` pixels goes along the consoles: its
    /// swipe does until the wheel rests, as it set out.
    pub(crate) fn along(&mut self, by: Vec2, now_s: f64) -> bool {
        let going = self
            .swipe
            .filter(|(at, _)| now_s - at <= SETTLE_S)
            .map_or(sideways(by), |(_, along)| along);
        self.swipe = Some((now_s, going));
        going
    }

    /// How far the pinch in hand has gone, for [`Stage::pinch`]: one that
    /// rested starts again.
    ///
    /// [`Stage::pinch`]: crate::stage::Stage::pinch
    pub(crate) fn spare(&mut self, now_s: f64) -> &mut f32 {
        let going = self.pinch.filter(|(at, _)| now_s - at <= SETTLE_S);
        let (at, spare) = self.pinch.insert(going.unwrap_or((now_s, 1.0)));
        *at = now_s;
        spare
    }
}

/// Steps the wheel turns the key under `r` this frame: up and right
/// raise, down and left lower. A swipe goes by its longer side.
pub(crate) fn steps(ui: &Ui, r: &Response) -> i32 {
    turn(ui, r, STEP, raises)
}

/// As [`steps`], for the knob or the slider under `r`.
pub(crate) fn turns(ui: &Ui, r: &Response) -> i32 {
    turn(ui, r, GLIDE, raises)
}

/// How far a swipe raises, by its longer side.
fn raises(d: Vec2) -> f32 {
    if sideways(d) { -d.x } else { d.y }
}

/// As [`turns`], but only up and down: a sideways swipe stays for the
/// rail that the control under `r` stands on.
pub(crate) fn upright(ui: &Ui, r: &Response) -> i32 {
    if !r.contains_pointer() {
        return 0;
    }
    take(ui, r.id, GLIDE, |d| (!sideways(d)).then_some(d.y))
}

/// Steps the wheel moves a list under `r` this frame: on as the page
/// scrolls on, down or right.
pub(crate) fn pages(ui: &Ui, r: &Response) -> i32 {
    turn(ui, r, STEP, |d| if sideways(d) { -d.x } else { -d.y })
}

/// Points the wheel slides a rail under `r` this frame, from `scroll` in
/// `0..=reach` points: on as the page scrolls on, as far as the glide
/// goes on the screen, the device drawn at `scale` pixels a point. Only a
/// sideways swipe does or, with `any`, one either way. A notch that would
/// push the rail past either end is left for what lies under it.
pub(crate) fn slide(
    ui: &Ui,
    r: &Response,
    (scroll, reach): (f32, f32),
    scale: f32,
    any: bool,
) -> f32 {
    if !r.contains_pointer() || reach <= 0.0 {
        return 0.0;
    }
    let slid = ui.input_mut(|i| {
        let mut to = scroll;
        i.events.retain(|event| {
            let Some(d) = wheel(event).filter(|&d| any || sideways(d)) else {
                return true;
            };
            let along = if sideways(d) { d.x } else { d.y };
            let by = -along / scale;
            let room = if by < 0.0 { to > 0.0 } else { to < reach };
            if room {
                to = (to + by).clamp(0.0, reach);
            }
            !room
        });
        to - scroll
    });
    if slid != 0.0 {
        rest(ui, r.id, 0.0);
    }
    slid
}

/// Whether the wheel is still on what it slid under `r`: it turned there
/// last and has not rested since.
pub(crate) fn holds(ui: &Ui, r: &Response) -> bool {
    let now = ui.input(|i| i.time);
    let rest: Option<Rest> = ui.data(|d| d.get_temp(Id::unique(REST)));
    rest.is_some_and(|rest| rest.target == r.id && now - rest.at <= SETTLE_S)
}

/// Notes that the wheel is on `target`, `travel` of a step into its next.
fn rest(ui: &Ui, target: Id, travel: f32) {
    let at = ui.input(|i| i.time);
    let rest = Rest { target, travel, at };
    ui.data_mut(|d| d.insert_temp(Id::unique(REST), rest));
}

/// The wheel no control took this frame, in the page's pixels.
pub(crate) fn left(i: &InputState) -> Vec2 {
    i.events
        .iter()
        .filter_map(wheel)
        .fold(Vec2::ZERO, |a, b| a + b)
}

/// Takes the wheel over `r` and turns it into steps, each `travel` of
/// `step` pixels of it.
fn turn(ui: &Ui, r: &Response, step: f32, travel: impl Fn(Vec2) -> f32) -> i32 {
    if !r.contains_pointer() {
        return 0;
    }
    take(ui, r.id, step, |d| Some(travel(d)))
}

/// Banks the wheel turns over `rect`, for `target`: a sideways swipe,
/// or, with `any`, one either way. On as the page scrolls on, as
/// [`pages`]; what it leaves goes on to what lies under.
pub(crate) fn banks(ui: &Ui, (target, rect): (Id, egui::Rect), any: bool) -> i32 {
    let over = ui.input(|i| i.pointer.hover_pos());
    if !over.is_some_and(|p| rect.contains(p)) {
        return 0;
    }
    let on = |d: Vec2| if sideways(d) { -d.x } else { -d.y };
    take(ui, target, BANK, |d| (any || sideways(d)).then(|| on(d)))
}

/// Takes the wheel events `travel` reads for `target` and turns them
/// into steps, each `step` pixels of glide or a line of a mouse's; the
/// rest stay.
fn take(ui: &Ui, target: Id, step: f32, travel: impl Fn(Vec2) -> Option<f32>) -> i32 {
    let turned: f32 = ui.input_mut(|i| {
        let mut sum = 0.0;
        i.events.retain(|event| {
            let Some(along) = wheel(event).and_then(&travel) else {
                return true;
            };
            sum += match event {
                Event::MouseWheel {
                    unit: MouseWheelUnit::Line,
                    ..
                } => along / STEP,
                _ => along / step,
            };
            false
        });
        sum
    });
    if turned == 0.0 {
        return 0;
    }
    let now = ui.input(|i| i.time);
    let was: Option<Rest> = ui.data(|d| d.get_temp(Id::unique(REST)));
    let kept = was
        .filter(|rest| rest.target == target && now - rest.at <= SETTLE_S)
        .map_or(0.0, |rest| rest.travel);
    let travel = kept + turned;
    let steps = travel.trunc();
    rest(ui, target, travel - steps);
    steps as i32
}

/// A plain wheel event's travel in pixels; Ctrl and the command key zoom.
fn wheel(event: &Event) -> Option<Vec2> {
    match event {
        Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta,
            ..
        } => Some(*delta * STEP),
        Event::MouseWheel { delta, .. } => Some(*delta),
        _ => None,
    }
}

/// Whether a swipe goes more across than down.
fn sideways(d: Vec2) -> bool {
    d.x.abs() > d.y.abs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        Context, Modifiers, MouseWheelSource, Pos2, RawInput, Rect, Sense, TouchPhase, pos2, vec2,
    };

    /// Two controls, one over the other.
    const A: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 50.0));
    const B: Rect = Rect::from_min_max(pos2(0.0, 60.0), pos2(100.0, 110.0));

    /// A screen with the two controls on it, and its clock in seconds.
    struct Screen {
        ctx: Context,
        time: f64,
    }

    impl Screen {
        /// A screen whose first frame laid the controls out.
        fn new() -> Self {
            let mut screen = Self {
                ctx: Context::default(),
                time: 0.0,
            };
            screen.frame(pos2(300.0, 300.0), Vec2::ZERO, |_, _| 0);
            screen
        }

        /// A frame with the pointer at `at` and the wheel turned `by`
        /// pixels: what `read` makes of the controls, and the wheel left.
        fn frame<T: Default>(
            &mut self,
            at: Pos2,
            by: Vec2,
            mut read: impl FnMut(&Ui, [Response; 2]) -> T,
        ) -> (T, Vec2) {
            self.time += 1.0 / 60.0;
            let mut events = vec![Event::PointerMoved(at)];
            if by != Vec2::ZERO {
                events.push(Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: by,
                    phase: TouchPhase::Move,
                    source: MouseWheelSource::Unknown,
                    modifiers: Modifiers::NONE,
                });
            }
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 400.0))),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let mut out = (T::default(), Vec2::ZERO);
            let output = self.ctx.run_ui(input, |ui| {
                let a = ui.interact(A, Id::unique("a"), Sense::hover());
                let b = ui.interact(B, Id::unique("b"), Sense::hover());
                out.0 = read(ui, [a, b]);
                out.1 = ui.input(left);
            });
            output.drop_without_applying_deltas();
            out
        }
    }

    fn on_a(ui: &Ui, [a, _]: [Response; 2]) -> i32 {
        steps(ui, &a)
    }

    fn on_b(ui: &Ui, [_, b]: [Response; 2]) -> i32 {
        steps(ui, &b)
    }

    #[test]
    fn a_notch_is_a_step_up_and_right_raise() {
        let mut s = Screen::new();
        let over = A.center();
        assert_eq!(s.frame(over, vec2(0.0, 40.0), on_a).0, 1, "a notch up");
        assert_eq!(s.frame(over, vec2(0.0, -80.0), on_a).0, -2, "two down");
        assert_eq!(s.frame(over, vec2(-40.0, 0.0), on_a).0, 1, "a swipe right");
        assert_eq!(
            s.frame(over, vec2(40.0, 5.0), on_a).0,
            -1,
            "by its longer side"
        );
    }

    #[test]
    fn parts_of_a_step_add_up_until_the_wheel_rests_or_moves_on() {
        let mut s = Screen::new();
        let over = A.center();
        assert_eq!(s.frame(over, vec2(0.0, 25.0), on_a).0, 0);
        assert_eq!(s.frame(over, vec2(0.0, 25.0), on_a).0, 1, "parts add up");
        s.time += 0.3;
        assert_eq!(s.frame(over, vec2(0.0, 30.0), on_a).0, 0, "a rest forgets");
        let other = B.center();
        assert_eq!(
            s.frame(other, vec2(0.0, 30.0), on_b).0,
            0,
            "so does another"
        );
    }

    #[test]
    fn a_control_takes_only_the_wheel_over_it() {
        let mut s = Screen::new();
        let (n, left) = s.frame(B.center(), vec2(0.0, 40.0), on_a);
        assert_eq!((n, left), (0, vec2(0.0, 40.0)), "it goes on");
        let (n, left) = s.frame(A.center(), vec2(0.0, 40.0), on_a);
        assert_eq!((n, left), (1, Vec2::ZERO), "taken");
    }

    #[test]
    fn a_list_goes_on_as_the_page_scrolls_down_or_right() {
        let mut s = Screen::new();
        let on = |ui: &Ui, [a, _]: [Response; 2]| pages(ui, &a);
        let over = A.center();
        assert_eq!(s.frame(over, vec2(0.0, -40.0), on).0, 1, "down");
        assert_eq!(s.frame(over, vec2(-40.0, 0.0), on).0, 1, "right");
        assert_eq!(s.frame(over, vec2(0.0, 80.0), on).0, -2, "up");
    }

    #[test]
    fn a_rail_follows_the_glide_and_goes_on_at_its_ends() {
        let mut s = Screen::new();
        let over = A.center();
        let slid = |range: (f32, f32), scale: f32| {
            move |ui: &Ui, [a, _]: [Response; 2]| slide(ui, &a, range, scale, true)
        };
        let (by, left) = s.frame(over, vec2(0.0, -30.0), slid((0.0, 100.0), 1.0));
        assert_eq!((by, left), (30.0, Vec2::ZERO), "down slides it on");
        let (by, _) = s.frame(over, vec2(-30.0, 0.0), slid((0.0, 100.0), 2.0));
        assert_eq!(by, 15.0, "as far as the glide on the screen");
        let (by, _) = s.frame(over, vec2(0.0, -30.0), slid((90.0, 100.0), 1.0));
        assert_eq!(by, 10.0, "up to its end");
        for (range, by) in [
            ((100.0, 100.0), -30.0),
            ((0.0, 100.0), 30.0),
            ((0.0, 0.0), -30.0),
        ] {
            let (moved, left) = s.frame(over, vec2(0.0, by), slid(range, 1.0));
            assert_eq!((moved, left), (0.0, vec2(0.0, by)), "{range:?} goes on");
        }
    }
}
