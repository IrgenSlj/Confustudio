//! Merges a design hand-off's two paint lists, studio and stage, into the
//! one list the board reads, then checks that each look reads back as
//! its hand-off painted it.
//!
//! `cargo run -p confu-widgets --example board-merge -- STUDIO STAGE OUT`
//!
//! An export that holds both looks in one file comes with its tokens and
//! its control sheet; `CONTROL`s keep the items of those controls alone:
//!
//! `… -- PAINT SHEET TOKENS OUT OUT-SHEET [CONTROL…]`

mod export;

use confu_json::Value;
use confu_widgets::board::{Board, hex, look};
use confu_widgets::tokens::{Rgba, STAGE, STUDIO, Tokens};

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match &args[..] {
        [studio, stage, out] => {
            let look = |path: &str| -> Result<Value, String> {
                let mut root = json(path)?;
                // The merged list holds both looks.
                if let Value::Object(fields) = &mut root {
                    fields.retain(|(k, _)| k != "theme");
                }
                Ok(root)
            };
            merge(&look(studio)?, &look(stage)?, out)
        }
        [paint, sheet, tokens, out, out_sheet, keep @ ..] => {
            let css = export::Css::read(&read(tokens)?)?;
            let paint = json(paint)?;
            let look = |n| export::paint(&paint, &css, n, keep);
            merge(&look(0)?, &look(1)?, out)?;
            let sheet = export::controls(&json(sheet)?, &css, keep)?.canonical()? + "\n";
            std::fs::write(out_sheet, &sheet).map_err(|e| format!("{out_sheet}: {e}"))?;
            println!("{out_sheet}: {} bytes", sheet.len());
            Ok(())
        }
        _ => Err("usage: board-merge STUDIO STAGE OUT\n       \
             board-merge PAINT SHEET TOKENS OUT OUT-SHEET [CONTROL…]"
            .into()),
    }
}

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}

fn json(path: &str) -> Result<Value, String> {
    confu_json::parse(&read(path)?).map_err(|e| format!("{path}: {e}"))
}

/// Writes the looks `a`, studio, and `b`, stage, to `out` as one list.
fn merge(a: &Value, b: &Value, out: &str) -> Result<(), String> {
    let tokens = |theme| Tokens::built_in(theme).map_err(|e| format!("{e:?}"));
    let looks = [tokens(STUDIO)?, tokens(STAGE)?];
    let hex = |c: Rgba| {
        let mut out = String::new();
        hex(&mut out, c);
        out
    };
    let names: Vec<(&str, [String; 2])> = Tokens::colour_names()
        .filter_map(|n| Some((n, [hex(looks[0].colour(n)?), hex(looks[1].colour(n)?)])))
        .collect();
    let merged = Merger { names }.root(a, b)?;
    let text = write(&merged)?;
    for (tokens, want) in looks.iter().zip([a, b]) {
        let got = look(&text, tokens).map_err(|e| format!("{e:?}"))?;
        if got.canonical()? != want.canonical()? {
            return Err(format!("the {} look does not read back", tokens.theme));
        }
        Board::parse(&text, tokens).map_err(|e| format!("{}: {e:?}", tokens.theme))?;
    }
    let (pairs, literals) = (text.matches("pair(").count(), literals(&text));
    std::fs::write(out, &text).map_err(|e| format!("{out}: {e}"))?;
    let tokens = text.matches("var(--").count();
    println!(
        "{out}: {} bytes, {tokens} tokens, {pairs} pairs, {literals} literals",
        text.len()
    );
    Ok(())
}

struct Merger<'a> {
    /// Each colour token's value in studio and in stage.
    names: Vec<(&'a str, [String; 2])>,
}

