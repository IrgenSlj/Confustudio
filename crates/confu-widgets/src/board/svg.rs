//! The inline SVG a paint list carries, as looks: circles filled flat or
//! with gradients and drop shadows, circle pens and dashed arcs, lines,
//! paths filled or stroked, groups placed and turned by `use`, boxes in
//! them with four `data-radii`, lit from one side however they turn,
//! clipping to a circle, and text along an arc. Only what the hand-offs write is read.

use egui::emath::Rot2;
use egui::{Pos2, Rect, Vec2, pos2, vec2};

use super::read::{face, row};
use super::{Art, Boxed, Curved, Fill, Look, Ramp, Ring};
use crate::tokens::{Layer, Rgba};
use crate::vector::{self, Icon, Line};

/// One tag: its name, its attributes, whether it opens and closes, and
/// the text after it.
#[derive(Clone, Copy, Debug)]
struct Tag<'a> {
    name: &'a str,
    attrs: &'a str,
    open: bool,
    close: bool,
    text: &'a str,
}

fn tags(svg: &str) -> Vec<Tag<'_>> {
    let mut out = Vec::new();
    let mut rest = svg;
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>') else {
            break;
        };
        let inner = &rest[start + 1..start + end];
        rest = &rest[start + end + 1..];
        let text = &rest[..rest.find('<').unwrap_or(rest.len())];
        if let Some(name) = inner.strip_prefix('/') {
            out.push(Tag {
                name: name.trim(),
                attrs: "",
                open: false,
                close: true,
                text,
            });
            continue;
        }
        let selfclosing = inner.ends_with('/');
        let inner = inner.trim_end_matches('/');
        let (name, attrs) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
        out.push(Tag {
            name,
            attrs,
            open: true,
            close: selfclosing,
            text,
        });
    }
    out
}

/// The value of `name="…"` among `attrs`.
fn get<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(at) = attrs[from..].find(name) {
        let start = from + at;
        let before = attrs[..start].chars().next_back();
        let tail = &attrs[start + name.len()..];
        if before.is_none_or(char::is_whitespace) && tail.starts_with("=\"") {
            let tail = &tail[2..];
            return Some(&tail[..tail.find('"')?]);
        }
        from = start + name.len();
    }
    None
}

fn num(attrs: &str, name: &str, default: f32) -> f32 {
    get(attrs, name)
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

/// A gradient in a box's own units.
#[derive(Clone, Debug)]
enum Gradient {
    Radial { at: Vec2, r: f32, ramp: Ramp },
    Linear { from: Vec2, to: Vec2, ramp: Ramp },
}

impl Gradient {
    fn ramp(&self) -> &Ramp {
        match self {
            Self::Radial { ramp, .. } | Self::Linear { ramp, .. } => ramp,
        }
    }
}

/// What a group passes down to what it holds.
#[derive(Clone, Copy, Debug, Default)]
struct Inherit<'a> {
    fill: Option<&'a str>,
    stroke: Option<&'a str>,
    width: Option<f32>,
    round: Option<bool>,
    /// A clip to a circle of this radius about the origin.
    clip: Option<f32>,
    /// How far a `use` turned it about its origin, in radians.
    turn: f32,
}

impl<'a> Inherit<'a> {
    fn with(self, attrs: &'a str, defs: &Defs) -> Self {
        Self {
            fill: get(attrs, "fill").or(self.fill),
            stroke: get(attrs, "stroke").or(self.stroke),
            width: get(attrs, "stroke-width")
                .and_then(|w| w.parse().ok())
                .or(self.width),
            round: get(attrs, "stroke-linecap")
                .map(|c| c == "round")
                .or(self.round),
            clip: url(get(attrs, "clip-path"))
                .and_then(|id| defs.clips.get(id).copied())
                .or(self.clip),
            turn: self.turn,
        }
    }
}

#[derive(Default)]
struct Defs<'a> {
    gradients: std::collections::HashMap<&'a str, Gradient>,
    shadows: std::collections::HashMap<&'a str, Layer>,
    clips: std::collections::HashMap<&'a str, f32>,
    paths: std::collections::HashMap<&'a str, &'a str>,
    /// A group's tags, by its id: from its open tag to its close.
    groups: std::collections::HashMap<&'a str, (usize, usize)>,
}

