//! The pads' painted faces: the sheen every pad wears, and the light of a
//! step, whose form tells what the step does.

use confu_song::{Project, Step, Track};
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::tokens::Rgba;
use egui::{
    Color32, ColorImage, Context, Rect, TextureHandle, TextureId, TextureOptions, Vec2, pos2, vec2,
};

use super::{CORNERS, mix};
/// The pads' faces are drawn at this many points a texel and filtered.
const TEXEL: f32 = 2.0;
/// Faces kept before the cache starts over: a few tracks' worth.
const FACES: usize = 32;

/// The sheen: a soft highlight from the upper left, to transparent at
/// [`SHEEN_END`] of its reach.
pub(super) const SHEEN_AT: [f32; 2] = [0.3, 0.14];
const SHEEN_REACH: [f32; 2] = [0.9, 0.7];
const SHEEN_END: f32 = 0.7;

/// The light behind a lit pad: from the track's colour whitened by
/// [`HOT`] where it is brightest to that colour [`CAP`] as bright, at
/// [`FAR`] of half the pad's diagonal; the colour itself lies along the
/// rim, [`RIM`] strong at half a [`RIM_WIDE`] from the edge.
pub(super) const HOT: f32 = 0.45;
pub(super) const CAP: f32 = 0.8;
const FAR: f32 = 0.78;
const RIM: f32 = 0.98;
const RIM_WIDE: f32 = 18.0;
/// The forms' sizes for a pad with this half diagonal: how far the arms of
/// the cross reach across and down, half the square's side, the circle's
/// radius, and how wide all three are softened.
const DIAGONAL: f32 = 107.41;
const ARM: f32 = 25.0;
const SQUARE: f32 = 21.0;
const CIRCLE: f32 = 29.0;
const SOFT: f32 = 6.0;
/// How much faster than the dot's their light falls.
const FALLS: f32 = 1.9;

/// What the light of a step looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    /// It plays on every loop.
    Dot,
    /// It plays on some loops only.
    Cross,
    /// It follows FILL.
    Square,
    /// Its pitch is locked.
    Circle,
}

/// The form of `step`, and its rule in words, if it has one.
pub(crate) fn rule(project: &Project, track: &Track, step: &Step) -> (Form, Option<String>) {
    let words = |text: Text| Some(text.name().to_owned());
    match step.condition {
        0 if project.pitch_lock(track, step).is_some() => (Form::Circle, words(Text::PitchLocked)),
        0 => (Form::Dot, None),
        1 => (Form::Square, words(Text::OnlyOnFill)),
        2 => (Form::Square, words(Text::NotOnFill)),
        3 => (Form::Cross, words(Text::OnlyFirstLoop)),
        4 => (Form::Cross, words(Text::NotFirstLoop)),
        code => {
            let loops = format!("{} of {}", code % 10, code / 10);
            (Form::Cross, Some(Text::PlaysOnLoop.with(loops)))
        }
    }
}

/// The pads' painted faces at their size: the sheen every pad wears, and
/// each light in each form.
#[derive(Default)]
pub struct Faces {
    size: Vec2,
    sheen: Option<(Rgba, TextureHandle)>,
    glows: Vec<((Rgba, Form), TextureHandle)>,
}

impl Faces {
    /// Starts over when the pads change size.
    pub(crate) fn fit(&mut self, size: Vec2) {
        if size != self.size {
            *self = Self {
                size,
                ..Self::default()
            };
        }
    }

    pub(super) fn sheen(&mut self, ctx: &Context, sheen: Rgba) -> TextureId {
        if self.sheen.as_ref().is_none_or(|s| s.0 != sheen) {
            let image = sheen_image(self.size, sheen);
            self.sheen = Some((
                sheen,
                ctx.load_texture("pad sheen", image, TextureOptions::LINEAR),
            ));
        }
        self.sheen
            .as_ref()
            .map_or(TextureId::default(), |s| s.1.id())
    }

    pub(super) fn glow(&mut self, ctx: &Context, track: Rgba, form: Form) -> TextureId {
        let key = (track, form);
        if let Some((_, handle)) = self.glows.iter().find(|g| g.0 == key) {
            return handle.id();
        }
        if self.glows.len() >= FACES {
            self.glows.clear();
        }
        let image = glow_image(self.size, track, form);
        let handle = ctx.load_texture("pad glow", image, TextureOptions::LINEAR);
        let id = handle.id();
        self.glows.push((key, handle));
        id
    }
}

/// How many texels a face of `size` has.
fn texels(size: Vec2) -> [usize; 2] {
    [size.x, size.y].map(|side| (side / TEXEL).ceil().max(1.0) as usize)
}

