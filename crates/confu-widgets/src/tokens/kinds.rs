//! How each kind of token's value reads and scales.

use super::*;

/// A token's kind: how its value reads.
pub(super) trait Kind {
    type Out;
    fn read(text: &str) -> Option<Self::Out>;
    /// Scales `value` by `k` where it is a length.
    fn scale(_value: &mut Self::Out, _k: f32) {}
    /// `value` where it is a colour.
    fn rgba(_value: &Self::Out) -> Option<Rgba> {
        None
    }
    /// `value` where it is a colour, to change it.
    fn rgba_mut(_value: &mut Self::Out) -> Option<&mut Rgba> {
        None
    }
    /// `value` where it is a shadow.
    fn layers(_value: &Self::Out) -> Option<&[Layer]> {
        None
    }
}

pub(super) struct Colour;
pub(super) struct Shadow;
pub(super) struct Length;
pub(super) struct Number;
pub(super) struct Em;
pub(super) struct Duration;
pub(super) struct Curve;
pub(super) struct Fonts;
pub(super) struct Edges;

impl Kind for Colour {
    type Out = Rgba;
    fn rgba(value: &Rgba) -> Option<Rgba> {
        Some(*value)
    }
    fn rgba_mut(value: &mut Rgba) -> Option<&mut Rgba> {
        Some(value)
    }
    fn read(text: &str) -> Option<Rgba> {
        let digits = (text.strip_prefix('#')?.chars())
            .map(|c| c.to_digit(16))
            .collect::<Option<Vec<u32>>>()?;
        // Each digit is 0 to 15, so every channel fits in a byte.
        let channel = |i: usize| match digits.len() {
            3 | 4 => Some((digits[i] * 17) as u8),
            6 | 8 => Some((digits[2 * i] * 16 + digits[2 * i + 1]) as u8),
            _ => None,
        };
        let alpha = match digits.len() {
            3 | 6 => Some(255),
            _ => channel(3),
        };
        Some(Rgba {
            r: channel(0)?,
            g: channel(1)?,
            b: channel(2)?,
            a: alpha?,
        })
    }
}

impl Kind for Length {
    type Out = f32;
    fn read(text: &str) -> Option<f32> {
        match text.strip_suffix("px") {
            Some(n) => number(n),
            None => (number(text)? == 0.0).then_some(0.0),
        }
    }
    fn scale(value: &mut f32, k: f32) {
        *value *= k;
    }
}

impl Kind for Number {
    type Out = f32;
    fn read(text: &str) -> Option<f32> {
        number(text)
    }
}

impl Kind for Em {
    type Out = f32;
    fn read(text: &str) -> Option<f32> {
        number(text.strip_suffix("em")?)
    }
}

impl Kind for Duration {
    type Out = f32;
    fn read(text: &str) -> Option<f32> {
        match text.strip_suffix("ms") {
            Some(ms) => Some(number(ms)? / 1000.0),
            None => number(text.strip_suffix('s')?),
        }
    }
}

impl Kind for Curve {
    type Out = Ease;
    fn read(text: &str) -> Option<Ease> {
        let args = text.strip_prefix("cubic-bezier(")?.strip_suffix(')')?;
        let n = args
            .split(',')
            .map(|a| number(a.trim()))
            .collect::<Option<Vec<_>>>()?;
        let [x1, y1, x2, y2] = n[..] else { return None };
        ((0.0..=1.0).contains(&x1) && (0.0..=1.0).contains(&x2)).then_some(Ease {
            p1: [x1, y1],
            p2: [x2, y2],
        })
    }
}

impl Kind for Fonts {
    type Out = Vec<String>;
    fn read(text: &str) -> Option<Vec<String>> {
        let names = split(text, ',')
            .map(|name| {
                let name = name.trim();
                let quoted = name
                    .strip_prefix('"')
                    .and_then(|n| n.strip_suffix('"'))
                    .or_else(|| name.strip_prefix('\'').and_then(|n| n.strip_suffix('\'')));
                quoted.unwrap_or(name).to_owned()
            })
            .collect::<Vec<_>>();
        names.iter().all(|n| !n.is_empty()).then_some(names)
    }
}

impl Kind for Shadow {
    type Out = Vec<Layer>;
    fn layers(value: &Vec<Layer>) -> Option<&[Layer]> {
        Some(value)
    }
    fn read(text: &str) -> Option<Vec<Layer>> {
        if text == "none" {
            return Some(Vec::new());
        }
        split(text, ',')
            .map(|layer| {
                // `inset`, the colour and the lengths come in any order,
                // the lengths together.
                let (mut inset, mut colour) = (false, None);
                let (mut n, mut first) = (Vec::new(), None);
                for (i, word) in layer.split_whitespace().enumerate() {
                    if word == "inset" && !inset {
                        inset = true;
                    } else if word.starts_with('#') && colour.is_none() {
                        colour = Some(Colour::read(word)?);
                    } else {
                        let first = *first.get_or_insert(i);
                        (first + n.len() == i).then_some(())?;
                        n.push(Length::read(word)?);
                    }
                }
                let colour = colour?;
                let (offset, blur, spread) = match n[..] {
                    [x, y] => ([x, y], 0.0, 0.0),
                    [x, y, blur] => ([x, y], blur, 0.0),
                    [x, y, blur, spread] => ([x, y], blur, spread),
                    _ => return None,
                };
                (blur >= 0.0).then_some(Layer {
                    inset,
                    offset,
                    blur,
                    spread,
                    colour,
                })
            })
            .collect()
    }
    fn scale(value: &mut Vec<Layer>, k: f32) {
        for layer in value {
            layer.offset = layer.offset.map(|n| n * k);
            layer.blur *= k;
            layer.spread *= k;
        }
    }
}

impl Kind for Edges {
    type Out = [f32; 4];
    fn read(text: &str) -> Option<[f32; 4]> {
        let n = text
            .split_whitespace()
            .map(Length::read)
            .collect::<Option<Vec<_>>>()?;
        // Top, right, bottom, left, each side repeating the one across.
        match n[..] {
            [all] => Some([all; 4]),
            [y, x] => Some([y, x, y, x]),
            [top, x, bottom] => Some([top, x, bottom, x]),
            [top, right, bottom, left] => Some([top, right, bottom, left]),
            _ => None,
        }
    }
    fn scale(value: &mut [f32; 4], k: f32) {
        *value = value.map(|n| n * k);
    }
}

pub(super) fn number(text: &str) -> Option<f32> {
    let ok = !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'.' || b == b'-');
    ok.then(|| text.parse().ok())
        .flatten()
        .filter(|n: &f32| n.is_finite())
}

/// `text` split at `sep` where it is outside brackets and quotes.
pub(super) fn split(text: &str, sep: char) -> impl Iterator<Item = &str> {
    let mut depth = 0i32;
    let mut quote = None;
    let mut start = 0;
    let mut parts = Vec::new();
    for (i, c) in text.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth -= 1,
            (None, c) if c == sep && depth == 0 => {
                parts.push(&text[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts.into_iter()
}
