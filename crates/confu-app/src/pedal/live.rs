//! The prints that follow the sound: the Delay's rings, the Reverb's tunnel
//! and the Ensemble's lights are drawn from the pedal's own knobs, under a
//! picture of what in them stands still, and the Marsattack's pilots wake
//! with their heads. Notes move them while the song plays; a pedal that is
//! off, a stopped song and a device held still leave them as they are.

use std::collections::BTreeMap;
use std::sync::Arc;

use confu_engine::status::PLAYING;
use confu_modules::echo::HEAD_SETS;
use confu_modules::{delay, echo, ensemble, reverb};
use confu_song::{Block, BlockId};
use egui::epaint::Mesh;
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Ui, pos2, vec2};

mod curtains;
mod hits;
mod rings;
mod sheet;
#[cfg(test)]
mod tests;
mod tunnel;

use curtains::Curtains;
use hits::Hits;
use rings::Rings;
use sheet::Sheet;
use tunnel::Tunnel;

use super::Form;
use crate::asks::Asks;
use crate::control::Param;
use crate::mode::Cx;
use crate::prints;

/// The picture of the Delay's planets, and how many are on it.
const PLANETS: &str = "delay-planets";
const TILES: f32 = 3.0;
/// The part of the Marsattack's print its picture of open eyes has, and
/// where on it each head's pilot is.
const EYES: [Rect; 2] = [
    Rect::from_min_max(pos2(104.0, 130.0), pos2(240.0, 164.0)),
    Rect::from_min_max(pos2(50.0, 180.0), pos2(232.0, 280.0)),
];
const PILOTS: [[f32; 2]; 3] = [[104.0, 144.0], [144.0, 198.0], [198.0, 240.0]];
/// The least between two pictures of the moving lights, in seconds; how
/// much of the way their light and the tunnel's night go in one.
const BEAT: f64 = 1.0 / 30.0;
const EASE: f32 = 0.05;
/// The lights' level with no sound and off, and how soon a note's fades.
const LOW: f32 = 0.9;
const OFF: f32 = 0.45;
const FADES: f64 = 0.42;
/// The most pedals whose drawings are kept.
const MOST: usize = 64;

/// The colour under `module`'s moving print, if it has one.
pub fn ground(module: &str) -> Option<Color32> {
    match module {
        m if m == delay::DESCRIPTOR.id => Some(rings::GROUND),
        m if m == reverb::DESCRIPTOR.id => Some(tunnel::GROUND),
        m if m == ensemble::DESCRIPTOR.id => Some(curtains::GROUND),
        _ => None,
    }
}

/// Where a pedal is drawn: its top left, points a unit, its form and
/// height.
#[derive(Clone, Copy)]
pub struct Spot {
    pub at: Pos2,
    pub u: f32,
    pub form: Form,
    pub height: f32,
}

/// A drawing and what it was drawn for.
#[derive(Default)]
struct Drawn {
    of: Vec<u32>,
    at: Pos2,
    mesh: Arc<Mesh>,
}

impl Drawn {
    /// Shows it at `spot`, drawn anew when `of` is another than before.
    fn show(&mut self, painter: &Painter, spot: Spot, of: &[f32], draw: impl FnOnce(&mut Sheet)) {
        let pixel = 1.0 / (spot.u * painter.ctx().pixels_per_point());
        let of: Vec<u32> = ([pixel, spot.u, spot.height].iter().chain(of))
            .map(|n| n.to_bits())
            .collect();
        if self.of != of {
            let mut sheet = Sheet::new(spot.height, pixel);
            draw(&mut sheet);
            self.mesh = Arc::new(sheet.finish(spot.at, spot.u));
            (self.of, self.at) = (of, spot.at);
        } else if self.at != spot.at {
            Arc::make_mut(&mut self.mesh).translate(spot.at - self.at);
            self.at = spot.at;
        }
        painter.add(Shape::Mesh(Arc::clone(&self.mesh)));
    }
}

/// What is kept of one pedal's print from frame to frame.
struct Kept {
    still: Drawn,
    moving: Drawn,
    /// When it last moved, where the lights' sway is, and how light the
    /// lights and how dark the tunnel are.
    moved: f64,
    sway: f32,
    lift: f32,
    night: f32,
}

