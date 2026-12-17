//! A control sheet: each style of control, the controls drawn in it, and
//! the states it takes, each state a box of parts written like the paint
//! list's items.
//!
//! A state restyles a control rather than redrawing it: its k-th part
//! paints the control's k-th item, which keeps its place, its words and
//! its art. So one style's states fit every size the style comes in, and
//! a key keeps its own legend in each.

use confu_json::Value;

use super::{Board, Error, Look, Placed, read};
use crate::tokens::{STAGE, Tokens};

/// What a control is, as the sheet names it, and the states it is drawn in.
#[derive(Clone, Debug)]
pub struct Kind {
    /// The control's place in [`Board::controls`].
    pub control: u16,
    /// The sheet's word for what it does: `toggle`, `key`, `fader`…
    pub kind: Box<str>,
    /// Its states, the sheet's then [`UNLIT`]; looks of the `n`th carry
    /// [`Placed::state`] `n + 1`.
    pub states: Vec<Box<str>>,
    /// The state the board draws it in, when one of the sheet's matches.
    pub drawn: Option<u8>,
}

/// The state every control with states gains: as drawn, its glow out and
/// its legend dim.
pub const UNLIT: &str = "unlit";

impl Board {
    /// Reads a paint list in both looks and the control sheet that goes
    /// with it, in `tokens`' look.
    pub fn parse_with(json: &str, sheet: &str, tokens: &Tokens) -> Result<Self, Error> {
        let root = super::look(json, tokens)?;
        let stage = tokens.theme == STAGE;
        let mut board = Self::read(&root)?;
        let items = super::items(&root)?;
        let sheet = confu_json::parse(sheet).map_err(Error::Json)?;
        let styles =
            (sheet.get("styles").and_then(Value::as_object)).ok_or(Error::Sheet("styles"))?;
        let side = if stage { "stage" } else { "studio" };
        for (_, style) in styles {
            let kind = style
                .get("kind")
                .and_then(Value::as_str)
                .ok_or(Error::Sheet("kind"))?;
            let states = style
                .get("states")
                .and_then(Value::as_object)
                .unwrap_or(&[]);
            let users = style
                .get("used_by")
                .and_then(Value::as_array)
                .unwrap_or(&[]);
            for name in users.iter().filter_map(Value::as_str) {
                let Some(control) = board.control(name) else {
                    continue;
                };
                let own: Vec<(usize, &Value)> = (items.iter().enumerate())
                    .filter(|(_, item)| item.get("control").and_then(Value::as_str) == Some(name))
                    .collect();
                let mut kind = Kind {
                    control,
                    kind: kind.into(),
                    states: Vec::new(),
                    drawn: None,
                };
                if !states.is_empty() {
                    for (n, (state, look)) in states.iter().enumerate() {
                        let parts = look.get(side).and_then(Value::as_array).unwrap_or(&[]);
                        let mut same = true;
                        for (k, &(i, item)) in own.iter().enumerate() {
                            let styled = match parts.get(k) {
                                Some(part) if paints(item, part) => restyle(item, part),
                                _ => item.clone(),
                            };
                            same &= alike(&styled, item);
                            board.add(i, control, n + 1, &styled, |l| l)?;
                        }
                        if same && kind.drawn.is_none() {
                            kind.drawn = u8::try_from(n).ok();
                        }
                        kind.states.push(state.as_str().into());
                    }
                    for &(i, item) in &own {
                        board.add(i, control, states.len() + 1, item, unlit)?;
                    }
                    kind.states.push(UNLIT.into());
                }
                board.kinds.push(kind);
            }
        }
        Ok(board)
    }

    /// The kind of the control `control`, if the sheet names it.
    pub fn kind(&self, control: u16) -> Option<&Kind> {
        self.kinds.iter().find(|k| k.control == control)
    }

    /// Adds the looks of item `i`, as `item` draws it, for `control` in
    /// state `state`, each changed by `with`.
    fn add(
        &mut self,
        i: usize,
        control: u16,
        state: usize,
        item: &Value,
        with: impl Fn(Look) -> Look,
    ) -> Result<(), Error> {
        let bounds = super::bounds(item);
        let state = u8::try_from(state).map_err(|_| Error::Sheet("states"))?;
        for look in read(item, &mut self.ramps).map_err(|what| Error::Item(i, what))? {
            self.looks.push(Placed {
                item: i as u16,
                control: Some(control),
                bounds,
                state,
                look: with(look),
            });
        }
        Ok(())
    }
}

