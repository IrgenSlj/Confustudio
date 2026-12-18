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
        let size = vec2(number(device, "w"), number(device, "h"));
        let mut board = Self {
            size,
            looks: Vec::new(),
            controls: Vec::new(),
            ramps: Vec::new(),
            kinds: Vec::new(),
        };
        for (i, item) in items(root)?.iter().enumerate() {
            let control = item.get("control").and_then(Value::as_str).map(|name| {
                let at = board.controls.iter().position(|c| &**c == name);
                at.unwrap_or_else(|| {
                    board.controls.push(name.into());
                    board.controls.len() - 1
                }) as u16
            });
            let bounds = bounds(item);
            for look in read(item, &mut board.ramps).map_err(|what| Error::Item(i, what))? {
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
        (origin, ppp, atlas): (Pos2, f32, &TextureHandle),
        keep: impl Fn(usize, &Placed) -> bool,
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
        for (_, placed) in self.looks.iter().enumerate().filter(|&(i, p)| keep(i, p)) {
            match &placed.look {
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

/// The looks one paint-list item draws.
/// A paint list's items.
fn items(root: &Value) -> Result<&[Value], Error> {
    (root.get("items").and_then(Value::as_array)).ok_or(Error::Item(0, "items"))
}

/// An item's box on the device.
fn bounds(item: &Value) -> Rect {
    Rect::from_min_size(
        pos2(number(item, "x"), number(item, "y")),
        vec2(number(item, "w"), number(item, "h")),
    )
}

fn read(item: &Value, ramps: &mut Vec<Ramp>) -> Result<Vec<Look>, &'static str> {
    let bounds = bounds(item);
    // Parse reads the bounds again for each look it keeps.
    let kind = item.get("kind").and_then(Value::as_str).ok_or("kind")?;
    let scale = item.get("css_scale").and_then(Value::as_f64).unwrap_or(1.0) as f32;
    let transform = item.get("transform").and_then(Value::as_str).unwrap_or("");
    let turn = turn(transform);
    let rect = unturned(bounds, turn);
    let opacity = match item.get("opacity") {
        Some(Value::String(s)) => s.parse::<f32>().map_err(|_| "opacity")?,
        Some(v) => v.as_f64().ok_or("opacity")? as f32,
        None => 1.0,
    };
    if kind == "svg" {
        let text = item.get("svg").and_then(Value::as_str).ok_or("svg")?;
        // An svg drawn in its carrier's space, not in its own box, says
        // where the carrier stands.
        let carrier = item.get("carrier").and_then(Value::as_array);
        let at = carrier.map_or(bounds, |c| {
            let n = |k: usize| c.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32;
            Rect::from_min_size(pos2(n(0), n(1)), bounds.size())
        });
        return svg::read(text, at, ramps).ok_or("svg");
    }
    let mut looks = Vec::new();
    let radii = if kind == "circle" {
        [rect.width().min(rect.height()) / 2.0; 4]
    } else {
        match item.get("radius").and_then(Value::as_array) {
            Some(r) => {
                let r: Vec<f32> = r
                    .iter()
                    .filter_map(Value::as_f64)
                    .map(|n| n as f32 * scale)
                    .collect();
                <[f32; 4]>::try_from(r).map_err(|_| "radius")?
            }
            None => [0.0; 4],
        }
    };
    let fills = (item
        .get("fill")
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter())
    .map(|f| fill(f, rect.size(), scale, ramps))
    .collect::<Option<Vec<_>>>()
    .ok_or("fill")?;
    let shadows = layers(item.get("shadows"), scale).ok_or("shadows")?;
    let blur = item
        .get("filter")
        .and_then(Value::as_str)
        .and_then(|f| {
            f.strip_prefix("blur(")?
                .strip_suffix("px)")?
                .parse::<f32>()
                .ok()
        })
        .map_or(0.0, |b| b * scale);
    // A key's own legend centres on it; loose text sits in a box of its
    // size unless it asks to centre.
    let cap = !fills.is_empty();
    let key = cap || item.get("control").is_some();
    if !fills.is_empty() || !shadows.is_empty() {
        looks.push(Look::Box(Boxed {
            rect,
            turn,
            radii,
            fills,
            shadows,
            opacity,
            blur,
        }));
    }
    if let Some(text) = item.get("text") {
        looks.push(Look::Text(
            label(text, rect, turn, scale, opacity, (key, cap)).ok_or("text")?,
        ));
    }
    Ok(looks)
}

fn label(
    text: &Value,
    rect: Rect,
    turn: f32,
    scale: f32,
    opacity: f32,
    (key, cap): (bool, bool),
) -> Option<Label> {
    let size = text.get("size")?.as_f64()? as f32 * scale;
    let face = face(text.get("font")?.as_str()?)?;
    let mut words = text.get("content")?.as_str()?.to_owned();
    if text.get("case").and_then(Value::as_str) == Some("uppercase") {
        words = words.to_uppercase();
    }
    let spacing = text
        .get("letter_spacing")
        .and_then(Value::as_str)
        .map_or(Some(0.0), |s| length(s, size))?
        * if text
            .get("letter_spacing")
            .is_some_and(|s| s.as_str().is_some_and(|s| s.ends_with("em")))
        {
            1.0
        } else {
            scale
        };
    let ink = text
        .get("color")
        .and_then(Value::as_str)
        .map_or(Some(Rgba::hex(0x131314ff)), Rgba::css)?;
    let ink = Rgba {
        a: (f32::from(ink.a) * opacity) as u8,
        ..ink
    };
    Some(Label {
        rect,
        turn,
        text: words,
        face,
        size,
        spacing,
        ink,
        centred: key || text.get("align").and_then(Value::as_str) == Some("center"),
        // A key's legend keeps a quarter of its height clear each side;
        // other words may outgrow the box the design measured them in a
        // little, as the app's labels set wider than the design's.
        room: if cap {
            rect.width() - size / 2.0
        } else {
            rect.width() * SLACK
        },
        glow: layers(text.get("glow"), scale)?,
    })
}

/// The face a design font name stands for.
fn face(font: &str) -> Option<Face> {
    match font {
        // The wordmark's faces: the app draws the wordmark itself.
        "Saira" | "ConfuMark" | "Confu" => Some(Face::Sans),
        "Martian" => Some(Face::Mono),
        "Doto" => Some(Face::Display),
        _ => None,
    }
}

/// A CSS length: points, or ems of `size`.
fn length(text: &str, size: f32) -> Option<f32> {
    if let Some(em) = text.strip_suffix("em") {
        return Some(em.parse::<f32>().ok()? * size);
    }
    text.trim_end_matches("px").parse().ok()
}

fn layers(list: Option<&Value>, scale: f32) -> Option<Vec<Layer>> {
    let Some(list) = list else {
        return Some(Vec::new());
    };
    (list.as_array()?.iter())
        .map(|s| {
            Some(Layer {
                inset: matches!(s.get("inset"), Some(Value::Bool(true))),
                offset: [number(s, "x") * scale, number(s, "y") * scale],
                blur: number(s, "blur") * scale,
                spread: number(s, "spread") * scale,
                colour: Rgba::css(s.get("color")?.as_str()?)?,
            })
        })
        .collect()
}

/// A fill over a box of `size`, its lengths in points `scale` times the
/// design's.
fn fill(f: &Value, size: Vec2, scale: f32, ramps: &mut Vec<Ramp>) -> Option<Fill> {
    let kind = f.get("type")?.as_str()?;
    if kind == "solid" {
        return Some(Fill::Solid(Rgba::css(f.get("color")?.as_str()?)?));
    }
    let repeat = kind.starts_with("repeating-");
    let kind = kind.trim_start_matches("repeating-");
    let stops = f.get("stops")?.as_array()?;
    let at = match f.get("at").and_then(Value::as_array) {
        Some([x, y]) => vec2(place(x, size.x, scale)?, place(y, size.y, scale)?),
        _ => size / 2.0,
    };
    match kind {
        "linear-gradient" => {
            let angle = (f.get("angle_deg")?.as_f64()? as f32).to_radians();
            let dir = vec2(angle.sin(), -angle.cos());
            let length = (size.x * angle.sin()).abs() + (size.y * angle.cos()).abs();
            let ramp = ramp(stops, length / scale, repeat)?;
            if repeat {
                return hatch(&ramp, length);
            }
            let ramp = row(ramps, ramp);
            Some(Fill::Linear {
                from: size / 2.0 - dir * length / 2.0,
                along: dir / length.max(1e-3),
                ramp,
            })
        }
        "radial-gradient" => {
            let far = vec2(at.x.max(size.x - at.x), at.y.max(size.y - at.y));
            let radii = if f.get("shape").and_then(Value::as_str) == Some("ellipse") {
                far * std::f32::consts::SQRT_2
            } else {
                Vec2::splat(far.length())
            };
            if let Some(tile) = f.get("tile").and_then(Value::as_str) {
                return dots(stops, tile, at, scale);
            }
            let ramp = ramp(stops, radii.x / scale, repeat)?;
            let ramp = row(ramps, ramp);
            Some(Fill::Radial { at, radii, ramp })
        }
        "conic-gradient" => {
            let from = (f.get("from_deg")?.as_f64()? as f32).to_radians();
            let ramp = ramp(stops, 360.0, repeat)?;
            Some(Fill::Conic { at, from, ramp })
        }
        _ => None,
    }
}

/// `ramp`'s row in `ramps`, added if it is new.
fn row(ramps: &mut Vec<Ramp>, ramp: Ramp) -> u16 {
    let at = ramps.iter().position(|r| *r == ramp);
    at.unwrap_or_else(|| {
        ramps.push(ramp);
        ramps.len() - 1
    }) as u16
}

/// A place along an axis of `size`: a percentage of it, or design points.
fn place(v: &Value, size: f32, scale: f32) -> Option<f32> {
    match v {
        Value::String(s) => Some(s.strip_suffix('%')?.parse::<f32>().ok()? / 100.0 * size),
        v => Some(v.as_f64()? as f32 * scale),
    }
}

/// A gradient's stops, their places as fractions of `length` design
/// units, placed as CSS places those it leaves out.
fn ramp(stops: &[Value], length: f32, repeat: bool) -> Option<Ramp> {
    let mut placed: Vec<(Option<f32>, Rgba)> = Vec::new();
    for s in stops {
        let ink = Rgba::css(s.get("color")?.as_str()?)?;
        let at = s.get("pos")?.as_array()?;
        if at.is_empty() {
            placed.push((None, ink));
        }
        for p in at {
            let t = match p {
                Value::String(s) => s.strip_suffix('%')?.parse::<f32>().ok()? / 100.0,
                p => p.as_f64()? as f32 / length,
            };
            placed.push((Some(t), ink));
        }
    }
    let n = placed.len();
    if n == 0 {
        return None;
    }
    if placed[0].0.is_none() {
        placed[0].0 = Some(0.0);
    }
    if placed[n - 1].0.is_none() {
        placed[n - 1].0 = Some(1.0);
    }
    // Places left out share the room between their neighbours evenly.
    let mut i = 0;
    while i < n {
        if placed[i].0.is_some() {
            i += 1;
            continue;
        }
        let from = i - 1;
        let to = (i..n).find(|&j| placed[j].0.is_some())?;
        let (a, b) = (placed[from].0?, placed[to].0?);
        for (k, stop) in placed.iter_mut().enumerate().take(to).skip(i) {
            stop.0 = Some(a + (b - a) * (k - from) as f32 / (to - from) as f32);
        }
        i = to;
    }
    // A place before the one ahead of it moves up to it.
    let mut last = f32::MIN;
    let stops: Vec<(f32, Rgba)> = (placed.into_iter())
        .map(|(t, ink)| {
            last = last.max(t.unwrap_or(0.0));
            (last, ink)
        })
        .collect();
    let period = repeat.then(|| stops[stops.len() - 1].0 - stops[0].0);
    Some(Ramp { stops, period })
}

/// A repeating linear ramp of one coloured line then clear, as hatching.
fn hatch(ramp: &Ramp, length: f32) -> Option<Fill> {
    let [(a, light), (b, _), ..] = ramp.stops[..] else {
        return None;
    };
    Some(Fill::Hatch(Hatched {
        period: ramp.period? * length,
        line: (b - a) * length,
        light,
        shade: Rgba::hex(0),
    }))
}

/// A tiled radial dot: its colour, solid to its first stop and clear by
/// its last.
fn dots(stops: &[Value], tile: &str, at: Vec2, scale: f32) -> Option<Fill> {
    // `0 0 / 7px 7px`: the tile's size after the slash.
    let (_, size) = tile.split_once('/')?;
    let mut n = size
        .split_whitespace()
        .map(|s| s.trim_end_matches("px").parse::<f32>());
    let pitch = vec2(n.next()?.ok()?, n.next()?.ok()?) * scale;
    let ramp = ramp(stops, 1.0, false)?;
    let (first, last) = (ramp.stops[0], ramp.stops[ramp.stops.len() - 1]);
    Some(Fill::Dots {
        at,
        pitch,
        radius: (first.0 + last.0) / 2.0 * scale,
        ink: first.1,
    })
}

/// The turn a CSS transform gives, in radians.
fn turn(transform: &str) -> f32 {
    transform
        .split("rotate(")
        .nth(1)
        .and_then(|r| r.split("deg)").next())
        .and_then(|d| d.trim().parse::<f32>().ok())
        .map_or(0.0, f32::to_radians)
}

/// The box that, turned by `turn` about its centre, has `bounds` as its
/// bounding box.
fn unturned(bounds: Rect, turn: f32) -> Rect {
    if turn == 0.0 {
        return bounds;
    }
    let (c, s) = (turn.cos().abs(), turn.sin().abs());
    let (w, h) = (bounds.width(), bounds.height());
    let d = c * c - s * s;
    let size = if d.abs() < 0.1 {
        Vec2::splat(w / (c + s))
    } else {
        vec2((w * c - h * s) / d, (h * c - w * s) / d)
    };
    Rect::from_center_size(bounds.center(), size)
}

fn number(v: &Value, key: &str) -> f32 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0) as f32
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
mod tests {
    use super::*;

    #[test]
    fn stops_left_out_share_the_room_and_places_keep_their_order() {
        let stops = confu_json::parse(
            r##"[{"color":"#000","pos":[]},{"color":"#fff","pos":[]},{"color":"#f00","pos":["40%"]},{"color":"#0f0","pos":["20%"]}]"##,
        )
        .unwrap();
        let ramp = ramp(stops.as_array().unwrap(), 1.0, false).unwrap();
        let at: Vec<f32> = ramp.stops.iter().map(|s| s.0).collect();
        assert_eq!(at, [0.0, 0.2, 0.4, 0.4]);
    }

    #[test]
    fn a_turned_box_comes_back_from_its_bounds() {
        let r = unturned(
            Rect::from_min_size(Pos2::ZERO, vec2(22.0, 45.0)),
            -90f32.to_radians(),
        );
        assert!(
            (r.width() - 45.0).abs() < 1e-3 && (r.height() - 22.0).abs() < 1e-3,
            "{r:?}"
        );
    }
}

#[cfg(test)]
mod hand_off {
    use super::*;

    const SHEETS: [&str; 2] = [
        include_str!("../../../assets/boards/pl1-controls.json"),
        include_str!("../../../assets/boards/mx1-controls.json"),
    ];

    const JSON: [&str; 4] = [
        include_str!("../../../assets/boards/pl1.json"),
        include_str!("../../../assets/boards/mx1-1ch.json"),
        include_str!("../../../assets/boards/mx1-2ch.json"),
        include_str!("../../../assets/boards/mx1-4ch.json"),
    ];

    /// Each board in each look, with its paint list.
    fn boards() -> impl Iterator<Item = (Board, &'static str)> {
        use crate::tokens::{STAGE, STUDIO};
        let looks = [STUDIO, STAGE].map(|t| Tokens::built_in(t).unwrap());
        (JSON.iter()).flat_map(move |json| {
            looks
                .iter()
                .map(|t| (Board::parse(json, t).unwrap(), *json))
                .collect::<Vec<_>>()
        })
    }

    #[test]
    fn the_colours_no_token_names_only_fall() {
        // A pair names two colours no token holds; as tokens take them
        // the count falls, and it may not rise.
        let (mut pairs, mut tokens) = (0, 0);
        for json in JSON {
            pairs += json.matches("pair(").count();
            tokens += json.matches("var(--").count();
        }
        assert!(pairs <= 969, "{pairs} pairs: lower the bound");
        assert!(tokens >= 758, "{tokens} tokens");
    }

    #[test]
    fn a_board_names_the_shadows_it_shares() {
        use crate::tokens::{STAGE, STUDIO};
        let looks = [STUDIO, STAGE].map(|t| Tokens::built_in(t).unwrap());
        for json in JSON {
            let raw = confu_json::parse(json).unwrap();
            let [studio, stage] = looks.each_ref().map(|t| look(json, t).unwrap());
            let read = |root: &Value, i: usize| {
                layers(items(root).unwrap()[i].get("shadows"), 1.0).unwrap()
            };
            for (i, item) in items(&raw).unwrap().iter().enumerate() {
                if !matches!(item.get("shadows"), Some(Value::Array(_))) {
                    continue;
                }
                let own = [read(&studio, i), read(&stage, i)];
                for name in Tokens::shadow_names() {
                    let copies = (looks.iter().zip(&own)).all(|(t, o)| t.shadow(name) == Some(o));
                    assert!(!copies, "item {i} copies --{name}: name it");
                }
            }
        }
        // A sheet's states paint each look on its own side.
        for sheet in SHEETS {
            let sheet = confu_json::parse(sheet).unwrap();
            let styles = sheet.get("styles").and_then(Value::as_object).unwrap();
            let states = styles
                .iter()
                .filter_map(|(_, s)| s.get("states")?.as_object());
            for (state, paints) in states.flatten() {
                for (t, side) in looks.iter().zip(["studio", "stage"]) {
                    let paints = paints.get(side).and_then(Value::as_array);
                    for p in paints.into_iter().flatten() {
                        let Some(own @ Value::Array(_)) = p.get("shadows") else {
                            continue;
                        };
                        let own = layers(Some(own), 1.0).unwrap();
                        for name in Tokens::shadow_names() {
                            let copies = t.shadow(name) == Some(&own);
                            assert!(!copies, "{state} {side} copies --{name}: name it");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_hand_off_board_reads_whole() {
        for (board, json) in boards() {
            let items = confu_json::parse(json).unwrap();
            let items = items.get("items").and_then(Value::as_array).unwrap();
            // Every item past the chassis draws something, but a group.
            let drawn: std::collections::BTreeSet<u16> =
                board.looks.iter().map(|l| l.item).collect();
            let missing: Vec<usize> = (12..items.len())
                .filter(|&i| items[i].get("kind").and_then(Value::as_str) != Some("group"))
                .filter(|i| !drawn.contains(&(*i as u16)))
                .collect();
            assert!(missing.is_empty(), "{} {missing:?}", board.size.x);
            assert!(board.ramps.len() < 512, "{}", board.ramps.len());
        }
    }

    #[test]
    fn every_label_has_room_for_a_letter_a_char_wide() {
        for (board, _) in boards() {
            for l in board.looks.iter().filter_map(|l| match &l.look {
                Look::Text(t) => Some(t),
                _ => None,
            }) {
                let wide = l.text.chars().count() as f32 * l.size / 2.0;
                assert!(l.room >= wide.min(l.size * 0.6), "{} {}", l.text, l.room);
            }
        }
    }

    #[test]
    fn only_a_controls_legend_glows() {
        // Light means state: a printed caption is ink on the console, and
        // glow is kept for lit keys and readouts, which a control owns.
        for (board, _) in boards() {
            let printed: Vec<&str> = (board.looks.iter())
                .filter(|l| l.control.is_none())
                .filter_map(|l| match &l.look {
                    Look::Text(t) if !t.glow.is_empty() => Some(&*t.text),
                    _ => None,
                })
                .collect();
            assert!(printed.is_empty(), "{} {printed:?}", board.size.x);
        }
    }

    #[test]
    fn the_chassis_is_the_first_twelve_items() {
        for (board, _) in boards() {
            let body = board.looks.iter().find(|l| l.item == 1).unwrap();
            let Look::Box(b) = &body.look else {
                panic!("body")
            };
            let device = Rect::from_min_size(Pos2::ZERO, board.size);
            assert!((b.rect.max - device.max).length() < 0.01, "{:?}", b.rect);
            let words: Vec<&str> = (board.looks.iter())
                .filter(|l| (10..12).contains(&l.item))
                .filter_map(|l| match &l.look {
                    Look::Text(t) => Some(t.text.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(words, ["CONFU", "STUDIO"]);
        }
    }
}
