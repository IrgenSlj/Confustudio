//! A range of the curve, picked along the ruler: its four handles tilt,
//! spread and move what lies in it, and it can be filled, repeated and taken
//! away. What lies outside stays as it is.

use confu_song::automation::Breakpoint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::epaint::{CornerRadius, StrokeKind};
use egui::{Id, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};

use super::draw::{self, RULER};
use super::line::{Kind, LETS_GO, Later};
use super::page::{Points, Stretch, Tab, Track};
use super::place::{FINE, Place};
use super::{Over, State};
use crate::action::Action;
use crate::asks::Asks;
use crate::bar::Look;

/// The light over what is picked, the lines at its ends, and the bar at the
/// ruler's foot.
const OVER: f32 = 0.12;
const END_LINE: f32 = 2.0;
const BAR: f32 = 4.6;
/// A handle, how far its middle stands from the range's end, the rows' top
/// and their foot, and how near a finger has it.
const HANDLE: (f32, f32) = (31.4, 22.2);
const FROM_END: f32 = 18.3;
const FROM_TOP: f32 = 15.7;
const FROM_FOOT: f32 = 17.0;
pub(super) const TOUCH: f32 = 29.0;
const CORNERS: CornerRadius = CornerRadius {
    nw: 3,
    ne: 3,
    sw: 3,
    se: 8,
};
const SIGN_LINE: f32 = 2.3;
/// A range narrower than this has no room to tilt.
const NARROW: f32 = 111.0;
/// How much a drag over the whole height spreads.
const SPREADS: f64 = 2.5;

/// What a handle does to the curve in the range.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Handle {
    /// Moves the start, less and less towards the end.
    Start,
    /// Spreads or flattens it round its mean.
    Spread,
    End,
    Move,
}

const HANDLES: [(Handle, Text); 4] = [
    (Handle::Start, Text::TiltStart),
    (Handle::Spread, Text::SpreadRange),
    (Handle::End, Text::TiltEnd),
    (Handle::Move, Text::MoveRange),
];

/// From where to where on the glass, in steps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Range {
    pub(super) from: f64,
    pub(super) to: f64,
}

impl Range {
    /// Between two places of a finger, on the grid: one place of it at the
    /// least.
    pub(super) fn between(place: &Place, a: f64, b: f64) -> Self {
        let (snap, end) = (place.snap, place.kind().end);
        let on = |at: f64| ((at / snap).round() * snap).clamp(0.0, end);
        let (from, to) = (on(a.min(b)), on(a.max(b)));
        if from < to {
            Self { from, to }
        } else if from + snap <= end {
            Self {
                from,
                to: from + snap,
            }
        } else {
            Self {
                from: (end - snap).max(0.0),
                to: end,
            }
        }
    }

    /// How a line over it is played.
    pub(super) fn kind(self, stretches: &[Stretch]) -> Kind {
        Kind {
            end: self.to - self.from,
            ..stretches[0].kind
        }
    }

    /// Its part of `stretch`, in the stretch's own steps.
    fn on(self, stretch: &Stretch) -> Option<(f64, f64)> {
        let a = (self.from - stretch.from).max(0.0);
        let b = (self.to - stretch.from).min(stretch.kind.end);
        (a < b).then_some((a, b))
    }

    /// The line in it, from 0 on. A section with none lets go there.
    pub(super) fn cut(self, stretches: &[Stretch], points: &Points) -> Vec<Breakpoint> {
        let part = |(s, points): (&Stretch, &Vec<Breakpoint>)| {
            let (a, b) = self.on(s)?;
            let line = match points.is_empty() {
                true => vec![LETS_GO],
                false => s.kind.part(&s.kind.level(points), a, b),
            };
            let by = s.from + a - self.from;
            Some(line.into_iter().map(move |p| p.later(by)))
        };
        let parts = stretches.iter().zip(points).filter_map(part);
        parts.flatten().collect()
    }

    /// The curve with `line` in it: each section has its part.
    pub(super) fn laid(
        self,
        stretches: &[Stretch],
        points: &Points,
        line: &[Breakpoint],
    ) -> Points {
        let whole = self.kind(stretches);
        let lay = |(s, points): (&Stretch, &Vec<Breakpoint>)| {
            let Some((a, b)) = self.on(s) else {
                return points.clone();
            };
            let from = s.from + a - self.from;
            let part = whole.part(line, from, from + b - a);
            if points.is_empty() && part.iter().all(super::line::rests) {
                return Vec::new();
            }
            s.kind.with(points, (a, b), &part)
        };
        stretches.iter().zip(points).map(lay).collect()
    }

