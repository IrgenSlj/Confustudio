//! Vector art from the sheets' SVG icons, drawn as meshes.
//!
//! An icon is the `<path>`s in a `viewBox`. Each path's commands are read
//! in full (moves, lines, cubic and quadratic curves and their smooth
//! forms, arcs, closes, absolute and relative); curves are flattened to
//! within a thousandth of the icon's height, a quarter pixel when it
//! stands 250 pixels tall. A path is filled unless its `fill` is `none`,
//! and drawn with a pen when it has a `stroke`.
//!
//! Each closed outline is filled on its own: outlines that overlap add, so
//! holes are not cut (no icon has one). A fill is ear-clipped, then
//! feathered over one pixel as egui feathers its own shapes, so edges stay
//! smooth at every zoom. A pen's line is egui's own stroke.

use egui::epaint::{Color32, Mesh, Shape, Stroke};
use egui::{Painter, Pos2, Rect, Vec2, pos2, vec2};

/// An icon's outlines and lines in its own units, and the box they are
/// drawn in.
#[derive(Clone, Debug, PartialEq)]
pub struct Icon {
    /// The `viewBox`.
    pub view: Rect,
    /// Closed outlines, each counter-clockwise on screen.
    pub outlines: Vec<Vec<Pos2>>,
    /// Lines drawn with a pen.
    pub lines: Vec<Line>,
}

/// A line an icon draws with a pen, in the icon's units.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Its points in order. An open line's round or square caps are in
    /// them: its ends reach half the pen past where the path ends.
    pub points: Vec<Pos2>,
    /// It closes on its first point.
    pub closed: bool,
    /// The pen's width.
    pub width: f32,
}

/// What is wrong with an icon's source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// No `viewBox`, or not four numbers.
    View,
    /// No path with a `d` attribute, or a pen width that is not a number.
    Path,
    /// A command letter or number that does not parse, at this byte.
    Syntax(usize),
}

impl Icon {
    /// Reads the paths of an SVG icon.
    pub fn parse(svg: &str) -> Result<Self, Error> {
        let view = attribute(svg, "viewBox").ok_or(Error::View)?;
        let n: Vec<f32> = view
            .split([' ', ','])
            .filter(|s| !s.is_empty())
            .map(str::parse)
            .collect::<Result<_, _>>()
            .map_err(|_| Error::View)?;
        let [x, y, w, h] = n[..] else {
            return Err(Error::View);
        };
        let mut icon = Self {
            view: Rect::from_min_size(pos2(x, y), vec2(w, h)),
            outlines: Vec::new(),
            lines: Vec::new(),
        };
        let mut read = false;
        for tag in svg.split("<path").skip(1) {
            let tag = &tag[..tag.find('>').unwrap_or(tag.len())];
            let Some(d) = attribute(tag, " d") else {
                continue;
            };
            read = true;
            let paths = subpaths(d, h / 1000.0)?;
            if attribute(tag, " fill") != Some("none") {
                icon.outlines
                    .extend(paths.iter().filter_map(|(points, _)| ring(points)));
            }
            if attribute(tag, " stroke").is_some_and(|s| s != "none") {
                let width = attribute(tag, " stroke-width")
                    .map_or(Ok(1.0), str::parse)
                    .map_err(|_| Error::Path)?;
                let capped = matches!(attribute(tag, " stroke-linecap"), Some("round" | "square"));
                let cap = if capped { width / 2.0 } else { 0.0 };
                icon.lines.extend(
                    (paths.into_iter())
                        .filter_map(|(points, closed)| line(points, closed, width, cap)),
                );
            }
        }
        if read { Ok(icon) } else { Err(Error::Path) }
    }

    /// The box its outlines cover, in its view's units: the view less any
    /// margin the art leaves.
    pub fn inked(&self) -> Rect {
        let points = (self.outlines.iter()).chain(self.lines.iter().map(|l| &l.points));
        points
            .flatten()
            .fold(Rect::NOTHING, |r, &p| r.union(Rect::from_min_max(p, p)))
    }