impl Default for Kept {
    fn default() -> Self {
        Self {
            still: Drawn::default(),
            moving: Drawn::default(),
            moved: 0.0,
            sway: curtains::REST,
            lift: 1.0,
            night: 0.0,
        }
    }
}

/// The moving prints of one place's pedals.
#[derive(Default)]
pub struct Live {
    hits: Hits,
    kept: BTreeMap<BlockId, Kept>,
}

impl Live {
    /// Draws what moves in `block`'s print, under its picture.
    pub fn under(
        &mut self,
        ui: &Ui,
        painter: &Painter,
        spot: Spot,
        (cx, block): (&Cx, &Block),
        asks: &Asks,
    ) {
        if ground(block.module).is_none() {
            return;
        }
        let project = cx.session.project();
        let shown = |id: &str, travel: bool| {
            let param = Param::of(project, block.id, id).map(|p| p.within(cx.scene));
            param.map_or(0.0, |p| match travel {
                true => asks.curves.along(&p, project) as f32,
                false => asks.curves.value(&p, project) as f32,
            })
        };
        let (value, along) = (|id| shown(id, false), |id| shown(id, true));
        let now = ui.input(|i| i.time);
        // A device held still has no motion of its own.
        let calm = ui.style().animation_time == 0.0;
        let playing = cx.engine.filter(|s| s.flags & PLAYING != 0);
        let heard = match playing {
            Some(status) if !calm => {
                self.hits.hear(project, status, now);
                let chain = project.topology().chain_of(block.id);
                let chain = chain.filter(|_| !block.bypass);
                chain.map(|chain| self.hits.heard(project, chain))
            }
            _ => {
                self.hits.stop();
                None
            }
        };
        if self.kept.len() > MOST {
            self.kept.clear();
        }
        let kept = self.kept.entry(block.id).or_default();
        let tempo = playing.map_or(120.0, |s| s.led.tempo);
        match block.module {
            m if m == delay::DESCRIPTOR.id => {
                let knobs = [
                    value("time"),
                    value("feedback"),
                    along("tone"),
                    value("mix"),
                ];
                let rings = Rings::new(spot.form, spot.height, knobs);
                kept.still
                    .show(painter, spot, &knobs, |sheet| rings.draw(sheet));
                if let Some(heard) = heard.filter(|heard| !heard.is_empty()) {
                    once(painter, spot, |sheet| rings.waves(sheet, &heard, tempo));
                }
            }
            m if m == reverb::DESCRIPTOR.id => {
                let knobs = [
                    along("size"),
                    along("decay"),
                    along("damping"),
                    value("mix"),
                ];
                let tunnel = Tunnel::new(spot.form, spot.height, knobs, value("decay"));
                kept.still
                    .show(painter, spot, &knobs, |sheet| tunnel.draw(sheet));
                kept.tunnel(painter, spot, (&tunnel, heard.as_deref()), now);
            }
            _ => {
                let knobs = [
                    value("mode"),
                    value("rate"),
                    value("depth"),
                    value("shimmer"),
                    value("mix"),
                ];
                let lights = Curtains::new(spot.form, knobs);
                kept.still
                    .show(painter, spot, &[], |sheet| lights.sky(sheet));
                kept.sway(&lights, heard.as_deref(), now);
                let lift = if block.bypass { OFF } else { kept.lift };
                let sway = kept.sway;
                let of = [knobs.as_slice(), &[sway, lift]].concat();
                (kept.moving).show(painter, spot, &of, |sheet| lights.draw(sheet, sway, lift));
            }
        }
    }

