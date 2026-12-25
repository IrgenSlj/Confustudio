//! What the pedals with a screen share: the glass, a curve on it and the
//! handles that shape it.

use confu_session::Session;
use confu_song::{Command, Project};
use confu_widgets::paint;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{Rgba, Tokens};
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{
    Align2, Color32, EventFilter, Id, Key, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui,
    WidgetInfo, accesskit, vec2,
};

use crate::action::Action;
use crate::asks::{Asks, count};
use crate::control::{Also, Control, Sideways, Target};
use crate::wheel;

/// The glass, its bezel's inset and its columns a curve is drawn in.
pub const INSET: f32 = 4.0;
pub const COLUMNS: usize = 96;
/// A handle's radius, drawn and for a finger, in rack units.
pub const DOT: f32 = 6.0;
const REACH: f32 = 16.0;
const MARK: f32 = 9.0;
/// How much of the light fills a curve.
const FILL: f32 = 0.18;

/// Draws the glass over `rect` and returns the inside of its bezel.
pub fn glass(painter: &Painter, rect: Rect, u: f32, tokens: &Tokens) -> Rect {
    let corner = round(tokens.sizes.radius_sm * u).into();
    let sunk = &tokens.shadows.well;
    paint::rounded_box(painter, rect, corner, tokens.colours.screen, sunk);
    rect.shrink(INSET * u)
}

/// Draws the curve through `points`, left to right, filled as far as
/// `base`, over a dashed line at `rest`.
pub fn curve(painter: &Painter, points: Vec<Pos2>, (base, rest): (f32, f32), light: Rgba, u: f32) {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return;
    };
    let light = colour(light);
    let ends = [Pos2::new(first.x, rest), Pos2::new(last.x, rest)];
    let faint = Stroke::new(u, light.gamma_multiply(0.4));
    painter.extend(Shape::dashed_line(&ends, faint, 3.0 * u, 3.0 * u));
    let fill = light.gamma_multiply(FILL);
    let mut mesh = Mesh::default();
    for (n, p) in (0u32..).zip(&points) {
        for y in [p.y, base] {
            mesh.vertices.push(Vertex {
                pos: Pos2::new(p.x, y),
                uv: WHITE_UV,
                color: fill,
            });
        }
        if n > 0 {
            let at = 2 * n;
            mesh.add_triangle(at - 2, at - 1, at);
            mesh.add_triangle(at - 1, at, at + 1);
        }
    }
    painter.add(mesh);
    painter.line(points, Stroke::new(1.5 * u, light));
}

/// The edit that moves `target` by `step` of its travel.
fn by(target: Target, project: &Project, step: f64) -> Command {
    target.to((target.travel(project) + step).clamp(0.0, 1.0))
}

/// A step of handle `r`'s turn along its `way`: each is a turn of its own.
fn turn(r: &Response, way: usize, command: Command) -> Action {
    Action::Turn {
        id: r.id.with(way).value(),
        command,
    }
}

/// Where a finger takes a pedal's handle at `at`.
pub fn reach(at: Pos2, u: f32) -> Rect {
    Rect::from_center_size(at, vec2(REACH, REACH) * 2.0 * u)
}

/// One direction of a handle: what it moves and how far.
#[derive(Clone, Copy)]
pub struct Way {
    /// What a finger going this way moves.
    pub target: Target,
    /// Travel gained per point right, or down.
    pub per_point: f64,
    /// Travel an arrow key moves it, and with Shift held.
    pub steps: [f64; 2],
}

