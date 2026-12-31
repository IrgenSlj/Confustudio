//! A board: a product's face as its design hand-off paints it.
//!
//! The hand-off's paint list holds every item the design page paints, in
//! paint order, in points from the device's top-left corner, its CSS look
//! written out: fills (solid, linear, radial and conic gradients, their
//! repeating forms, a tiled dot), box shadows, corner radii, opacity, text
//! and inline SVG. [`Board::parse`] reads it once into looks;
//! [`Board::shapes`] turns them into egui shapes for a place and a pixel
//! density, which the caller keeps until either changes.
//!
//! egui has no gradients and no inner shadows, so [`mesh`] draws a box as
//! rings of points round its rounded outline, each point coloured by the
//! fill there; an inner shadow is the band between the box and the box
//! moved by the shadow's offset, its blur a ramp.

mod cut;
mod grow;
mod look;
mod mesh;
mod read;
mod sheet;
mod svg;

pub use look::{hex, look};
pub use sheet::{Kind, UNLIT};

use std::sync::Arc;

use egui::epaint::{CornerRadius, Mesh, Shape};
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Color32, Context, FontFamily, FontId, Pos2, Rect, TextureHandle, TextureOptions,
    TextureWrapMode, Vec2, pos2, vec2,
};

use confu_json::Value;

use crate::print::Hatched;
use crate::style::colour;
use crate::tokens::{Layer, Rgba, Tokens};
use crate::vector::Icon;

/// A product's face: its size and its looks in paint order.
#[derive(Clone, Debug)]
pub struct Board {
    /// The device's size, in points.
    pub size: Vec2,
    /// Every look, in paint order.
    pub looks: Vec<Placed>,
    /// The controls the looks belong to, by [`Placed::control`].
    pub controls: Vec<Box<str>>,
    /// The linear and radial ramps, each a row of [`Board::atlas`].
    pub ramps: Vec<Ramp>,
    /// What each control the control sheet names is, and its states.
    pub kinds: Vec<Kind>,
}

/// One look and where it came from.
#[derive(Clone, Debug)]
pub struct Placed {
    /// The paint list's item it was read from.
    pub item: u16,
    /// Its control's place in [`Board::controls`], if it draws one.
    pub control: Option<u16>,
    /// Its item's box on the device, turned and scaled as drawn.
    pub bounds: Rect,
    /// 0 as the paint list draws it, else the state of its control's
    /// [`Kind`] it draws, counted from 1.
    pub state: u8,
    /// What it draws.
    pub look: Look,
}

/// What a look draws.
#[derive(Clone, Debug)]
pub enum Look {
    /// A rounded box with its fills and shadows.
    Box(Boxed),
    /// A line of text.
    Text(Label),
    /// Vector art in one colour.
    Art(Art),
    /// A circle's pen, or an arc of it.
    Ring(Ring),
    /// Text set along an arc.
    Curved(Curved),
}

/// A rounded box, a circle when its radii are half its side.
#[derive(Clone, Debug)]
pub struct Boxed {
    /// The box before it turns.
    pub rect: Rect,
    /// How far it turns about its centre, in radians, clockwise.
    pub turn: f32,
    /// Corner radii: top left, top right, bottom right, bottom left.
    pub radii: [f32; 4],
    /// Fills, the first on top, as CSS lists them.
    pub fills: Vec<Fill>,
    /// Shadows, the first on top.
    pub shadows: Vec<Layer>,
    /// The whole box's opacity, from 0 to 1.
    pub opacity: f32,
    /// A blur over the whole box, in points.
    pub blur: f32,
}