impl Merger<'_> {
    fn root(&self, a: &Value, b: &Value) -> Result<Value, String> {
        let (Value::Object(a), Value::Object(b)) = (a, b) else {
            return Err("not a paint list".into());
        };
        let mut out = Vec::new();
        for ((key, a), (_, b)) in a.iter().zip(b) {
            let value = if key == "items" {
                let (Value::Array(a), Value::Array(b)) = (a, b) else {
                    return Err("items".into());
                };
                if a.len() != b.len() {
                    return Err("the looks hold different items".into());
                }
                Value::Array(a.iter().zip(b).map(|(a, b)| self.item(a, b)).collect())
            } else {
                self.value(a, b)
                    .ok_or(format!("the looks differ in {key}"))?
            };
            out.push((key.clone(), value));
        }
        Ok(Value::Object(out))
    }

    /// One item: each field merged, those that part in shape under `stage`.
    fn item(&self, a: &Value, b: &Value) -> Value {
        let (Value::Object(a), Value::Object(b)) = (a, b) else {
            return a.clone();
        };
        let mut out = Vec::new();
        let mut stage = Vec::new();
        for (key, x) in a {
            match b.iter().find(|(k, _)| k == key) {
                Some((_, y)) => match self.value(x, y) {
                    Some(v) => out.push((key.clone(), v)),
                    None => {
                        out.push((key.clone(), x.clone()));
                        stage.push((key.clone(), y.clone()));
                    }
                },
                None => {
                    out.push((key.clone(), x.clone()));
                    stage.push((key.clone(), Value::Null));
                }
            }
        }
        for (key, y) in b {
            if !a.iter().any(|(k, _)| k == key) {
                stage.push((key.clone(), y.clone()));
            }
        }
        if !stage.is_empty() {
            out.push(("stage".into(), Value::Object(stage)));
        }
        Value::Object(out)
    }

    /// `a` and `b` as one value, if they differ only in colours.
    fn value(&self, a: &Value, b: &Value) -> Option<Value> {
        Some(match (a, b) {
            (Value::String(a), Value::String(b)) => Value::String(self.text(a, b)?),
            (Value::Array(a), Value::Array(b)) if a.len() == b.len() => Value::Array(
                (a.iter().zip(b))
                    .map(|(a, b)| self.value(a, b))
                    .collect::<Option<_>>()?,
            ),
            (Value::Object(a), Value::Object(b)) if a.len() == b.len() => Value::Object(
                (a.iter().zip(b))
                    .map(|((k, a), (l, b))| (k == l).then(|| Some((k.clone(), self.value(a, b)?))))
                    .collect::<Option<Option<_>>>()??,
            ),
            _ if a == b => a.clone(),
            _ => return None,
        })
    }

    /// Two texts that differ only in their colours, as one.
    fn text(&self, a: &str, b: &str) -> Option<String> {
        let (x, y) = (colours(a), colours(b));
        if x.len() != y.len() {
            return None;
        }
        let mut out = String::new();
        let (mut i, mut j) = (0, 0);
        for (&(p, q), &(r, s)) in x.iter().zip(&y) {
            if a[i..p] != b[j..r] {
                return None;
            }
            out.push_str(&a[i..p]);
            let (c, d) = (&a[p..q], &b[r..s]);
            if c == d {
                out.push_str(c);
            } else {
                // A token only where it writes out as the hand-off wrote it.
                let pair = [c, d];
                match self.names.iter().find(|(_, v)| *v == pair) {
                    Some((name, _)) => out.push_str(&format!("var(--{name})")),
                    None => out.push_str(&format!("pair({c},{d})")),
                }
            }
            (i, j) = (q, s);
        }
        (a[i..] == b[j..]).then(|| out + &a[i..])
    }
}

/// Where each `#hex` colour stands in `text`.
fn colours(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    for (at, _) in text.match_indices('#') {
        let digits = bytes[at + 1..]
            .iter()
            .take_while(|b| b.is_ascii_hexdigit())
            .count();
        let end = at + 1 + digits;
        let next = bytes.get(end).copied().unwrap_or(b' ');
        let word = next.is_ascii_alphanumeric() || next == b'_' || next == b'-';
        if matches!(digits, 3 | 4 | 6 | 8) && !word {
            out.push((at, end));
        }
    }
    out
}

/// How many colours `text` writes out as `#hex`.
fn literals(text: &str) -> usize {
    colours(text).len()
}

/// The list as the repository keeps it: one item a line.
fn write(root: &Value) -> Result<String, String> {
    let Value::Object(fields) = root else {
        return Err("not a paint list".into());
    };
    let mut out = String::from("{");
    for (n, (key, value)) in fields.iter().enumerate() {
        if n > 0 {
            out.push(',');
        }
        out.push_str(&confu_json::escape(key));
        out.push(':');
        match value {
            Value::Array(items) if key == "items" => {
                out.push('[');
                for (n, item) in items.iter().enumerate() {
                    out.push_str(if n > 0 { ",\n" } else { "\n" });
                    out.push_str(&item.canonical()?);
                }
                out.push_str("\n]");
            }
            value => out.push_str(&value.canonical()?),
        }
    }
    out.push_str("}\n");
    Ok(out)
}
