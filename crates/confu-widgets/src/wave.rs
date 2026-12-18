//! Waveform strips: a track's peaks drawn by Rust into textures.
//!
//! A screen column is one texture row, so painting it is a few run fills.
//! A strip keeps a ring of rows around its view: while the track plays only
//! the new columns are painted and uploaded, and the view moves by texture
//! coordinates in whole device pixels, so it stays sharp. Rows go in tiles
//! of at most [`TILE`], the size WebGL2 guarantees.

use std::cmp::Ordering;
use std::ops::Range;

use confu_media::wave::{COLUMNS_PER_SECOND, Column, Wave};
use egui::epaint::Vertex;
use egui::{
    Color32, ColorImage, Context, Mesh, Painter, Rect, Shape, TextureHandle, TextureOptions, pos2,
};

pub use confu_media::wave::TILE;

/// Columns painted past each side of the view, so playing paints in batches.
const MARGIN: i64 = 64;

/// How a column is coloured, mirrored about the strip's middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    /// Low, mid and high peaks, painted back to front and blended.
    Bands([Color32; 3]),
    /// The whole signal's peak in one colour.
    One(Color32),
}

impl Look {
    /// Paints `column` across `row`; an odd row's last pixel stays clear.
    pub fn paint(self, column: Column, row: &mut [Color32]) {
        Shades::new(self).paint(column, row);
    }
}

/// A look's colours, with every blend of fully covering layers made once.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shades {
    look: Look,
    colours: [Color32; 3],
    layers: usize,
    /// By the set of layers covering a pixel, one bit a layer.
    full: [Color32; 8],
}

impl Shades {
    fn new(look: Look) -> Self {
        let (colours, layers) = match look {
            Look::Bands(c) => (c, 3),
            Look::One(c) => ([c; 3], 1),
        };
        let full = std::array::from_fn(|set| {
            (0..layers)
                .filter(|i| set >> i & 1 == 1)
                .fold(Color32::TRANSPARENT, |under, i| under.blend(colours[i]))
        });
        Self {
            look,
            colours,
            layers,
            full,
        }
    }

    fn paint(&self, column: Column, row: &mut [Color32]) {
        let (half, n) = (row.len() / 2, self.layers);
        let peaks = match self.look {
            Look::Bands(_) => [column.low, column.mid, column.high],
            Look::One(_) => [column.all; 3],
        };
        // Each layer's reach from the middle in 256ths of a pixel: the
        // whole pixels it covers, and how much of the next.
        let reach = peaks.map(|p| u32::from(p) * half as u32 * 256 / 255);
        let whole = reach.map(|r| (r >> 8) as usize);
        let covering = |d: usize| {
            (0..n)
                .filter(|&i| whole[i] > d)
                .fold(0, |set, i| set | 1 << i)
        };
        // Spans where every layer covers fully or not at all, each layer's
        // edge pixel between them.
        let mut ends = whole;
        ends[..n].sort_unstable();
        let mut d = 0;
        for &e in ends[..n].iter().chain([&half]) {
            if e > d {
                let c = self.full[covering(d)];
                row[half + d..half + e].fill(c);
                row[half - e..half - d].fill(c);
                d = e;
            }
            if e == d && d < half {
                let c = (0..n).fold(Color32::TRANSPARENT, |under, i| match whole[i].cmp(&d) {
                    Ordering::Greater => under.blend(self.colours[i]),
                    Ordering::Equal => {
                        under.blend(self.colours[i].gamma_multiply_u8(reach[i] as u8))
                    }
                    Ordering::Less => under,
                });
                (row[half + d], row[half - 1 - d]) = (c, c);
                d += 1;
            }
        }
        row[half * 2..].fill(Color32::TRANSPARENT);
    }
}

/// The peaks under one device pixel `px` seconds wide, the `g`th from the
/// track's start: the coarsest level with a column or more a pixel.
fn column(wave: &Wave, g: i64, px: f64) -> Column {
    let levels = wave.levels();
    let mut per = px * f64::from(COLUMNS_PER_SECOND);
    let k = if per >= 1.0 {
        (per as u64).ilog2() as usize
    } else {
        0
    }
    .min(levels.len() - 1);
    per /= f64::from(1u32 << k);
    let level = &levels[k];
    let a = (g as f64 * per).floor();
    let b = ((g + 1) as f64 * per).floor().max(a + 1.0);
    let (a, b) = (a.max(0.0) as usize, (b.max(0.0) as usize).min(level.len()));
    level
        .get(a..b)
        .unwrap_or_default()
        .iter()
        .fold(Column::default(), |m, &c| m.max(c))
}

