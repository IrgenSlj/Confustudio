//! The speaker's dot matrix: a drilled grille whose every hole is an LED,
//! and the five-by-seven font it spells with.
//!
//! The grille is drilled into a texture once a pixel density, and a lit
//! or glowing LED is a sprite stamped over its hole, drawn once a density
//! at four sub-pixel phases a side so it lands on the device pixels it
//! would have been drawn on. Both are rebuilt when the density settles:
//! while a pinch zooms, the last ones stretch.

use egui::{
    Color32, ColorImage, CornerRadius, Mesh, Painter, Pos2, Rect, TextureHandle, TextureOptions,
    Vec2, pos2, vec2,
};

use std::f32::consts::{PI, TAU};

use crate::tokens::{Rgba, Speaker};

/// A glyph's rows.
pub const ROWS: usize = 7;
/// A glyph's columns.
pub const COLUMNS: usize = 5;
/// The columns from one glyph's start to the next's: five and a dark one.
pub const ADVANCE: usize = COLUMNS + 1;

/// A dot font: each glyph seven rows of five dots.
#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    /// Glyphs by character, sorted; bits 4 to 0 of a row are its dots
    /// left to right, the first row on top.
    glyphs: Vec<(char, [u8; ROWS])>,
}

impl Font {
    /// The font the device ships with.
    pub fn built_in() -> Result<Font, String> {
        Font::parse(include_str!("../../../assets/dot-font.json"))
    }

    /// A font from a JSON object of one-character keys, each glyph's rows
    /// as fourteen hex digits, top row first. `?` stands in for whatever
    /// the font lacks, so it must be there.
    pub fn parse(json: &str) -> Result<Font, String> {
        let value = confu_json::parse(json)?;
        let entries = value.as_object().ok_or("a dot font is an object")?;
        let mut glyphs = Vec::with_capacity(entries.len());
        for (key, rows) in entries {
            let mut chars = key.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else {
                return Err(format!("{key:?} is not one character"));
            };
            let hex = rows
                .as_str()
                .filter(|hex| hex.len() == ROWS * 2 && hex.is_ascii())
                .ok_or_else(|| format!("{key:?} is not {} hex digits", ROWS * 2))?;
            let mut glyph = [0; ROWS];
            for (row, dots) in glyph.iter_mut().enumerate() {
                *dots = u8::from_str_radix(&hex[row * 2..row * 2 + 2], 16)
                    .map_err(|_| format!("{key:?} is not {} hex digits", ROWS * 2))?;
                if *dots >> COLUMNS != 0 {
                    return Err(format!("{key:?} is wider than {COLUMNS} dots"));
                }
            }
            glyphs.push((c, glyph));
        }
        crate::sort_few_by(&mut glyphs, |a, b| a.0 > b.0);
        if let Some(pair) = glyphs.windows(2).find(|pair| pair[0].0 == pair[1].0) {
            return Err(format!("{:?} is in the font twice", pair[0].0));
        }
        let font = Font { glyphs };
        if !font.has('?') {
            return Err("a dot font needs '?', which stands in for the rest".into());
        }
        Ok(font)
    }

    /// Whether the font draws `c` itself, not as `?`.
    pub fn has(&self, c: char) -> bool {
        self.find(c).is_some()
    }

    fn find(&self, c: char) -> Option<[u8; ROWS]> {
        let at = self.glyphs.binary_search_by_key(&c, |&(c, _)| c).ok()?;
        Some(self.glyphs[at].1)
    }

    /// `text` in capitals as columns of dots, left to right: bit `r` of a
    /// column lights row `r` from the top. Glyphs stand [`ADVANCE`]
    /// columns apart, so a text of `n` glyphs is `ADVANCE * n - 1` wide.
    pub fn columns(&self, text: &str) -> Vec<u8> {
        let mut out = Vec::new();
        for c in text.chars().flat_map(char::to_uppercase) {
            let rows = self.find(c).or_else(|| self.find('?')).unwrap_or_default();
            if !out.is_empty() {
                out.push(0);
            }
            for column in 0..COLUMNS {
                let bit = 1 << (COLUMNS - 1 - column);
                let lit = (rows.iter().enumerate())
                    .filter(|&(_, dots)| dots & bit != 0)
                    .fold(0, |mask, (row, _)| mask | 1 << row);
                out.push(lit);
            }
        }
        out
    }
}