/// Whether `part` can paint `item`: art keeps its own colours.
fn paints(item: &Value, part: &Value) -> bool {
    let art = |v: &Value| v.get("kind").and_then(Value::as_str) == Some("svg");
    !art(item) && !art(part)
}

/// Whether `a` and `b` hold the same, their fields in any order.
fn alike(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && (a.iter()).all(|(k, x)| b.iter().any(|(l, y)| k == l && alike(x, y)))
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| alike(x, y))
        }
        _ => a == b,
    }
}

/// `item` painted as `part`: its fills, shadows and opacity, and its
/// legend's colour and glow.
fn restyle(item: &Value, part: &Value) -> Value {
    let mut out = item.clone();
    for key in ["fill", "shadows", "opacity"] {
        set(&mut out, key, part.get(key));
    }
    if let (Some(text), Some(from)) = (field(&mut out, "text"), part.get("text")) {
        for key in ["color", "glow"] {
            set(text, key, from.get(key));
        }
    }
    out
}

/// The field `key` of the object `v`.
fn field<'a>(v: &'a mut Value, key: &str) -> Option<&'a mut Value> {
    let Value::Object(fields) = v else {
        return None;
    };
    fields.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// Sets the field `key` of the object `v` to `to`, or takes it out.
fn set(v: &mut Value, key: &str, to: Option<&Value>) {
    let Value::Object(fields) = v else {
        return;
    };
    let at = fields.iter().position(|(k, _)| k == key);
    match (at, to) {
        (Some(at), Some(to)) => fields[at].1 = to.clone(),
        (Some(at), None) => drop(fields.remove(at)),
        (None, Some(to)) => fields.push((key.into(), to.clone())),
        (None, None) => {}
    }
}

/// A look with its light off: no glow round it, its legend dim.
fn unlit(look: Look) -> Look {
    match look {
        Look::Box(mut b) => {
            b.shadows.retain(|l| l.inset || l.blur <= l.offset[1].abs());
            Look::Box(b)
        }
        Look::Text(mut t) => {
            t.glow.clear();
            t.ink.a /= 2;
            Look::Text(t)
        }
        Look::Art(mut a) => {
            a.glow.clear();
            a.ink.a /= 2;
            Look::Art(a)
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAINT: &str = include_str!("../../../../assets/boards/pl1.json");
    const SHEET: &str = include_str!("../../../../assets/boards/pl1-controls.json");

    #[test]
    fn every_control_with_states_is_drawn_in_one_of_them() {
        let board = Board::parse_with(
            PAINT,
            SHEET,
            &Tokens::built_in(crate::tokens::STUDIO).unwrap(),
        )
        .unwrap();
        let lamps = board.kinds.iter().filter(|k| !k.states.is_empty());
        let (drawn, unknown): (Vec<_>, Vec<_>) = lamps.partition(|k| k.drawn.is_some());
        let names: Vec<_> = (unknown.iter())
            .map(|k| &*board.controls[usize::from(k.control)])
            .collect();
        assert!(drawn.len() > 20, "{} drawn, unknown {names:?}", drawn.len());
    }

    #[test]
    fn a_state_keeps_each_keys_own_legend() {
        let board = Board::parse_with(
            PAINT,
            SHEET,
            &Tokens::built_in(crate::tokens::STUDIO).unwrap(),
        )
        .unwrap();
        let quantize = board.control("quantize").unwrap();
        let kind = board.kind(quantize).unwrap();
        let on = kind.states.iter().position(|s| &**s == "on").unwrap() + 1;
        let words: Vec<&str> = (board.looks.iter())
            .filter(|p| p.control == Some(quantize) && usize::from(p.state) == on)
            .filter_map(|p| match &p.look {
                Look::Text(t) => Some(&*t.text),
                _ => None,
            })
            .collect();
        assert_eq!(words, ["QUANT"]);
    }
}
