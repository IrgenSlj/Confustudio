//! Reads a design export that holds both looks in one file and names its
//! colours, and writes each look out as the board's paint list: colours as
//! `#hex`, lengths and stops as CSS writes them, and only what it draws.

use confu_json::Value;
use confu_widgets::board::hex;
use confu_widgets::tokens::Rgba;

/// The tokens each look gives, read from the export's `tokens.css`.
pub struct Css {
    looks: [Vec<(String, Rgba)>; 2],
}

impl Css {
    /// Reads `css`: the studio block, then the stage block, which names
    /// only what it changes.
    pub fn read(css: &str) -> Result<Self, String> {
        let block = |at: usize| -> Vec<(String, Rgba)> {
            let body = css[at..].split_once('{').map_or("", |(_, b)| b);
            let body = body.split_once('}').map_or("", |(b, _)| b);
            (body.lines())
                .filter_map(|l| {
                    let (name, value) = l.trim().strip_prefix("--")?.split_once(':')?;
                    let value = value.split(';').next()?.trim();
                    Some((name.to_owned(), Rgba::css(value)?))
                })
                .collect()
        };
        let place = |theme: &str| {
            css.find(&format!("[data-theme=\"{theme}\"]"))
                .ok_or(format!("no {theme} tokens"))
        };
        Ok(Self {
            looks: [block(place("studio")?), block(place("stage")?)],
        })
    }

    fn token(&self, look: usize, name: &str) -> Result<Rgba, String> {
        let own = |l: usize| self.looks[l].iter().find(|(n, _)| n == name);
        (own(look).or_else(|| own(0)))
            .map(|(_, c)| *c)
            .ok_or(format!("no token {name}"))
    }

    /// `text` as a colour of `look`: a token, a mix of two, or `#hex`.
    fn colour(&self, look: usize, text: &str) -> Result<Rgba, String> {
        let text = text.trim();
        if let Some(name) = text
            .strip_prefix("var(--")
            .and_then(|t| t.strip_suffix(')'))
        {
            return self.token(look, name);
        }
        let mix = text.strip_prefix("color-mix(in oklab,");
        if let Some((a, b)) = mix.and_then(|t| t.strip_suffix(')')?.split_once(',')) {
            let (a, share) = a.trim().rsplit_once(' ').ok_or(format!("mix {text}"))?;
            let share = (share.strip_suffix('%'))
                .and_then(|s| s.parse::<f64>().ok())
                .ok_or(format!("mix {text}"))?;
            let (a, b) = (self.colour(look, a)?, self.colour(look, b)?);
            return Ok(mixed(a, b, share / 100.0));
        }
        Rgba::css(text).ok_or(format!("colour {text}"))
    }

    /// `markup` with each token written out.
    fn markup(&self, look: usize, markup: &str) -> Result<String, String> {
        let mut out = String::new();
        let mut rest = markup;
        while let Some((before, after)) = rest.split_once("var(--") {
            let (name, after) = after.split_once(')').ok_or("markup")?;
            out.push_str(before);
            hex(&mut out, self.token(look, name)?);
            rest = after;
        }
        out.push_str(rest);
        Ok(out)
    }

    /// `v` as the paint list writes it in `look`.
    pub fn plain(&self, look: usize, v: &Value) -> Result<Value, String> {
        Ok(match v {
            Value::Array(list) => Value::Array(
                (list.iter())
                    .map(|v| self.plain(look, v))
                    .collect::<Result<_, _>>()?,
            ),
            Value::Object(fields) => {
                let alpha = v.get("alpha").and_then(Value::as_f64);
                let mut out = Vec::new();
                for (key, value) in fields {
                    if let Some(value) = self.field(look, (key, value), alpha)? {
                        out.push((key.clone(), value));
                    }
                }
                Value::Object(out)
            }
            v => v.clone(),
        })
    }

    /// The field `key` of an item, or none if it draws nothing.
    fn field(
        &self,
        look: usize,
        (key, value): (&str, &Value),
        alpha: Option<f64>,
    ) -> Result<Option<Value>, String> {
        let percent = |v: &Value| match v.as_f64() {
            Some(n) => Value::String(format!("{}%", (n * 1e4).round() / 1e2)),
            None => v.clone(),
        };
        let bare = matches!(value, Value::Null)
            || (value.as_array()).is_some_and(|a| a.iter().all(|v| v.as_f64() == Some(0.0)));
        Ok(match (key, value) {
            // A stop without a place keeps its empty list.
            ("pos" | "at", Value::Array(at)) => {
                Some(Value::Array(at.iter().map(percent).collect()))
            }
            _ if bare => None,
            // What the board works out itself, or only people read.
            ("i" | "shadow_token" | "box" | "alpha" | "weight", _) => None,
            ("case", Value::String(s)) if s == "as-written" => None,
            ("color", Value::String(text)) => {
                let mut c = self.colour(look, text)?;
                c.a = (f64::from(c.a) * alpha.unwrap_or(1.0)).round() as u8;
                let mut out = String::new();
                hex(&mut out, c);
                Some(Value::String(out))
            }
            ("svg", Value::String(markup)) => Some(Value::String(self.markup(look, markup)?)),
            ("font", Value::String(name)) => Some(Value::String(
                name.split(' ').next().unwrap_or_default().into(),
            )),
            ("letter_spacing", Value::Number(n)) => {
                (*n != 0.0).then(|| Value::String(format!("{n}px")))
            }
            (_, value) => Some(self.plain(look, value)?),
        })
    }
}