/// A grille of holes on a square pitch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grille {
    /// Holes across.
    pub cols: usize,
    /// Holes down.
    pub rows: usize,
    /// From one hole's centre to the next, in points.
    pub pitch: f32,
}

/// The pitch the holes and LEDs are drawn for; another pitch scales them.
const PITCH: f32 = 7.0;

/// A hole's discs at a seven-point pitch, each painted over the last: the
/// rim the light catches below it, the lip, then the bore, raised a touch.
/// Each is how far its centre drops below the hole's, and its radius, in
/// points.
const DISCS: [(f32, f32); 3] = [(1.0, 2.7), (0.5, 2.5), (-0.3, 1.9)];

/// A lit LED at a seven-point pitch, in points: its lens's radius, and the
/// spread of the bloom around it. The first version blurred the lens by
/// nine pixels of a screen of two a point: a spread of 2.25 points.
const LENS: f32 = 2.25;
const BLOOM: f32 = 2.25;

/// The hot core in a lit LED's lens: where it sits from the lens's centre,
/// and its radius, in points.
const CORE: (Vec2, f32) = (vec2(-0.3, -0.3), 0.9);

/// The bloom's spread around an LED a pulse lights, which has no core:
/// wider than the first version's five pixels (1.25 points), still
/// tighter than a lit LED's.
const GLOW: f32 = 1.75;

/// A pulse's ring at a seven-point pitch: its spread, in points, and the
/// light below which a hole stays dark.
const RING: f32 = 22.0;
const FAINT: f32 = 0.08;

/// How a hole's LED shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Led {
    /// Dark.
    Off,
    /// Lit whole, its core hot: a message's dots.
    On,
    /// Glowing without its core, this bright from 0 to 1: a pulse.
    Glow(f32),
}

/// Sub-pixel phases a side that an LED's sprite is drawn at.
const PHASES: usize = 4;

impl Grille {
    /// The head band's grille: 68 holes by 9, eight points apart.
    pub const WIDE: Grille = Grille {
        cols: 68,
        rows: 9,
        pitch: 8.0,
    };

    /// Its size, in points.
    pub fn size(self) -> Vec2 {
        vec2(self.cols as f32, self.rows as f32) * self.pitch
    }

    /// The centre of hole (`col`, `row`) from the grille's top left corner.
    pub fn hole(self, col: usize, row: usize) -> Vec2 {
        (vec2(col as f32, row as f32) + Vec2::splat(0.5)) * self.pitch
    }

    /// The row a glyph's top row lights, so text sits in the middle.
    pub fn text_row(self) -> usize {
        self.rows.saturating_sub(ROWS) / 2
    }

    /// How bright a pulse `age` through its life, from 0 to 1, lights hole
    /// (`col`, `row`): a ring spreading from the middle to the corners,
    /// fading as it goes. A hole it barely reaches stays dark (0).
    pub fn ring(self, col: usize, row: usize, age: f32) -> f32 {
        if !(0.0..1.0).contains(&age) {
            return 0.0;
        }
        let middle = self.size() / 2.0;
        let off = (self.hole(col, row) - middle).length() - middle.length() * age;
        let spread = RING * self.pitch / PITCH;
        let light = (1.0 - age) * (-(off / spread).powi(2)).exp();
        if light > FAINT { light } else { 0.0 }
    }

    /// Whether `columns` of dots, the first at column `start`, light hole
    /// (`col`, `row`).
    pub fn spells(self, columns: &[u8], start: i64, col: usize, row: usize) -> bool {
        let Some(row) = row.checked_sub(self.text_row()).filter(|&r| r < ROWS) else {
            return false;
        };
        let at = col as i64 - start;
        (usize::try_from(at).ok())
            .and_then(|at| columns.get(at))
            .is_some_and(|dots| dots >> row & 1 != 0)
    }