/// A box's fill.
#[derive(Clone, Debug)]
pub enum Fill {
    /// One colour.
    Solid(Rgba),
    /// Along a line: a point's place on the ramp is its offset from
    /// `from` dotted with `along`, the ramp's direction over its length.
    Linear {
        /// Where the ramp starts, from the box's top left.
        from: Vec2,
        /// Its direction divided by its length.
        along: Vec2,
        /// Its row in [`Board::ramps`].
        ramp: u16,
    },
    /// Out from `at`, reaching the ramp's end at `radii` across and down.
    Radial {
        /// The centre, from the box's top left.
        at: Vec2,
        /// The ending shape's radii.
        radii: Vec2,
        /// Its row in [`Board::ramps`].
        ramp: u16,
    },
    /// Round `at`, clockwise from `from` radians past straight up.
    Conic {
        /// The centre, from the box's top left.
        at: Vec2,
        /// Where the turn starts.
        from: f32,
        /// Its colours, over one turn.
        ramp: Ramp,
    },
    /// Diagonal lines, rising to the right.
    Hatch(Hatched),
    /// Round dots of `radius` every `pitch` points, the first centred at
    /// `at`.
    Dots {
        /// The first dot's centre, from the box's top left.
        at: Vec2,
        /// From one dot to the next.
        pitch: Vec2,
        /// A dot's radius, to the middle of its edge.
        radius: f32,
        /// Its colour.
        ink: Rgba,
    },
}

/// A gradient's colours at their places along it, from 0 at its start to
/// 1 at its end, repeating every `period` when it has one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ramp {
    /// Places and colours, the places in order.
    pub stops: Vec<(f32, Rgba)>,
    /// The repeat, if the gradient repeats.
    pub period: Option<f32>,
}

/// A line of text in a box.
#[derive(Clone, Debug)]
pub struct Label {
    /// The box before it turns.
    pub rect: Rect,
    /// How far it turns about its centre, in radians, clockwise.
    pub turn: f32,
    /// The words.
    pub text: String,
    /// The face.
    pub face: Face,
    /// The size, in points.
    pub size: f32,
    /// Space after each letter, in points.
    pub spacing: f32,
    /// The colour, opacity applied.
    pub ink: Rgba,
    /// Centred in the box, or from its left.
    pub centred: bool,
    /// The widest the words may set, in points: wider, they close their
    /// spacing, then shrink.
    pub room: f32,
    /// Glow layers.
    pub glow: Vec<Layer>,
}

/// Text set along an arc, centred on one point of it.
#[derive(Clone, Debug)]
pub struct Curved {
    /// The arc's centre.
    pub centre: Pos2,
    /// Its radius, to the text's foot.
    pub radius: f32,
    /// Where the text's middle stands, clockwise from the right, radians.
    pub at: f32,
    /// The words.
    pub text: String,
    /// The face.
    pub face: Face,
    /// The size, in points.
    pub size: f32,
    /// Space after each letter, in points.
    pub spacing: f32,
    /// The colour.
    pub ink: Rgba,
}

/// A design face, matched to one of the app's font families.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// The label sans.
    Sans,
    /// The mono.
    Mono,
    /// The dot display face.
    Display,
}

/// The app's families for each [`Face`].
#[derive(Clone, Debug)]
pub struct Faces {
    /// For [`Face::Sans`].
    pub sans: FontFamily,
    /// For [`Face::Mono`].
    pub mono: FontFamily,
    /// For [`Face::Display`].
    pub display: FontFamily,
}

impl Faces {
    fn of(&self, face: Face) -> FontFamily {
        match face {
            Face::Sans => self.sans.clone(),
            Face::Mono => self.mono.clone(),
            Face::Display => self.display.clone(),
        }
    }
}

/// Vector art: outlines and pens in device points, in one colour.
#[derive(Clone, Debug)]
pub struct Art {
    /// The art, its view the box it covers.
    pub icon: Icon,
    /// Its colour.
    pub ink: Rgba,
    /// Glow layers under its pens.
    pub glow: Vec<Layer>,
}

/// A circle's pen, whole or an arc of it.
#[derive(Clone, Debug)]
pub struct Ring {
    /// The centre.
    pub centre: Pos2,
    /// The pen's middle, from the centre.
    pub radius: f32,
    /// The pen's width.
    pub width: f32,
    /// Its colour.
    pub ink: Rgba,
    /// Where an arc starts, clockwise from the right, and how far it goes;
    /// a whole circle when `None`.
    pub arc: Option<(f32, f32)>,
    /// Glow layers under it.
    pub glow: Vec<Layer>,
}

