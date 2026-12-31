//! Reads a board's items: what each paints, and where.

use super::*;

/// The looks one paint-list item draws.
/// A paint list's items.
pub(super) fn items(root: &Value) -> Result<&[Value], Error> {
    (root.get("items").and_then(Value::as_array)).ok_or(Error::Item(0, "items"))
}

/// An item's box on the device.
pub(super) fn bounds(item: &Value) -> Rect {
    Rect::from_min_size(
        pos2(number(item, "x"), number(item, "y")),
        vec2(number(item, "w"), number(item, "h")),
    )
}

pub(super) fn looks(item: &Value, ramps: &mut Vec<Ramp>) -> Result<Vec<Look>, &'static str> {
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
    // size unless it asks to centre, and a legend moved up or down alone
    // starts where the design has it, beside its lamp.
    let cap = !fills.is_empty();
    let moved = item.get("transform").and_then(Value::as_str);
    let beside = moved.is_some_and(|t| t.starts_with("translate(0,"));
    let key = cap || (item.get("control").is_some() && !beside);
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

pub(super) fn label(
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
pub(super) fn face(font: &str) -> Option<Face> {
    match font {
        // The wordmark's faces: the app draws the wordmark itself.
        "Saira" | "ConfuMark" | "Confu" => Some(Face::Sans),
        "Martian" => Some(Face::Mono),
        "Doto" => Some(Face::Display),
        _ => None,
    }
}

/// A CSS length: points, or ems of `size`.
pub(super) fn length(text: &str, size: f32) -> Option<f32> {
    if let Some(em) = text.strip_suffix("em") {
        return Some(em.parse::<f32>().ok()? * size);
    }
    text.trim_end_matches("px").parse().ok()
}

/// A list of shadows, the first on top; a token's own list may stand in it.
pub(super) fn layers(list: Option<&Value>, scale: f32) -> Option<Vec<Layer>> {
    let mut all = Vec::new();
    for s in list.map_or(Some(&[][..]), Value::as_array)? {
        if s.as_array().is_some() {
            all.extend(layers(Some(s), scale)?);
            continue;
        }
        all.push(Layer {
            inset: matches!(s.get("inset"), Some(Value::Bool(true))),
            offset: [number(s, "x") * scale, number(s, "y") * scale],
            blur: number(s, "blur") * scale,
            spread: number(s, "spread") * scale,
            colour: Rgba::css(s.get("color")?.as_str()?)?,
        });
    }
    Some(all)
}

/// A fill over a box of `size`, its lengths in points `scale` times the
/// design's.
pub(super) fn fill(f: &Value, size: Vec2, scale: f32, ramps: &mut Vec<Ramp>) -> Option<Fill> {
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
pub(super) fn row(ramps: &mut Vec<Ramp>, ramp: Ramp) -> u16 {
    let at = ramps.iter().position(|r| *r == ramp);
    at.unwrap_or_else(|| {
        ramps.push(ramp);
        ramps.len() - 1
    }) as u16
}

/// A place along an axis of `size`: a percentage of it, or design points.
pub(super) fn place(v: &Value, size: f32, scale: f32) -> Option<f32> {
    match v {
        Value::String(s) => Some(s.strip_suffix('%')?.parse::<f32>().ok()? / 100.0 * size),
        v => Some(v.as_f64()? as f32 * scale),
    }
}

/// A gradient's stops, their places as fractions of `length` design
/// units, placed as CSS places those it leaves out.
pub(super) fn ramp(stops: &[Value], length: f32, repeat: bool) -> Option<Ramp> {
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
pub(super) fn hatch(ramp: &Ramp, length: f32) -> Option<Fill> {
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
pub(super) fn dots(stops: &[Value], tile: &str, at: Vec2, scale: f32) -> Option<Fill> {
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
pub(super) fn turn(transform: &str) -> f32 {
    transform
        .split("rotate(")
        .nth(1)
        .and_then(|r| r.split("deg)").next())
        .and_then(|d| d.trim().parse::<f32>().ok())
        .map_or(0.0, f32::to_radians)
}

/// The box that, turned by `turn` about its centre, has `bounds` as its
/// bounding box.
pub(super) fn unturned(bounds: Rect, turn: f32) -> Rect {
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

pub(super) fn number(v: &Value, key: &str) -> f32 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0) as f32
}