/// `url(#id)`'s id.
fn url(v: Option<&str>) -> Option<&str> {
    v?.strip_prefix("url(#")?.strip_suffix(')')
}

fn defs<'a>(tags: &[Tag<'a>]) -> Defs<'a> {
    let mut d = Defs::default();
    let mut i = 0;
    while i < tags.len() {
        let t = tags[i];
        let id = get(t.attrs, "id");
        match (t.name, id, t.open) {
            ("radialGradient" | "linearGradient", Some(id), true) => {
                let mut stops = Vec::new();
                while i + 1 < tags.len() && (tags[i + 1].name != t.name || tags[i + 1].open) {
                    i += 1;
                    let s = tags[i];
                    if s.name == "stop" && s.open {
                        stops.push(stop(s.attrs));
                    }
                }
                let ramp = Ramp {
                    stops: stops.into_iter().flatten().collect(),
                    period: None,
                };
                let g = if t.name == "radialGradient" {
                    let at = vec2(num(t.attrs, "cx", 0.5), num(t.attrs, "cy", 0.5));
                    Gradient::Radial {
                        at,
                        r: num(t.attrs, "r", 0.5),
                        ramp,
                    }
                } else {
                    let from = vec2(num(t.attrs, "x1", 0.0), num(t.attrs, "y1", 0.0));
                    let to = vec2(num(t.attrs, "x2", 1.0), num(t.attrs, "y2", 0.0));
                    Gradient::Linear { from, to, ramp }
                };
                d.gradients.insert(id, g);
            }
            ("filter", Some(id), true) => {
                if let Some(s) = tags[i + 1..]
                    .iter()
                    .take_while(|s| s.name != "filter")
                    .find(|s| s.name == "feDropShadow")
                {
                    let ink = colour(
                        get(s.attrs, "flood-color").unwrap_or("#000"),
                        num(s.attrs, "flood-opacity", 1.0),
                    );
                    let layer = Layer {
                        inset: false,
                        offset: [num(s.attrs, "dx", 2.0), num(s.attrs, "dy", 2.0)],
                        blur: num(s.attrs, "stdDeviation", 2.0) * 2.0,
                        spread: 0.0,
                        colour: ink.unwrap_or(Rgba::hex(0)),
                    };
                    d.shadows.insert(id, layer);
                }
            }
            ("clipPath", Some(id), true) => {
                let path = tags[i + 1..]
                    .iter()
                    .take_while(|s| s.name != "clipPath")
                    .find(|s| s.name == "path");
                let points = path.and_then(|p| vector::subpaths(get(p.attrs, "d")?, 0.5).ok());
                if let Some((ring, _)) = points.as_ref().and_then(|p| p.first()) {
                    let mean = ring.iter().map(|p| p.to_vec2().length()).sum::<f32>()
                        / ring.len().max(1) as f32;
                    d.clips.insert(id, mean);
                }
            }
            ("path", Some(id), true) => {
                if let Some(path) = get(t.attrs, "d") {
                    d.paths.insert(id, path);
                }
            }
            ("g", Some(id), true) => {
                let mut depth = 0;
                let end = (i..tags.len()).find(|&j| {
                    let s = tags[j];
                    if s.name == "g" {
                        depth += i32::from(s.open) - i32::from(s.close);
                    }
                    depth == 0
                });
                d.groups.insert(id, (i, end.unwrap_or(tags.len() - 1)));
            }
            _ => {}
        }
        i += 1;
    }
    d
}

fn stop(attrs: &str) -> Option<(f32, Rgba)> {
    let offset = get(attrs, "offset")?;
    let t = match offset.strip_suffix('%') {
        Some(p) => p.parse::<f32>().ok()? / 100.0,
        None => offset.parse().ok()?,
    };
    Some((
        t,
        colour(get(attrs, "stop-color")?, num(attrs, "stop-opacity", 1.0))?,
    ))
}

/// A colour with an opacity applied.
fn colour(text: &str, opacity: f32) -> Option<Rgba> {
    let c = Rgba::css(text)?;
    Some(Rgba {
        a: (f32::from(c.a) * opacity.clamp(0.0, 1.0)).round() as u8,
        ..c
    })
}

