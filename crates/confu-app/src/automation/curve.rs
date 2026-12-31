//! How a curve is painted: on the glass, and small in its lane.

use egui::epaint::Mesh;
use egui::{Color32, Painter, Pos2, Stroke, pos2};

use super::line::Line;
use super::page::Points;
use super::place::Place;

/// Where the control stands on each stretch, at each of its steps.
pub(super) type Way<'a> = &'a dyn Fn(usize, f64) -> f64;

/// Points of the window between two of a curve's.
const FINENESS: f32 = 3.0;

/// How strong a curve is.
#[derive(Clone, Copy, Debug)]
pub(super) struct Style {
    pub(super) ink: Color32,
    pub(super) line: f32,
    /// How much of the ink fills it, down to `foot`.
    pub(super) fill: f32,
    pub(super) foot: f32,
}

/// Paints the curve `points` at `place`. Where nothing is drawn the control
/// goes its own way, which `own` says, faintly shown.
pub(super) fn paint(
    painter: &Painter,
    place: &Place,
    points: &Points,
    style: Style,
    own: Option<(Stroke, Way)>,
) {
    let whole = place.kind().end;
    for (n, (stretch, points)) in place.stretches.iter().zip(points).enumerate() {
        let end = stretch.kind.end;
        // A wave's end is its start again; the line stops before it.
        let hair = end * 1e-6;
        let wide = place.glass.width() * (end / whole) as f32;
        let count = (wide / FINENESS).ceil().max(1.0) as usize;
        let mut at: Vec<f64> = (0..=count).map(|i| i as f64 / count as f64 * end).collect();
        // A steep edge falls where its points stand, not between two spots.
        let edges = points.iter().map(|p| p.at).filter(|at| *at < end);
        at.extend(edges.flat_map(|at| [at, (at - hair).max(0.0)]));
        confu_json::few::sort_by(&mut at, f64::total_cmp);
        let line = Line::of(points, stretch.kind);
        let spot = |at: f64, value| place.spot(stretch.from + at, value);
        let read = |at: f64| Some(spot(at, line.read(at.min(end - hair))?));
        let runs: Vec<_> = at.iter().map(|&at| (at, read(at))).collect();
        for run in runs.chunk_by(|a, b| a.1.is_some() == b.1.is_some()) {
            let line: Vec<Pos2> = run.iter().filter_map(|r| r.1).collect();
            if !line.is_empty() {
                filled(painter, line, style);
            } else if let Some((faint, own)) = own {
                let way = run.iter().map(|&(at, _)| spot(at, own(n, at)));
                painter.line(way.collect(), faint);
            }
        }
    }
}

/// `line` with the ground under it: one mesh, so that no seam shows.
fn filled(painter: &Painter, line: Vec<Pos2>, style: Style) {
    let mut body = Mesh::default();
    let ink = style.ink.gamma_multiply(style.fill);
    for (i, p) in (0..).zip(&line) {
        body.colored_vertex(*p, ink);
        body.colored_vertex(pos2(p.x, style.foot), ink);
        if i > 0 {
            body.add_triangle(2 * i - 2, 2 * i - 1, 2 * i);
            body.add_triangle(2 * i - 1, 2 * i, 2 * i + 1);
        }
    }
    painter.add(body);
    painter.line(line, Stroke::new(style.line, style.ink));
}