    /// The curve with `handle` pulled up by the share `by` of the height.
    pub(super) fn pulled(
        self,
        stretches: &[Stretch],
        points: &Points,
        (handle, by): (Handle, f64),
    ) -> Points {
        let kind = self.kind(stretches);
        let mut line = self.cut(stretches, points);
        if handle == Handle::Spread {
            line = kind.spread(&line, (1.0 + SPREADS * by).max(0.0));
        } else {
            for p in &mut line {
                let along = p.at / kind.end;
                let share = match handle {
                    Handle::Start => 1.0 - along,
                    Handle::End => along,
                    Handle::Move | Handle::Spread => 1.0,
                };
                p.value = (p.value + by * share).clamp(kind.low, 1.0);
            }
        }
        self.laid(stretches, points, &line)
    }

    /// The curve with what is in it again and again up to the end.
    pub(super) fn repeated(self, stretches: &[Stretch], points: &Points) -> Points {
        let end = stretches.iter().map(|s| s.kind.end).sum();
        let after = Self {
            from: self.to,
            to: end,
        };
        let (line, wide) = (self.cut(stretches, points), self.to - self.from);
        let rounds = ((after.to - after.from) / wide).ceil().max(0.0) as u32;
        let round = |n| line.iter().map(move |p| p.later(f64::from(n) * wide));
        let all: Vec<_> = (0..rounds).flat_map(round).collect();
        after.laid(stretches, points, &all)
    }

    /// The curve without its points here. A section with no other points
    /// has no curve then.
    pub(super) fn removed(self, stretches: &[Stretch], points: &Points) -> Points {
        let take = |(s, points): (&Stretch, &Vec<Breakpoint>)| {
            let Some((a, b)) = self.on(s) else {
                return points.clone();
            };
            let here = points.iter().filter(|p| (a..b).contains(&p.at)).count();
            match here {
                0 => points.clone(),
                n if n == points.len() => Vec::new(),
                _ => s.kind.with(points, (a, b), &[]),
            }
        };
        stretches.iter().zip(points).map(take).collect()
    }

    /// Its handles, those it has room for, and where each stands.
    pub(super) fn handles(self, place: &Place) -> impl Iterator<Item = (Handle, Text, Rect)> {
        let u = place.u;
        let [left, right] = [self.from, self.to].map(|at| place.spot(at, 0.0).x);
        let (top, foot) = (
            place.rows.top() + FROM_TOP * u,
            place.rows.bottom() - FROM_FOOT * u,
        );
        let middle = (left + right) / 2.0;
        let tilts = right - left >= NARROW * u;
        let has = move |h| tilts || matches!(h, Handle::Spread | Handle::Move);
        let all = HANDLES.into_iter().filter(move |(h, _)| has(*h));
        all.map(move |(handle, text)| {
            let at = match handle {
                Handle::Start => pos2(left + FROM_END * u, top),
                Handle::Spread => pos2(middle, top),
                Handle::End => pos2(right - FROM_END * u, top),
                Handle::Move => pos2(middle, foot),
            };
            let size = vec2(HANDLE.0, HANDLE.1) * u;
            (handle, text, Rect::from_center_size(at, size))
        })
    }
}