/// A ramp's colours, each counted once.
fn average(ramp: &Ramp) -> Rgba {
    let n = ramp.stops.len().max(1) as f32;
    let sum = |f: fn(&Rgba) -> u8| {
        (ramp.stops.iter().map(|s| f32::from(f(&s.1))).sum::<f32>() / n).round() as u8
    };
    Rgba {
        r: sum(|c| c.r),
        g: sum(|c| c.g),
        b: sum(|c| c.b),
        a: sum(|c| c.a),
    }
}

/// `drop-shadow(x y blur colour)` filters in a style or filter attribute.
fn drops(style: &str) -> Vec<Layer> {
    style
        .split("drop-shadow(")
        .skip(1)
        .filter_map(|d| {
            let body = d.split(')').next()?;
            let mut parts = body.split_whitespace();
            let mut n = || parts.next()?.trim_end_matches("px").parse::<f32>().ok();
            let (x, y, blur) = (n()?, n()?, n()?);
            let ink = Rgba::css(body.split_whitespace().last()?)?;
            Some(Layer {
                inset: false,
                offset: [x, y],
                blur,
                spread: 0.0,
                colour: ink,
            })
        })
        .collect()
}

/// From the SVG's own units to device points.
#[derive(Clone, Copy, Debug)]
struct Map {
    origin: Pos2,
    scale: f32,
    shift: Vec2,
}

impl Map {
    fn at(self, p: Pos2) -> Pos2 {
        self.origin + (p.to_vec2() + self.shift) * self.scale
    }

    fn moved(self, by: Vec2) -> Self {
        Self {
            shift: self.shift + by,
            ..self
        }
    }
}

fn translate(attrs: &str) -> Vec2 {
    let Some(t) = get(attrs, "transform").and_then(|t| t.strip_prefix("translate(")) else {
        return Vec2::ZERO;
    };
    let mut n = t
        .trim_end_matches(')')
        .split([' ', ','])
        .filter_map(|v| v.parse::<f32>().ok());
    vec2(n.next().unwrap_or(0.0), n.next().unwrap_or(0.0))
}

fn rotation(attrs: &str) -> f32 {
    get(attrs, "transform")
        .and_then(|t| t.strip_prefix("rotate("))
        .and_then(|t| t.split([' ', ')']).next()?.parse::<f32>().ok())
        .map_or(0.0, f32::to_radians)
}

/// Reads the SVG of an item whose box is `bounds`.
pub(super) fn read(svg: &str, bounds: Rect, ramps: &mut Vec<Ramp>) -> Option<Vec<Look>> {
    let tags = tags(svg);
    let root = tags.first().filter(|t| t.name == "svg")?;
    let defs = defs(&tags);
    let glow = drops(get(root.attrs, "style").unwrap_or(""));
    let map = match get(root.attrs, "viewBox") {
        Some(vb) => {
            let v: Vec<f32> = vb
                .split_whitespace()
                .filter_map(|n| n.parse().ok())
                .collect();
            let [x, y, w, _] = v[..] else { return None };
            let scale = bounds.width() / w;
            Map {
                origin: bounds.min,
                scale,
                shift: vec2(-x, -y),
            }
        }
        // No view: the art is in device points, moved so its ink, pens
        // included, fills the item's box.
        None => {
            let mut ink = Rect::NOTHING;
            for t in tags.iter().filter(|t| t.name == "line") {
                let half = num(t.attrs, "stroke-width", 1.0) / 2.0;
                let a = pos2(num(t.attrs, "x1", 0.0), num(t.attrs, "y1", 0.0));
                let b = pos2(num(t.attrs, "x2", 0.0), num(t.attrs, "y2", 0.0));
                ink = ink.union(Rect::from_two_pos(a, b).expand(half));
            }
            if !ink.is_positive() {
                return None;
            }
            Map {
                origin: bounds.min,
                scale: 1.0,
                shift: -ink.min.to_vec2(),
            }
        }
    };
    let mut out = Draw {
        looks: Vec::new(),
        ramps,
        defs: &defs,
        glow,
        tags: &tags,
    };
    out.run(1, tags.len(), map, Inherit::default());
    Some(out.looks)
}