/// A handle on a curve: a finger moves its settings the way it goes, the
/// arrow keys step them, and one undo takes a drag back.
pub struct Handle<'a> {
    /// Its egui ID.
    pub id: Id,
    /// Its middle.
    pub at: Pos2,
    /// Its radius as drawn, in rack units.
    pub dot: f32,
    /// Where a finger takes it.
    pub room: Rect,
    /// Its name and, in words, where it stands.
    pub says: (&'a str, String),
    /// What it moves going across and going up and down.
    pub ways: [Option<Way>; 2],
    /// Which way holds the value a screen reader steps.
    pub leads: usize,
    /// What up and down turn with Alt held, and by how much travel.
    pub turns: Option<(Target, f64)>,
    /// What is printed on it, and whether it is picked out: others are
    /// hollow.
    pub mark: (&'a str, bool),
    /// As [`Control::resets`]: not where its view answers a double click.
    pub resets: bool,
}

impl Handle<'_> {
    /// Draws it in `light` and takes its keys, wheel and assistive actions;
    /// the next finger to land on it moves it.
    pub fn show(
        &self,
        ui: &Ui,
        (u, clip): (f32, Rect),
        (session, tokens, light): (&Session, &Tokens, Color32),
        asks: &mut Asks,
    ) -> Option<Response> {
        let lead = self.ways[self.leads]?;
        let project = session.project();
        let painter = ui.painter_at(clip);
        let dark = colour(tokens.colours.screen);
        let (words, lit) = self.mark;
        let (fill, edge) = if lit { (light, dark) } else { (dark, light) };
        painter.circle(self.at, self.dot * u, fill, Stroke::new(1.5 * u, edge));
        let type_ = super::font(MARK * u);
        painter.text(self.at, Align2::CENTER_CENTER, words, type_, edge);
        let corner = Rect::from_center_size(self.at, vec2(2.0, 2.0) * self.dot * u);
        for way in self.ways.iter().flatten() {
            asks.curves.mark(&painter, corner, u, light, &way.target);
        }
        let shown = self.room.intersect(clip);
        if !shown.is_positive() {
            return None;
        }
        let r = ui.interact(shown, self.id, Sense::click_and_drag());
        let (name, reads) = &self.says;
        r.widget_info(|| WidgetInfo::slider(true, lead.target.value(project), *name));
        if r.has_focus() {
            let stroke = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus_led));
            painter.circle_stroke(self.at, (self.dot + 3.0) * u, stroke);
        }

        // Its arrows step it, rather than move the focus.
        if r.has_focus() {
            let filter = EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..EventFilter::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
            let (arrows, coarse, plain) = ui.input(|i| {
                let n = |key| i.num_presses(key);
                (
                    [
                        count(n(Key::ArrowRight), n(Key::ArrowLeft)),
                        count(n(Key::ArrowDown), n(Key::ArrowUp)),
                    ],
                    usize::from(i.modifiers.shift),
                    !i.modifiers.alt,
                )
            });
            if let Some((target, step)) = self.turns.filter(|_| !plain && arrows[1] != 0) {
                let command = by(target, project, -f64::from(arrows[1]) * step);
                asks.actions.push(turn(&r, self.ways.len(), command));
            }
            for (n, (way, pressed)) in self.ways.iter().zip(arrows).enumerate() {
                if let Some(way) = way.filter(|_| pressed != 0 && plain) {
                    let step = f64::from(pressed) * way.steps[coarse] * way.per_point.signum();
                    asks.actions
                        .push(turn(&r, n, by(way.target, project, step)));
                }
            }
            if ui.input(|i| i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)) {
                let rest = self.ways.iter().flatten().map(|way| way.target.unset());
                asks.actions
                    .push(Action::Edit(Command::Batch(rest.collect())));
            }
        }
        let travel = lead.target.travel(project);
        let (asked, set_to) = ui.input(|i| {
            let n = |action| i.num_accesskit_action_requests(r.id, action);
            let set = i.accesskit_action_requests(r.id, accesskit::Action::SetValue);
            let set = set.filter_map(|request| match request.data {
                Some(accesskit::ActionData::NumericValue(v)) => Some(v),
                _ => None,
            });
            (
                count(
                    n(accesskit::Action::Increment),
                    n(accesskit::Action::Decrement),
                ),
                set.last(),
            )
        });
        if let Some(v) = set_to {
            asks.actions.push(Action::Edit(lead.target.set(v)));
        }
        for steps in [asked, wheel::turns(ui, &r)] {
            if steps != 0 {
                let command = by(lead.target, project, f64::from(steps) * lead.steps[0]);
                asks.actions.push(turn(&r, self.leads, command));
            }
        }

        let (min, max) = lead.target.range();
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_value(reads.as_str());
            node.set_min_numeric_value(min);
            node.set_max_numeric_value(max);
            node.add_action(accesskit::Action::SetValue);
            if travel < 1.0 {
                node.add_action(accesskit::Action::Increment);
            }
            if travel > 0.0 {
                node.add_action(accesskit::Action::Decrement);
            }
        });

        let [across, upright] = self.ways;
        let across = across.map(|way| ([way.per_point, 0.0], way.target));
        let upright = upright.map(|way| ([0.0, way.per_point], way.target));
        let (first, also) = match (across, upright) {
            (Some(across), upright) => (across, upright),
            (None, Some(upright)) => (upright, None),
            (None, None) => return Some(r),
        };
        asks.controls.push(Control {
            owner: r.id.value(),
            rect: shown,
            policy: confu_surface::Policy::Newest,
            per_point: first.0,
            target: first.1,
            also: also.map(|(per_point, target)| Also { per_point, target }),
            sideways: Sideways::Turns,
            resets: self.resets,
            layer: r.layer_id,
        });
        Some(r)
    }
}
