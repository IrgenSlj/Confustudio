//! The sister products' controls that light, under a finger: keys,
//! switches that stay down, keys that light one of a row, and hot cue
//! pads. Each draws live over the face in the state it is in, from the
//! looks its board's control sheet gives it. Their states live here, one
//! set per product, kept while another shows and never saved.

use std::sync::Arc;

use egui::epaint::Shape;
use egui::{Context, Id, Pos2, Rect, TextureHandle, Ui, vec2};

use confu_widgets::board::{Board, Faces, Kind, Placed, UNLIT};

use crate::app::Action;
use crate::mode::{Cx, Finger, Mode};
use crate::product::Product;
use crate::view::Asks;

/// How far a cap goes down under a finger, in points.
const PRESS: f32 = 2.0;

/// A control that lights, painted for one place and zoom.
pub struct Lamp {
    /// Its place in the board's controls.
    pub control: u16,
    /// Where a finger takes it, in points.
    rect: Rect,
    /// What a finger does to it.
    act: Act,
    /// The state it starts in, as [`confu_widgets::board::Placed::state`].
    start: u8,
    /// Each state's shapes: the socket, which stays, and the cap, which
    /// goes down under a finger.
    looks: Vec<(u8, Vec<Shape>, Vec<Shape>)>,
}

/// What a finger does to a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// It goes down while held, into its own pressed state if it has one.
    Key { pressed: Option<u8> },
    /// It lights, or goes out when lit unless it `stays`. Lit in a `row`,
    /// it puts the others in the row out.
    Light {
        off: u8,
        on: u8,
        row: Option<u8>,
        stays: bool,
    },
    /// An empty pad stores; a stored one calls.
    Pad { empty: u8, stored: u8 },
}

/// The controls of `board` that light, painted from `origin` at `ppp`
/// pixels a point with its ramps in `atlas`.
pub fn lamps(
    ctx: &Context,
    board: &Board,
    faces: &Faces,
    (origin, ppp, atlas): (Pos2, f32, &TextureHandle),
) -> Vec<Lamp> {
    let shift = origin.to_vec2();
    (board.kinds.iter())
        .filter_map(|kind| {
            let (act, start) = act(kind, &board.controls[usize::from(kind.control)])?;
            let own = || (board.looks.iter()).filter(|p| p.control == Some(kind.control));
            let rect = own().map(|p| p.bounds).reduce(Rect::union)?;
            let mut states = vec![start];
            match act {
                Act::Key { pressed } => states.extend(pressed),
                Act::Light { off, on, .. } => states.extend([off, on]),
                Act::Pad { empty, stored } => states.extend([empty, stored]),
            }
            states.sort_unstable();
            states.dedup();
            let looks = (states.into_iter())
                .map(|state| {
                    let socket = own().find(|p| p.state == state);
                    let at = (origin, ppp, atlas);
                    let socket_only = |p: &Placed| socket.is_some_and(|s| std::ptr::eq(s, p));
                    let base = board.shapes(ctx, faces, at, socket_only);
                    let cap = board.shapes(ctx, faces, at, |p| {
                        p.control == Some(kind.control) && p.state == state && !socket_only(p)
                    });
                    (state, base, cap)
                })
                .collect();
            Some(Lamp {
                control: kind.control,
                rect: rect.translate(shift),
                act,
                start,
                looks,
            })
        })
        .collect()
}

/// Rows of keys of which one lights at a time, by control name, after
/// the sheet's own row of radio keys: the sound colour effects, which may
/// all be out, and the beat effects, of which one is always picked.
const ROWS: [(&[&str], bool); 2] = [
    (
        &["scfx_dub_echo", "scfx_sweep", "scfx_noise", "scfx_filter"],
        false,
    ),
    (
        &[
            "bfx_delay",
            "bfx_echo",
            "bfx_reverb",
            "bfx_trans",
            "bfx_flanger",
            "bfx_phaser",
        ],
        true,
    ),
];

