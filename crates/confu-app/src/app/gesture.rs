//! Gestures: the kernel's output moved onto the controls and the view.

use super::scrolls::Goes;
use super::*;
use crate::control::{Dial, Target};
use crate::pull::{across, slack};

impl App {
    /// Moves the controls and the view as the kernel says. Returns whether
    /// anything changed.
    pub(super) fn grip(&mut self, out: Vec<Out>, now_ms: f64) -> bool {
        let mut changed = false;
        for record in out {
            if self.glide.follow(&record) {
                changed = true;
                continue;
            }
            let twice = self.twice.follow(&record, now_ms);
            if let Out::End { hold } | Out::Cancel { hold } = record {
                self.scrolls.end(hold);
            }
            match record {
                Out::Begin { hold, owner, at } if self.views.owns(owner) => {
                    if self.views.faces.upright(owner) {
                        self.scrolls.watch(hold, at);
                    }
                    let at = pos2(at.x, at.y) / self.scale;
                    changed |= self.finger(
                        Finger::Down {
                            hold: hold.0,
                            owner,
                            at,
                        },
                        now_ms,
                    );
                }
                Out::Begin { hold, owner, at } => {
                    if let Some(&(.., key)) = self.strip_zones.iter().find(|k| k.0 == owner) {
                        let at = pos2(at.x, at.y) / self.scale;
                        match key {
                            StripKey::Track(track, _) if self.strip.playing() => {
                                changed |= self.play_track(track, 0, Some(hold.0), now_ms);
                            }
                            StripKey::Track(key, from) | StripKey::Group(key, from)
                                if !self.strip.playing() =>
                            {
                                self.strip.down(hold.0, key, from, at, now_ms);
                            }
                            key => self.strip.pin(hold.0, key, at, now_ms),
                        }
                        continue;
                    }
                    let Some(control) = self.controls.iter().find(|c| c.owner == owner) else {
                        // 0 is what egui presses.
                        if owner != 0 {
                            self.pulls.begin(hold, owner, at);
                            changed = true;
                        }
                        continue;
                    };
                    let control = control.clone();
                    self.yield_knobs(&control, now_ms);
                    self.follow();
                    let ours = insert::moves(&control);
                    let locking = self.locking.filter(|_| !ours);
                    let control = control.within(locking.map(|(scene, _)| scene));
                    let from = control.from(self.document(ours).project());
                    let Some(target) = control.to(from, at, at).target() else {
                        continue;
                    };
                    // The finger holds its control from the moment it
                    // lands; one someone else holds stays theirs.
                    // With a scene held it locks into that hold's gesture.
                    let hold_on =
                        locking.filter(|&(scene, _)| target == confu_song::Target::Scene(scene));
                    let gesture = hold_on.map_or_else(|| self.next_gesture(), |(_, joined)| joined);
                    let locks = hold_on.map(|_| control.locks(self.session.project()));
                    if locks.is_some()
                        || (self.document(ours))
                            .grab(Actor::User, gesture, target, now_ms)
                            .is_ok()
                    {
                        if locks.is_some() {
                            self.views.perform.used();
                        }
                        self.grips.push(Grip {
                            hold,
                            gesture,
                            control,
                            from,
                            start: at,
                            since: now_ms,
                            locks,
                            across: None,
                        });
                    }
                }
                Out::Drive { hold, at } => {
                    self.pulls.drive(hold, at);
                    if let Some(g) = self.grips.iter_mut().find(|g| g.hold == hold) {
                        let document = match insert::moves(&g.control) {
                            true => self.insert.session(),
                            false => &mut self.session,
                        };
                        g.from = g.control.from(document.project());
                        g.start = at;
                    }
                }
                // A held key plays on: bent, softer or harder.
                Out::Move { hold, at } if self.sounding.has(hold.0) => {
                    let at = pos2(at.x, at.y) / self.scale;
                    let mut shapes = Vec::new();
                    self.sounding.bend(hold.0, [at.x, at.y], &mut shapes);
                    self.out.shapes(&shapes);
                }
                Out::Move { hold, at } if self.scrolls.moves(hold) => {
                    changed |= self.carry(hold, at);
                }
                Out::Move { hold, at } if self.views.has(hold.0) => {
                    let at = match self.scrolls.goes(hold, at) {
                        Goes::Nowhere => continue,
                        Goes::To(at) => at,
                        Goes::Across(start) => {
                            changed |= self.finger(Finger::Cancel { hold: hold.0 }, now_ms);
                            changed |= self.scroll(hold, start, at);
                            continue;
                        }
                    };
                    let at = pos2(at.x, at.y) / self.scale;
                    changed |= self.finger(Finger::Move { hold: hold.0, at }, now_ms);
                }
                Out::Move { hold, at } if self.strip.has(hold.0) => {
                    changed |=
                        self.strip
                            .moved(hold.0, pos2(at.x, at.y) / self.scale, SLOP / self.scale);
                }
                Out::Move { hold, at } if self.pulls.has(hold) => {
                    self.pulls.moved(hold, at);
                    let goes = self.pulls.sideways(hold);
                    if let Some((_, start)) = goes.filter(|on| self.dials.contains(&on.0)) {
                        self.pulls.end(hold, pull::State::Cancelled);
                        self.scroll(hold, start, at);
                    }
                    changed = true;
                }
                Out::Move { hold, at } => {
                    if let Some(swiped) = self.swipe(hold, at) {
                        changed |= swiped;
                        continue;
                    }
                    if let Some(g) = self.grips.iter().find(|g| g.hold == hold) {
                        let (gesture, to) = (g.gesture, g.control.to(g.from, g.start, at));
                        let (moved, picked) = self.drive(gesture, to, now_ms);
                        changed |= moved.unwrap_or(false);
                        let grip = self.grips.iter_mut().find(|g| g.hold == hold);
                        if let Some(g) = grip.filter(|_| picked) {
                            g.from = g.control.from(self.session.project());
                            g.start = at;
                        }
                    }
                }
                // A key lets go: latched under Hold; called off, never.
                Out::End { hold } | Out::Cancel { hold } if self.sounding.has(hold.0) => {
                    let latch = matches!(record, Out::End { .. }) && self.modes.hold;
                    let mut live = Vec::new();
                    self.sounding.lift(hold.0, latch, &mut live);
                    self.out.notes(&live);
                    changed = true;
                }
                Out::End { hold } if self.views.has(hold.0) => {
                    changed |= self.finger(Finger::Up { hold: hold.0 }, now_ms);
                    changed |= twice.is_some_and(|owner| self.views.faces.rest(owner));
                }
                Out::End { hold } if self.strip.has(hold.0) => {
                    let shift = self.ctx.input(|i| i.modifiers.shift);
                    let ask = self.strip.up(hold.0, now_ms, shift);
                    changed |= self.strip_ask(ask, now_ms);
                }
                Out::End { hold } | Out::Cancel { hold } if self.pulls.has(hold) => {
                    let state = match record {
                        Out::End { .. } => pull::State::Dropped,
                        _ => pull::State::Cancelled,
                    };
                    self.pulls.end(hold, state);
                    if twice.is_some() {
                        self.pulls.again(hold);
                    }
                    changed = true;
                }
                Out::Cancel { hold } if self.strip.has(hold.0) => {
                    changed |= self.strip.cancel(hold.0);
                }
                Out::Cancel { hold } if self.views.has(hold.0) => {
                    changed |= self.finger(Finger::Cancel { hold: hold.0 }, now_ms);
                }
                Out::End { hold } => {
                    let Some(g) = self.release(hold) else {
                        continue;
                    };
                    let locked = g.locks.unwrap_or_default().iter().any(Option::is_some);
                    // After a swipe the sound stays as it was.
                    if g.across == Some(true) {
                        // Past its reach it turns the bank.
                        let swipe = core::mem::take(&mut self.views.wheel.swipe);
                        if g.locks.is_none() {
                            self.session.cancel(Actor::User, g.gesture).ok();
                        }
                        if swipe.abs() * self.scale > SWIPE {
                            self.turn_bank(if swipe < 0.0 { 1 } else { -1 });
                        }
                        changed = true;
                    } else if g.locks.is_some() {
                        // A tap on what the held scene locks lets it go.
                        if g.across.is_none() && locked {
                            let free = g.control.relock([None; 2]);
                            let done = self.session.update(Actor::User, g.gesture, free, now_ms);
                            changed |= done.unwrap_or(false);
                        }
                    } else if twice.is_some() && g.control.resets {
                        self.call_off(g.gesture).ok();
                        changed |= self.run(vec![Action::Edit(g.control.unset())], now_ms);
                    } else {
                        changed |= self.finish(g.gesture, now_ms);
                        let tempo = Target::Song(Dial::Tempo(self.session.cue().song));
                        if g.across.is_none() && g.control.target == tempo {
                            changed |= self.tap_tempo(g.since, now_ms);
                        }
                    }
                }
                Out::Cancel { hold } => {
                    if let Some(g) = self.release(hold) {
                        changed |= core::mem::take(&mut self.views.wheel.swipe) != 0.0;
                        let done = match g.locks {
                            // The hold's other locks stay.
                            Some(locks) => {
                                let back = g.control.relock(locks);
                                self.session.update(Actor::User, g.gesture, back, now_ms)
                            }
                            None => self.call_off(g.gesture),
                        };
                        changed |= done.unwrap_or(false);
                    }
                }
                Out::View { pan, zoom, about } => {
                    // Scaled about where the fingers were, then moved with
                    // them: the same view as pan-then-scale, but a pan
                    // that starts a pinch at fit, where nothing pans, is
                    // not lost.
                    let mut stage = self.stage;
                    let pan = vec2(pan.x, pan.y);
                    let was = pos2(about.x, about.y) - pan;
                    let spare = self.scroll.spare(now_ms / 1000.0);
                    stage.pinch(zoom, spare, was, self.window);
                    stage.pan_by(pan, self.window);
                    changed |= self.view(stage);
                }
            }
        }
        changed |= self.follow();
        self.perform();
        changed
    }

