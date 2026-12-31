//! The screens on the instruments' faces, drawn from the modules' own models
//! of what they do to the sound.

use confu_modules::poly::{self, chorus_delay_sweep};
use confu_modules::{acid, mono};
use confu_song::{Block, Project, descriptor};
use confu_widgets::strings::Text;
use egui::accesskit::Role;
use egui::{Align, Color32, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};

use crate::asks::Asks;
use crate::control::{Locks, Param, Target};
use crate::fittings::{IVORY, Pen, figures, white};

/// The least and most the filter's picture hears, in hertz, and how many
/// points its curve has.
const HZ: [f32; 2] = [30.0, 18_000.0];
const HEARD: usize = 72;
const RATE: f32 = 48_000.0;
/// The curve's room at the sides and over it, where it is even with the
/// sound, how high a decibel is, and the room for the values under it.
const PLOT: [f32; 2] = [10.0, 9.0];
const EVEN: f32 = 38.0;
const DECIBEL: f32 = 1.05;
const VALUES: f32 = 24.0;
/// The lines across the screen, and the curve's and the other's width.
const LINES: usize = 8;
const CURVE: f32 = 2.6;
const REACH: f32 = 1.4;
/// The values' type.
const VALUE: f32 = 12.4;

/// How many decibels a filter lets through: its settings, its envelope, a
/// frequency and the rate.
type Response = fn(&[f32], f32, f32, f32) -> f32;

/// Draws on the `screen` of the section `name` what it does to the sound, in
/// `light`: the chorus's delay, or the filter's curve at rest.
pub(super) fn show(
    ui: &mut Ui,
    (screen, clip, u): (Rect, Rect, f32),
    (project, block, held): (&Project, &Block, Option<Locks>),
    (name, light): (&str, Color32),
    asks: &Asks,
) {
    let value = |id: &str| {
        let param = Param::of(project, block.id, id)?;
        let param = Param {
            lock: held,
            ..param
        };
        Some((param, asks.curves.value(&param, project)))
    };
    if name == "Chorus" {
        if let Some((_, setting)) = value("chorus") {
            chorus(ui, (screen, clip, u), setting as f32, light);
        }
        return;
    }
    let (response, peak): (Response, _) = match block.module {
        "confu.poly" => (poly::filter_response_db, "resonance"),
        "confu.mono" => (mono::filter_response_db, "emphasis"),
        "confu.acid" => (acid::filter_response_db, "resonance"),
        _ => return,
    };
    let params = descriptor(block.module).map_or(&[][..], |d| d.params);
    let values: Vec<f32> = (params.iter())
        .map(|param| value(param.id).map_or(0.0, |v| v.1 as f32))
        .collect();
    let label = Text::FilterCurve.name();
    let figure = crate::sliders::node(ui, screen.intersect(clip), label, (Role::Figure, label));
    let painter = figure.painter_at(clip.intersect(screen));
    let pen = Pen {
        painter: &painter,
        u,
    };
    pen.glass(screen);
    let floor = screen.bottom() - VALUES * u;
    let rung = Stroke::new(u, white(0.09));
    for n in 1..LINES {
        let x = screen.left() + screen.width() * n as f32 / LINES as f32;
        let to = pos2(x, screen.bottom() - (VALUES + 2.0) * u);
        painter.line_segment([pos2(x, screen.top() + 8.0 * u), to], rung);
    }
    // The curve at rest, and how far its envelope opens it: each ends where
    // it meets the floor.
    let curve = |envelope: f32| -> Vec<Pos2> {
        let plot = screen.shrink2(vec2(PLOT[0], PLOT[1]) * u);
        (0..HEARD)
            .map(|n| {
                let along = n as f32 / (HEARD - 1) as f32;
                let hz = HZ[0] * (HZ[1] / HZ[0]).powf(along);
                let y = screen.top() + (EVEN - response(&values, envelope, hz, RATE) * DECIBEL) * u;
                pos2(plot.left() + along * plot.width(), y.max(plot.top()))
            })
            .take_while(|at| at.y <= floor)
            .collect()
    };
    let far = Stroke::new(REACH * u, IVORY.gamma_multiply(0.45));
    painter.extend(Shape::dashed_line(&curve(1.0), far, 3.0 * u, 4.0 * u));
    painter.add(Shape::line(curve(0.0), Stroke::new(CURVE * u, light)));
    let base = screen.bottom() - 9.0 * u;
    let ends = [
        ("cutoff", screen.left() + 12.0 * u, Align::Min),
        (peak, screen.right() - 14.0 * u, Align::Max),
    ];
    for (id, x, from) in ends {
        if let Some((param, value)) = value(id) {
            let reads = Target::Param(param).reads(project, value);
            pen.say(pos2(x, base), from, (reads, figures(VALUE * u)), IVORY);
        }
    }
}

/// Draws both sides of the chorus over one turn on the same scale of 0 to
/// 6 ms for every mode, the left in `light`.
pub(super) fn chorus(
    ui: &mut Ui,
    (screen, clip, u): (Rect, Rect, f32),
    setting: f32,
    light: Color32,
) {
    const POINTS: usize = 33;
    const DELAY_MS: f32 = 6.0;
    let label = "Chorus delay preview";
    let figure = crate::sliders::node(ui, screen.intersect(clip), label, (Role::Figure, label));
    let painter = figure.painter_at(clip);
    let pen = Pen {
        painter: &painter,
        u,
    };
    pen.glass(screen);
    let plot = screen.shrink2(vec2(6.0, 9.0) * u);
    let (mut left, mut right) = ([0.0; POINTS], [0.0; POINTS]);
    chorus_delay_sweep(setting, &mut left, &mut right);
    for (delays, ink, width) in [(right, IVORY.gamma_multiply(0.5), 1.5), (left, light, 2.1)] {
        let point = |(n, delay): (usize, f32)| {
            let along = n as f32 / (POINTS - 1) as f32;
            let down = 1.0 - delay / DELAY_MS;
            plot.min + vec2(along, down) * plot.size()
        };
        let points = delays.into_iter().enumerate().map(point).collect();
        painter.add(Shape::line(points, Stroke::new(width * u, ink)));
    }
}