/// What a finger does to the control `name` of `kind`, and the state it
/// starts in, for a control that lights.
fn act(kind: &Kind, name: &str) -> Option<(Act, u8)> {
    // The states as looks count them, from 1; 0 is as the board draws it.
    let named = |names: &[&str]| {
        (kind.states.iter().position(|s| names.contains(&&**s)))
            .and_then(|n| u8::try_from(n + 1).ok())
    };
    let start = kind.drawn.map_or(0, |n| n + 1);
    let unlit = named(&[UNLIT])?;
    let off = named(&["off", "open", "empty"]).unwrap_or(unlit);
    // A control drawn lit is on as drawn; else the sheet names its on.
    let on = match start {
        s if s != off => s,
        _ => named(&["on", "muted", "stored"]).unwrap_or(0),
    };
    let act = match &*kind.kind {
        "key" => Act::Key {
            pressed: named(&["pressed"]),
        },
        "toggle" | "radio" => {
            let row = ROWS.iter().position(|(names, _)| names.contains(&name));
            let radio = kind.kind.as_ref() == "radio";
            Act::Light {
                off,
                on,
                row: if radio {
                    Some(0)
                } else {
                    row.and_then(|r| u8::try_from(r + 1).ok())
                },
                stays: radio || row.is_some_and(|r| ROWS[r].1),
            }
        }
        "pad" => Act::Pad {
            empty: off,
            stored: on,
        },
        _ => return None,
    };
    Some((act, start))
}

/// The slot of `product`'s states.
fn slot(product: Product) -> Option<usize> {
    match product {
        Product::Groovebox => None,
        Product::Player => Some(0),
        Product::Mixer(n) => Some(usize::from(n)),
    }
}

/// A finger on a control, and what the control was before it.
#[derive(Clone, Debug)]
struct Held {
    hold: u64,
    lamp: usize,
    before: Vec<(usize, u8)>,
}

/// The sister products' controls: their states and the fingers on them.
#[derive(Default)]
pub struct State {
    /// Each product's states, by lamp, set on first showing.
    states: [Vec<u8>; 5],
    /// The product shown last frame, by slot.
    shown: usize,
    /// Its lamps, as last drawn.
    lamps: Arc<Vec<Lamp>>,
    /// Each lamp's zone, by owner.
    zones: Vec<u64>,
    /// The fingers on them.
    held: Vec<Held>,
}

/// Draws the lamps of `product` over its face in their states, and asks
/// for a zone each.
pub fn show(ui: &Ui, product: Product, lamps: Arc<Vec<Lamp>>, state: &mut State, asks: &mut Asks) {
    let Some(slot) = slot(product) else {
        return;
    };
    if slot != state.shown || !Arc::ptr_eq(&lamps, &state.lamps) {
        // Another product, or a new place: fingers on the old one go.
        if slot != state.shown {
            state.held.clear();
        }
        state.shown = slot;
        state.lamps = lamps;
    }
    let values = &mut state.states[slot];
    if values.len() != state.lamps.len() {
        *values = state.lamps.iter().map(|l| l.start).collect();
    }
    state.zones.clear();
    let painter = ui.painter();
    for (i, lamp) in state.lamps.iter().enumerate() {
        let held = state.held.iter().any(|h| h.lamp == i);
        let mut value = values[i];
        let mut down = held;
        if let (true, Act::Key { pressed: Some(p) }) = (held, lamp.act) {
            value = p;
            down = false;
        }
        if let Some((_, base, cap)) = lamp.looks.iter().find(|(s, ..)| *s == value) {
            painter.extend(base.iter().cloned());
            let by = vec2(0.0, if down { PRESS } else { 0.0 });
            painter.extend(cap.iter().cloned().map(|mut s| {
                s.translate(by);
                s
            }));
        }
        let owner = Id::unique(("sister", i)).value();
        state.zones.push(owner);
        asks.zones.push((owner, lamp.rect));
    }
}

impl State {
    /// A finger lands on the lamp `lamp`: what it does to the states, and
    /// what they were before, for a cancel to put back.
    fn press(&mut self, lamp: usize) -> Vec<(usize, u8)> {
        let values = &mut self.states[self.shown];
        let mut before = vec![(lamp, values[lamp])];
        match self.lamps[lamp].act {
            Act::Key { .. } => {}
            Act::Light {
                off,
                on,
                row,
                stays,
            } => {
                let lit = values[lamp] == on && !stays;
                values[lamp] = if lit { off } else { on };
                if row.is_some() && !lit {
                    for (i, l) in self.lamps.iter().enumerate().filter(|&(i, _)| i != lamp) {
                        if let Act::Light { off, row: r, .. } = l.act
                            && r == row
                        {
                            before.push((i, values[i]));
                            values[i] = off;
                        }
                    }
                }
            }
            Act::Pad { empty, stored } => {
                if values[lamp] == empty {
                    values[lamp] = stored;
                }
            }
        }
        before
    }
}

