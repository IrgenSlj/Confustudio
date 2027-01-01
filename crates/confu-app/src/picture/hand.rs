//! The points a finger takes on a picture of the sound: each moves what
//! the sliders beside it move, the way it goes. The band's member for the
//! track stands by the one in hand, or the first, on the picture's line.

use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Rgba;
use egui::epaint::CornerRadius;
use egui::{Align2, Color32, Id, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};

use super::{Scene, TYPE, mono};
use crate::action::Action;
use crate::asks::Asks;
use crate::band::{self, Pose};
use crate::control::Target;
use crate::pedal::screen::{Handle, Way};
use crate::seq::Focus;
use confu_song::Command;

/// A point's radius, and the ring round the one in hand.
const DOT: f32 = 7.0;
const RING: f32 = 15.0;
const HALO: f32 = 23.0;
/// The value over a finger: how far over its point, its height, and the
/// room beside its words.
const OVER: f32 = 41.0;
const BUBBLE: f32 = 23.0;
const BUBBLE_SIDE: f32 = 9.0;
/// The member's cells, how far beside its point it stands, how near the
/// picture's edge, and how long it takes to walk there, in seconds.
const CELL: f32 = 3.0;
const BESIDE: f32 = 56.0;
const EDGE: f32 = 24.0;
const WALK: f32 = 0.35;

/// A point on a picture.
pub struct Point {
    /// Where it stands.
    pub at: Pos2,
    /// What it moves going across, and going up and down.
    pub ways: [Option<Way>; 2],
    /// Its colour.
    pub ink: Color32,
}

impl Point {
    fn targets(&self) -> impl Iterator<Item = Target> + '_ {
        self.ways.iter().flatten().map(|way| way.target)
    }
}

/// A way that moves `target` by its whole travel over `span` points, right
/// or down; left or up when `span` is negative.
pub fn way(target: Target, span: f32) -> Option<Way> {
    let step = target.key_step();
    Some(Way {
        target,
        per_point: 1.0 / f64::from(span),
        steps: [step, (10.0 * step).min(1.0)],
    })
}

/// Where a finger takes each of `points`: `wide` across and down inside
/// `area`, two that would meet each keeping its half of what is between.
fn rooms(points: &[Pos2], area: Rect, wide: f32) -> Vec<Rect> {
    let whole = |at: Pos2| {
        let half = Vec2::splat(wide / 2.0);
        Rect::from_center_size(at.clamp(area.min + half, area.max - half), half * 2.0)
    };
    let mut rooms: Vec<Rect> = points.iter().map(|&at| whole(at)).collect();
    for b in 1..points.len() {
        for a in 0..b {
            if !rooms[a].intersect(rooms[b]).is_positive() {
                continue;
            }
            let apart = points[b] - points[a];
            if apart.y.abs() > apart.x.abs() {
                let middle = f32::midpoint(points[a].y, points[b].y);
                let (up, low) = if apart.y > 0.0 { (a, b) } else { (b, a) };
                rooms[up].max.y = rooms[up].max.y.min(middle);
                rooms[low].min.y = rooms[low].min.y.max(middle);
            } else {
                let middle = f32::midpoint(points[a].x, points[b].x);
                let (left, right) = if apart.x >= 0.0 { (a, b) } else { (b, a) };
                rooms[left].max.x = rooms[left].max.x.min(middle);
                rooms[right].min.x = rooms[right].min.x.max(middle);
            }
        }
    }
    rooms
}

/// Shows `points` in `area`, the track's member on `line`, which says how
/// high the picture stands at an x.
pub fn show(
    ui: &Ui,
    (area, salt): (Rect, &str),
    scene: &Scene,
    points: &[Point],
    line: &dyn Fn(f32) -> f32,
    asks: &mut Asks,
) {
    let (project, tokens) = (scene.session.project(), scene.tokens);
    let c = &tokens.colours;
    let held = |p: &Point| {
        let touched = scene.touched;
        touched.is_some_and(|t| p.targets().any(|target| t.moves(&target)))
    };
    let hand = points.iter().position(held);
    if let Some(by) = points.get(hand.unwrap_or(0)) {
        member(ui, area, scene, by.at, line);
    }
    let painter = ui.painter_at(area.expand(HALO));
    let at: Vec<Pos2> = points.iter().map(|p| p.at).collect();
    let rooms = rooms(&at, area, tokens.sizes.touch_min);
    for (n, (point, room)) in points.iter().zip(rooms).enumerate() {
        let Some(lead) = point.ways[0].or(point.ways[1]) else {
            continue;
        };
        if hand == Some(n) {
            let white = colour(c.milk_50);
            painter.circle_filled(point.at, HALO, white.gamma_multiply(0.18));
            painter.circle_stroke(point.at, RING, Stroke::new(2.0, white));
        }
        let name = match lead.target {
            Target::Param(p) => Text::PointOf.with(p.descriptor.name),
            Target::Step(_) | Target::Song(_) => continue,
        };
        let reads: Vec<String> = (point.targets())
            .map(|t| t.reads(project, asks.curves.shown(&t, project).0))
            .collect();
        let reads = reads.join(" · ");
        let handle = Handle {
            id: Id::unique(("picture point", salt, n)),
            at: point.at,
            dot: DOT,
            room,
            says: (&name, reads.clone()),
            ways: point.ways,
            leads: usize::from(point.ways[0].is_none()),
            turns: None,
            mark: ("", true),
            resets: false,
        };
        let look = (scene.session, tokens, point.ink);
        let Some(r) = handle.show(ui, (1.0, area.expand(DOT)), look, asks) else {
            continue;
        };
        if r.double_clicked() {
            let rest = point.targets().map(|t| t.unset()).collect();
            asks.actions.push(Action::Edit(Command::Batch(rest)));
        }
        if hand == Some(n) {
            bubble(&painter, (point.at, area), &reads, (c.milk_50, c.screen));
        }
    }
}