struct Draw<'a, 'b> {
    looks: Vec<Look>,
    ramps: &'b mut Vec<Ramp>,
    defs: &'b Defs<'a>,
    glow: Vec<Layer>,
    tags: &'b [Tag<'a>],
}

impl<'a> Draw<'a, '_> {
    /// Draws tags `from..to`, skipping definitions.
    fn run(&mut self, from: usize, to: usize, map: Map, inherit: Inherit<'a>) {
        let mut stack = vec![inherit];
        let mut skip = 0;
        let mut i = from;
        while i < to {
            let t = self.tags[i];
            i += 1;
            if matches!(
                t.name,
                "defs" | "clipPath" | "filter" | "radialGradient" | "linearGradient"
            ) {
                if t.open && !t.close {
                    skip += 1;
                } else if !t.open {
                    skip -= 1;
                }
                continue;
            }
            if skip > 0 {
                continue;
            }
            let here = *stack.last().unwrap_or(&inherit);
            match t.name {
                "g" if t.open && !t.close => stack.push(here.with(t.attrs, self.defs)),
                "g" if !t.open => {
                    stack.pop();
                }
                "use" if t.open => {
                    let id = get(t.attrs, "href").and_then(|h| h.strip_prefix('#'));
                    if let Some(&(a, b)) = id.and_then(|id| self.defs.groups.get(id)) {
                        let by = vec2(num(t.attrs, "x", 0.0), num(t.attrs, "y", 0.0));
                        let group = Inherit {
                            turn: here.turn + rotation(t.attrs),
                            ..here.with(self.tags[a].attrs, self.defs)
                        };
                        self.run(a + 1, b, map.moved(by), group);
                    }
                }
                "circle" if t.open => self.circle(t.attrs, map, here),
                "rect" if t.open => self.rect(t.attrs, map, here),
                "line" if t.open => self.line(t.attrs, map, here),
                "path" if t.open && get(t.attrs, "id").is_none() => self.path(t.attrs, map, here),
                "textPath" if t.open => self.text(i - 2, t, map),
                _ => {}
            }
        }
    }

    fn paint(&mut self, attrs: &str, inherit: Inherit<'a>, which: &str) -> Option<Paint> {
        let (value, default) = if which == "fill" {
            (get(attrs, "fill").or(inherit.fill), Some("#000"))
        } else {
            (get(attrs, "stroke").or(inherit.stroke), None)
        };
        let value = value.or(default)?;
        if value == "none" {
            return None;
        }
        let opacity = num(attrs, &format!("{which}-opacity"), 1.0) * num(attrs, "opacity", 1.0);
        match url(Some(value)) {
            Some(id) => self
                .defs
                .gradients
                .get(id)
                .cloned()
                .map(|g| Paint::Gradient(g, opacity)),
            None => colour(value, opacity).map(Paint::Flat),
        }
    }

    fn circle(&mut self, attrs: &str, map: Map, inherit: Inherit<'a>) {
        let centre = map.at(pos2(num(attrs, "cx", 0.0), num(attrs, "cy", 0.0)));
        let mut r = num(attrs, "r", 0.0);
        if let Some(clip) = inherit.clip {
            r = r.min(clip);
        }
        let radius = r * map.scale;
        let side = 2.0 * radius;
        if let Some(paint) = self.paint(attrs, inherit, "fill") {
            let fill = self.fill(paint, side, 0.0);
            let filter = url(get(attrs, "filter")).and_then(|id| self.defs.shadows.get(id));
            let shadows = filter.map(|l| Layer {
                offset: l.offset.map(|o| o * map.scale),
                blur: l.blur * map.scale,
                ..*l
            });
            self.looks.push(Look::Box(Boxed {
                rect: Rect::from_center_size(centre, Vec2::splat(side)),
                turn: 0.0,
                radii: [radius; 4],
                fills: vec![fill],
                shadows: shadows.into_iter().collect(),
                opacity: 1.0,
                blur: 0.0,
            }));
        }
        if let Some(paint) = self.paint(attrs, inherit, "stroke") {
            let width = get(attrs, "stroke-width")
                .and_then(|w| w.parse().ok())
                .or(inherit.width)
                .unwrap_or(1.0);
            let arc = get(attrs, "stroke-dasharray")
                .and_then(|d| d.split_whitespace().next()?.parse::<f32>().ok());
            let mut glow = drops(get(attrs, "style").unwrap_or(""));
            glow.iter_mut().for_each(|l| l.blur *= map.scale);
            self.looks.push(Look::Ring(Ring {
                centre,
                radius,
                width: width * map.scale,
                ink: paint.flat(),
                arc: arc.map(|dash| (rotation(attrs), dash / r.max(1e-3))),
                glow,
            }));
        }
    }

    /// A paint as the fill of a square `side` wide that turns by `turn`,
    /// its light staying where it is.
    fn fill(&mut self, paint: Paint, side: f32, turn: f32) -> Fill {
        let back = Rot2::from_angle(-turn);
        let middle = Vec2::splat(0.5);
        let still = |v: Vec2| middle + back * (v - middle);
        match paint {
            Paint::Flat(c) => Fill::Solid(c),
            Paint::Gradient(Gradient::Radial { at, r, ramp }, a) => Fill::Radial {
                at: still(at) * side,
                radii: Vec2::splat(r * side),
                ramp: row(self.ramps, faded(ramp, a)),
            },
            Paint::Gradient(Gradient::Linear { from, to, ramp }, a) => {
                let v = back * (to - from) * side;
                Fill::Linear {
                    from: still(from) * side,
                    along: v / v.length_sq().max(1e-6),
                    ramp: row(self.ramps, faded(ramp, a)),
                }
            }
        }
    }

    /// A square `width` wide about its group's origin, turned with it.
    fn rect(&mut self, attrs: &str, map: Map, inherit: Inherit<'a>) {
        let side = num(attrs, "width", 0.0) * map.scale;
        let Some(paint) = self.paint(attrs, inherit, "fill") else {
            return;
        };
        let mut radii = [0.0; 4];
        let each = get(attrs, "data-radii").unwrap_or("").split(' ');
        for (to, r) in radii.iter_mut().zip(each) {
            *to = r.parse().unwrap_or(0.0) * map.scale;
        }
        let fills = vec![self.fill(paint, side, inherit.turn)];
        self.looks.push(Look::Box(Boxed {
            rect: Rect::from_center_size(map.at(Pos2::ZERO), Vec2::splat(side)),
            turn: inherit.turn,
            radii,
            fills,
            shadows: Vec::new(),
            opacity: 1.0,
            blur: 0.0,
        }));
    }

    fn line(&mut self, attrs: &str, map: Map, inherit: Inherit<'a>) {
        let a = map.at(pos2(num(attrs, "x1", 0.0), num(attrs, "y1", 0.0)));
        let b = map.at(pos2(num(attrs, "x2", 0.0), num(attrs, "y2", 0.0)));
        let Some(ink) = self.paint(attrs, inherit, "stroke") else {
            return;
        };
        let width = get(attrs, "stroke-width")
            .and_then(|w| w.parse().ok())
            .or(inherit.width)
            .unwrap_or(1.0);
        let round = get(attrs, "stroke-linecap")
            .map(|c| c == "round")
            .or(inherit.round)
            .unwrap_or(false);
        let line = vector::line(vec![a, b], false, width * map.scale, 0.0);
        self.art(Vec::new(), line.into_iter().collect(), ink.flat());
        if round {
            self.caps(&[a, b], width * map.scale, ink.flat());
        }
    }

    fn path(&mut self, attrs: &str, map: Map, inherit: Inherit<'a>) {
        let Some(d) = get(attrs, "d") else { return };
        let Ok(parts) = vector::subpaths(d, 0.25 / map.scale) else {
            return;
        };
        let map = map.moved(translate(attrs));
        let parts: Vec<(Vec<Pos2>, bool)> = parts
            .into_iter()
            .map(|(p, closed)| (p.into_iter().map(|p| map.at(p)).collect(), closed))
            .collect();
        if let Some(ink) = self.paint(attrs, inherit, "fill") {
            let outlines = parts.iter().filter_map(|(p, _)| vector::ring(p)).collect();
            self.art(outlines, Vec::new(), ink.flat());
        }
        if let Some(ink) = self.paint(attrs, inherit, "stroke") {
            let width = get(attrs, "stroke-width")
                .and_then(|w| w.parse().ok())
                .or(inherit.width)
                .unwrap_or(1.0);
            let width = width * map.scale;
            let lines: Vec<Line> = parts
                .iter()
                .filter_map(|(p, closed)| vector::line(p.clone(), *closed, width, 0.0))
                .collect();
            if inherit.round.unwrap_or(false) || get(attrs, "stroke-linecap") == Some("round") {
                let ends: Vec<Pos2> = lines
                    .iter()
                    .filter(|l| !l.closed)
                    .flat_map(|l| [l.points[0], l.points[l.points.len() - 1]])
                    .collect();
                self.art(Vec::new(), lines, ink.flat());
                self.caps(&ends, width, ink.flat());
            } else {
                self.art(Vec::new(), lines, ink.flat());
            }
        }
    }

    fn art(&mut self, outlines: Vec<Vec<Pos2>>, lines: Vec<Line>, ink: Rgba) {
        if outlines.is_empty() && lines.is_empty() {
            return;
        }
        let mut icon = Icon {
            view: Rect::NOTHING,
            outlines,
            lines,
        };
        icon.view = icon.inked().expand(1.0);
        self.looks.push(Look::Art(Art {
            icon,
            ink,
            glow: self.glow.clone(),
        }));
    }

    /// Round ends for a pen: a disc at each.
    fn caps(&mut self, ends: &[Pos2], width: f32, ink: Rgba) {
        for &c in ends {
            self.looks.push(Look::Box(Boxed {
                rect: Rect::from_center_size(c, Vec2::splat(width)),
                turn: 0.0,
                radii: [width / 2.0; 4],
                fills: vec![Fill::Solid(ink)],
                shadows: Vec::new(),
                opacity: 1.0,
                blur: 0.0,
            }));
        }
    }

    /// A `textPath` at `at`, its `text` the tag before.
    fn text(&mut self, before: usize, t: Tag<'_>, map: Map) {
        let style = self.tags[before].attrs;
        let id = get(t.attrs, "href").and_then(|h| h.strip_prefix('#'));
        let Some(d) = id.and_then(|id| self.defs.paths.get(id)) else {
            return;
        };
        let Some((centre, radius, mid)) = arc(d) else {
            return;
        };
        let Some(face) = get(style, "font-family").and_then(face) else {
            return;
        };
        let ink = colour(
            get(style, "fill").unwrap_or("#000"),
            num(style, "fill-opacity", 1.0),
        );
        self.looks.push(Look::Curved(Curved {
            centre: map.at(centre),
            radius: radius * map.scale,
            at: mid,
            text: t.text.trim().to_owned(),
            face,
            size: num(style, "font-size", 10.0) * map.scale,
            spacing: num(style, "letter-spacing", 0.0) * map.scale,
            ink: ink.unwrap_or(Rgba::hex(0xff)),
        }));
    }
}