/// `share` of `a` in `b`, mixed in Oklab as CSS mixes opaque colours.
fn mixed(a: Rgba, b: Rgba, share: f64) -> Rgba {
    let (x, y) = (oklab(a), oklab(b));
    let at = |k: usize| x[k] * share + y[k] * (1.0 - share);
    let (l, p, q) = (at(0), at(1), at(2));
    let cube = |v: f64| v * v * v;
    let (l, m, s) = (
        cube(l + 0.396_337_777_4 * p + 0.215_803_757_3 * q),
        cube(l - 0.105_561_345_8 * p - 0.063_854_172_8 * q),
        cube(l - 0.089_484_177_5 * p - 1.291_485_548 * q),
    );
    let byte = |v: f64| {
        let v = if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (v.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    Rgba {
        r: byte(4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s),
        g: byte(-1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s),
        b: byte(-0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701 * s),
        a: 255,
    }
}

fn oklab(c: Rgba) -> [f64; 3] {
    let linear = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (linear(c.r), linear(c.g), linear(c.b));
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_994_5 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    [
        0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s,
    ]
}

/// The look `look` of `export`, its items of `keep`'s controls alone, or
/// every item when `keep` is empty.
pub fn paint(export: &Value, css: &Css, look: usize, keep: &[String]) -> Result<Value, String> {
    let theme = ["studio", "stage"][look];
    let items = (export
        .get("themes")
        .and_then(|t| t.get(theme)?.get("items")))
    .and_then(Value::as_array)
    .ok_or(format!("no {theme} items"))?;
    let device = export.get("device").ok_or("no device")?;
    let items = (items.iter())
        .filter(|i| kept(i.get("control").and_then(Value::as_str), keep))
        .map(|i| css.plain(look, i))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Value::Object(vec![
        ("format".into(), Value::String("confu.paint/1".into())),
        ("device".into(), device.clone()),
        ("items".into(), Value::Array(items)),
    ]))
}

/// Whether the control `name` is one of `keep`'s: `ch02` keeps `ch02.pan`.
fn kept(name: Option<&str>, keep: &[String]) -> bool {
    let first = |n: &str| n.split('.').next().unwrap_or_default().to_owned();
    keep.is_empty() || name.is_some_and(|n| keep.iter().any(|k| k == n || *k == first(n)))
}

/// The control sheet `sheet` for `keep`'s controls: each style they use,
/// with the states the export draws.
pub fn controls(sheet: &Value, css: &Css, keep: &[String]) -> Result<Value, String> {
    let styles = (sheet.get("styles").and_then(Value::as_object)).ok_or("no styles")?;
    let mut out = Vec::new();
    for (name, style) in styles {
        let users: Vec<Value> = (style.get("used_by").and_then(Value::as_array))
            .unwrap_or(&[])
            .iter()
            .filter(|u| kept(u.as_str(), keep))
            .cloned()
            .collect();
        let looks = style.get("looks").and_then(Value::as_object).unwrap_or(&[]);
        if users.is_empty() {
            continue;
        }
        let mut states = Vec::new();
        for (state, look) in looks {
            let (Some(a), Some(b)) = (look.get("studio"), look.get("stage")) else {
                continue;
            };
            states.push((
                state.clone(),
                Value::Object(vec![
                    ("studio".into(), css.plain(0, a)?),
                    ("stage".into(), css.plain(1, b)?),
                ]),
            ));
        }
        // One drawn state is the board's own look.
        if states.len() < 2 {
            states.clear();
        }
        let kind = style.get("kind").cloned().ok_or("no kind")?;
        out.push((
            name.clone(),
            Value::Object(vec![
                ("kind".into(), kind),
                ("used_by".into(), Value::Array(users)),
                ("states".into(), Value::Object(states)),
            ]),
        ));
    }
    Ok(Value::Object(vec![
        ("format".into(), Value::String("confu.controls/1".into())),
        ("styles".into(), Value::Object(out)),
    ]))
}
