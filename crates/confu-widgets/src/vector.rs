//! Vector art from the sheets' SVG icons, drawn as meshes.
//!
//! An icon is one `<path>` in a `viewBox`. The path's commands are read in
//! full (moves, lines, cubic and quadratic curves, arcs, closes, absolute
//! and relative); curves are flattened to within a thousandth of the
//! icon's height, a quarter pixel when it stands 250 pixels tall. Each closed outline is filled on its own: outlines
//! that overlap add, so holes are not cut (no icon has one). A fill is
//! ear-clipped, then feathered over one pixel as egui feathers its own
//! shapes, so edges stay smooth at every zoom.

use egui::epaint::{Color32, Mesh};
use egui::{Painter, Pos2, Rect, Vec2, pos2, vec2};

/// An icon's outlines in its own units, and the box they are drawn in.
#[derive(Clone, Debug, PartialEq)]
pub struct Icon {
    /// The `viewBox`.
    pub view: Rect,
    /// Closed outlines, each counter-clockwise on screen.
    pub outlines: Vec<Vec<Pos2>>,
}

/// What is wrong with an icon's source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// No `viewBox`, or not four numbers.
    View,
    /// No `d` attribute.
    Path,
    /// A command letter or number that does not parse, at this byte.
    Syntax(usize),
}

impl Icon {
    /// Reads the first path of an SVG icon.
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
        let d = attribute(svg, " d").ok_or(Error::Path)?;
        let outlines = outlines(d, h / 1000.0)?;
        Ok(Self {
            view: Rect::from_min_size(pos2(x, y), vec2(w, h)),
            outlines,
        })
    }

    /// Draws the icon filling `rect`, keeping its proportions, centred.
    pub fn paint(&self, painter: &Painter, rect: Rect, colour: Color32) {
        let scale = (rect.width() / self.view.width()).min(rect.height() / self.view.height());
        let size = self.view.size() * scale;
        let at = rect.center() - size / 2.0;
        let place = |p: Pos2| at + (p - self.view.min) * scale;
        let feather = 1.0 / painter.pixels_per_point();
        let mut mesh = Mesh::default();
        for outline in &self.outlines {
            let points: Vec<Pos2> = outline.iter().map(|&p| place(p)).collect();
            fill(&mut mesh, &points, feather, colour);
        }
        painter.add(mesh);
    }
}

/// The value of `name="…"` in the first tag that has it.
fn attribute<'a>(svg: &'a str, name: &str) -> Option<&'a str> {
    let start = svg.find(&format!("{name}=\""))? + name.len() + 2;
    let end = svg[start..].find('"')?;
    Some(&svg[start..start + end])
}

/// Reads path data into closed outlines, curves flattened to `tolerance`.
fn outlines(d: &str, tolerance: f32) -> Result<Vec<Vec<Pos2>>, Error> {
    let mut out = Vec::new();
    let mut lex = Lexer {
        s: d.as_bytes(),
        at: 0,
    };
    let mut current: Vec<Pos2> = Vec::new();
    let (mut pen, mut start) = (Pos2::ZERO, Pos2::ZERO);
    let mut command = 0u8;
    let close = |current: &mut Vec<Pos2>, out: &mut Vec<Vec<Pos2>>| {
        let mut ring = std::mem::take(current);
        ring.dedup_by(|a, b| a.distance(*b) < 1e-4);
        if ring.len() > 1 && ring[0].distance(ring[ring.len() - 1]) < 1e-4 {
            ring.pop();
        }
        if ring.len() >= 3 {
            if area(&ring) < 0.0 {
                ring.reverse();
            }
            out.push(ring);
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
        match c.to_ascii_uppercase() {
            b'M' => {
                close(&mut current, &mut out);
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
            b'C' => {
                let (a, b, e) = (
                    base + lex.point()?,
                    base + lex.point()?,
                    base + lex.point()?,
                );
                cubic(&mut current, [pen, a, b, e], tolerance);
                pen = e;
            }
            b'Q' => {
                let (a, e) = (base + lex.point()?, base + lex.point()?);
                let (b1, b2) = (pen + (a - pen) * (2.0 / 3.0), e + (a - e) * (2.0 / 3.0));
                cubic(&mut current, [pen, b1, b2, e], tolerance);
                pen = e;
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
                close(&mut current, &mut out);
                pen = start;
                current.push(pen);
            }
            _ => return Err(Error::Syntax(lex.at - 1)),
        }
    }
    close(&mut current, &mut out);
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