    /// The grille drilled at `scale` pixels a point: each hole's discs in
    /// `look`'s colours, row by row, clipped to the insert's `corners`;
    /// clear between the holes.
    pub fn drill(self, look: &Speaker, corners: CornerRadius, scale: f32) -> ColorImage {
        let [w, h] = pixels(self.size(), scale);
        // A coarse pixel holds a few samples a side, so that an edge's
        // ramp is narrow enough for the holes to keep their size.
        let n = (3.0 / scale).ceil().clamp(1.0, 4.0) as usize;
        let fine = scale * n as f32;
        let mut image = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let mut sum = Ink::CLEAR;
                for j in 0..n {
                    for i in 0..n {
                        let sample =
                            vec2((x * n + i) as f32, (y * n + j) as f32) + Vec2::splat(0.5);
                        let ink = self.ink(look, corners, (sample / fine).to_pos2(), fine);
                        sum = Ink(std::array::from_fn(|c| sum.0[c] + ink.0[c]));
                    }
                }
                image.push(sum.times(1.0 / (n * n) as f32).pixel());
            }
        }
        ColorImage::new([w, h], image)
    }

    /// The drilled grille at `p`, sampled `scale` to a point: the discs
    /// of the holes around it in the order they are drilled.
    fn ink(self, look: &Speaker, corners: CornerRadius, p: Pos2, scale: f32) -> Ink {
        let k = self.pitch / PITCH;
        let inks = [look.rim, look.lip, look.hole].map(Ink::of);
        let half = 0.5 / scale;
        let row = ((p.y / self.pitch) as usize).min(self.rows - 1);
        let col = ((p.x / self.pitch) as usize).min(self.cols - 1);
        let mut ink = Ink::CLEAR;
        for r in row.saturating_sub(1)..=(row + 1).min(self.rows - 1) {
            for c in col.saturating_sub(1)..=(col + 1).min(self.cols - 1) {
                let centre = self.hole(c, r);
                for (&(drop, radius), &disc) in DISCS.iter().zip(&inks) {
                    let d = p - centre.to_pos2() - vec2(0.0, drop * k);
                    let reach = radius * k + half;
                    if d.length_sq() < reach * reach {
                        ink = disc.over(cover(radius * k - d.length(), scale), ink);
                    }
                }
            }
        }
        ink.times(clip(p, self.size(), corners, scale))
    }
}

/// The pixels a `size` in points takes at `scale`, one at least a side.
fn pixels(size: Vec2, scale: f32) -> [usize; 2] {
    let side = |points: f32| (points * scale).round().max(1.0) as usize;
    [side(size.x), side(size.y)]
}

/// How much of a pixel `scale` to a point an edge `inside` points within
/// its centre covers: half at the edge, all a half pixel in.
fn cover(inside: f32, scale: f32) -> f32 {
    (inside * scale + 0.5).clamp(0.0, 1.0)
}

/// How much of the pixel at `p` a `size` box rounded by `corners` covers.
fn clip(p: Pos2, size: Vec2, corners: CornerRadius, scale: f32) -> f32 {
    let right = p.x > size.x / 2.0;
    let low = p.y > size.y / 2.0;
    let radius = f32::from(match (right, low) {
        (false, false) => corners.nw,
        (true, false) => corners.ne,
        (false, true) => corners.sw,
        (true, true) => corners.se,
    });
    let x = if right { size.x - p.x } else { p.x };
    let y = if low { size.y - p.y } else { p.y };
    if x >= radius || y >= radius {
        return 1.0;
    }
    cover(radius - vec2(radius - x, radius - y).length(), scale)
}

/// A colour as premultiplied sRGB from 0 to 1, as a page's canvas mixes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ink([f32; 4]);

impl Ink {
    const CLEAR: Ink = Ink([0.0; 4]);

    fn of(c: Rgba) -> Ink {
        let a = f32::from(c.a) / 255.0;
        let channel = |v: u8| f32::from(v) / 255.0 * a;
        Ink([channel(c.r), channel(c.g), channel(c.b), a])
    }