    /// Draws the icon filling `rect`, keeping its proportions, centred.
    pub fn paint(&self, painter: &Painter, rect: Rect, colour: Color32) {
        let feather = 1.0 / painter.pixels_per_point();
        painter.extend(self.shapes(rect, colour, feather));
    }

    /// Draws the filled outlines' edges with `pen`, where `paint` sets
    /// them in `rect`.
    pub fn outline(&self, painter: &Painter, rect: Rect, pen: Stroke) {
        let place = self.placed(rect).1;
        painter.extend(self.outlines.iter().map(|outline| {
            let points = outline.iter().map(|&p| place(p)).collect();
            Shape::closed_line(points, pen)
        }));
    }

    /// How much larger the icon is in `rect`, and where a point of it goes.
    fn placed(&self, rect: Rect) -> (f32, impl Fn(Pos2) -> Pos2) {
        let scale = (rect.width() / self.view.width()).min(rect.height() / self.view.height());
        let at = rect.center() - self.view.size() * scale / 2.0;
        let from = self.view.min;
        (scale, move |p: Pos2| at + (p - from) * scale)
    }

    /// The shapes that draw the icon filling `rect`, keeping its
    /// proportions, centred, its fills' edges feathered over `feather`.
    pub fn shapes(&self, rect: Rect, colour: Color32, feather: f32) -> Vec<Shape> {
        let (scale, place) = self.placed(rect);
        let mut mesh = Mesh::default();
        for outline in &self.outlines {
            let points: Vec<Pos2> = outline.iter().map(|&p| place(p)).collect();
            fill(&mut mesh, &points, feather, colour);
        }
        let mut shapes = vec![Shape::mesh(mesh)];
        for line in &self.lines {
            let points = line.points.iter().map(|&p| place(p)).collect();
            let pen = Stroke::new(line.width * scale, colour);
            shapes.push(if line.closed {
                Shape::closed_line(points, pen)
            } else {
                Shape::line(points, pen)
            });
        }
        shapes
    }
}

/// The value of `name="…"` in the first tag that has it.
pub(crate) fn attribute<'a>(svg: &'a str, name: &str) -> Option<&'a str> {
    let start = svg.find(&format!("{name}=\""))? + name.len() + 2;
    let end = svg[start..].find('"')?;
    Some(&svg[start..start + end])
}

/// A subpath as a fill closes it: a ring of three points or more turning
/// counter-clockwise on screen, or nothing.
pub(crate) fn ring(points: &[Pos2]) -> Option<Vec<Pos2>> {
    let mut ring = points.to_vec();
    ring.dedup_by(|a, b| a.distance(*b) < 1e-4);
    if ring.len() > 1 && ring[0].distance(ring[ring.len() - 1]) < 1e-4 {
        ring.pop();
    }
    if ring.len() < 3 {
        return None;
    }
    if area(&ring) < 0.0 {
        ring.reverse();
    }
    Some(ring)
}

/// A subpath as a pen `width` wide draws it, an open one's ends reaching
/// `cap` further: a round cap drawn square, which at an icon's sizes
/// strays from round by under half a pixel, and leaves one shape to draw.
pub(crate) fn line(points: Vec<Pos2>, closed: bool, width: f32, cap: f32) -> Option<Line> {
    let mut points = points;
    points.dedup_by(|a, b| a.distance(*b) < 1e-4);
    if closed && points.len() > 2 && points[0].distance(points[points.len() - 1]) < 1e-4 {
        points.pop();
    }
    let n = points.len();
    if n < 2 {
        return None;
    }
    if !closed {
        let reach = |end: Pos2, from: Pos2| end + (end - from).normalized() * cap;
        points[0] = reach(points[0], points[1]);
        points[n - 1] = reach(points[n - 1], points[n - 2]);
    }
    Some(Line {
        points,
        closed,
        width,
    })
}

