//! The sequencer's pads (S1): where they lie in the middle, and what the
//! fingers on them mean. Pure: geometry in points, presses by the kernel's
//! holds at the host's clock.
//!
//! A tap lights a dark pad or clears a lit one, and a second tap within a
//! double tap gives it the track's plain step. A finger that slides off
//! its pad onto another paints: from a dark pad it lights every dark pad
//! it crosses, from a lit one it clears every lit one, the first pad
//! included, all in one undo step. A finger that rests holds its pad and
//! picks it; while it is held, other fingers pick theirs, and afterwards
//! taps add or drop pads until a double tap ends the pick. Every finger is
//! its own press.

use crate::locks::Axis;
use egui::emath::GuiRounding;
use egui::{Pos2, Rect, Vec2, pos2, vec2};

/// Pads a page: one bar of steps.
pub const PAGE: usize = confu_song::PAGE_STEPS;
/// The pads' columns, the function keys' beside them, and the rows.
pub const COLUMNS: usize = 4;
pub const ROWS: usize = 4;

use crate::black::page;
use crate::chassis::SPACE;
use crate::seq::PAD_SHADOW;
use confu_widgets::paint::hang;
/// The bar of keys over the pads.
const BAR: f32 = 56.0;

/// A press resting this long holds its pad.
pub const HOLD_MS: f64 = 360.0;
/// Two taps closer than this are a double tap.
pub(crate) const DOUBLE_MS: f64 = 300.0;

/// A painted step's velocity from the slide's speed, in points a
/// millisecond: `BASE + SPEED · speed`, within `LEAST..=1`, to the
/// hundredth.
const BASE: f64 = 0.5;
const SPEED: f64 = 0.3;
const LEAST: f64 = 0.3;

/// Where the sequencer's parts lie in the middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// The bar of keys over the pads.
    pub bar: Rect,
    /// The pads, row by row from the top left.
    pub pads: [Rect; PAGE],
    /// The function keys' tray at the pads' right, a column as wide as
    /// theirs.
    pub tray: Rect,
}

/// How tall a middle `width` points wide is once its pads are square.
pub const fn squares(width: f32) -> f32 {
    let n = (COLUMNS + 1) as f32;
    let side = (width - 2.0 * SPACE - (n - 1.0) * SPACE) / n;
    ROWS as f32 * (side + SPACE) - SPACE + BAR + 3.0 * SPACE
}

impl Grid {
    /// The parts in the middle at `middle`.
    pub fn of(middle: Rect) -> Self {
        let inner = middle.shrink(SPACE);
        let bar = Rect::from_min_size(inner.min, vec2(inner.width(), BAR));
        let room = Rect::from_min_max(pos2(inner.left(), bar.bottom() + SPACE), inner.max);
        let n = (COLUMNS + 1) as f32;
        Self::with(bar, room, (room.width() - (n - 1.0) * SPACE) / n)
    }

    /// The same on a page whose bar ends in Undo and Redo: the keys at the
    /// right are as wide as Redo, and the pads take the rest.
    pub fn page(middle: Rect) -> Self {
        let Self { bar, tray, .. } = Self::of(middle);
        let left = page::part(bar, page::ENDS[1]).left();
        let room = tray.with_min_x(bar.left());
        let n = COLUMNS as f32;
        Self::with(bar, room, (left - room.left()) / n - SPACE)
    }

    /// The same with no keys beside the pads, which take all the width.
    pub fn whole(middle: Rect) -> Self {
        let Self { bar, tray, .. } = Self::of(middle);
        let room = tray.with_min_x(bar.left());
        let n = COLUMNS as f32;
        Self::with(bar, room, (room.width() + SPACE) / n - SPACE)
    }

    /// The pads, `wide` each, and at their right the tray, in `room`.
    fn with(bar: Rect, room: Rect, wide: f32) -> Self {
        let size = vec2(
            wide,
            (room.height() - (ROWS as f32 - 1.0) * SPACE) / ROWS as f32,
        );
        // A pad's side hangs in the space under its face, so the faces
        // stand as far apart down as across.
        let slot = size + vec2(0.0, hang(&PAD_SHADOW));
        let at = |col: usize, row: usize| {
            room.min + vec2(col as f32 * (size.x + SPACE), row as f32 * (size.y + SPACE))
        };
        let pads =
            core::array::from_fn(|i| Rect::from_min_size(at(i % COLUMNS, i / COLUMNS), slot));
        let tray = Rect::from_min_max(at(COLUMNS, 0), room.max);
        Self { bar, pads, tray }
    }
}