/// What is wrong with a paint list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not JSON.
    Json(String),
    /// A field missing or of the wrong kind, in this item.
    Item(usize, &'static str),
    /// A field missing or of the wrong kind in the control sheet.
    Sheet(&'static str),
}

impl Board {
    /// Reads a paint list in `tokens`' look.
    pub fn parse(json: &str, tokens: &Tokens) -> Result<Self, Error> {
        Self::read(&look(json, tokens)?)
    }

    /// Reads a parsed paint list.
    fn read(root: &Value) -> Result<Self, Error> {
        let device = root.get("device").ok_or(Error::Item(0, "device"))?;
        let size = vec2(read::number(device, "w"), read::number(device, "h"));
        let mut board = Self {
            size,
            looks: Vec::new(),
            controls: Vec::new(),
            ramps: Vec::new(),
            kinds: Vec::new(),
        };
        for (i, item) in read::items(root)?.iter().enumerate() {
            let control = item.get("control").and_then(Value::as_str).map(|name| {
                let at = board.controls.iter().position(|c| &**c == name);
                at.unwrap_or_else(|| {
                    board.controls.push(name.into());
                    board.controls.len() - 1
                }) as u16
            });
            let bounds = read::bounds(item);
            for look in read::looks(item, &mut board.ramps).map_err(|what| Error::Item(i, what))? {
                board.looks.push(Placed {
                    item: i as u16,
                    control,
                    bounds,
                    state: 0,
                    look,
                });
            }
        }
        Ok(board)
    }

    /// The control named `name`'s place in [`Board::controls`].
    pub fn control(&self, name: &str) -> Option<u16> {
        self.controls
            .iter()
            .position(|c| &**c == name)
            .map(|i| i as u16)
    }

    /// Gives the line of text of `control` other words. Returns whether
    /// that changed it.
    pub fn reword(&mut self, control: u16, words: &str) -> bool {
        let mut looks = self.looks.iter_mut();
        let label = looks.find_map(|p| match &mut p.look {
            Look::Text(label) if p.control == Some(control) => Some(label),
            _ => None,
        });
        let Some(label) = label.filter(|l| l.text != words) else {
            return false;
        };
        words.clone_into(&mut label.text);
        true
    }

    /// The texture holding the board's ramps, one row each. Keep it while
    /// its shapes are drawn.
    pub fn atlas(&self, ctx: &Context) -> TextureHandle {
        let options = TextureOptions {
            wrap_mode: TextureWrapMode::ClampToEdge,
            ..TextureOptions::LINEAR
        };
        ctx.load_texture("board", mesh::atlas(&self.ramps), options)
    }

    /// The shapes that draw the looks `keep` takes, by their place in
    /// [`Board::looks`], the board's corner at `origin`, edges feathered
    /// over one pixel at `ppp` pixels a point, its ramps from `atlas`.
    pub fn shapes(
        &self,
        ctx: &Context,
        faces: &Faces,
        at: (Pos2, f32, &TextureHandle),
        keep: impl Fn(usize, &Placed) -> bool,
    ) -> Vec<Shape> {
        let kept = self.looks.iter().enumerate().filter(|&(i, p)| keep(i, p));
        self.paint(ctx, faces, at, kept.map(|(_, p)| &p.look))
    }

    /// The shapes that draw `looks`, the board's own or ones made from
    /// them, as [`Board::shapes`] does.
    pub fn paint<'a>(
        &self,
        ctx: &Context,
        faces: &Faces,
        (origin, ppp, atlas): (Pos2, f32, &TextureHandle),
        looks: impl Iterator<Item = &'a Look>,
    ) -> Vec<Shape> {
        let pen = mesh::Pen {
            feather: 1.0 / ppp,
            ppp,
            atlas: mesh::Atlas {
                id: atlas.id(),
                rows: self.ramps.len() + 1,
            },
        };
        let mut out = Shapes {
            done: Vec::new(),
            mesh: Mesh::with_texture(pen.atlas.id),
            pen,
        };
        let shift = origin.to_vec2();
        for look in looks {
            match look {
                Look::Box(b) => out.boxed(ctx, b, shift),
                Look::Ring(r) => {
                    let ring = Ring {
                        centre: r.centre + shift,
                        ..r.clone()
                    };
                    mesh::ring(&mut out.mesh, out.pen, &ring);
                }
                Look::Art(a) => {
                    for layer in a.glow.iter().rev() {
                        out.art_glow(a, layer, shift);
                    }
                    out.flush();
                    let rect = a.icon.view.translate(shift);
                    out.done
                        .extend(a.icon.shapes(rect, colour(a.ink), out.pen.feather));
                }
                Look::Text(l) => out.label(ctx, faces, l, shift),
                Look::Curved(c) => out.curved(ctx, faces, c, shift),
            }
        }
        out.flush();
        out.done
    }
}