    /// `self` covering `cover` of a pixel, over `under`.
    fn over(self, cover: f32, under: Ink) -> Ink {
        let keep = 1.0 - self.0[3] * cover;
        Ink(std::array::from_fn(|i| {
            self.0[i] * cover + under.0[i] * keep
        }))
    }

    fn times(self, k: f32) -> Ink {
        Ink(self.0.map(|v| v * k))
    }

    fn pixel(self) -> Color32 {
        let [r, g, b, a] = self.0.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8);
        Color32::from_rgba_premultiplied(r, g, b, a)
    }
}

/// An LED's sprites at one density: one cell a sub-pixel phase, each the
/// bloom, the lens over it and, lit whole, the core over that. The lit
/// cells come first, then the glowing ones below them.
#[derive(Debug)]
struct Sprites {
    /// The pixels from a cell's corner to the LED's centre at phase zero.
    half: usize,
    /// A cell's side in pixels.
    side: usize,
}

impl Sprites {
    fn at(scale: f32, k: f32) -> Sprites {
        let half = ((LENS + 3.0 * BLOOM) * k * scale).ceil() as usize;
        Sprites {
            half,
            side: 2 * half + 1,
        }
    }

    /// The atlas: phase (`i`, `j`) of a lit LED in the cell `i` across
    /// and `j` down, and of a glowing one `j` + [`PHASES`] down.
    fn draw(&self, look: &Speaker, scale: f32, k: f32) -> ColorImage {
        let blooms = [BLOOM, GLOW].map(|spread| Bloom::new(LENS * k, spread * k));
        let [led, core] = [look.led, look.core].map(Ink::of);
        let side = self.side * PHASES;
        let mut image = vec![Color32::TRANSPARENT; 2 * side * side];
        for (kind, bloom) in blooms.iter().enumerate() {
            for j in 0..PHASES {
                for i in 0..PHASES {
                    let centre =
                        Vec2::splat(self.half as f32) + vec2(i as f32, j as f32) / PHASES as f32;
                    let top = (kind * PHASES + j) * self.side;
                    for y in 0..self.side {
                        for x in 0..self.side {
                            let p = (vec2(x as f32, y as f32) + Vec2::splat(0.5) - centre) / scale;
                            let mut ink = led.times(bloom.at(p.length()));
                            ink = led.over(cover(LENS * k - p.length(), scale), ink);
                            if kind == 0 {
                                let to_core = p - CORE.0 * k;
                                ink = core.over(cover(CORE.1 * k - to_core.length(), scale), ink);
                            }
                            image[(top + y) * side + i * self.side + x] = ink.pixel();
                        }
                    }
                }
            }
        }
        ColorImage::new([side, 2 * side], image)
    }

    /// Where an LED centred `at` pixels along from the grille's corner
    /// lands: its cell's first pixel, and its phase.
    fn stamp(&self, at: f32) -> (f32, usize) {
        let whole = at.floor();
        let phase = ((at - whole) * PHASES as f32).round() as usize;
        let (whole, phase) = if phase == PHASES {
            (whole + 1.0, 0)
        } else {
            (whole, phase)
        };
        (whole - self.half as f32, phase)
    }
}

/// A disc of radius `lens` blurred by a Gaussian of spread `sigma`, as a
/// table of how opaque it is by distance from its centre.
struct Bloom {
    step: f32,
    table: Vec<f32>,
}

impl Bloom {
    /// Table steps from the centre to three spreads past the lens.
    const STEPS: usize = 128;
    /// The disc is summed in rings and sectors, each a small area at its
    /// middle.
    const RINGS: usize = 32;
    const SECTORS: usize = 64;

