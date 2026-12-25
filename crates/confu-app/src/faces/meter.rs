//! The mixer's meters: a ladder of lights for each channel, before its
//! fader, and one for each side of what the studio puts out. They read the
//! levels GB-1's strips read, on the same scale.

use egui::epaint::{CornerRadius, RectShape};
use egui::{Color32, Painter, Pos2, Rect};

use confu_widgets::board::{Board, Fill, Kind, Look};
use confu_widgets::style::colour;

use super::State;
use crate::mixer::meters::{Lights, Meters, Source};

/// The channels, then the left and the right of the output.
const METERS: usize = 6;
const NAMES: [&str; METERS] = [
    "ch1_meter",
    "ch2_meter",
    "ch3_meter",
    "ch4_meter",
    "master_meter_l",
    "master_meter_r",
];
/// How strongly an unlit light shows its colour.
const UNLIT: f32 = 0.2;
/// How far a lit one glows, in points of the board.
const GLOW: f32 = 6.0;

pub(super) type Levels = [Lights; METERS];

/// Which level the meter `name` shows.
pub(super) fn source(name: &str) -> Option<usize> {
    NAMES.iter().position(|n| *n == name)
}

/// A meter as drawn live, in app points.
#[derive(Clone)]
pub(super) struct Meter {
    source: usize,
    /// Its lights from the foot up, with their colours.
    lights: Vec<(Rect, Color32)>,
}

/// The control of `kind` as a meter, if it is one, and the board's looks it
/// draws live: its lights, all but the well they stand in.
pub(super) fn plan(
    board: &Board,
    kind: &Kind,
    name: &str,
    origin: Pos2,
) -> Option<(Meter, Vec<usize>)> {
    let source = source(name)?;
    let mut found: Vec<_> = (board.looks.iter().enumerate())
        .filter(|(_, p)| p.control == Some(kind.control) && p.state == 0)
        .skip(1)
        .filter_map(|(i, p)| match &p.look {
            Look::Box(b) => match b.fills.first() {
                Some(Fill::Solid(ink)) => Some((i, (b.rect, colour(*ink)))),
                _ => None,
            },
            _ => None,
        })
        .collect();
    // The board lists them from the foot; a tall one may add some after.
    confu_widgets::sort_few_by(&mut found, |a, b| a.1.0.top() < b.1.0.top());
    let (looks, lights): (Vec<_>, Vec<_>) = found.into_iter().unzip();
    let lights = (lights.into_iter())
        .map(|(rect, ink)| (rect.translate(origin.to_vec2()), ink))
        .collect();
    Some((Meter { source, lights }, looks))
}

impl Meter {
    pub(super) fn show(&self, painter: &Painter, levels: &Levels) {
        let of = self.lights.len();
        for (n, &(rect, ink)) in self.lights.iter().enumerate() {
            let radius = CornerRadius::same(1);
            if levels[self.source].lit(n + 1, of) {
                let glow =
                    RectShape::filled(rect.expand(GLOW / 4.0), radius, ink.gamma_multiply(0.6));
                painter.add(glow.with_blur_width(GLOW));
                painter.rect_filled(rect, radius, ink);
            } else {
                painter.rect_filled(rect, radius, ink.gamma_multiply(UNLIT));
            }
        }
    }
}

impl State {
    /// Takes the levels from `meters`, dark when the engine no longer reports.
    pub(crate) fn hear(&mut self, meters: &Meters, reports: bool) {
        for (i, level) in self.levels.iter_mut().enumerate() {
            let source = match i {
                4 | 5 => Source::Side(i as u8 - 4),
                _ => Source::Desk(i as u8),
            };
            *level = meters.of(source, reports);
        }
    }
}