/// Draws the range that is picked, and has the keyboard reach the ruler and
/// the handles: Enter picks a bar on the ruler or lets go, the arrows move
/// the range and its end, and pull a handle.
pub(super) fn show(
    ui: &Ui,
    painter: &Painter,
    track: &Track,
    (place, points): (&Place, &Points),
    state: &mut State,
    look: &Look<'_>,
    asks: &mut Asks,
) {
    let Tab::Lane(_, over) = place.tab else {
        return;
    };
    let (u, rows) = (place.u, place.rows);
    let c = &look.tokens.colours;
    let glow = colour(c.strip_lit);
    let focus = |r: &Response| {
        if r.has_focus() {
            let line = Stroke::new(look.tokens.sizes.stroke_bold, colour(c.focus));
            painter.rect_stroke(r.rect, 2.0, line, StrokeKind::Inside);
        }
    };

    let ruler = rows.with_min_y(rows.top() - RULER * u);
    let ruler = ruler.with_max_y(rows.top());
    let r = ui.interact(
        ruler,
        Id::unique("automation ruler"),
        Sense::focusable_noninteractive(),
    );
    let on = state.range.is_some();
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, Text::CurveRange.name()));
    if let Some(range) = state.range {
        let said = format!("{} – {}", range.from, range.to);
        ui.ctx()
            .accesskit_node_builder(r.id, |node| node.set_value(said));
    }
    let (presses, up, along) = draw::pressed(ui, &r);
    if presses > 0 {
        let bar = track.pages(over).bar() as f64;
        state.range = (!on).then(|| Range::between(place, 0.0, bar));
        state.picked = None;
    } else if let Some(range) = state.range.filter(|_| up != 0.0 || along != 0.0) {
        let end = place.kind().end;
        let by = (along * place.snap).clamp(-range.from, end - range.to);
        let to = range.to + by + up * place.snap;
        let least = range.from + by + place.snap;
        state.range = Some(Range {
            from: range.from + by,
            to: to.min(end).max(least.min(end)),
        });
    }
    focus(&r);

    let Some(range) = state.range else {
        return;
    };
    let [left, right] = [range.from, range.to].map(|at| place.spot(at, 0.0).x);
    let picked = Rect::from_x_y_ranges(left..=right, rows.y_range());
    painter.rect_filled(picked, 0.0, glow.gamma_multiply(OVER));
    painter.rect_filled(
        picked
            .with_min_y(rows.top() - BAR * u)
            .with_max_y(rows.top()),
        0.0,
        glow,
    );
    for x in [left, right] {
        painter.vline(x, rows.y_range(), Stroke::new(END_LINE * u, glow));
    }
    if points.iter().all(Vec::is_empty) {
        return;
    }
    for (handle, text, rect) in range.handles(place) {
        painter.rect_filled(rect, CORNERS, glow);
        let ink = Stroke::new(SIGN_LINE * u, colour(c.pad_ink));
        for line in sign(handle) {
            let at = line.map(|[x, y]| rect.center() + vec2(x, y) * u);
            painter.line(at.to_vec(), ink);
        }
        let id = Id::unique(("automation handle", handle));
        let r = ui.interact(rect, id, Sense::focusable_noninteractive());
        r.widget_info(|| WidgetInfo::labeled(egui::Role::Slider, true, text.name()));
        let (_, up, _) = draw::pressed(ui, &r);
        if up != 0.0 {
            let pulled = range.pulled(&place.stretches, points, (handle, up * FINE));
            let edit = track.set(place.tab, pulled.into_iter().enumerate().collect());
            asks.actions.extend(edit.map(Action::Edit));
        }
        focus(&r);
    }
}

/// The lines of a handle's sign, from its middle.
fn sign(handle: Handle) -> Vec<[[f32; 2]; 3]> {
    let head = |tip: f32, foot: f32, wide: f32| [[-wide, foot], [0.0, tip], [wide, foot]];
    let line = |a: [f32; 2], b: [f32; 2]| [a, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], b];
    match handle {
        Handle::Start => vec![line([-8.0, -5.4], [8.0, 5.4])],
        Handle::End => vec![line([-8.0, 5.4], [8.0, -5.4])],
        Handle::Spread => vec![
            line([-9.2, 0.0], [9.2, 0.0]),
            head(-8.0, -3.2, 7.0),
            head(8.0, 3.2, 7.0),
        ],
        Handle::Move => vec![
            line([0.0, -7.4], [0.0, 7.4]),
            head(-7.4, -3.0, 4.6),
            head(7.4, 3.0, 4.6),
        ],
    }
}

/// Whether `at` is on the ruler, and the glass has one to pick on.
pub(super) fn ruled(place: &Place, at: Pos2) -> bool {
    matches!(place.tab, Tab::Lane(_, Over::Pattern | Over::Song)) && at.y < place.rows.top()
}

#[cfg(test)]
mod tests {
    use super::super::line::{Line, point};
    use super::*;

    const LANE: Kind = Kind {
        cycle: false,
        stepped: false,
        end: 16.0,
        low: 0.0,
    };