/// A pad's `face` on whole pixels, `density` a point: the space after it is
/// as many pixels wide as down, wherever the pad lies.
pub fn on_pixels(face: Rect, density: f32) -> Rect {
    let space = Vec2::splat(SPACE);
    let next = (face.max + space).round_to_pixels(density);
    Rect::from_min_max(
        face.min.round_to_pixels(density),
        next - space.round_to_pixels(density),
    )
}

/// How many places along a finger's way between two frames are looked at:
/// across the whole block that is over two in the middle half of each pad.
const LOOKS: usize = 32;

/// What the pads ask of the song and the selection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// Light the step or clear it.
    Toggle(usize),
    /// Give the step the track's plain step.
    Reset(usize),
    /// A press rested on the step: add it to the pick, and show its locks.
    Hold(usize),
    /// Another finger landed on the step while one holds: add it.
    Pick(usize),
    /// Add the step to the pick or drop it.
    Flip(usize),
    /// End the pick.
    Unpick,
    /// The slide by `hold` lights `step` at `velocity` if it is dark, or
    /// clears it when it erases.
    Paint {
        /// The slide.
        hold: u64,
        /// The step.
        step: usize,
        /// Clears instead.
        erase: bool,
        /// How hard a lit step plays.
        velocity: f64,
    },
    /// The held pad under `hold` dragged `by` points along `axis`, up or
    /// right, since it landed: its step takes the edit the drag makes.
    Drag {
        /// The drag.
        hold: u64,
        /// The step.
        step: usize,
        /// Which way.
        axis: Axis,
        /// How far.
        by: f32,
    },
    /// The slide or drag by `hold` ended: what it changed is one undo step.
    Done(u64),
    /// The slide or drag by `hold` was called off: what it changed comes
    /// back.
    Undone(u64),
}

/// What a press is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    /// It may still be a tap.
    Tap,
    /// It rested: its pad is held and picked.
    Held,
    /// It landed while another was held and picked its pad.
    Joined,
    /// It slid off its pad: it paints, `painted` the steps so far.
    Paint { erase: bool, painted: u64 },
    /// It held a lit pad and dragged: it edits the step along `Axis`.
    Drag(Axis),
}

#[derive(Clone, Copy, Debug)]
struct Press {
    hold: u64,
    step: usize,
    /// The step was lit when the press landed.
    lit: bool,
    /// Where and when it landed.
    origin: Pos2,
    landed: f64,
    /// The last place and time the slide's speed was taken from.
    last: (Pos2, f64),
    /// Where it was seen last.
    seen: Pos2,
    state: State,
}

/// The presses on the pads.
#[derive(Debug, Default)]
pub struct Pads {
    presses: Vec<Press>,
    /// The last tap: its step and when.
    tapped: Option<(usize, f64)>,
}

impl Pads {
    /// The kernel's `hold` landed on `step` at `at`, in points, at
    /// `now_ms`; `lit` says whether the step is on.
    pub fn down(
        &mut self,
        hold: u64,
        step: usize,
        lit: bool,
        at: Pos2,
        now_ms: f64,
    ) -> Option<Ask> {
        let joins = self.presses.iter().any(|p| p.state == State::Held);
        self.presses.push(Press {
            hold,
            step,
            lit,
            origin: at,
            landed: now_ms,
            last: (at, now_ms),
            seen: at,
            state: if joins { State::Joined } else { State::Tap },
        });
        joins.then_some(Ask::Pick(step))
    }

    /// Holds each press that rested since it landed, as of `now_ms`.
    pub fn tick(&mut self, now_ms: f64, asks: &mut Vec<Ask>) {
        for p in &mut self.presses {
            if p.state == State::Tap && now_ms - p.landed >= HOLD_MS {
                p.state = State::Held;
                asks.push(Ask::Hold(p.step));
            }
        }
    }