/// `words` on a card over the point at `at`, inside `area`.
fn bubble(painter: &egui::Painter, (at, area): (Pos2, Rect), words: &str, inks: (Rgba, Rgba)) {
    let (card, ink) = (colour(inks.0), colour(inks.1));
    let text = painter.layout_no_wrap(words.to_owned(), mono(TYPE), ink);
    let size = vec2(text.size().x + 2.0 * BUBBLE_SIDE, BUBBLE);
    // Under a point that stands too high for it.
    let over = if at.y - OVER - BUBBLE / 2.0 < area.top() {
        -OVER
    } else {
        OVER
    };
    let half = size.x / 2.0;
    let x = at.x.clamp(
        area.left() + half,
        (area.right() - half).max(area.left() + half),
    );
    let rect = Rect::from_center_size(pos2(x, at.y - over), size);
    let corner = CornerRadius {
        nw: 2,
        ne: 2,
        sw: 2,
        se: 8,
    };
    painter.rect_filled(rect, corner, card);
    painter.galley(rect.center() - text.size() / 2.0, text, ink);
}

/// The track's member beside `by`, on `line`: it walks there, and looks
/// at it.
fn member(ui: &Ui, area: Rect, scene: &Scene, by: Pos2, line: &dyn Fn(f32) -> f32) {
    let Some(focus) = Focus::of(scene.session) else {
        return;
    };
    let left = by.x - BESIDE;
    let to = if left >= area.left() + EDGE {
        left
    } else {
        by.x + BESIDE
    };
    let to = to.clamp(area.left() + EDGE, area.right() - EDGE);
    let x = walks(ui, scene, to);
    stand(ui, scene, &focus, (x, line(x)), (by.x - x).signum());
}

/// The track's member on `ground` at `x`, once it has walked there; it
/// looks ahead.
pub fn stands(ui: &Ui, scene: &Scene, focus: &Focus, (x, ground): (f32, f32)) {
    stand(ui, scene, focus, (walks(ui, scene, x), ground), 0.0);
}

/// Where the member is on its way to `to`.
fn walks(ui: &Ui, scene: &Scene, to: f32) -> f32 {
    let time = if scene.calm { 0.0 } else { WALK };
    let id = Id::unique("picture member");
    ui.ctx().animate_value_with_time(id, to, time)
}

fn stand(ui: &Ui, scene: &Scene, focus: &Focus, (x, ground): (f32, f32), look: f32) {
    let pose = Pose {
        k: band::hit_energy((scene.hit)(focus.track.seq) / 1000.0),
        look,
        ..Pose::default()
    };
    let c = &scene.tokens.colours;
    let light = crate::seq::light(focus.track, scene.tokens)[1];
    let inks = [c.milk_50, c.grey_400, light];
    let place = (band::member_of(focus.track), x, ground, CELL);
    band::draw(ui.painter(), place, inks, &pose, scene.calm);
}

/// A line dropped from a point to the picture's foot.
pub fn drop(ui: &Ui, at: Pos2, foot: f32, ink: Color32) {
    let line = Stroke::new(1.0, ink.gamma_multiply(0.7));
    ui.painter()
        .add(Shape::line_segment([at, pos2(at.x, foot)], line));
}

/// A bracket from `from` to `to` at `y`, and `words` after it.
pub fn bracket(ui: &Ui, (from, to): (f32, f32), y: f32, words: &str, ink: Color32) {
    let line = Stroke::new(2.0, ink);
    let painter = ui.painter();
    painter.hline(from..=to, y, line);
    for x in [from, to] {
        painter.vline(x, y - 5.0..=y + 5.0, line);
    }
    painter.text(
        pos2(to + 16.0, y),
        Align2::LEFT_CENTER,
        words,
        mono(TYPE),
        ink,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_points_near_each_other_share_the_room_between() {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 200.0));
        let at = [
            pos2(2.0, 100.0),
            pos2(200.0, 100.0),
            pos2(210.0, 130.0),
            pos2(210.0, 130.0),
        ];
        let rooms = rooms(&at, area, 48.0);
        assert_eq!(rooms[0].size(), vec2(48.0, 48.0), "whole at the edge");
        for (a, room) in rooms.iter().enumerate() {
            assert!(area.contains_rect(*room) && room.is_positive());
            for other in &rooms[..a] {
                assert!(!room.intersect(*other).is_positive(), "{room:?} {other:?}");
            }
        }
    }
}