/// Splits global columns into runs that neither wrap the ring nor leave a
/// tile: (first column, ring row, columns).
fn runs(range: Range<i64>, ring: i64) -> impl Iterator<Item = (i64, usize, usize)> {
    let mut g = range.start;
    std::iter::from_fn(move || {
        (g < range.end).then(|| {
            let row = g.rem_euclid(ring);
            let tile = TILE as i64;
            let n = (range.end - g).min(((row / tile + 1) * tile).min(ring) - row);
            g += n;
            (g - n, row as usize, n as usize)
        })
    })
}

/// A waveform drawn into a ring of texture rows.
pub struct Strip {
    shades: Shades,
    tiles: Vec<TextureHandle>,
    /// Device pixels across the wave: a row's length.
    across: usize,
    /// Rows in the ring.
    ring: i64,
    /// Seconds a device pixel.
    px: f64,
    /// The columns the ring holds.
    held: Range<i64>,
    /// The wave's columns when they were painted.
    columns: usize,
    scratch: Vec<Color32>,
    painted: usize,
}

impl Strip {
    /// An empty strip that paints with `look`.
    pub fn new(look: Look) -> Self {
        Self {
            shades: Shades::new(look),
            tiles: Vec::new(),
            across: 0,
            ring: 0,
            px: 0.0,
            held: 0..0,
            columns: 0,
            scratch: Vec::new(),
            painted: 0,
        }
    }

    /// Columns painted so far, for tests and the frame stats.
    pub fn painted(&self) -> usize {
        self.painted
    }

    /// Paints again on the next frame: a different track of as many
    /// columns. A track still being analysed repaints as it grows.
    pub fn clear(&mut self) {
        self.held = 0..0;
    }

    /// Paints with `look` from the next frame.
    pub fn set_look(&mut self, look: Look) {
        if look != self.shades.look {
            self.shades = Shades::new(look);
            self.held = 0..0;
        }
    }

    /// Draws `wave` into `rect`, `seconds` across from `from` seconds at
    /// its left edge, the columns on whole device pixels.
    pub fn show(&mut self, painter: &Painter, rect: Rect, wave: &Wave, from: f64, seconds: f64) {
        let ppp = painter.pixels_per_point();
        let [x0, x1, y0, y1] =
            [rect.min.x, rect.max.x, rect.min.y, rect.max.y].map(|v| (v * ppp).round());
        let (width, across) = ((x1 - x0) as i64, (y1 - y0) as usize);
        let spans = seconds.is_finite() && seconds > 0.0;
        if width <= 0 || across == 0 || !spans {
            return;
        }
        let px = seconds / width as f64;
        let ring = width + 2 * MARGIN;
        if (across, ring) != (self.across, self.ring) {
            self.tiles.clear();
            (self.across, self.ring) = (across, ring);
            self.held = 0..0;
        }
        let columns = wave.levels()[0].len();
        if (px, columns) != (self.px, self.columns) {
            (self.px, self.columns) = (px, columns);
            self.held = 0..0;
        }
        let start = (from / px).round() as i64;
        let view = start..start + width;
        if view.start < self.held.start || self.held.end < view.end {
            self.fill(painter.ctx(), wave, view.start - MARGIN..view.end + MARGIN);
        }
        let mut meshes: Vec<Mesh> = self
            .tiles
            .iter()
            .map(|t| Mesh::with_texture(t.id()))
            .collect();
        for (g, row, n) in runs(view, ring) {
            let tile = row / TILE;
            let rows = self.rows(tile) as f32;
            let left = x0 + (g - start) as f32;
            let at = |x: f32, y: f32| pos2(x / ppp, y / ppp);
            let v = (row - tile * TILE) as f32 / rows;
            // Texture rows run across the screen; a row's pixels run down.
            let mesh = &mut meshes[tile];
            let i = mesh.vertices.len() as u32;
            let v1 = v + n as f32 / rows;
            for (pos, uv) in [
                (at(left, y0), pos2(0.0, v)),
                (at(left + n as f32, y0), pos2(0.0, v1)),
                (at(left, y1), pos2(1.0, v)),
                (at(left + n as f32, y1), pos2(1.0, v1)),
            ] {
                mesh.vertices.push(Vertex {
                    pos,
                    uv,
                    color: Color32::WHITE,
                });
            }
            mesh.add_triangle(i, i + 1, i + 2);
            mesh.add_triangle(i + 2, i + 1, i + 3);
        }
        for mesh in meshes.into_iter().filter(|m| !m.is_empty()) {
            painter.add(Shape::mesh(mesh));
        }
    }