    /// The pads `hold` crosses on its way to `at`, in order: those of
    /// `zones` whose middle the straight line runs through, and the one
    /// it ends on. A finger can fly over several between two frames.
    pub fn crossed(&self, hold: u64, at: Pos2, zones: &[(u64, Rect, usize)]) -> Vec<usize> {
        let from = self.presses.iter().find(|p| p.hold == hold);
        let from = from.map_or(at, |p| p.seen);
        let mut steps = Vec::new();
        for n in 1..=LOOKS {
            let on = from.lerp(at, n as f32 / LOOKS as f32);
            let zone = zones.iter().find(|(_, rect, _)| {
                // The middle half: a slide past a corner is not on the pad.
                let shy = if n < LOOKS { 0.25 } else { 0.0 };
                rect.shrink2(rect.size() * shy).contains(on)
            });
            if let Some(&(.., step)) = zone
                && !steps.contains(&step)
            {
                steps.push(step);
            }
        }
        steps
    }

    /// `hold` moved to `at` at `now_ms`, over the pads of `over` in turn:
    /// each one's step and whether it is lit. Before the hold a slide paints;
    /// after it, a drag past `slop` points edits a lit pad's step, up and down
    /// or sideways, whichever it went further first.
    pub fn moved(
        &mut self,
        hold: u64,
        over: impl IntoIterator<Item = (usize, bool)>,
        (at, slop): (Pos2, f32),
        now_ms: f64,
        asks: &mut Vec<Ask>,
    ) {
        let Some(p) = self.presses.iter_mut().find(|p| p.hold == hold) else {
            return;
        };
        p.seen = at;
        let over: Vec<_> = over.into_iter().collect();
        let (erase, mut painted) = match p.state {
            State::Paint { erase, painted } => (erase, painted),
            // A slide starts on another pad, before the press holds.
            State::Tap if over.iter().any(|&(step, _)| step != p.step) => (p.lit, 1 << p.step),
            State::Held | State::Drag(_) if p.lit => {
                let d = at - p.origin;
                let axis = match p.state {
                    State::Drag(axis) => axis,
                    _ if d.x.abs().max(d.y.abs()) < slop => return,
                    _ if d.x.abs() > d.y.abs() => Axis::Across,
                    _ => Axis::Up,
                };
                p.state = State::Drag(axis);
                let by = match axis {
                    Axis::Across => d.x,
                    Axis::Up => -d.y,
                };
                asks.push(Ask::Drag {
                    hold,
                    step: p.step,
                    axis,
                    by,
                });
                return;
            }
            _ => return,
        };
        let (from, then) = p.last;
        let speed = f64::from(from.distance(at)) / (now_ms - then).max(1.0);
        p.last = (at, now_ms);
        let velocity = ((BASE + SPEED * speed).clamp(LEAST, 1.0) * 100.0).round() / 100.0;
        // The first pad decides: only pads in its state join the slide.
        for (step, lit) in over {
            if lit != erase || painted & (1 << step) != 0 {
                continue;
            }
            // The first pad goes with the first one the slide adds.
            if painted == 1 << p.step {
                asks.push(Ask::Paint {
                    hold,
                    step: p.step,
                    erase,
                    velocity,
                });
            }
            painted |= 1 << step;
            asks.push(Ask::Paint {
                hold,
                step,
                erase,
                velocity,
            });
        }
        p.state = State::Paint { erase, painted };
    }

    /// `hold` lifted at `now_ms`; `picking` says whether a pick is open.
    pub fn up(&mut self, hold: u64, now_ms: f64, picking: bool) -> Option<Ask> {
        let p = self.remove(hold)?;
        match p.state {
            State::Paint { .. } | State::Drag(_) => Some(Ask::Done(hold)),
            State::Held | State::Joined => None,
            State::Tap => {
                let double = self.tapped.take();
                let tap = Some((p.step, now_ms));
                if picking {
                    // During a pick a double tap on any pad ends it.
                    if double.is_some_and(|(_, t)| now_ms - t < DOUBLE_MS) {
                        return Some(Ask::Unpick);
                    }
                    self.tapped = tap;
                    return Some(Ask::Flip(p.step));
                }
                if double.is_some_and(|(step, t)| step == p.step && now_ms - t < DOUBLE_MS) {
                    return Some(Ask::Reset(p.step));
                }
                self.tapped = tap;
                Some(Ask::Toggle(p.step))
            }
        }
    }