    /// Brings the page's `events` to points at the scale of the frame they
    /// landed on, and takes the wheel turns that move the device: with
    /// Ctrl or the command key they zoom it about the pointer, and
    /// zoomed in, plain ones pan it. Zoomed in on several consoles, a
    /// sideways swipe goes along them from its first move to its last,
    /// whatever control passes under the pointer.
    pub(super) fn land(&mut self, events: &mut Vec<Event>, now_s: f64) {
        let (s, window) = (self.scale, self.window);
        let mut stage = self.stage;
        events.retain_mut(|event| {
            if let Event::PointerMoved(at) = event {
                self.pointer = *at;
            }
            self.nudge.follow(event);
            match event {
                Event::PointerMoved(at) => *at = *at / s,
                Event::PointerButton { pos, .. } | Event::Touch { pos, .. } => *pos = *pos / s,
                Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                    ..
                } => {
                    let px = *delta
                        * match unit {
                            MouseWheelUnit::Point => 1.0,
                            MouseWheelUnit::Line => wheel::STEP,
                            MouseWheelUnit::Page => window.y,
                        };
                    if modifiers.ctrl || modifiers.command || modifiers.mac_cmd {
                        let by = (px.y * WHEEL_ZOOM).exp();
                        stage.pinch(by, self.scroll.spare(now_s), self.pointer, window);
                        return false;
                    }
                    if stage.is_setup() && stage.zoom() > 1.0 && self.scroll.along(px, now_s) {
                        stage.pan_by(px, window);
                        return false;
                    }
                    // The views take it in the page's pixels, whatever the
                    // device's scale, or in a mouse's lines; what they leave
                    // pans the device (see `frame`).
                    if *unit == MouseWheelUnit::Page {
                        *unit = MouseWheelUnit::Point;
                        *delta = px;
                    }
                }
                _ => {}
            }
            true
        });
        self.nudge.settle();
        self.view(stage);
    }

    /// Moves the device to `stage`; whether it moved.
    pub(super) fn view(&mut self, stage: Stage) -> bool {
        let moved = stage != self.stage;
        self.stage = stage;
        moved
    }

    /// Does what a finger on the pads asks. Returns whether anything
    /// changed.
    fn finger(&mut self, finger: Finger, now_ms: f64) -> bool {
        let mut actions = Vec::new();
        (self.views).finger(&cx!(self, now_ms), (finger, now_ms), &mut actions);
        self.run(actions, now_ms)
    }

    /// Takes the move of a finger that does not turn its control: before
    /// it has shown its [way](across), or as it swipes the screen's banks,
    /// slides the rail or scrolls what the control stands on. Returns
    /// whether anything changed, or `None` where the value moves.
    fn swipe(&mut self, hold: Hold, at: Point) -> Option<bool> {
        let g = self.grips.iter_mut().find(|g| g.hold == hold)?;
        let sideways = g.control.sideways;
        let turns = sideways == Sideways::Turns;
        let d = vec2(at.x - g.start.x, at.y - g.start.y);
        if g.across.is_none() {
            if turns {
                // Any way turns it, from here on: nothing jumps.
                if d.length() >= SLOP {
                    g.across = Some(false);
                    let slack = d.normalized() * SLOP;
                    g.start = Point::new(g.start.x + slack.x, g.start.y + slack.y);
                }
            } else {
                g.across = across(d);
                if g.across == Some(false) {
                    g.start.y += slack(d);
                }
            }
        }
        match g.across {
            None => Some(false),
            Some(false) => None,
            Some(true) if sideways == Sideways::Scrolls => {
                let grip = self.release(hold)?;
                if grip.locks.is_none() {
                    self.call_off(grip.gesture).ok();
                }
                Some(self.scroll(hold, grip.start, at))
            }
            Some(true) if sideways == Sideways::Slides => {
                g.start.x = at.x;
                Some(self.slide(-d.x / self.scale))
            }
            Some(true) => {
                let to = d.x / self.scale;
                Some(core::mem::replace(&mut self.views.wheel.swipe, to) != to)
            }
        }
    }

    /// Slides the rail of track keys `by` points on; whether it moved.
    pub(super) fn slide(&mut self, by: f32) -> bool {
        let was = self.strip.scroll();
        self.strip.slide(by) != was
    }

    /// Pushes the screen's sliders on `by`: a send, or a bank round the wheel.
    fn turn_bank(&mut self, by: i32) -> bool {
        let project = self.session.project();
        let Some(track) =
            (self.session.selection().track()).and_then(|seq| banks::track(project, seq))
        else {
            return false;
        };
        let track = &*self.modes.sounding(track);
        let mixer = self.views.area == Area::Mixer;
        let held =
            (self.views.seq.held.filter(|_| !mixer)).and_then(|step| Held::of(&self.session, step));
        let all = banks::of(project, track, mixer, held);
        let Some(to) = banks::pushed(&all, self.views.wheel.bank, by) else {
            return false;
        };
        core::mem::replace(&mut self.views.wheel.bank, to) != to
    }

    fn release(&mut self, hold: Hold) -> Option<Grip> {
        let at = self.grips.iter().position(|g| g.hold == hold)?;
        Some(self.grips.remove(at))
    }

    /// A step of the wheel's or a key's turn on control `id`: it goes on the
    /// turn's gesture while the turn stays on the control and keeps going, or
    /// else begins a new one. Returns whether anything changed.
    pub(super) fn turn(&mut self, id: u64, command: Command, now_ms: f64) -> bool {
        if let Some(hold) = self.joins(&command) {
            self.rest();
            let done = self.session.update(Actor::User, hold, command, now_ms);
            return done.unwrap_or(false);
        }
        let gesture = match self.turning {
            Some((on, gesture, at)) if on == id && now_ms - at < wheel::REST_MS => gesture,
            _ => {
                self.rest();
                self.next_gesture()
            }
        };
        self.turning = Some((id, gesture, now_ms));
        let done = self.drive(gesture, command, now_ms).0;
        done.unwrap_or_else(|e| self.refused(&e, now_ms))
    }

    /// Ends the wheel's turn, if one is under way: its steps are one undo
    /// step, and its control is free for fingers and keys.
    pub(super) fn rest(&mut self) {
        if let Some((_, gesture, at)) = self.turning.take() {
            self.finish(gesture, at);
        }
    }

    pub(super) fn next_gesture(&mut self) -> u64 {
        self.gesture += 1;
        self.gesture
    }
}