/// Shapes being made: those done, and the mesh being added to.
struct Shapes {
    done: Vec<Shape>,
    mesh: Mesh,
    pen: mesh::Pen,
}

impl Shapes {
    /// Ends the mesh being added to, so a shape can go over it.
    fn flush(&mut self) {
        if !self.mesh.is_empty() {
            let next = Mesh::with_texture(self.pen.atlas.id);
            self.done
                .push(Shape::mesh(std::mem::replace(&mut self.mesh, next)));
        }
    }

    fn boxed(&mut self, ctx: &Context, b: &Boxed, shift: Vec2) {
        let rect = b.rect.translate(shift);
        let round = mesh::Round::new(rect, b.radii);
        let start = self.mesh.vertices.len();
        let edge = (b.blur * mesh::BLUR).max(self.pen.feather);
        // CSS paints the first shadow and the first fill on top.
        for layer in b.shadows.iter().rev().filter(|l| !l.inset) {
            mesh::shadow(&mut self.mesh, self.pen, round, layer, b.opacity);
        }
        for fill in b.fills.iter().rev() {
            match fill {
                Fill::Hatch(hatch) => {
                    self.flush();
                    let corners = CornerRadius {
                        nw: crate::style::round(b.radii[0]),
                        ne: crate::style::round(b.radii[1]),
                        se: crate::style::round(b.radii[2]),
                        sw: crate::style::round(b.radii[3]),
                    };
                    let shape = hatch.shape(ctx, (rect, corners), rect.min);
                    self.done.push(shape.into());
                }
                fill => mesh::fill(&mut self.mesh, self.pen, round, fill, edge, b.opacity),
            }
        }
        for layer in b.shadows.iter().rev().filter(|l| l.inset) {
            mesh::inset(&mut self.mesh, self.pen, round, layer, b.opacity);
        }
        if b.turn != 0.0 {
            let turn = egui::emath::Rot2::from_angle(b.turn);
            let c = rect.center();
            for v in &mut self.mesh.vertices[start..] {
                v.pos = c + turn * (v.pos - c);
            }
        }
    }

    fn art_glow(&mut self, a: &Art, layer: &Layer, shift: Vec2) {
        for line in &a.icon.lines {
            let points: Vec<Pos2> = line.points.iter().map(|&p| p + shift).collect();
            mesh::glow(
                &mut self.mesh,
                self.pen,
                (&points, line.closed, line.width),
                layer,
            );
        }
    }

    fn label(&mut self, ctx: &Context, faces: &Faces, l: &Label, shift: Vec2) {
        let set = |size, spacing| layout(ctx, faces, (&l.text, l.face, size, spacing), l.ink);
        let mut galley = set(l.size, l.spacing);
        if galley.size().x > l.room && l.spacing > 0.0 {
            galley = set(l.size, 0.0);
        }
        if galley.size().x > l.room {
            galley = set(l.size * l.room / galley.size().x, 0.0);
        }
        let rect = l.rect.translate(shift);
        let size = galley.size();
        // Loose words fill the box the design measured them in, so wider
        // ones spread from its centre.
        let at = if l.centred || size.x > rect.width() {
            rect.center() - size / 2.0
        } else {
            pos2(rect.left(), rect.center().y - size.y / 2.0)
        };
        let start = if l.turn == 0.0 {
            at
        } else {
            rect.center() - egui::emath::Rot2::from_angle(l.turn) * (size / 2.0)
        };
        let words = |pos: Pos2, ink: Rgba| {
            Shape::from(
                egui::epaint::TextShape::new(pos, galley.clone(), colour(ink))
                    .with_override_text_color(colour(ink))
                    .with_angle(l.turn),
            )
        };
        // A glow as tight as the strokes hugs the letters: the words again
        // in its colour, a little off each way. A wider one is a haze round
        // the line, as strong as the ink around it: a fraction of a box's.
        let mut edges = Vec::new();
        for layer in l.glow.iter().rev() {
            let alpha = |share: f32| Rgba {
                a: (f32::from(layer.colour.a) * share) as u8,
                ..layer.colour
            };
            // The words again in the glow's colour, round the ink: four
            // copies close in for a glow as tight as the strokes, eight on a
            // ring a quarter of the blur out, short of a quarter of the size,
            // for a wider one. Shaped as the letters, never as their box.
            let (r, around, share) = if layer.blur <= l.size * EDGE {
                ((layer.blur / 2.0).max(0.5), 4, EDGE_INK)
            } else {
                ((layer.blur / 4.0).min(l.size / 4.0), 8, RING_INK)
            };
            for k in 0..around {
                let a = (k as f32 + 0.5) * std::f32::consts::TAU / around as f32;
                edges.push(words(start + r * Vec2::angled(a), alpha(share)));
            }
        }
        self.flush();
        self.done.extend(edges);
        self.done.push(words(start, l.ink));
    }