impl Mode for State {
    /// Drawn over its product's face by [`show`].
    fn show(&mut self, _cx: &Cx, _ui: &mut Ui, _rect: Rect, _asks: &mut Asks) {}

    fn owns(&self, owner: u64) -> bool {
        self.zones.contains(&owner)
    }

    fn has(&self, hold: u64) -> bool {
        self.held.iter().any(|h| h.hold == hold)
    }

    fn finger(&mut self, _cx: &Cx, (finger, _): (Finger, f64), _out: &mut Vec<Action>) {
        match finger {
            Finger::Down { hold, owner, .. } => {
                let at = self.zones.iter().position(|&o| o == owner);
                if let Some(lamp) = at.filter(|&l| l < self.lamps.len()) {
                    let before = self.press(lamp);
                    self.held.push(Held { hold, lamp, before });
                }
            }
            Finger::Move { .. } => {}
            Finger::Up { hold } => self.held.retain(|h| h.hold != hold),
            Finger::Cancel { hold } => {
                if let Some(at) = self.held.iter().position(|h| h.hold == hold) {
                    let values = &mut self.states[self.shown];
                    for (i, v) in self.held.remove(at).before {
                        values[i] = v;
                    }
                }
            }
        }
    }

    fn idle(&self) -> bool {
        self.held.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A state showing lamps that do `acts`, each in its start state.
    fn shown(acts: &[Act]) -> State {
        let lamps: Vec<Lamp> = (acts.iter())
            .map(|&act| Lamp {
                control: 0,
                rect: Rect::ZERO,
                act,
                start: 1,
                looks: Vec::new(),
            })
            .collect();
        let mut state = State {
            shown: 1,
            ..State::default()
        };
        state.states[1] = vec![1; lamps.len()];
        state.lamps = Arc::new(lamps);
        state
    }

    const fn light(row: Option<u8>, stays: bool) -> Act {
        Act::Light {
            off: 1,
            on: 2,
            row,
            stays,
        }
    }

    #[test]
    fn a_key_lit_in_a_row_puts_the_others_out() {
        let mut state = shown(&[light(Some(1), false); 3]);
        state.press(0);
        state.press(1);
        assert_eq!(state.states[1], [1, 2, 1]);
        // Pressed again it goes out, and the row stays dark.
        state.press(1);
        assert_eq!(state.states[1], [1, 1, 1]);
    }

    #[test]
    fn a_radio_key_stays_lit_and_a_cancel_puts_the_row_back() {
        let mut state = shown(&[
            light(Some(0), true),
            light(Some(0), true),
            light(None, false),
        ]);
        state.press(0);
        let before = state.press(1);
        state.press(1);
        assert_eq!(state.states[1], [1, 2, 1]);
        for (i, v) in before {
            state.states[1][i] = v;
        }
        assert_eq!(state.states[1], [2, 1, 1]);
    }

    #[test]
    fn every_light_of_the_mixer_lies_in_its_row() {
        let board = crate::product::board(Product::Mixer(4), false).unwrap();
        let act = |name: &str| {
            let kind = board.kind(board.control(name).unwrap()).unwrap();
            act(kind, name).unwrap().0
        };
        assert!(matches!(
            act("scfx_noise"),
            Act::Light {
                row: Some(1),
                stays: false,
                ..
            }
        ));
        assert!(matches!(
            act("bfx_echo"),
            Act::Light {
                row: Some(2),
                stays: true,
                ..
            }
        ));
        assert!(matches!(
            act("bfx_ch1"),
            Act::Light {
                row: Some(0),
                stays: true,
                ..
            }
        ));
        assert!(matches!(act("ch1_cue"), Act::Light { row: None, .. }));
    }
}