    fn new(lens: f32, sigma: f32) -> Bloom {
        let (rings, sectors) = (Self::RINGS as f32, Self::SECTORS as f32);
        let step = (lens + 3.0 * sigma) / Self::STEPS as f32;
        let two_sigma_sq = 2.0 * sigma * sigma;
        let table = (0..=Self::STEPS)
            .map(|i| {
                let rho = i as f32 * step;
                let mut sum = 0.0;
                for ring in 0..Self::RINGS {
                    let t = (ring as f32 + 0.5) / rings * lens;
                    for sector in 0..Self::SECTORS {
                        let theta = (sector as f32 + 0.5) / sectors * TAU;
                        let d_sq = rho * rho + t * t - 2.0 * rho * t * theta.cos();
                        sum += t * (-d_sq / two_sigma_sq).exp();
                    }
                }
                sum * (lens / rings) * (TAU / sectors) / (PI * two_sigma_sq)
            })
            .collect();
        Bloom { step, table }
    }

    /// How opaque the bloom is `rho` from its centre.
    fn at(&self, rho: f32) -> f32 {
        let at = rho / self.step;
        let i = at as usize;
        if i >= Self::STEPS {
            return 0.0;
        }
        let f = at - i as f32;
        self.table[i] * (1.0 - f) + self.table[i + 1] * f
    }
}

/// A grille's textures at one density and look, kept from frame to frame.
pub struct Panel {
    grille: Grille,
    /// The density the last frame asked for: one that repeats has settled.
    wanted: f32,
    built: Option<Built>,
}

struct Built {
    scale: f32,
    look: Speaker,
    corners: CornerRadius,
    drilled: TextureHandle,
    leds: TextureHandle,
    sprites: Sprites,
}

impl Panel {
    /// A panel for `grille`, drilled when first drawn.
    pub fn new(grille: Grille) -> Panel {
        Panel {
            grille,
            wanted: 0.0,
            built: None,
        }
    }

    /// The grille it draws.
    pub fn grille(&self) -> Grille {
        self.grille
    }

    /// Whether it was drawn, so that it can light.
    pub fn is_drilled(&self) -> bool {
        self.built.is_some()
    }

    /// Draws the grille with its corner at `corner`, rounded by `corners`,
    /// every LED off, in `look`'s colours.
    pub fn paint(
        &mut self,
        painter: &Painter,
        corner: Pos2,
        corners: CornerRadius,
        look: &Speaker,
    ) {
        let ctx = painter.ctx();
        let ppp = ctx.pixels_per_point();
        let size = self.grille.size();
        // A texture holds no more than the page's largest side.
        let side = ctx.input(|i| i.max_texture_side) as f32;
        let want = ppp.min(side / size.x.max(size.y));
        let settled = want == self.wanted;
        self.wanted = want;
        let rebuild = match &self.built {
            None => true,
            Some(built) if built.look != *look || built.corners != corners => true,
            Some(built) if built.scale != want => {
                if !settled {
                    // Its next frame tells whether the density has settled.
                    ctx.request_repaint();
                }
                settled
            }
            Some(_) => false,
        };
        if rebuild {
            self.build(ctx, look, corners, want);
        }
        let Some(built) = &self.built else { return };
        let corner = (corner.to_vec2() * ppp).round() / ppp;
        let size_drawn = {
            let [w, h] = built.drilled.resolution();
            vec2(w as f32, h as f32) / built.scale
        };
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        painter.image(
            built.drilled.id(),
            Rect::from_min_size(corner.to_pos2(), size_drawn),
            uv,
            Color32::WHITE,
        );
    }

    /// Lights the LEDs of the grille last painted, its corner at `corner`,
    /// as `led` says.
    pub fn light(&self, painter: &Painter, corner: Pos2, led: impl Fn(usize, usize) -> Led) {
        let Some(built) = &self.built else { return };
        let ppp = painter.ctx().pixels_per_point();
        let corner = (corner.to_vec2() * ppp).round() / ppp;
        let mut mesh = Mesh::with_texture(built.leds.id());
        let cell = built.sprites.side as f32;
        let atlas = vec2(1.0, 2.0) * cell * PHASES as f32;
        for row in 0..self.grille.rows {
            for col in 0..self.grille.cols {
                let (band, tint) = match led(col, row) {
                    Led::On => (0, Color32::WHITE),
                    // The eye reads light by its root: a half-faded ring
                    // still looks lit.
                    Led::Glow(light) if light > 0.0 => {
                        (PHASES, Color32::WHITE.gamma_multiply(light.min(1.0).sqrt()))
                    }
                    Led::Off | Led::Glow(_) => continue,
                };
                let at = self.grille.hole(col, row) * built.scale;
                let (x, i) = built.sprites.stamp(at.x);
                let (y, j) = built.sprites.stamp(at.y);
                let rect = Rect::from_min_size(
                    corner.to_pos2() + vec2(x, y) / built.scale,
                    Vec2::splat(cell / built.scale),
                );
                let uv = Rect::from_min_size(
                    (vec2(i as f32, (band + j) as f32) * cell / atlas).to_pos2(),
                    Vec2::splat(cell) / atlas,
                );
                mesh.add_rect_with_uv(rect, uv, tint);
            }
        }
        if !mesh.is_empty() {
            painter.add(mesh);
        }
    }