/// A gradient's colours with an opacity applied.
fn faded(mut ramp: Ramp, opacity: f32) -> Ramp {
    for s in &mut ramp.stops {
        s.1.a = (f32::from(s.1.a) * opacity).round() as u8;
    }
    ramp
}

enum Paint {
    Flat(Rgba),
    Gradient(Gradient, f32),
}

impl Paint {
    /// One colour for a pen: a gradient's on average.
    fn flat(&self) -> Rgba {
        match self {
            Self::Flat(c) => *c,
            Self::Gradient(g, a) => {
                let c = average(g.ramp());
                Rgba {
                    a: (f32::from(c.a) * a).round() as u8,
                    ..c
                }
            }
        }
    }
}

/// `M x y A r r 0 large sweep x y`: its centre, radius and the angle of
/// its middle, clockwise from the right.
fn arc(d: &str) -> Option<(Pos2, f32, f32)> {
    let n: Vec<f32> = d
        .replace(['M', 'A', ','], " ")
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    let [x0, y0, r, _, _, large, sweep, x1, y1] = n[..] else {
        return None;
    };
    let (p0, p1) = (pos2(x0, y0), pos2(x1, y1));
    let half = (p0 - p1) / 2.0;
    let reach = (r * r - half.length_sq()).max(0.0).sqrt();
    let sign = if (large != 0.0) == (sweep != 0.0) {
        -1.0
    } else {
        1.0
    };
    let centre = p0.lerp(p1, 0.5) + sign * reach * vec2(half.y, -half.x) / half.length().max(1e-6);
    let a0 = (p0 - centre).angle();
    let a1 = (p1 - centre).angle();
    let span = if sweep != 0.0 {
        (a1 - a0).rem_euclid(std::f32::consts::TAU)
    } else {
        -(a0 - a1).rem_euclid(std::f32::consts::TAU)
    };
    Some((centre, r, a0 + span / 2.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arc_over_the_top_has_its_middle_at_the_top() {
        let (c, r, mid) = arc("M 14.5 79 A 64.5 64.5 0 0 1 143.5 79").unwrap();
        assert!((c - pos2(79.0, 79.0)).length() < 1e-3 && r == 64.5);
        assert!((mid.sin() + 1.0).abs() < 1e-3, "{mid}");
    }

    #[test]
    fn a_box_turns_with_its_use_and_its_light_does_not() {
        let svg = r##"<svg width="80" height="40" viewBox="0 0 80 40"><defs><radialGradient id="l" cx="0.5" cy="0.25" r="0.75"><stop offset="0" stop-color="#ffffff"></stop><stop offset="1" stop-color="#000000"></stop></radialGradient><g id="h"><rect width="24" data-radii="4 4 10 4" fill="url(#l)"></rect></g></defs><use href="#h" x="20" y="20"></use><use href="#h" x="60" y="20" transform="rotate(90)"></use></svg>"##;
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(80.0, 40.0));
        let looks = read(svg, bounds, &mut Vec::new()).unwrap();
        let light = |look: &Look| {
            let Look::Box(b) = look else { unreachable!() };
            let Fill::Radial { at, .. } = b.fills[0] else {
                unreachable!()
            };
            assert_eq!(b.radii, [4.0, 4.0, 10.0, 4.0]);
            let off = Rot2::from_angle(b.turn) * (at - b.rect.size() / 2.0);
            (b.rect.center(), b.turn, off)
        };
        let ((a, still, from), (b, turned, to)) = (light(&looks[0]), light(&looks[1]));
        assert_eq!((a, b), (pos2(20.0, 20.0), pos2(60.0, 20.0)));
        assert_eq!((still, turned), (0.0, std::f32::consts::FRAC_PI_2));
        assert!((from - to).length() < 1e-3 && from.y < -5.0, "{from} {to}");
    }

    #[test]
    fn a_knob_reads_as_its_shadow_body_cap_and_pointer() {
        let svg = r##"<svg width="90" height="90" viewBox="-45 -45 90 90"><defs><radialGradient id="c" cx=".42" cy=".3" r=".8"><stop offset="0" stop-color="#b4b1ad"></stop><stop offset="1" stop-color="#55524f"></stop></radialGradient><filter id="f"><feDropShadow dx="0" dy="3" stdDeviation="2.5" flood-color="#000" flood-opacity=".4"></feDropShadow></filter></defs><circle r="33" cy="2.5" fill="#000" filter="url(#f)"></circle><circle r="33" fill="url(#c)"></circle><circle r="30.8" fill="none" stroke="#fcfbf9" stroke-width="2.2"></circle><line x1="0" y1="-3" x2="0" y2="-29" stroke="#fcfbf9" stroke-width="4.6" stroke-linecap="round"></line></svg>"##;
        let mut ramps = Vec::new();
        let bounds = Rect::from_min_size(pos2(100.0, 200.0), vec2(90.0, 90.0));
        let looks = read(svg, bounds, &mut ramps).unwrap();
        let kinds: Vec<&str> = looks
            .iter()
            .map(|l| match l {
                Look::Box(_) => "box",
                Look::Ring(_) => "ring",
                Look::Art(_) => "art",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, ["box", "box", "ring", "art", "box", "box"]);
        let Look::Box(shadow) = &looks[0] else {
            unreachable!()
        };
        assert_eq!(shadow.rect.center(), pos2(145.0, 247.5));
        assert_eq!(shadow.shadows[0].blur, 5.0);
        assert_eq!(ramps.len(), 1);
    }
}