    /// Two sections of 16 steps and a curve over both, bent at the border.
    fn song() -> (Vec<Stretch>, Points) {
        let stretch = |from| Stretch {
            span: None,
            from,
            kind: LANE,
        };
        let bent = Breakpoint {
            tension: 0.6,
            ..point(2.0, 0.2)
        };
        let points = vec![
            vec![bent, point(14.0, 0.8)],
            vec![point(0.0, 0.8), point(10.0, 0.3)],
        ];
        (vec![stretch(0.0), stretch(16.0)], points)
    }

    fn read(points: &Points, at: f64) -> Option<f64> {
        let n = usize::from(at >= 16.0);
        (!points[n].is_empty()).then_some(())?;
        Line::of(&points[n], LANE).read(at - 16.0 * n as f64)
    }

    /// Outside `range` `new` reads as `old`, but for the hair at an edge.
    fn outside(range: Range, old: &Points, new: &Points) {
        for at in (0..640).map(|i| f64::from(i) / 20.0) {
            if (range.from - 0.02..range.to).contains(&at) {
                continue;
            }
            let (new, old) = (read(new, at).expect("new"), read(old, at).expect("old"));
            assert!((new - old).abs() < 2e-3, "at {at}: {new}, not {old}");
        }
    }

    #[test]
    fn a_handle_changes_only_the_range() {
        let (stretches, points) = song();
        for (from, to) in [(4.0, 8.0), (12.0, 20.0), (28.0, 32.0)] {
            let range = Range { from, to };
            let old = |at| read(&points, at).expect("a line");
            for (handle, by) in [
                (Handle::Start, 0.1),
                (Handle::End, -0.2),
                (Handle::Spread, -1.0),
                (Handle::Move, 0.15),
            ] {
                let new = range.pulled(&stretches, &points, (handle, by));
                outside(range, &points, &new);
                let new = |at| read(&new, at).expect("a line");
                let (first, last) = (from, to - 0.05);
                let moved = [new(first) - old(first), new(last) - old(last)];
                let near = |a: f64, b: f64| (a - b).abs() < 6e-3;
                match handle {
                    Handle::Start => assert!(near(moved[0], by) && near(moved[1], 0.0)),
                    Handle::End => assert!(near(moved[0], 0.0) && near(moved[1], by)),
                    Handle::Move => assert!(near(moved[0], by) && near(moved[1], by)),
                    Handle::Spread => assert!(near(new(first), new(last)), "flat"),
                }
            }
        }
    }

    #[test]
    fn a_range_repeats_to_the_end_and_goes() {
        let (stretches, points) = song();
        let range = Range {
            from: 4.0,
            to: 10.0,
        };
        let new = range.repeated(&stretches, &points);
        for at in (0..320).map(|i| 0.05 + f64::from(i) / 10.0) {
            let was = if at < 10.0 {
                at
            } else {
                4.0 + (at - 4.0) % 6.0
            };
            // A jump takes a hair.
            if (was - 4.0).abs() < 0.06 || was > 9.94 {
                continue;
            }
            let (new, old) = (read(&new, at), read(&points, was));
            let (new, old) = (new.expect("new"), old.expect("old"));
            assert!((new - old).abs() < 3e-3, "at {at}: {new}, not {old}");
        }
        let range = Range {
            from: 12.0,
            to: 18.0,
        };
        let less = range.removed(&stretches, &points);
        outside(range, &points, &less);
        assert!(less[0].iter().all(|p| p.value != 0.8 || p.at < 12.0));
        let first = Range {
            from: 0.0,
            to: 16.0,
        };
        assert_eq!(first.removed(&stretches, &points)[0], []);
        let none = Range { from: 5.0, to: 9.0 };
        assert_eq!(none.removed(&stretches, &points), points, "no point there");
    }

    #[test]
    fn a_line_in_an_empty_section_lets_go_round_itself() {
        let (stretches, _) = song();
        let none = vec![Vec::new(), Vec::new()];
        let range = Range { from: 4.0, to: 8.0 };
        let new = range.laid(&stretches, &none, &[point(0.0, 0.2), point(3.9, 0.6)]);
        assert_eq!(new[1], []);
        assert_eq!([2.0, 9.0].map(|at| read(&new, at)), [None, None]);
        assert!((read(&new, 4.0).expect("a line") - 0.2).abs() < 1e-6);
    }
}