/// Reads path data into subpaths, each with whether it closes, curves
/// flattened to `tolerance`.
pub(crate) fn subpaths(d: &str, tolerance: f32) -> Result<Vec<(Vec<Pos2>, bool)>, Error> {
    let mut out = Vec::new();
    let mut lex = Lexer {
        s: d.as_bytes(),
        at: 0,
    };
    let mut current: Vec<Pos2> = Vec::new();
    let (mut pen, mut start) = (Pos2::ZERO, Pos2::ZERO);
    let mut command = 0u8;
    // The last curve's kind and the control point a smooth curve after it
    // mirrors.
    let mut control: Option<(u8, Pos2)> = None;
    let end = |current: &mut Vec<Pos2>, out: &mut Vec<(Vec<Pos2>, bool)>, closed: bool| {
        let points = std::mem::take(current);
        if points.len() > 1 {
            out.push((points, closed));
        }
    };
    while let Some(c) = lex.command()? {
        // A number where a command letter belongs repeats the last one; a
        // move repeated is a line.
        let c = match c {
            Some(c) => c,
            None if command == b'M' => b'L',
            None if command == b'm' => b'l',
            None if command != 0 && !command.eq_ignore_ascii_case(&b'z') => command,
            None => return Err(Error::Syntax(lex.at)),
        };
        command = c;
        let rel = c.is_ascii_lowercase();
        // Where relative coordinates count from.
        let base = if rel { pen } else { Pos2::ZERO };
        // A smooth curve's first control: the last one mirrored through
        // the pen after a curve of its kind, else the pen.
        let mirrored = |kind: u8| match control {
            Some((k, p)) if k == kind => pen + (pen - p),
            _ => pen,
        };
        let mut next = None;
        match c.to_ascii_uppercase() {
            b'M' => {
                end(&mut current, &mut out, false);
                pen = base + lex.point()?;
                start = pen;
                current.push(pen);
            }
            b'L' => {
                pen = base + lex.point()?;
                current.push(pen);
            }
            b'H' => {
                pen.x = lex.number()? + base.x;
                current.push(pen);
            }
            b'V' => {
                pen.y = lex.number()? + base.y;
                current.push(pen);
            }
            upper @ (b'C' | b'S') => {
                let a = if upper == b'C' {
                    base + lex.point()?
                } else {
                    mirrored(b'C')
                };
                let (b, e) = (base + lex.point()?, base + lex.point()?);
                cubic(&mut current, [pen, a, b, e], tolerance);
                pen = e;
                next = Some((b'C', b));
            }
            upper @ (b'Q' | b'T') => {
                let a = if upper == b'Q' {
                    base + lex.point()?
                } else {
                    mirrored(b'Q')
                };
                let e = base + lex.point()?;
                let (b1, b2) = (pen + (a - pen) * (2.0 / 3.0), e + (a - e) * (2.0 / 3.0));
                cubic(&mut current, [pen, b1, b2, e], tolerance);
                pen = e;
                next = Some((b'Q', a));
            }
            b'A' => {
                let (rx, ry, turn) = (lex.number()?, lex.number()?, lex.number()?);
                let (large, sweep) = (lex.flag()?, lex.flag()?);
                let e = base + lex.point()?;
                arc(
                    &mut current,
                    pen,
                    e,
                    vec2(rx, ry),
                    turn,
                    large,
                    sweep,
                    tolerance,
                );
                pen = e;
            }
            b'Z' => {
                current.push(start);
                end(&mut current, &mut out, true);
                pen = start;
                current.push(pen);
            }
            _ => return Err(Error::Syntax(lex.at - 1)),
        }
        control = next;
    }
    end(&mut current, &mut out, false);
    Ok(out)
}

/// Twice the signed area: positive counter-clockwise on screen (y down).
fn area(ring: &[Pos2]) -> f32 {
    let mut sum = 0.0;
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        sum += a.x * b.y - b.x * a.y;
    }
    -sum
}

/// Path data, read a token at a time.
struct Lexer<'a> {
    s: &'a [u8],
    at: usize,
}

