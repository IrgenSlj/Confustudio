//! Finger ownership and the live face values it changes.

use super::{Act, Grip, Held, State, TURN, wheel};
use crate::app::Action;
use crate::mode::{Cx, Finger, Mode};
use crate::view::Asks;
use egui::{Rect, Ui};

impl State {
    /// An adjustment takes the control from a previous finger.
    pub(super) fn yield_grip(&mut self, same: impl Fn(&Grip) -> bool) {
        for held in &mut self.held {
            if same(&held.grip) {
                held.grip = Grip::Let;
            }
        }
    }

    pub(super) fn lamp_down(&self, i: usize) -> bool {
        self.tapped.contains(&i)
            || self
                .held
                .iter()
                .any(|h| matches!(h.grip, Grip::Lamp { lamp, .. } if lamp == i))
    }

    /// A deck left the set: its slot starts again at rest when next shown.
    pub fn forget(&mut self, slot: usize) {
        self.states[slot].clear();
        self.places[slot].clear();
        self.turns[slot].clear();
    }

    /// A finger lands on the lamp `lamp`: what it does to the states, and
    /// what they were before, for a cancel to put back.
    pub(super) fn press(&mut self, lamp: usize) -> Vec<(usize, u8)> {
        let lamps = &self.live.lamps;
        let values = &mut self.states[self.shown];
        let mut before = vec![(lamp, values[lamp])];
        match lamps[lamp].act {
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
                    for (i, l) in lamps.iter().enumerate().filter(|&(i, _)| i != lamp) {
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

    /// What `finger` does to the controls.
    pub(super) fn touch(&mut self, finger: Finger) {
        let lamps = self.live.lamps.len();
        let slides = self.live.slides.len();
        let held = |s: &Self, hold| s.held.iter().position(|h| h.hold == hold);
        match finger {
            Finger::Down { hold, owner, at } => {
                let Some(n) = self.zones.iter().position(|&o| o == owner) else {
                    return;
                };
                let grip = if n < lamps {
                    let before = self.press(n);
                    Grip::Lamp { lamp: n, before }
                } else if n == lamps + slides + self.live.knobs.len() {
                    let Some(jog) = &self.live.jog else {
                        return;
                    };
                    let r = (at - jog.centre).length();
                    if r > jog.edge {
                        Grip::Let
                    } else {
                        let vinyl = self.live.on(self.live.vinyl, &self.states[self.shown]);
                        let touch = if r < jog.top && vinyl {
                            wheel::Touch::Hold
                        } else {
                            wheel::Touch::Nudge
                        };
                        self.spin.grab(hold, touch, wheel::bearing(jog.centre, at));
                        Grip::Jog
                    }
                } else if n >= lamps + slides {
                    // A newer finger takes the knob where it points.
                    let knob = n - lamps - slides;
                    self.yield_grip(
                        |grip| matches!(grip, Grip::Knob { knob: k, .. } if *k == knob),
                    );
                    let from = self.turns[self.shown][knob];
                    Grip::Knob {
                        knob,
                        at: at.y,
                        from,
                    }
                } else {
                    // A newer finger takes the slide where it stands.
                    let slide = n - lamps;
                    self.yield_grip(
                        |grip| matches!(grip, Grip::Slide { slide: s, .. } if *s == slide),
                    );
                    let Some(s) = self.live.slides.get(slide) else {
                        return;
                    };
                    let from = self.places[self.shown][slide];
                    let at = at[s.travel.axis];
                    Grip::Slide { slide, at, from }
                };
                self.held.push(Held { hold, grip });
            }
            Finger::Move { hold, at } => {
                let Some(h) = held(self, hold) else {
                    return;
                };
                match self.held[h].grip {
                    Grip::Slide {
                        slide,
                        at: landed,
                        from,
                    } => {
                        let t = &self.live.slides[slide].travel;
                        let to = t.settle(from + (at[t.axis] - landed) / t.span);
                        self.places[self.shown][slide] = to;
                    }
                    Grip::Knob {
                        knob,
                        at: landed,
                        from,
                    } => {
                        let k = &self.live.knobs[knob];
                        self.turns[self.shown][knob] = k.settle(from + (landed - at.y) / TURN);
                    }
                    Grip::Jog => {
                        if let Some(jog) = &self.live.jog {
                            self.spin.drag(hold, wheel::bearing(jog.centre, at));
                        }
                    }
                    Grip::Lamp { .. } | Grip::Let => {}
                }
            }
            Finger::Up { hold } => {
                self.spin.free(hold);
                self.held.retain(|h| h.hold != hold);
            }
            Finger::Cancel { hold } => {
                let Some(h) = held(self, hold) else {
                    return;
                };
                match self.held.remove(h).grip {
                    Grip::Lamp { before, .. } => {
                        for (i, v) in before {
                            self.states[self.shown][i] = v;
                        }
                    }
                    Grip::Slide { slide, from, .. } => self.places[self.shown][slide] = from,
                    Grip::Knob { knob, from, .. } => self.turns[self.shown][knob] = from,
                    Grip::Jog => self.spin.free(hold),
                    Grip::Let => {}
                }
            }
        }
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
        // From the face's own origin, where its controls stand.
        let finger = match finger {
            Finger::Down { hold, owner, at } => Finger::Down {
                hold,
                owner,
                at: at - self.corner,
            },
            Finger::Move { hold, at } => Finger::Move {
                hold,
                at: at - self.corner,
            },
            other => other,
        };
        self.touch(finger);
    }

    fn idle(&self) -> bool {
        self.held.is_empty()
    }
}