    fn build(&mut self, ctx: &egui::Context, look: &Speaker, corners: CornerRadius, scale: f32) {
        let k = self.grille.pitch / PITCH;
        let drilled = self.grille.drill(look, corners, scale);
        let sprites = Sprites::at(scale, k);
        let leds = sprites.draw(look, scale, k);
        let options = TextureOptions::LINEAR;
        let built = match self.built.take() {
            Some(mut built) => {
                built.drilled.set(drilled, options);
                built.leds.set(leds, options);
                Built {
                    scale,
                    look: look.clone(),
                    corners,
                    sprites,
                    ..built
                }
            }
            None => Built {
                scale,
                look: look.clone(),
                corners,
                drilled: ctx.load_texture("speaker-grille", drilled, options),
                leds: ctx.load_texture("speaker-leds", leds, options),
                sprites,
            },
        };
        self.built = Some(built);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::Tokens;

    fn look(theme: &str) -> Speaker {
        Tokens::built_in(theme).expect("a built-in theme").speaker
    }

    fn font() -> Font {
        Font::built_in().expect("the built-in font")
    }

    #[test]
    fn the_font_spells_capitals_six_columns_apart() {
        let font = font();
        assert_eq!(font.columns("I"), [0x00, 0x41, 0x7f, 0x41, 0x00]);
        assert_eq!(font.columns("i"), font.columns("I"));
        assert_eq!(font.columns("AB").len(), 2 * ADVANCE - 1);
        assert_eq!(font.columns("AB")[COLUMNS], 0, "a dark column between");
        assert!(font.columns("").is_empty());
        assert!(!font.has('~'));
        assert_eq!(
            font.columns("~"),
            font.columns("?"),
            "what it lacks reads as '?'"
        );
    }

    #[test]
    fn a_font_says_what_is_wrong_with_it() {
        for (json, problem) in [
            ("[]", "an object"),
            (
                r#"{"ab": "00000000000000", "?": "00000000000000"}"#,
                "one character",
            ),
            (r#"{"a": "0000", "?": "00000000000000"}"#, "hex digits"),
            (
                r#"{"a": "zz000000000000", "?": "00000000000000"}"#,
                "hex digits",
            ),
            (r#"{"a": "20000000000000", "?": "00000000000000"}"#, "wider"),
            (r#"{"a": "00000000000000"}"#, "'?'"),
        ] {
            let error = Font::parse(json).expect_err(json);
            assert!(error.contains(problem), "{json}: {error}");
        }
    }

    #[test]
    fn text_lights_the_middle_rows_from_its_start() {
        let grille = Grille::WIDE;
        assert_eq!(grille.text_row(), 1);
        let columns = font().columns("I");
        let lit: Vec<usize> = (0..grille.rows)
            .filter(|&row| grille.spells(&columns, 10, 12, row))
            .collect();
        assert_eq!(lit, (1..8).collect::<Vec<_>>(), "the I's stem");
        assert!(!grille.spells(&columns, 10, 9, 4), "before it");
        assert!(!grille.spells(&columns, 10, 15, 4), "after it");
        assert!(
            grille.spells(&columns, -2, 0, 4),
            "scrolled in from the left"
        );
    }

    #[test]
    fn a_drilled_hole_is_its_bore_and_between_the_holes_is_clear() {
        let look = look("studio");
        let grille = Grille::WIDE;
        for scale in [1.0, 2.0, 3.0] {
            let image = grille.drill(&look, CornerRadius::ZERO, scale);
            let [w, h] = image.resolution();
            assert_eq!([w, h], [544, 72].map(|side| side * scale as usize));
            let at = |p: Vec2| image.pixels()[(p.y * scale) as usize * w + (p.x * scale) as usize];
            let bore = grille.hole(5, 5) + vec2(0.0, -0.3);
            assert_eq!(at(bore), Ink::of(look.hole).pixel(), "at {scale}");
            assert_eq!(at(vec2(16.0, 16.0)), Color32::TRANSPARENT, "at {scale}");
        }
        let image = grille.drill(&look, CornerRadius::ZERO, 4.0);
        assert_eq!(
            image.pixels()[31 * image.resolution()[0] + 16],
            Ink::of(look.rim).pixel(),
            "under the lip, the rim catches the light"
        );
    }

    #[test]
    fn the_holes_cover_the_same_area_at_every_density() {
        let look = look("stage");
        let area = |scale: f32| {
            let image = Grille::WIDE.drill(&look, CornerRadius::ZERO, scale);
            let alpha: f32 = image.pixels().iter().map(|p| f32::from(p.a())).sum();
            alpha / 255.0 / (scale * scale)
        };
        let truth = area(4.0);
        for scale in [1.0, 1.37, 2.0, 3.0] {
            let error = (area(scale) - truth).abs() / truth;
            assert!(error < 0.01, "{error} at {scale}");
        }
    }

    #[test]
    fn the_insert_rounds_off_the_holes_in_its_corners() {
        let look = look("studio");
        let corners = CornerRadius {
            nw: 2,
            ne: 2,
            sw: 2,
            se: 10,
        };
        let alpha = |corners| {
            let image = Grille::WIDE.drill(&look, corners, 2.0);
            image.pixels()[141 * image.resolution()[0] + 1085].a()
        };
        assert!(alpha(CornerRadius::ZERO) > 0, "the last hole's rim");
        assert_eq!(alpha(corners), 0);
    }

    #[test]
    fn a_lit_led_is_a_lens_with_a_hot_core_in_a_fading_bloom() {
        let look = look("studio");
        for scale in [1.0, 2.0, 3.0] {
            let sprites = Sprites::at(scale, 1.0);
            let atlas = sprites.draw(&look, scale, 1.0);
            let side = sprites.side * PHASES;
            assert_eq!(atlas.resolution(), [side, 2 * side]);
            // At phase zero the LED's centre is the corner of pixel `half`;
            // a glowing one's is `side` lower.
            let at = |p: Vec2, glow: bool| {
                let q = Vec2::splat(sprites.half as f32) + p * scale;
                let y = q.y as usize + usize::from(glow) * side;
                atlas.pixels()[y * side + q.x as usize]
            };
            assert_eq!(at(CORE.0, false), Ink::of(look.core).pixel(), "at {scale}");
            assert_eq!(at(vec2(1.0, 0.5), false), Ink::of(look.led).pixel());
            let fade = [4.0, 5.0, 6.0, 7.0].map(|r| at(vec2(r, 0.0), false).a());
            assert!(fade.windows(2).all(|w| w[0] > w[1]), "{fade:?} at {scale}");
            assert!(fade[0] < 64, "{fade:?} at {scale}");
            // Glowing, the lens has no core and a tighter bloom.
            assert_eq!(at(CORE.0, true), Ink::of(look.led).pixel(), "at {scale}");
            let glow = [3.0, 4.0].map(|r| at(vec2(r, 0.0), true).a());
            assert!(glow[0] > glow[1], "{glow:?}");
            assert!(glow[1] < fade[0], "{glow:?} at {scale}");
        }
    }

    #[test]
    fn a_pulse_rings_out_from_the_middle_and_fades() {
        let grille = Grille::WIDE;
        let (middle, corner) = ((34, 4), (0, 0));
        let ring = |(col, row), age| grille.ring(col, row, age);
        assert!(ring(middle, 0.0) > 0.9, "it starts in the middle");
        assert_eq!(ring(corner, 0.0), 0.0);
        // Halfway, it lights a ring halfway out, at half its light.
        let half = grille.size().length() / 4.0;
        let on_it = (0..grille.cols)
            .map(|col| (col, 4))
            .find(|&(col, row)| {
                let off = (grille.hole(col, row) - grille.size() / 2.0).length() - half;
                off.abs() < grille.pitch / 2.0
            })
            .expect("a hole on the ring");
        assert!(
            (ring(on_it, 0.5) - 0.5).abs() < 0.02,
            "{}",
            ring(on_it, 0.5)
        );
        assert_eq!(ring(middle, 0.5), 0.0, "it has left the middle dark");
        // It fades out before it reaches the corners.
        assert!((0..100).all(|i| ring(corner, i as f32 / 100.0) == 0.0));
        for age in [-0.1, 1.0, 2.0] {
            assert_eq!(ring(middle, age), 0.0, "{age}");
        }
    }

    #[test]
    fn the_bloom_is_the_lens_blurred() {
        let bloom = Bloom::new(LENS, BLOOM);
        let centre = 1.0 - (-(LENS * LENS) / (2.0 * BLOOM * BLOOM)).exp();
        assert!(
            (bloom.at(0.0) - centre).abs() < 0.005 * centre,
            "{}",
            bloom.at(0.0)
        );
        let mass: f32 = (0..Bloom::STEPS)
            .map(|i| {
                let rho = (i as f32 + 0.5) * bloom.step;
                bloom.at(rho) * TAU * rho * bloom.step
            })
            .sum();
        let lens = PI * LENS * LENS;
        assert!(
            (mass - lens).abs() < 0.02 * lens,
            "a blur keeps the light: {mass}"
        );
    }

    #[test]
    fn an_led_lands_on_the_nearest_quarter_pixel() {
        let sprites = Sprites { half: 9, side: 19 };
        assert_eq!(sprites.stamp(10.3), (1.0, 1));
        assert_eq!(sprites.stamp(10.5), (1.0, 2));
        assert_eq!(sprites.stamp(10.9), (2.0, 0));
    }

    #[test]
    fn the_panel_redrills_once_the_density_settles() {
        let ctx = egui::Context::default();
        let mut panel = Panel::new(Grille::WIDE);
        let mut frame = |ppp: f32, theme: &str| {
            let mut input = egui::RawInput::default();
            let root = input.viewports.entry(egui::ViewportId::ROOT).or_default();
            root.native_pixels_per_point = Some(ppp);
            let look = look(theme);
            let mut output = ctx.run_ui(input, |ui| {
                let led = |col, row| {
                    if (col, row) == (3, 4) {
                        Led::On
                    } else {
                        Led::Off
                    }
                };
                panel.paint(ui.painter(), Pos2::ZERO, CornerRadius::ZERO, &look);
                panel.light(ui.painter(), Pos2::ZERO, led);
            });
            output.textures_delta.clear();
            let again = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            let built = panel.built.as_ref().expect("drilled on the first frame");
            let meshes = (output.shapes.iter())
                .filter(|s| matches!(&s.shape, egui::Shape::Mesh(m) if m.texture_id == built.leds.id() && m.vertices.len() == 4))
                .count();
            (built.scale, built.look.clone(), again.is_zero(), meshes)
        };
        let (scale, _, _, leds) = frame(2.0, "studio");
        assert_eq!((scale, leds), (2.0, 1), "one LED lit");
        let (scale, _, again, _) = frame(2.5, "studio");
        assert_eq!(
            (scale, again),
            (2.0, true),
            "the old one stretches, and a frame comes"
        );
        let (scale, ..) = frame(2.5, "studio");
        assert_eq!(scale, 2.5, "settled");
        let (_, _, again, _) = frame(2.5, "studio");
        assert!(!again, "and then it rests");
        let (_, stage, _, _) = frame(2.5, "stage");
        assert_eq!(stage, look("stage"), "a new look drills at once");
    }
}