impl Lexer<'_> {
    fn skip(&mut self) {
        while self.at < self.s.len()
            && matches!(self.s[self.at], b' ' | b',' | b'\n' | b'\r' | b'\t')
        {
            self.at += 1;
        }
    }

    /// The next command letter, `Some(None)` if a number comes first, or
    /// `None` at the end.
    fn command(&mut self) -> Result<Option<Option<u8>>, Error> {
        self.skip();
        let Some(&c) = self.s.get(self.at) else {
            return Ok(None);
        };
        if c.is_ascii_alphabetic() {
            self.at += 1;
            Ok(Some(Some(c)))
        } else if c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.') {
            Ok(Some(None))
        } else {
            Err(Error::Syntax(self.at))
        }
    }

    fn number(&mut self) -> Result<f32, Error> {
        self.skip();
        let from = self.at;
        let mut end = from;
        let s = self.s;
        if matches!(s.get(end), Some(b'-' | b'+')) {
            end += 1;
        }
        let mut dot = false;
        while let Some(&c) = s.get(end) {
            if c.is_ascii_digit() {
                end += 1;
            } else if c == b'.' && !dot {
                dot = true;
                end += 1;
            } else {
                break;
            }
        }
        if matches!(s.get(end), Some(b'e' | b'E')) {
            let mut e = end + 1;
            if matches!(s.get(e), Some(b'-' | b'+')) {
                e += 1;
            }
            if s.get(e).is_some_and(u8::is_ascii_digit) {
                end = e;
                while s.get(end).is_some_and(u8::is_ascii_digit) {
                    end += 1;
                }
            }
        }
        let text = std::str::from_utf8(&s[from..end]).map_err(|_| Error::Syntax(from))?;
        self.at = end;
        text.parse().map_err(|_| Error::Syntax(from))
    }

    fn point(&mut self) -> Result<Vec2, Error> {
        Ok(vec2(self.number()?, self.number()?))
    }

    /// An arc flag: one digit, which may touch the next number.
    fn flag(&mut self) -> Result<bool, Error> {
        self.skip();
        let at = self.at;
        match self.s.get(at) {
            Some(b'0') => {
                self.at += 1;
                Ok(false)
            }
            Some(b'1') => {
                self.at += 1;
                Ok(true)
            }
            _ => Err(Error::Syntax(at)),
        }
    }
}

/// A cubic Bézier from `p[0]`, flattened: segments enough that the curve
/// strays from them by less than `tolerance`.
fn cubic(out: &mut Vec<Pos2>, p: [Pos2; 4], tolerance: f32) {
    // The second difference bounds the deviation of a uniform split:
    // n ≥ √(0.75·max|Δ²| / tolerance).
    let d1 = (p[0].to_vec2() - 2.0 * p[1].to_vec2() + p[2].to_vec2()).length();
    let d2 = (p[1].to_vec2() - 2.0 * p[2].to_vec2() + p[3].to_vec2()).length();
    let n = ((0.75 * d1.max(d2) / tolerance).sqrt().ceil() as usize).clamp(1, 64);
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let u = 1.0 - t;
        let v = p[0].to_vec2() * (u * u * u)
            + p[1].to_vec2() * (3.0 * u * u * t)
            + p[2].to_vec2() * (3.0 * u * t * t)
            + p[3].to_vec2() * (t * t * t);
        out.push(v.to_pos2());
    }
}