/// A face of `size` points, `texel` giving each texel's colour from its
/// place in the row of them and its centre in points.
fn face(size: Vec2, texel: impl Fn(usize, Vec2) -> Color32) -> ColorImage {
    let [w, h] = texels(size);
    let pixels = (0..w * h).map(|i| {
        let at = vec2((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
        texel(i, at * size / vec2(w as f32, h as f32))
    });
    ColorImage::new([w, h], pixels.collect())
}

/// The sheen: `sheen` at its centre fading to nothing.
pub(super) fn sheen_image(size: Vec2, sheen: Rgba) -> ColorImage {
    let centre = vec2(SHEEN_AT[0] * size.x, SHEEN_AT[1] * size.y);
    let reach = vec2(SHEEN_REACH[0] * size.x, SHEEN_REACH[1] * size.y);
    face(size, |_, at| {
        let d = (at - centre) / reach;
        let left = (1.0 - d.length() / SHEEN_END).max(0.0);
        let alpha = (f32::from(sheen.a) * left).round() as u8;
        Color32::from_rgba_unmultiplied(sheen.r, sheen.g, sheen.b, alpha)
    })
}

/// `track` at the strength of the light away from its form.
pub(super) fn cap(track: Rgba) -> Rgba {
    let black = Rgba {
        a: track.a,
        ..Rgba::hex(0)
    };
    mix(track, black, 1.0 - CAP)
}

/// A lit pad's glow in `track`'s colour and in `form`. Opaque: the pad's
/// opacity says how hard it plays.
pub(super) fn glow_image(size: Vec2, track: Rgba, form: Form) -> ColorImage {
    let (cap, hot) = (cap(track), mix(track, Rgba::hex(0xff_ff_ff_ff), HOT));
    let pad = Rect::from_min_size(pos2(0.0, 0.0), size);
    let light = light(size, form);
    face(size, |i, at| {
        let edge = paint::depth(pad, CORNERS, at.to_pos2());
        let rim = RIM * (0.5 - edge / RIM_WIDE).clamp(0.0, 0.5);
        let c = mix(mix(cap, hot, light[i]), track, rim);
        Color32::from_rgb(c.r, c.g, c.b)
    })
}

/// How far each texel of a pad is from the cap's colour to the hot one, in
/// `form`. Every form gives as much light in all as the dot.
pub(super) fn light(size: Vec2, form: Form) -> Vec<f32> {
    let [w, h] = texels(size);
    let half = size.length() / 2.0;
    let far = FAR * half;
    let scale = half / DIAGONAL;
    let from_middle = |x: usize, y: usize, pad: usize| {
        let at = vec2(x as f32 + 0.5 - pad as f32, y as f32 + 0.5 - pad as f32);
        at * size / vec2(w as f32, h as f32) - size / 2.0
    };
    let dot: Vec<f32> = (0..w * h)
        .map(|i| (1.0 - from_middle(i % w, i / w, 0).length() / far).max(0.0))
        .collect();
    let away = |at: Vec2| match form {
        Form::Dot => at.length(),
        // The four arms are alike: only the one down to the right counts.
        Form::Cross => {
            let at = at.abs();
            let along = ((at.x + at.y) / 2.0).min(ARM * scale);
            (at - Vec2::splat(along)).length()
        }
        Form::Square => (at.abs() - Vec2::splat(SQUARE * scale))
            .max(Vec2::ZERO)
            .length(),
        Form::Circle => (at.length() - CIRCLE * scale).abs(),
    };
    if form == Form::Dot {
        return dot;
    }
    // The light goes on past the pad's edges, so the softening sees it.
    let soft = SOFT * scale / TEXEL;
    let pad = (3.0 * soft).ceil() as usize;
    let (wide, high) = (w + 2 * pad, h + 2 * pad);
    let sharp: Vec<f32> = (0..wide * high)
        .map(|i| 1.0 - FALLS * away(from_middle(i % wide, i / wide, pad)) / far)
        .collect();
    let mut bell: Vec<f32> = (0..=2 * pad)
        .map(|k| (-0.5 * ((k as f32 - pad as f32) / soft).powi(2)).exp())
        .collect();
    let all: f32 = bell.iter().sum();
    bell.iter_mut().for_each(|k| *k /= all);
    let blend = |of: &[f32], from: usize, step: usize| -> f32 {
        let along = of.iter().skip(from).step_by(step);
        along.zip(&bell).map(|(v, k)| v * k).sum()
    };
    let across: Vec<f32> = (0..w * high)
        .map(|i| blend(&sharp, i / w * wide + i % w, 1))
        .collect();
    let mut soft: Vec<f32> = (0..w * h).map(|i| blend(&across, i, w)).collect();
    // One number on every texel evens the light out with the dot's.
    let want: f32 = dot.iter().sum();
    let (mut low, mut high) = (-2.0_f32, 2.0_f32);
    for _ in 0..24 {
        let add = (low + high) / 2.0;
        let sum: f32 = soft.iter().map(|v| (v + add).clamp(0.0, 1.0)).sum();
        if sum < want { low = add } else { high = add }
    }
    (soft.iter_mut()).for_each(|v| *v = (*v + low).clamp(0.0, 1.0));
    soft
}
