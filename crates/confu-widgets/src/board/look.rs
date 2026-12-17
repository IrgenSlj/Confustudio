//! One paint list for both looks. A colour is written once: `#hex` where
//! both looks agree, `var(--name)` where both take a design token, and
//! `pair(#studio,#stage)` where they part and no token fits. An item whose
//! looks differ in shape, not only in colour, carries the stage look's
//! fields under `stage`: each replaces the item's own, and `null` takes
//! one away.

use core::fmt::Write;

use confu_json::Value;

use super::Error;
use crate::tokens::{Rgba, STAGE, Tokens};

/// `json` as `tokens`' look paints it: its colours written out, and in
/// the stage look each item's `stage` fields in place of its own.
pub fn look(json: &str, tokens: &Tokens) -> Result<Value, Error> {
    let stage = tokens.theme == STAGE;
    let mut root = confu_json::parse(&resolve(json, tokens, stage)?).map_err(Error::Json)?;
    let Value::Object(fields) = &mut root else {
        return Err(Error::Item(0, "items"));
    };
    let items = fields.iter_mut().find(|(k, _)| k == "items");
    let Some((_, Value::Array(items))) = items else {
        return Err(Error::Item(0, "items"));
    };
    for (i, item) in items.iter_mut().enumerate() {
        let Value::Object(fields) = item else {
            continue;
        };
        let Some(at) = fields.iter().position(|(k, _)| k == "stage") else {
            continue;
        };
        let (_, own) = fields.remove(at);
        if !stage {
            continue;
        }
        let Value::Object(own) = own else {
            return Err(Error::Item(i, "stage"));
        };
        for (key, value) in own {
            let at = fields.iter().position(|(k, _)| *k == key);
            match (at, value) {
                (Some(at), Value::Null) => drop(fields.remove(at)),
                (Some(at), value) => fields[at].1 = value,
                (None, Value::Null) => {}
                (None, value) => fields.push((key, value)),
            }
        }
    }
    Ok(root)
}

/// `json` with each `var(--name)` written out as `#hex`, and each
/// `pair(…)` as the look's own.
fn resolve(json: &str, tokens: &Tokens, stage: bool) -> Result<String, Error> {
    let mut out = String::with_capacity(json.len());
    let mut rest = json;
    loop {
        let var = rest.find("var(--");
        let pair = rest.find("pair(");
        let (at, is_var) = match (var, pair) {
            (Some(v), Some(p)) => (v.min(p), v < p),
            (Some(v), None) => (v, true),
            (None, Some(p)) => (p, false),
            (None, None) => break,
        };
        out.push_str(&rest[..at]);
        let start = at + if is_var { 6 } else { 5 };
        let end = start + rest[start..].find(')').ok_or(Error::Item(0, "colour"))?;
        let inner = &rest[start..end];
        if is_var {
            let colour = tokens.colour(inner);
            hex(
                &mut out,
                colour.ok_or_else(|| Error::Json(format!("no colour {inner}")))?,
            );
        } else {
            let (studio, staged) = inner.split_once(',').ok_or(Error::Item(0, "colour"))?;
            out.push_str(if stage { staged } else { studio });
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// `c` as `#rrggbb`, or `#rrggbbaa` when it is not opaque.
pub fn hex(out: &mut String, c: Rgba) {
    // Writing to a String cannot fail.
    let _ = write!(out, "#{:02x}{:02x}{:02x}", c.r, c.g, c.b);
    if c.a != 255 {
        let _ = write!(out, "{:02x}", c.a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::STUDIO;

    #[test]
    fn a_colour_takes_each_looks_own() {
        let json = r##"{"items":[{"fill":"pair(#ffffff,#000000)","text":"var(--ink)",
            "x":1,"stage":{"x":2,"y":null}}]}"##;
        for (theme, fill, x) in [(STUDIO, "#ffffff", 1.0), (STAGE, "#000000", 2.0)] {
            let tokens = Tokens::built_in(theme).unwrap();
            let root = look(json, &tokens).unwrap();
            let item = &root.get("items").unwrap().as_array().unwrap()[0];
            assert_eq!(item.get("fill").unwrap().as_str(), Some(fill));
            let mut ink = String::new();
            hex(&mut ink, tokens.colours.ink);
            assert_eq!(item.get("text").unwrap().as_str(), Some(&*ink));
            assert_eq!(item.get("x").unwrap().as_f64(), Some(x));
            assert!(item.get("stage").is_none());
        }
    }
}