    fn curved(&mut self, ctx: &Context, faces: &Faces, c: &Curved, shift: Vec2) {
        self.flush();
        let style = |ch: &str| layout(ctx, faces, (ch, c.face, c.size, 0.0), c.ink);
        let glyphs: Vec<_> = c.text.chars().map(|ch| style(&ch.to_string())).collect();
        let advance = |g: &Arc<egui::Galley>| g.size().x + c.spacing;
        let total: f32 = glyphs.iter().map(advance).sum::<f32>() - c.spacing;
        let mut along = -total / 2.0;
        let centre = c.centre + shift;
        for g in glyphs {
            let w = g.size().x;
            let angle = c.at + (along + w / 2.0) / c.radius;
            let foot = centre + vec2(angle.cos(), angle.sin()) * c.radius;
            // Upright on the arc: the glyph's foot on it, its top outward.
            let turn = angle + std::f32::consts::FRAC_PI_2;
            let rot = egui::emath::Rot2::from_angle(turn);
            let pos = foot - rot * vec2(w / 2.0, g.size().y * 0.8);
            self.done.push(
                egui::epaint::TextShape::new(pos, g.clone(), colour(c.ink))
                    .with_angle(turn)
                    .into(),
            );
            along += advance(&g);
        }
    }
}

/// How much wider than the box the design measured loose words may set:
/// the app's labels set about a quarter wider than the design's.
const SLACK: f32 = 1.3;

/// The widest glow, for its text's size, that hugs the letters.
const EDGE: f32 = 0.25;

/// How much of an edge glow's colour each of its four copies keeps.
const EDGE_INK: f32 = 0.12;

/// How much of a wider glow's colour each of its eight copies keeps.
const RING_INK: f32 = 0.2;

fn layout(
    ctx: &Context,
    faces: &Faces,
    (text, face, size, spacing): (&str, Face, f32, f32),
    ink: Rgba,
) -> Arc<egui::Galley> {
    let mut job = LayoutJob::default();
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: FontId::new(size, faces.of(face)),
            extra_letter_spacing: spacing,
            color: colour(ink),
            ..Default::default()
        },
    );
    ctx.fonts_mut(|f| f.layout_job(job))
}

impl Ramp {
    /// The colour at `t`, premultiplied, its opacity times `alpha`.
    pub fn at(&self, t: f32, alpha: f32) -> Color32 {
        let t = match self.period {
            Some(p) if p > 0.0 => self.stops[0].0 + (t - self.stops[0].0).rem_euclid(p),
            _ => t,
        };
        let i = self.stops.partition_point(|s| s.0 <= t);
        if i == 0 {
            return mesh::premul(self.stops[0].1, alpha);
        }
        if i == self.stops.len() {
            return mesh::premul(self.stops[i - 1].1, alpha);
        }
        let ((a, ca), (b, cb)) = (self.stops[i - 1], self.stops[i]);
        let k = if b > a { (t - a) / (b - a) } else { 1.0 };
        mesh::premul(ca, alpha).lerp_to_gamma(mesh::premul(cb, alpha), k)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod hand_off;
