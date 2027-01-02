//! Finger ownership and the live face values it changes.

use super::effects::Key;
use super::{Act, Console, Grip, Held, State, TURN, wheel};
use crate::action::Action;
use crate::asks::Asks;
use crate::mode::{Cx, Finger, Mode};
use egui::{Rect, Ui};

impl Console {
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

    pub(super) fn hide(&mut self) {
        for held in core::mem::take(&mut self.held) {
            self.lift_hand(held.hold);
            if let Grip::Lamp { lamp, .. } = held.grip {
                self.let_go(lamp);
            }
        }
        self.zones.clear();
    }

    /// A finger lands on the lamp `lamp`: what it does to the states, and
    /// what they were before, for a cancel to put back.
    pub(super) fn press(&mut self, lamp: usize) -> Vec<(usize, u8)> {
        if self.idle(lamp) || self.rack.bare && self.live.effect(lamp) == Some(Key::Insert) {
            return Vec::new();
        }
        self.work(lamp);
        let lamps = &self.live.lamps;
        let values = &mut self.values;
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

    /// The finger `hold` leaves the wheel, if it is the hand on it.
    pub(super) fn lift_hand(&mut self, hold: u64) {
        let had = self.spin.hand().is_some();
        self.spin.free(hold);
        if had && self.spin.hand().is_none() {
            self.feel();
        }
    }

    /// Puts the slide or the knob of zone `n` back where it starts.
    /// Whether it is one.
    fn rest(&mut self, n: usize) -> bool {
        let live = &self.live;
        let slide = n.checked_sub(live.lamps.len());
        let knob = slide.and_then(|n| n.checked_sub(live.slides.len()));
        if let Some((i, s)) = slide.and_then(|i| Some((i, live.slides.get(i)?))) {
            self.places[i] = s.rest;
        } else if let Some((i, k)) = knob.and_then(|i| Some((i, live.knobs.get(i)?))) {
            self.turns[i] = k.rest;
        } else {
            return false;
        }
        true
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
                    self.auto_down(n, at);
                    Grip::Lamp { lamp: n, before }
                } else if n == lamps + slides + self.live.knobs.len() {
                    let Some(jog) = &self.live.jog else {
                        return;
                    };
                    let r = (at - jog.centre).length();
                    if r > jog.edge {
                        Grip::Let
                    } else {
                        let bearing = wheel::bearing(jog.centre, at);
                        let touch = self.grip(r < jog.top);
                        self.grab(hold, touch, bearing);
                        Grip::Jog
                    }
                } else if n >= lamps + slides {
                    // A newer finger takes the knob where it points.
                    let knob = n - lamps - slides;
                    self.yield_grip(
                        |grip| matches!(grip, Grip::Knob { knob: k, .. } if *k == knob),
                    );
                    let from = self.turns[knob];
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
                    let from = self.places[slide];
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
                        self.places[slide] = to;
                    }
                    Grip::Knob {
                        knob,
                        at: landed,
                        from,
                    } => {
                        let k = &self.live.knobs[knob];
                        self.turns[knob] =
                            k.settle(from + (landed - at.y) / self.turn.unwrap_or(TURN));
                    }
                    Grip::Jog => {
                        if let Some(jog) = &self.live.jog {
                            self.spin.drag(hold, wheel::bearing(jog.centre, at));
                            self.feel();
                        }
                    }
                    Grip::Lamp { lamp, .. } => self.auto_drag(lamp, at),
                    Grip::Let => {}
                }
            }
            Finger::Up { hold } => {
                let Some(h) = held(self, hold) else {
                    return;
                };
                match self.held.remove(h).grip {
                    Grip::Lamp { lamp, .. } => self.lift(lamp),
                    Grip::Slide { slide, .. } => self.spring(slide),
                    Grip::Jog => self.lift_hand(hold),
                    Grip::Knob { .. } | Grip::Let => {}
                }
            }
            Finger::Cancel { hold } => {
                let Some(h) = held(self, hold) else {
                    return;
                };
                match self.held.remove(h).grip {
                    Grip::Lamp { lamp, before } => {
                        // A key that slept was never pressed.
                        if let Some(&(_, was)) = before.first() {
                            self.take_back(lamp, was);
                        }
                        for (i, v) in before {
                            self.values[i] = v;
                        }
                    }
                    Grip::Slide { slide, from, .. } => self.places[slide] = from,
                    Grip::Knob { knob, from, .. } => self.turns[knob] = from,
                    Grip::Jog => self.lift_hand(hold),
                    Grip::Let => {}
                }
            }
        }
    }
}

impl State {
    /// Whether `owner` is a slider that goes up and down, or a knob: a finger
    /// going sideways there is none of its business.
    pub fn upright(&self, owner: u64) -> bool {
        self.slots.iter().any(|face| {
            let live = &face.live;
            let n = face.zones.iter().position(|&o| o == owner);
            let slide = n.and_then(|n| n.checked_sub(live.lamps.len()));
            slide.is_some_and(|n| match live.slides.get(n) {
                Some(slide) => slide.travel.axis == 1,
                None => n < live.slides.len() + live.knobs.len(),
            })
        })
    }

    /// Puts the slide or the knob whose zone is `owner` back where it
    /// starts. Whether it is one.
    pub fn rest(&mut self, owner: u64) -> bool {
        self.slots.iter_mut().any(|face| {
            let n = face.zones.iter().position(|&o| o == owner);
            n.is_some_and(|n| face.rest(n))
        })
    }
}

impl Mode for State {
    /// Drawn over each product's face by `faces::show`.
    fn show(&mut self, _cx: &Cx, _ui: &mut Ui, _rect: Rect, _asks: &mut Asks) {}

    fn owns(&self, owner: u64) -> bool {
        self.slots.iter().any(|face| face.zones.contains(&owner)) || self.waves.owns(owner)
    }

    fn has(&self, hold: u64) -> bool {
        self.slots
            .iter()
            .any(|face| face.held.iter().any(|h| h.hold == hold))
            || self.waves.has(hold)
    }

    fn finger(&mut self, cx: &Cx, (finger, now_ms): (Finger, f64), out: &mut Vec<Action>) {
        let on_wave = match finger {
            Finger::Down { owner, .. } => self.waves.owns(owner),
            Finger::Move { hold, .. } | Finger::Up { hold } | Finger::Cancel { hold } => {
                self.waves.has(hold)
            }
        };
        if on_wave {
            return self.on_wave((finger, now_ms), cx.slop, out);
        }
        let takes = |face: &&mut Console| match finger {
            Finger::Down { owner, .. } => face.zones.contains(&owner),
            Finger::Move { hold, .. } | Finger::Up { hold } | Finger::Cancel { hold } => {
                face.held.iter().any(|h| h.hold == hold)
            }
        };
        let Some(face) = self.slots.iter_mut().find(takes) else {
            return;
        };
        // From that face's own origin, where its controls stand.
        let finger = match finger {
            Finger::Down { hold, owner, at } => Finger::Down {
                hold,
                owner,
                at: at - face.corner,
            },
            Finger::Move { hold, at } => Finger::Move {
                hold,
                at: at - face.corner,
            },
            other => other,
        };
        face.now = now_ms;
        face.touch(finger);
    }

    fn tick(&mut self, _cx: &Cx, now_ms: f64, _out: &mut Vec<Action>) {
        self.stays(now_ms);
    }

    fn idle(&self) -> bool {
        self.slots.iter().all(|face| face.held.is_empty()) && self.waves.idle()
    }
}