    /// Draws what lies over `block`'s picture.
    pub fn over(&self, painter: &Painter, spot: Spot, (cx, block): (&Cx, &Block), asks: &Asks) {
        let project = cx.session.project();
        let value = |id| {
            let param = Param::of(project, block.id, id)?.within(cx.scene);
            Some(asks.curves.value(&param, project) as f32)
        };
        match block.module {
            m if m == delay::DESCRIPTOR.id => {
                let [Some(time), Some(feedback)] = [value("time"), value("feedback")] else {
                    return;
                };
                let rings = Rings::new(spot.form, spot.height, [time, feedback, 0.0, 1.0]);
                for (tile, at, half, turned) in rings.planets(spot.form) {
                    let left = tile as f32 / TILES;
                    let uv = Rect::from_min_max(pos2(left, 0.0), pos2(left + 1.0 / TILES, 1.0));
                    let rect = Rect::from_center_size(at, vec2(2.0 * half, 2.0 * half));
                    let print = prints::mesh(painter.ctx(), (rect, turned), (PLANETS, uv));
                    once(painter, spot, |sheet| sheet.picture(&print));
                }
            }
            m if m == echo::DESCRIPTOR.id => {
                let set = value("heads").map_or(0, |n| {
                    HEAD_SETS[(n.round().max(0.0) as usize).min(HEAD_SETS.len() - 1)]
                });
                let (eyes, print) = match spot.form {
                    Form::Tall => (EYES[0], "echo-pads-awake"),
                    Form::Short => (EYES[1], "echo-side-awake"),
                };
                for (n, pilot) in PILOTS.iter().enumerate() {
                    // The short one has the first pilot alone.
                    let [left, right] = match spot.form {
                        Form::Tall => *pilot,
                        Form::Short if n == 0 => [eyes.left(), eyes.right()],
                        Form::Short => break,
                    };
                    if set & (1 << n) == 0 {
                        continue;
                    }
                    let along = |x: f32| (x - eyes.left()) / eyes.width();
                    let uv = Rect::from_min_max(pos2(along(left), 0.0), pos2(along(right), 1.0));
                    let place = |x: f32, y: f32| spot.at + vec2(x, y) * spot.u;
                    let rect =
                        Rect::from_min_max(place(left, eyes.top()), place(right, eyes.bottom()));
                    prints::show(painter, (rect, CornerRadius::ZERO), (print, uv));
                }
            }
            _ => {}
        }
    }
}

impl Kept {
    /// Whether it is time for the next picture, at `now`; the seconds since
    /// the last, never many.
    fn next(&mut self, now: f64) -> Option<f32> {
        let gone = now - self.moved;
        (gone >= BEAT).then(|| {
            self.moved = now;
            gone.min(0.1) as f32
        })
    }

    /// Moves the lights on with the notes `heard`, if they move at all.
    fn sway(&mut self, lights: &Curtains, heard: Option<&[(f64, f32)]>, now: f64) {
        let Some(heard) = heard else {
            return;
        };
        if let Some(gone) = self.next(now) {
            self.sway += gone * lights.speed();
            let loud = |&(ago, loud): &(f64, f32)| loud * (-ago / FADES).exp() as f32;
            let level = heard.iter().map(loud).fold(0.0, f32::max);
            self.lift += (LOW + (1.0 - LOW) * level - self.lift) * EASE;
        }
    }

    /// Draws the notes `heard` in the tunnel, and its night.
    fn tunnel(
        &mut self,
        painter: &Painter,
        spot: Spot,
        (tunnel, heard): (&Tunnel, Option<&[(f64, f32)]>),
        now: f64,
    ) {
        let Some(heard) = heard else {
            self.night = 0.0;
            return;
        };
        if self.next(now).is_some() {
            self.night += (tunnel.dark(heard) - self.night) * EASE;
        }
        let night = self.night;
        once(painter, spot, |sheet| {
            Tunnel::night(sheet, spot.height, night);
            tunnel.waves(sheet, heard);
        });
    }
}

/// Draws at `spot` what is another in every frame.
fn once(painter: &Painter, spot: Spot, draw: impl FnOnce(&mut Sheet)) {
    let pixel = 1.0 / (spot.u * painter.ctx().pixels_per_point());
    let mut sheet = Sheet::new(spot.height, pixel);
    draw(&mut sheet);
    painter.add(sheet.finish(spot.at, spot.u));
}

/// How much of its inks a print shows with the pedal's Mix at `mix`: a
/// little less the drier it is, and never so little that they turn muddy.
fn strong(mix: f32) -> f32 {
    0.75 + 0.25 * mix
}

/// A colour of the prints.
const fn hex(rgb: u32) -> Color32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// The ink `t` of the way along `inks`.
fn ramp(inks: &[Color32], t: f32) -> Color32 {
    let last = inks.len() - 1;
    let along = t.clamp(0.0, 1.0) * last as f32;
    let n = (along as usize).min(last - 1);
    inks[n].lerp_to_gamma(inks[n + 1], along - n as f32)
}
