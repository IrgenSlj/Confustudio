//! Instrument-face previews derived from the modules' own DSP models.

use confu_modules::poly::{self, chorus_delay_sweep};
use confu_modules::{acid, mono};
use confu_song::{Block, Project, descriptor};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::{Rect, Shape, Stroke, Ui, pos2};

use crate::asks::Asks;
use crate::control::{Locks, Param};

/// The least and most the filter's picture hears, in hertz, how many
/// points its curve has, and its range in decibels over and under zero.
const HZ: [f32; 2] = [30.0, 18_000.0];
const HEARD: usize = 72;
const DB: [f32; 2] = [18.0, -42.0];
const RATE: f32 = 48_000.0;
/// How strong the ground under the curve is.
const GROUND: f32 = 0.16;

/// Draws on the `screen` of the section `name` what it does to the sound:
/// the chorus's delay or the filter's curve at rest.
pub(super) fn show(
    ui: &mut Ui,
    (screen, clip, u): (Rect, Rect, f32),
    (project, block, held): (&Project, &Block, Option<Locks>),
    name: &str,
    (tokens, asks): (&Tokens, &Asks),
) {
    let value = |id: &str| {
        let param = Param::of(project, block.id, id)?;
        let param = Param {
            lock: held,
            ..param
        };
        Some(asks.curves.value(&param, project) as f32)
    };
    if name == "Chorus" {
        if let Some(setting) = value("chorus") {
            chorus(ui, screen, clip, u, setting, tokens);
        }
        return;
    }
    let response = match block.module {
        "confu.poly" => poly::filter_response_db,
        "confu.mono" => mono::filter_response_db,
        "confu.acid" => acid::filter_response_db,
        _ => return,
    };
    let params = descriptor(block.module).map_or(&[][..], |d| d.params);
    let values: Vec<f32> = (params.iter())
        .map(|param| value(param.id).unwrap_or_default())
        .collect();
    let label = Text::FilterCurve.name();
    let figure = crate::sliders::node(ui, screen.intersect(clip), label, (Role::Figure, label));
    let painter = figure.painter_at(clip.intersect(screen));
    let plot = screen.shrink(6.0 * u);
    let curve: Vec<_> = (0..HEARD)
        .map(|i| {
            let along = i as f32 / (HEARD - 1) as f32;
            let hz = HZ[0] * (HZ[1] / HZ[0]).powf(along);
            let db = response(&values, 0.0, hz, RATE);
            let down = ((DB[0] - db) / (DB[0] - DB[1])).clamp(0.0, 1.0);
            pos2(
                plot.left() + along * plot.width(),
                plot.top() + down * plot.height(),
            )
        })
        .collect();
    let ink = colour(tokens.colours.led);
    let ground = ink.gamma_multiply(GROUND);
    painter.add(crate::picture::under(&curve, plot.bottom(), [ground; 2]));
    painter.add(Shape::line(curve, Stroke::new(2.5 * u, ink)));
}

/// Draws both channels on the same 0–6 ms scale for every chorus mode.
pub(super) fn chorus(ui: &mut Ui, screen: Rect, clip: Rect, u: f32, setting: f32, tokens: &Tokens) {
    const POINTS: usize = 33;
    const DELAY_MS: f32 = 6.0;
    let label = "Chorus delay preview";
    let figure = crate::sliders::node(ui, screen.intersect(clip), label, (Role::Figure, label));
    let painter = figure.painter_at(clip);
    let plot = screen.shrink(8.0 * u);
    let (mut left, mut right) = ([0.0; POINTS], [0.0; POINTS]);
    chorus_delay_sweep(setting, &mut left, &mut right);
    let c = &tokens.colours;
    for (delays, ink, width) in [(left, c.led, 3.0), (right, c.milk_100, 1.5)] {
        let points = delays
            .into_iter()
            .enumerate()
            .map(|(i, delay)| {
                let x = i as f32 / (POINTS - 1) as f32;
                pos2(
                    plot.left() + x * plot.width(),
                    plot.bottom() - delay / DELAY_MS * plot.height(),
                )
            })
            .collect();
        painter.add(Shape::line(points, Stroke::new(width * u, colour(ink))));
    }
}