/// An elliptical arc from `a` to `b` as SVG writes it (its implementation
/// notes, F.6.5 and F.6.6), flattened.
#[allow(clippy::too_many_arguments)]
fn arc(
    out: &mut Vec<Pos2>,
    a: Pos2,
    b: Pos2,
    radii: Vec2,
    turn: f32,
    large: bool,
    sweep: bool,
    tolerance: f32,
) {
    let (mut rx, mut ry) = (radii.x.abs(), radii.y.abs());
    if a.distance(b) < 1e-6 {
        return;
    }
    if rx < 1e-6 || ry < 1e-6 {
        out.push(b);
        return;
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    let h = (a - b) / 2.0;
    let x1 = cos * h.x + sin * h.y;
    let y1 = -sin * h.x + cos * h.y;
    // Radii too small to reach are scaled up just enough.
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut k = (num / den).max(0.0).sqrt();
    if large == sweep {
        k = -k;
    }
    let cx1 = k * rx * y1 / ry;
    let cy1 = -k * ry * x1 / rx;
    let mid = (a.to_vec2() + b.to_vec2()) / 2.0;
    let centre = pos2(cos * cx1 - sin * cy1 + mid.x, sin * cx1 + cos * cy1 + mid.y);
    let angle = |ux: f32, uy: f32| uy.atan2(ux);
    let start = angle((x1 - cx1) / rx, (y1 - cy1) / ry);
    let end = angle((-x1 - cx1) / rx, (-y1 - cy1) / ry);
    let mut delta = end - start;
    let tau = std::f32::consts::TAU;
    if sweep && delta < 0.0 {
        delta += tau;
    } else if !sweep && delta > 0.0 {
        delta -= tau;
    }
    // A chord of angle θ on radius r strays r·(1 − cos(θ/2)) from the arc.
    let r = rx.max(ry);
    let step = 2.0 * (1.0 - (tolerance / r).min(1.0)).acos();
    let n = ((delta.abs() / step.max(1e-3)).ceil() as usize).clamp(1, 128);
    for i in 1..=n {
        let t = start + delta * i as f32 / n as f32;
        let (s, c) = t.sin_cos();
        let (px, py) = (rx * c, ry * s);
        out.push(pos2(
            cos * px - sin * py + centre.x,
            sin * px + cos * py + centre.y,
        ));
    }
    if let Some(last) = out.last_mut() {
        *last = b;
    }
}

/// Adds a counter-clockwise outline to `mesh`: its inside ear-clipped,
/// its edge a ramp `feather` wide from `colour` to clear.
fn fill(mesh: &mut Mesh, ring: &[Pos2], feather: f32, colour: Color32) {
    let n = ring.len();
    // Each corner's outward normal, mitred, so the ramp keeps its width.
    let normals: Vec<Vec2> = (0..n)
        .map(|i| {
            let (prev, here, next) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
            let out = |a: Pos2, b: Pos2| {
                let d = (b - a).normalized();
                // Counter-clockwise on screen, y down: the outside is on
                // the right of the way round.
                vec2(-d.y, d.x)
            };
            let (n0, n1) = (out(prev, here), out(here, next));
            let m = (n0 + n1).normalized();
            let cos = m.dot(n1).max(0.25);
            m / cos
        })
        .collect();
    let base = mesh.vertices.len() as u32;
    let half = feather / 2.0;
    let clear = Color32::TRANSPARENT;
    for (i, &p) in ring.iter().enumerate() {
        mesh.colored_vertex(p - normals[i] * half, colour);
        mesh.colored_vertex(p + normals[i] * half, clear);
    }
    for i in 0..n as u32 {
        let j = (i + 1) % n as u32;
        let (ai, ao, bi, bo) = (
            base + 2 * i,
            base + 2 * i + 1,
            base + 2 * j,
            base + 2 * j + 1,
        );
        mesh.add_triangle(ai, ao, bo);
        mesh.add_triangle(ai, bo, bi);
    }
    let inner: Vec<Pos2> = (0..n).map(|i| ring[i] - normals[i] * half).collect();
    for [a, b, c] in ears(&inner) {
        mesh.add_triangle(base + 2 * a, base + 2 * b, base + 2 * c);
    }
}

/// Triangles covering a simple counter-clockwise polygon, by ear clipping.
fn ears(ring: &[Pos2]) -> Vec<[u32; 3]> {
    let mut left: Vec<u32> = (0..ring.len() as u32).collect();
    let mut out = Vec::with_capacity(ring.len().saturating_sub(2));
    let at = |i: u32| ring[i as usize];
    let cross = |a: Pos2, b: Pos2, c: Pos2| -((b - a).x * (c - a).y - (b - a).y * (c - a).x);
    let mut guard = 0;
    while left.len() > 3 && guard < 4 * ring.len() {
        guard += 1;
        let n = left.len();
        let mut clipped = false;
        for k in 0..n {
            let (i, j, l) = (left[(k + n - 1) % n], left[k], left[(k + 1) % n]);
            let (a, b, c) = (at(i), at(j), at(l));
            if cross(a, b, c) <= 0.0 {
                continue;
            }
            let inside = left.iter().any(|&m| {
                m != i && m != j && m != l && {
                    let p = at(m);
                    cross(a, b, p) >= 0.0 && cross(b, c, p) >= 0.0 && cross(c, a, p) >= 0.0
                }
            });
            if !inside {
                out.push([i, j, l]);
                left.remove(k);
                clipped = true;
                break;
            }
        }
        if !clipped {
            // Degenerate: fan what is left rather than drop it.
            break;
        }
    }
    for k in 1..left.len().saturating_sub(1) {
        out.push([left[0], left[k], left[k + 1]]);
    }
    out
}

/// The icons the device draws, from the sheets' art.
#[derive(Clone, Debug, PartialEq)]
pub struct Icons {
    /// Play.
    pub play: Icon,
    /// Pause.
    pub pause: Icon,
    /// Stop.
    pub stop: Icon,
    /// Record.
    pub record: Icon,
    /// The instrument key's keyboard.
    pub keys: Icon,
    /// A drum track.
    pub drum: Icon,
    /// A melodic track: a saw wave.
    pub melodic: Icon,
    /// A panel's close key.
    pub close: Icon,
    /// The key that adds a track.
    pub plus: Icon,
    /// The sampler: a waveform.
    pub sample: Icon,
    /// A MIDI socket.
    pub midi: Icon,
    /// A return: an arrow coming back.
    pub send: Icon,
    /// Import: an arrow into a tray.
    pub import: Icon,
    /// The deck's page.
    pub wave: Icon,
    /// The tracks to load.
    pub list: Icon,
    /// The hot cues.
    pub flag: Icon,
}

impl Icons {
    /// The icons the device ships with.
    pub fn built_in() -> Result<Self, Error> {
        Ok(Self {
            play: Icon::parse(include_str!("../../../assets/icons/play.svg"))?,
            pause: Icon::parse(include_str!("../../../assets/icons/pause.svg"))?,
            stop: Icon::parse(include_str!("../../../assets/icons/stop.svg"))?,
            record: Icon::parse(include_str!("../../../assets/icons/record.svg"))?,
            keys: Icon::parse(include_str!("../../../assets/icons/keyboard-keys.svg"))?,
            drum: Icon::parse(include_str!("../../../assets/icons/drum.svg"))?,
            melodic: Icon::parse(include_str!("../../../assets/icons/saw.svg"))?,
            close: Icon::parse(include_str!("../../../assets/icons/close.svg"))?,
            plus: Icon::parse(include_str!("../../../assets/icons/plus.svg"))?,
            sample: Icon::parse(include_str!("../../../assets/icons/sample.svg"))?,
            midi: Icon::parse(include_str!("../../../assets/icons/midi.svg"))?,
            send: Icon::parse(include_str!("../../../assets/icons/return.svg"))?,
            import: Icon::parse(include_str!("../../../assets/icons/import.svg"))?,
            wave: Icon::parse(include_str!("../../../assets/icons/wave.svg"))?,
            list: Icon::parse(include_str!("../../../assets/icons/list.svg"))?,
            flag: Icon::parse(include_str!("../../../assets/icons/flag.svg"))?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The area the ear clipping covers, outline by outline.
    fn covered(icon: &Icon) -> f32 {
        let tri =
            |[a, b, c]: [Pos2; 3]| ((b - a).x * (c - a).y - (b - a).y * (c - a).x).abs() / 2.0;
        icon.outlines
            .iter()
            .map(|o| {
                ears(o)
                    .iter()
                    .map(|t| tri(t.map(|i| o[i as usize])))
                    .sum::<f32>()
            })
            .sum()
    }

    #[test]
    fn the_icons_fill_their_drawn_areas() {
        let icons = Icons::built_in().expect("the icons read");
        let pi = std::f32::consts::PI;
        // Each drawing's area, worked out from its path by hand.
        for (name, icon, area) in [
            (
                "play: a triangle and a bar",
                &icons.play,
                18.0 * 13.0 / 2.0 + 2.0 * 18.0,
            ),
            (
                "stop: a square, one corner round",
                &icons.stop,
                144.0 - (16.0 - 4.0 * pi),
            ),
            ("record: a circle", &icons.record, pi * 6.5 * 6.5),
            (
                "pause: two bars with a rounded foot",
                &icons.pause,
                (3.5 * 14.0 - (2.25 - 2.25 * pi / 4.0)) + (3.5 * 14.0 - (12.25 - 12.25 * pi / 4.0)),
            ),
            (
                "keys: a white key notched on one side, two sides, one side",
                &icons.keys,
                (3.0 * 5.0 + 4.0 * 5.0) + (3.0 * 5.0 + 5.0 * 5.0) + (4.0 * 5.0 + 5.0 * 5.0),
            ),
        ] {
            let got = covered(icon);
            assert!((got - area).abs() < area * 0.01, "{name}: {got} for {area}");
            let outlined: f32 = icon.outlines.iter().map(|o| area_of(o) / 2.0).sum();
            assert!(
                (outlined - got).abs() < 1e-3 * area,
                "{name}: ears {got}, outline {outlined}"
            );
        }
    }

    fn area_of(ring: &[Pos2]) -> f32 {
        area(ring)
    }

    #[test]
    fn a_path_reads_as_written() {
        // Relative moves and lines, repeats, touching numbers, exponents.
        let icon = Icon::parse(
            r#"<svg viewBox="0 0 10 10"><path d="m1 1h4v4H1zM6-1e-1 9 0 9 4.5.5 4z"/></svg>"#,
        );
        let icon = icon.expect("it reads");
        assert_eq!(icon.view, Rect::from_min_size(Pos2::ZERO, vec2(10.0, 10.0)));
        assert_eq!(icon.outlines.len(), 2);
        assert!((area(&icon.outlines[0]) / 2.0 - 16.0).abs() < 1e-4);
        assert!(
            icon.outlines.iter().all(|o| area(o) > 0.0),
            "every outline turns one way"
        );
        for bad in [
            r#"<svg><path d="M0 0"/></svg>"#,
            r#"<svg viewBox="0 0 1"><path d="M0 0"/></svg>"#,
            r#"<svg viewBox="0 0 1 1"></svg>"#,
            r#"<svg viewBox="0 0 1 1"><path d="M0 0 X"/></svg>"#,
            r#"<svg viewBox="0 0 1 1"><path d="1 1"/></svg>"#,
        ] {
            assert!(Icon::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn every_shipped_icon_reads_and_draws_something() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/icons");
        let mut read = 0;
        for entry in std::fs::read_dir(folder).expect("the icons folder") {
            let path = entry.expect("an entry").path();
            let svg = std::fs::read_to_string(&path).expect("the icon");
            let icon = Icon::parse(&svg).unwrap_or_else(|e| panic!("{path:?}: {e:?}"));
            let pens = svg.matches("stroke-width").count();
            assert_eq!(icon.lines.is_empty(), pens == 0, "{path:?}");
            assert!(
                !(icon.outlines.is_empty() && icon.lines.is_empty()),
                "{path:?}"
            );
            for line in &icon.lines {
                assert!(line.points.len() >= 2 && line.width > 0.0, "{path:?}");
                let inside = icon.view.expand(1.0);
                assert!(line.points.iter().all(|p| inside.contains(*p)), "{path:?}");
            }
            read += 1;
        }
        assert!(read >= 16, "{read} icons");
    }

    #[test]
    fn a_pen_draws_lines_and_reaches_past_their_ends() {
        let pen = |d: &str, rest: &str| {
            let svg = format!(
                r#"<svg viewBox="0 0 24 24"><path d="{d}" fill="none" stroke="black" stroke-width="2"{rest}/></svg>"#
            );
            Icon::parse(&svg).expect("it reads")
        };
        let round = pen("M12 5v14", r#" stroke-linecap="round""#);
        assert!(round.outlines.is_empty(), "nothing filled");
        let line = &round.lines[0];
        assert_eq!(line.points, vec![pos2(12.0, 4.0), pos2(12.0, 20.0)]);
        assert!(!line.closed);
        // Butt ends stop where the path does.
        let butt = pen("M5 12h14", "");
        assert_eq!(
            butt.lines[0].points,
            vec![pos2(5.0, 12.0), pos2(19.0, 12.0)]
        );
        // A closed path is a closed line, its first point not repeated.
        let square = pen("M4 4h16v16H4z", r#" stroke-linecap="round""#);
        let line = &square.lines[0];
        assert!(line.closed);
        assert_eq!(line.points.len(), 4);
        assert_eq!(line.points[0], pos2(4.0, 4.0));
        // A path filled and stroked is both; one without a pen, filled.
        let both = Icon::parse(
            r#"<svg viewBox="0 0 24 24"><path d="M4 4h16v16H4z" stroke="black"/><path d="M1 1h2v2H1z"/></svg>"#,
        )
        .expect("it reads");
        assert_eq!((both.outlines.len(), both.lines.len()), (2, 1));
        assert_eq!(
            both.lines[0].width, 1.0,
            "a pen is one unit wide unless told"
        );
        let bad =
            r#"<svg viewBox="0 0 1 1"><path d="M0 0h1" stroke="black" stroke-width="x"/></svg>"#;
        assert_eq!(Icon::parse(bad), Err(Error::Path));
    }

    #[test]
    fn a_smooth_curve_mirrors_the_last_control() {
        let lines = |d: &str| {
            let svg = format!(
                r#"<svg viewBox="0 0 20 20"><path d="{d}" fill="none" stroke="black"/></svg>"#
            );
            Icon::parse(&svg).expect("it reads").lines.remove(0).points
        };
        // An arch up, then its mirror down: the smooth curve's first
        // control is the arch's last, mirrored through where they meet.
        for (d, peak) in [
            ("M0 0C0 10 10 10 10 0S20-10 20 0", 7.5),
            ("M0 0Q5 10 10 0T20 0", 5.0),
            ("m0 0q5 10 10 0t10 0", 5.0),
        ] {
            let points = lines(d);
            let (first, second): (Vec<Pos2>, Vec<Pos2>) = points.iter().partition(|p| p.x <= 10.0);
            let high = first.iter().map(|p| p.y).fold(f32::MIN, f32::max);
            let low = second.iter().map(|p| p.y).fold(f32::MAX, f32::min);
            assert!((high - peak).abs() < 0.05, "{d}: {high}");
            assert!((low + peak).abs() < 0.05, "{d}: {low}");
            assert!(first.iter().all(|p| p.y >= -1e-4), "{d}");
            assert!(second.iter().all(|p| p.y <= 1e-4), "{d}");
        }
        // After anything else, the pen is the first control: a smooth
        // curve after a line starts along its chord to the second.
        let points = lines("M0 0L10 0S20 10 20 0");
        assert!(points.iter().all(|p| p.y >= -1e-4));
    }

    #[test]
    fn an_arc_meets_its_ends_and_its_radius() {
        let mut out = vec![pos2(0.0, 0.0)];
        // A half circle of radius 5 from (0, 0) to (10, 0). Angles grow
        // clockwise on screen, so without the sweep flag it runs below.
        arc(
            &mut out,
            pos2(0.0, 0.0),
            pos2(10.0, 0.0),
            vec2(5.0, 5.0),
            0.0,
            false,
            false,
            0.01,
        );
        assert_eq!(*out.last().expect("points"), pos2(10.0, 0.0));
        for p in &out {
            assert!((p.distance(pos2(5.0, 0.0)) - 5.0).abs() < 1e-3, "{p:?}");
            assert!(p.y >= -1e-4, "{p:?} runs below");
        }
        // Radii too small to reach grow to the half circle; the sweep
        // runs above.
        let mut small = vec![pos2(0.0, 0.0)];
        arc(
            &mut small,
            pos2(0.0, 0.0),
            pos2(10.0, 0.0),
            vec2(1.0, 1.0),
            0.0,
            false,
            true,
            0.01,
        );
        assert!(
            small
                .iter()
                .all(|p| (p.distance(pos2(5.0, 0.0)) - 5.0).abs() < 1e-3)
        );
        assert!(small.iter().all(|p| p.y <= 1e-4), "the sweep runs above");
    }
}