    /// `hold` was called off: it changes nothing, and what it painted or
    /// dragged comes back.
    pub fn cancel(&mut self, hold: u64) -> Option<Ask> {
        let p = self.remove(hold)?;
        matches!(p.state, State::Paint { .. } | State::Drag(_)).then_some(Ask::Undone(hold))
    }

    /// Whether `hold` is a press on a pad.
    pub fn has(&self, hold: u64) -> bool {
        self.presses.iter().any(|p| p.hold == hold)
    }

    /// Whether no finger is on a pad.
    pub fn idle(&self) -> bool {
        self.presses.is_empty()
    }

    /// Whether a finger is down on `step`'s pad, and whether it holds it.
    pub fn pressed(&self, step: usize) -> Option<bool> {
        let on = || self.presses.iter().filter(move |p| p.step == step);
        on().next()?;
        Some(on().any(|p| matches!(p.state, State::Held | State::Joined | State::Drag(_))))
    }

    fn remove(&mut self, hold: u64) -> Option<Press> {
        let at = self.presses.iter().position(|p| p.hold == hold)?;
        Some(self.presses.remove(at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_surface::SLOP;
    use confu_widgets::paint::face_in;

    #[test]
    fn a_held_lit_pad_drags_along_the_way_it_went_first() {
        let mut pads = Pads::default();
        let mut asks = Vec::new();
        pads.down(1, 3, true, AT, 0.0);
        pads.tick(400.0, &mut asks);
        assert_eq!(asks, [Ask::Hold(3)]);
        asks.clear();
        pads.moved(
            1,
            Some((3, true)),
            (pos2(5.0, -5.0), SLOP),
            410.0,
            &mut asks,
        );
        assert!(asks.is_empty(), "within the slop");
        pads.moved(
            1,
            Some((3, true)),
            (pos2(3.0, -9.0), SLOP),
            420.0,
            &mut asks,
        );
        pads.moved(
            1,
            Some((7, false)),
            (pos2(40.0, -20.0), SLOP),
            430.0,
            &mut asks,
        );
        let drag = |by| Ask::Drag {
            hold: 1,
            step: 3,
            axis: Axis::Up,
            by,
        };
        assert_eq!(asks, [drag(9.0), drag(20.0)], "up stays up, over any pad");
        assert_eq!(pads.pressed(3), Some(true));
        assert_eq!(pads.up(1, 500.0, true), Some(Ask::Done(1)));

        // A dark pad held does not drag; one held sideways goes across.
        pads.down(2, 4, false, AT, 1000.0);
        pads.tick(1400.0, &mut asks);
        asks.clear();
        pads.moved(
            2,
            Some((5, false)),
            (pos2(30.0, 0.0), SLOP),
            1410.0,
            &mut asks,
        );
        assert!(asks.is_empty());
        assert_eq!(pads.cancel(2), None);
        pads.down(3, 4, true, AT, 2000.0);
        pads.tick(2400.0, &mut asks);
        asks.clear();
        pads.moved(3, None, (pos2(-12.0, 4.0), SLOP), 2410.0, &mut asks);
        let across = Ask::Drag {
            hold: 3,
            step: 4,
            axis: Axis::Across,
            by: -12.0,
        };
        assert_eq!(asks, [across]);
        assert_eq!(pads.cancel(3), Some(Ask::Undone(3)));
    }

    fn middle() -> Rect {
        // The middle of the device at its laid out size.
        Rect::from_min_size(pos2(26.0, 612.0), vec2(928.0, 602.0))
    }

    #[test]
    fn the_pads_tile_the_well_with_one_space_around_and_between() {
        let (m, g) = (middle(), Grid::of(middle()));
        assert_eq!(g.bar.min, m.min + vec2(SPACE, SPACE));
        assert_eq!(g.bar.width(), m.width() - 2.0 * SPACE);
        assert_eq!(g.pads[0].top(), g.bar.bottom() + SPACE);
        assert_eq!(g.pads[0].left(), m.left() + SPACE);
        // What shows is each pad's face: one space round it, both ways.
        let face = g.pads.map(|p| face_in(p, &PAD_SHADOW, &PAD_SHADOW));
        assert_eq!(face[PAGE - 1].bottom(), m.bottom() - SPACE);
        assert_eq!(face[0].size(), vec2(180.8, 130.5));
        assert_eq!(face[5].min, face[0].max + vec2(SPACE, SPACE));
        // On the screen's pixels too, at any zoom.
        for density in [0.9, 1.0, 1.31, 1.87, 2.0, 2.6] {
            let on = face.map(|f| on_pixels(f, density));
            let gap = (on[5].min - on[0].max) * density;
            let whole = (SPACE * density).round();
            for i in 0..PAGE - COLUMNS - 1 {
                if i % COLUMNS < COLUMNS - 1 {
                    let next = (on[i + COLUMNS + 1].min - on[i].max) * density;
                    assert!((next - gap).length() < 0.01, "{density}: {next}");
                }
            }
            assert!((gap - Vec2::splat(whole)).length() < 0.01, "{gap}");
        }
        // A finger finds one pad: the side under a face touches no other.
        assert!(g.pads[0].bottom() < g.pads[COLUMNS].top());
        // The tray is a fifth column, as far from the pads and the edge.
        assert_eq!(g.tray.left(), g.pads[COLUMNS - 1].right() + SPACE);
        assert_eq!(g.tray.right(), m.right() - SPACE);
        assert_eq!(g.tray.y_range(), face[0].top()..=face[PAGE - 1].bottom());
        assert!((g.tray.width() - g.pads[0].width()).abs() < 1e-3);
    }

    const AT: Pos2 = pos2(0.0, 0.0);

    #[test]
    fn a_tap_toggles_and_a_second_on_the_same_pad_resets() {
        let mut pads = Pads::default();
        assert_eq!(pads.down(1, 3, false, AT, 0.0), None);
        assert_eq!(pads.up(1, 80.0, false), Some(Ask::Toggle(3)));
        pads.down(2, 3, true, AT, 150.0);
        assert_eq!(pads.up(2, 200.0, false), Some(Ask::Reset(3)));
        // The double tap is spent: a third toggles again.
        pads.down(3, 3, false, AT, 250.0);
        assert_eq!(pads.up(3, 300.0, false), Some(Ask::Toggle(3)));
        // Another pad, or too late, is a tap of its own.
        pads.down(4, 4, false, AT, 350.0);
        assert_eq!(pads.up(4, 360.0, false), Some(Ask::Toggle(4)));
        pads.down(5, 4, true, AT, 700.0);
        assert_eq!(pads.up(5, 710.0, false), Some(Ask::Toggle(4)));
        assert!(pads.idle());
    }

    #[test]
    fn a_resting_press_holds_and_picks_and_others_join_it() {
        let mut pads = Pads::default();
        let mut asks = Vec::new();
        pads.down(1, 2, true, AT, 0.0);
        pads.tick(HOLD_MS - 1.0, &mut asks);
        assert!(asks.is_empty());
        assert_eq!(pads.pressed(2), Some(false));
        pads.tick(HOLD_MS, &mut asks);
        assert_eq!(asks, [Ask::Hold(2)]);
        assert_eq!(pads.pressed(2), Some(true));
        // A second finger joins the pick as it lands, and lifts quietly.
        assert_eq!(pads.down(2, 7, false, AT, 400.0), Some(Ask::Pick(7)));
        pads.tick(2000.0, &mut asks);
        assert_eq!(asks.len(), 1, "a joined press never holds again");
        assert_eq!(pads.up(2, 2000.0, true), None);
        assert_eq!(pads.up(1, 2000.0, true), None);
        assert_eq!(pads.pressed(2), None);
    }

    #[test]
    fn during_a_pick_taps_flip_pads_and_a_double_tap_anywhere_ends_it() {
        let mut pads = Pads::default();
        pads.down(1, 4, false, AT, 0.0);
        assert_eq!(pads.up(1, 50.0, true), Some(Ask::Flip(4)));
        pads.down(2, 9, false, AT, 100.0);
        assert_eq!(pads.up(2, 150.0, true), Some(Ask::Unpick));
        pads.down(3, 9, false, AT, 200.0);
        assert_eq!(pads.up(3, 250.0, true), Some(Ask::Flip(9)));
    }

    #[test]
    fn a_slide_from_a_dark_pad_lights_the_dark_pads_it_crosses() {
        let mut pads = Pads::default();
        let mut asks = Vec::new();
        pads.down(1, 0, false, pos2(0.0, 0.0), 0.0);
        // Moving inside its own pad is still a tap.
        pads.moved(1, Some((0, false)), (pos2(5.0, 0.0), SLOP), 10.0, &mut asks);
        assert!(asks.is_empty());
        // A lit pad first: the slide starts, and paints nothing yet.
        pads.moved(
            1,
            Some((1, true)),
            (pos2(100.0, 0.0), SLOP),
            100.0,
            &mut asks,
        );
        assert!(asks.is_empty());
        // A dark one: it and the first pad light, at the slide's speed.
        pads.moved(
            1,
            Some((2, false)),
            (pos2(200.0, 0.0), SLOP),
            200.0,
            &mut asks,
        );
        let paint = |step, velocity| Ask::Paint {
            hold: 1,
            step,
            erase: false,
            velocity,
        };
        assert_eq!(asks, [paint(0, 0.8), paint(2, 0.8)]);
        asks.clear();
        // Once each; fast slides play hard, slow ones soft.
        pads.moved(
            1,
            Some((2, false)),
            (pos2(210.0, 0.0), SLOP),
            210.0,
            &mut asks,
        );
        pads.moved(1, None, (pos2(400.0, 0.0), SLOP), 220.0, &mut asks);
        pads.moved(
            1,
            Some((3, false)),
            (pos2(401.0, 0.0), SLOP),
            320.0,
            &mut asks,
        );
        assert_eq!(asks, [paint(3, BASE)]);
        asks.clear();
        pads.moved(
            1,
            Some((4, false)),
            (pos2(1000.0, 0.0), SLOP),
            321.0,
            &mut asks,
        );
        assert_eq!(asks, [paint(4, 1.0)]);
        // The hold timer no longer runs, and the lift ends the stroke.
        pads.tick(5000.0, &mut asks);
        assert_eq!(asks.len(), 1);
        assert_eq!(pads.up(1, 5000.0, false), Some(Ask::Done(1)));
    }

    #[test]
    fn a_slide_from_a_lit_pad_clears_the_lit_pads_and_a_cancel_restores() {
        let mut pads = Pads::default();
        let mut asks = Vec::new();
        pads.down(1, 5, true, AT, 0.0);
        pads.moved(1, Some((6, true)), (AT, SLOP), 100.0, &mut asks);
        let erase = |step| Ask::Paint {
            hold: 1,
            step,
            erase: true,
            velocity: BASE,
        };
        assert_eq!(asks, [erase(5), erase(6)]);
        assert_eq!(pads.cancel(1), Some(Ask::Undone(1)));
        assert!(pads.idle());
        // A cancelled tap does nothing.
        pads.down(2, 5, true, AT, 0.0);
        assert_eq!(pads.cancel(2), None);
    }

    #[test]
    fn a_held_press_never_paints() {
        let mut pads = Pads::default();
        let mut asks = Vec::new();
        pads.down(1, 0, false, AT, 0.0);
        pads.tick(HOLD_MS, &mut asks);
        pads.moved(1, Some((1, false)), (AT, SLOP), 400.0, &mut asks);
        assert_eq!(asks, [Ask::Hold(0)]);
        assert_eq!(pads.up(1, 500.0, true), None);
    }

    #[test]
    fn every_finger_is_its_own_press() {
        let mut pads = Pads::default();
        pads.down(1, 0, false, AT, 0.0);
        pads.down(2, 1, true, AT, 10.0);
        assert!(pads.has(1) && pads.has(2));
        assert_eq!(pads.up(2, 50.0, false), Some(Ask::Toggle(1)));
        assert_eq!(pads.up(1, 60.0, false), Some(Ask::Toggle(0)));
        assert!(!pads.has(1));
    }
}