    /// Rows in tile `tile`.
    fn rows(&self, tile: usize) -> usize {
        (self.ring as usize - tile * TILE).min(TILE)
    }

    /// Paints and uploads the columns of `next` the ring lacks.
    fn fill(&mut self, ctx: &Context, wave: &Wave, next: Range<i64>) {
        let held = std::mem::replace(&mut self.held, next.clone());
        let lacking = if held.is_empty() || held.end <= next.start || next.end <= held.start {
            [next.clone(), 0..0]
        } else {
            [next.start..held.start, held.end..next.end]
        };
        if self.tiles.is_empty() {
            let tiles = (self.ring as usize).div_ceil(TILE);
            self.tiles = (0..tiles)
                .map(|t| {
                    let blank =
                        ColorImage::filled([self.across, self.rows(t)], Color32::TRANSPARENT);
                    ctx.load_texture("wave", blank, TextureOptions::NEAREST)
                })
                .collect();
        }
        for range in lacking {
            for (g, row, n) in runs(range, self.ring) {
                let tile = row / TILE;
                self.scratch.resize(n * self.across, Color32::TRANSPARENT);
                for (i, out) in self.scratch.chunks_exact_mut(self.across).enumerate() {
                    self.shades.paint(column(wave, g + i as i64, self.px), out);
                }
                let image = ColorImage::new([self.across, n], std::mem::take(&mut self.scratch));
                self.tiles[tile].set_partial(
                    [0, row - tile * TILE],
                    image,
                    TextureOptions::NEAREST,
                );
                self.painted += n;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_media::wave::Analyser;
    use egui::epaint::ImageDelta;
    use egui::{ImageData, RawInput, TextureId, pos2, vec2};
    use std::collections::HashMap;

    const LOOK: Look = Look::Bands([
        Color32::from_rgba_premultiplied(0, 40, 120, 200),
        Color32::from_rgba_premultiplied(120, 80, 0, 160),
        Color32::from_rgb(240, 240, 240),
    ]);

    /// Ten seconds of a beat with a bright hat, 48 kHz mono.
    fn track() -> Wave {
        let rate = 48_000;
        let samples: Vec<f32> = (0..rate * 10)
            .map(|i| {
                let beat = (i % (rate / 2)) as f32 / rate as f32;
                let kick =
                    (beat * 60.0 * std::f32::consts::TAU).sin() * (1.0 - beat * 8.0).max(0.0);
                let hat = if i % 3 == 0 { 0.2 } else { -0.1 } * (i % (rate / 4) < 800) as u8 as f32;
                kick + hat
            })
            .collect();
        let mut a = Analyser::new(rate as u32, 1);
        a.push(&samples);
        a.finish()
    }

    /// The textures as the page holds them after each frame's deltas.
    #[derive(Default)]
    struct Gpu(HashMap<TextureId, ColorImage>);

    impl Gpu {
        fn apply(&mut self, set: impl IntoIterator<Item = (TextureId, ImageDelta)>) {
            for (id, delta) in set {
                let ImageData::Color(image) = delta.image;
                match delta.pos {
                    None => {
                        self.0.insert(id, (*image).clone());
                    }
                    Some([x, y]) => {
                        let held = self.0.get_mut(&id).expect("a partial goes to a texture");
                        let w = held.width();
                        for (r, row) in image.pixels().chunks_exact(image.width()).enumerate() {
                            held.pixels_mut()[(y + r) * w + x..][..row.len()].copy_from_slice(row);
                        }
                    }
                }
            }
        }
    }

    /// Runs a frame showing `strip` and returns the meshes it drew.
    fn frame(
        ctx: &Context,
        gpu: &mut Gpu,
        strip: &mut Strip,
        wave: &Wave,
        from: f64,
        seconds: f64,
    ) -> Vec<Mesh> {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 200.0))),
            ..Default::default()
        };
        let rect = Rect::from_min_size(pos2(10.25, 20.0), vec2(462.0, 60.0));
        let mut out = ctx.run_ui(input, |ui| {
            strip.show(ui.painter(), rect, wave, from, seconds)
        });
        gpu.apply(
            (out.textures_delta.set.iter()).flat_map(|(id, d)| d.iter().map(|d| (*id, d.clone()))),
        );
        out.textures_delta.clear();
        std::mem::take(&mut out.shapes)
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Mesh(m) => Some((*m).clone()),
                _ => None,
            })
            .collect()
    }

    /// Every device pixel drawn shows the column it should, read back
    /// through the mesh's texture coordinates.
    fn check(gpu: &Gpu, meshes: &[Mesh], wave: &Wave, from: f64, seconds: f64, ppp: f32) {
        let px = seconds / f64::from((462.0 * ppp).round());
        let start = (from / px).round() as i64;
        let x0 = (10.25 * ppp).round();
        let mut drawn = 0;
        for mesh in meshes {
            let image = &gpu.0[&mesh.texture_id];
            let [w, h] = image.resolution();
            for q in mesh.vertices.chunks_exact(4) {
                let (left, right) = (q[0].pos.x * ppp, q[1].pos.x * ppp);
                for x in (left.round() as i64)..(right.round() as i64) {
                    let t = (x as f32 + 0.5 - left) / (right - left);
                    let row = ((q[0].uv.y + t * (q[1].uv.y - q[0].uv.y)) * h as f32) as usize;
                    let mut want = vec![Color32::TRANSPARENT; w];
                    LOOK.paint(column(wave, start + x - x0 as i64, px), &mut want);
                    assert_eq!(
                        &image.pixels()[row * w..][..w],
                        &want[..],
                        "column at x {x}"
                    );
                    drawn += 1;
                }
            }
        }
        assert_eq!(drawn, (462.0 * ppp).round() as i64, "every pixel once");
    }

    #[test]
    fn wave_strip_scrolls_painting_only_new_columns() {
        let wave = track();
        // Five points a pixel needs two tiles.
        for ppp in [1.0, 2.0, 5.0] {
            let (ctx, mut gpu) = (Context::default(), Gpu::default());
            ctx.set_pixels_per_point(ppp);
            let mut strip = Strip::new(LOOK);
            // Four seconds across, playing at 60 Hz from before the start to past the end.
            let mut from = -1.0;
            frame(&ctx, &mut gpu, &mut strip, &wave, from, 4.0);
            assert_eq!(ctx.pixels_per_point(), ppp);
            let width = (462.0 * ppp).round();
            let first = strip.painted();
            assert_eq!(first as f32, width + 2.0 * MARGIN as f32);
            for _ in 0..660 {
                from += 1.0 / 60.0;
                let meshes = frame(&ctx, &mut gpu, &mut strip, &wave, from, 4.0);
                check(&gpu, &meshes, &wave, from, 4.0, ppp);
            }
            let px = 4.0 / f64::from(width);
            let moved = ((from / px).round() - (-1.0 / px).round()) as usize;
            assert!(
                strip.painted() - first <= moved,
                "{} for {moved}",
                strip.painted() - first
            );
            // A zoom paints the view again, and so does a jump.
            for (from, seconds) in [(2.5, 8.0), (7.0, 8.0), (-3.0, 0.5)] {
                let meshes = frame(&ctx, &mut gpu, &mut strip, &wave, from, seconds);
                check(&gpu, &meshes, &wave, from, seconds, ppp);
            }
            // A track still being analysed, then whole again.
            let part = Wave::new(wave.levels()[0][..1_000].to_vec());
            for wave in [&part, &wave] {
                let meshes = frame(&ctx, &mut gpu, &mut strip, wave, 1.0, 4.0);
                check(&gpu, &meshes, wave, 1.0, 4.0, ppp);
            }
        }
    }

    #[test]
    fn wave_look_paints_bands_mirrored_back_to_front() {
        let [low, mid, high] = match LOOK {
            Look::Bands(c) => c,
            Look::One(_) => unreachable!(),
        };
        let mut row = [Color32::RED; 21];
        let c = |low, mid, high, all| Column {
            low,
            mid,
            high,
            all,
        };
        LOOK.paint(c(255, 102, 0, 9), &mut row);
        // Half is ten pixels: the low band fills it, the mid four on top.
        for d in 0..10 {
            assert_eq!(row[9 - d], row[10 + d], "mirrored at {d}");
            let want = if d < 4 { low.blend(mid) } else { low };
            assert_eq!(row[10 + d], want, "at {d}");
        }
        assert_eq!(row[20], Color32::TRANSPARENT, "an odd row's last pixel");
        // An edge pixel is covered by the peak's fraction; past it, nothing.
        LOOK.paint(c(0, 0, 64, 0), &mut row);
        let reach = 64.0 / 255.0 * 10.0;
        assert_eq!(row[10], high);
        assert_eq!(
            row[12],
            Color32::TRANSPARENT.blend(high.gamma_multiply(reach - 2.0))
        );
        assert_eq!(row[13], Color32::TRANSPARENT);
        // One colour reads the whole signal.
        Look::One(high).paint(c(255, 255, 255, 51), &mut row);
        assert_eq!(&row[10..12], &[high; 2]);
        assert_eq!(row[12], Color32::TRANSPARENT);
    }

    /// `pattern.F4`'s floor: how much slower the floor device runs the
    /// interface than this test runs natively. Provisional, as in the app's
    /// budget tests; the spike measures it.
    const FLOOR_SLOWER: f64 = 8.0;

    #[test]
    fn wave_strips_for_four_decks_fit_the_floor_frame() {
        let wave = track();
        let ctx = Context::default();
        ctx.set_pixels_per_point(2.0);
        // Four decks, each a zoomed and an overview strip, full width at two pixels a point.
        let mut strips: Vec<Strip> = (0..8).map(|_| Strip::new(LOOK)).collect();
        let input = || RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(924.0, 381.0))),
            ..Default::default()
        };
        let mut times = |from: &dyn Fn(usize) -> (f64, f64)| {
            let mut ms: Vec<f64> = (0..31)
                .map(|i| {
                    let took = std::time::Instant::now();
                    let mut out = ctx.run_ui(input(), |ui| {
                        for (n, strip) in strips.iter_mut().enumerate() {
                            let rect =
                                Rect::from_min_size(pos2(0.0, n as f32 * 40.0), vec2(924.0, 40.0));
                            let (at, seconds) = from(i + n);
                            strip.show(ui.painter(), rect, &wave, at, seconds);
                        }
                    });
                    out.textures_delta.clear();
                    took.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            ms.sort_by(f64::total_cmp);
            ms[ms.len() / 2]
        };
        // Every frame a new zoom, so every strip paints its whole view.
        let opening = times(&|i| (1.0, if i % 2 == 0 { 4.0 } else { 8.0 }));
        // One deck's zoom steps while the others play.
        let zooming = times(&|i| match i % 8 {
            0 => (1.0, if i % 16 == 0 { 4.0 } else { 8.0 }),
            _ => (1.0 + i as f64 / 60.0, 4.0),
        });
        // Playing: each strip moves a 60 Hz frame on.
        let playing = times(&|i| (1.0 + i as f64 / 60.0, 4.0));
        std::println!(
            "wave strips: opening {opening:.3}, zooming {zooming:.3}, playing {playing:.3} ms"
        );
        // Opening may drop a frame; a zoom step or playing may not.
        let frame = 1000.0 / 60.0;
        assert!(opening * FLOOR_SLOWER < frame, "opening {opening:.3} ms");
        assert!(
            zooming * FLOOR_SLOWER < frame / 4.0,
            "zooming {zooming:.3} ms"
        );
        assert!(
            playing * FLOOR_SLOWER < frame / 8.0,
            "playing {playing:.3} ms"
        );
    }
}
