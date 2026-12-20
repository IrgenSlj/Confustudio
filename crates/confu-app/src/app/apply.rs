//! Applying actions: keys, acts, the device, strokes and functions.

use super::*;

impl App {
    /// What a key command asks of the session. Commands whose view is
    /// not built yet ask nothing.
    pub(super) fn keyed(&self, command: keys::Command) -> Option<Action> {
        use keys::Command as K;
        if self.set.product() != Product::Gb1
            && !matches!(
                command,
                K::ZoomIn | K::ZoomOut | K::Fit | K::Show(keys::View::Settings)
            )
        {
            return None;
        }
        Some(match command {
            K::PlayPause => Action::Transport(Input::PlayPause),
            K::Restart => Action::Transport(Input::Restart),
            K::Arm => Action::Transport(Input::Arm(!self.session.transport().armed())),
            K::Metronome => Action::Settings(Settings {
                click: !self.settings.click,
                ..self.settings.clone()
            }),
            K::Undo => Action::Undo,
            K::Redo => Action::Redo,
            K::ZoomIn => Action::Zoom(stage::STEP),
            K::ZoomOut => Action::Zoom(1.0 / stage::STEP),
            K::Fit => Action::Fit,
            K::Show(keys::View::Sequencer) => Action::Area(Area::Sequencer),
            K::Show(keys::View::Mixer) => Action::Area(Area::Mixer),
            K::Show(keys::View::Project) => Action::Area(Area::Project),
            K::Show(keys::View::Instrument) => Action::Panels(Panels {
                instrument: !self.views.panels.instrument,
                ..self.views.panels
            }),
            K::Show(keys::View::Effects) => Action::Panels(Panels {
                effects: !self.views.panels.effects,
                ..self.views.panels
            }),
            K::Show(keys::View::Settings) => match self.sheet {
                Some(Sheet::Settings) => Action::Sheet(None),
                _ => Action::Sheet(Some(Sheet::Settings)),
            },
            K::AddTrack => Action::Pick,
            K::Track(n) => {
                let at = usize::from(n).checked_sub(1)?;
                Action::Select(Select::Track(self.session.project().tracks().get(at)?.seq))
            }
            // From the keyboard at once, as the strip with Shift.
            K::Mute | K::Solo => {
                let tracks = vec![self.session.selection().track()?];
                match command {
                    K::Mute => Action::Mute { tracks, now: true },
                    _ => Action::Solo { tracks, now: true },
                }
            }
            K::PreviousPattern | K::NextPattern => {
                let patterns = self.session.project().patterns();
                let focused = self.session.selection().pattern();
                let at = patterns.iter().position(|p| p.id == focused)?;
                let to = match command {
                    K::NextPattern => at + 1,
                    _ => at.checked_sub(1)?,
                };
                Action::Select(Select::Pattern(patterns.get(to)?.id))
            }
            K::PreviousTrack | K::NextTrack => {
                let tracks = self.session.project().tracks();
                let focused = self.session.selection().track();
                let at = tracks.iter().position(|t| Some(t.seq) == focused)?;
                let to = match command {
                    K::NextTrack => at + 1,
                    _ => at.checked_sub(1)?,
                };
                Action::Select(Select::Track(tracks.get(to)?.seq))
            }
            K::MoveTrackLeft | K::MoveTrackRight => {
                let tracks = self.session.project().tracks();
                let focused = self.ctx.memory(|m| m.focused());
                let track = (tracks.iter().map(|t| t.seq))
                    .find(|&seq| focused == Some(strip::id(seq)))
                    .or(self.session.selection().track())?;
                let at = tracks.iter().position(|t| t.seq == track)?;
                let to = match command {
                    K::MoveTrackRight => at + 1,
                    _ => at.checked_sub(1)?,
                };
                tracks.get(to)?;
                strip::move_to(track, to)
            }
            K::Hints => match self.sheet {
                Some(Sheet::Keyboard { .. }) => Action::Sheet(None),
                _ => Action::Sheet(Some(Sheet::Keyboard { listening: None })),
            },
            // The rest edit what a sheet would cover.
            _ if self.sheet.is_some() => return None,
            K::PreviousStep | K::NextStep | K::ToggleStep => {
                let focus = Focus::of(&self.session)?;
                if self.views.area != Area::Sequencer || self.modes.keys(focus.track) {
                    return None;
                }
                match (command, self.cursor()) {
                    (_, None) => Action::Cursor(0),
                    (K::PreviousStep, _) => Action::Cursor(-1),
                    (K::NextStep, _) => Action::Cursor(1),
                    (_, Some(step)) => Action::Edit(focus.toggle(step, &self.modes)),
                }
            }
            K::OctaveDown | K::OctaveUp => {
                if !self.modes.keys(Focus::of(&self.session)?.track) {
                    return None;
                }
                Action::Function(match command {
                    K::OctaveUp => Function::Up,
                    _ => Function::Down,
                })
            }
            K::Rename => Action::Press(Press::Rename),
            // The picked steps, else the cursor's, else the track, which
            // asks once more.
            K::Delete => match self.views.area {
                Area::Sequencer if !self.session.selection().picks().is_empty() => Action::Clear,
                Area::Sequencer | Area::Mixer => match self.cursor() {
                    Some(step) => {
                        let focus = Focus::of(&self.session)?;
                        focus.step(step)?;
                        Action::Edit(focus.reset(step))
                    }
                    None => Action::Press(Press::Delete),
                },
                _ => return None,
            },
            // Their views are not built yet.
            K::Show(keys::View::Roll | keys::View::Automation)
            | K::Master
            | K::Save
            | K::Export => return None,
        })
    }

    /// Applies the views' actions, then ends the presses the frame no
    /// longer reports. Returns whether anything changed.
    pub(super) fn act(&mut self, actions: Vec<Action>, now_ms: f64) -> bool {
        let changed = self.run(actions, now_ms);
        let pressed = core::mem::take(&mut self.pressed);
        for (id, gesture) in core::mem::replace(&mut self.pressing, pressed) {
            if !self.pressing.iter().any(|p| p.0 == id) {
                self.session.end(Actor::User, gesture);
            }
        }
        self.session.expire(now_ms);
        changed
    }

    /// Applies `actions` in order and says why any was refused. Returns
    /// whether anything changed.
    pub(super) fn run(&mut self, actions: Vec<Action>, now_ms: f64) -> bool {
        let mut changed = false;
        for action in actions {
            changed |= match self.apply(action, now_ms) {
                Outcome::Changed => true,
                Outcome::Same => false,
                Outcome::Refused(e) => self.refused(&e, now_ms),
            };
        }
        changed
    }

    /// Says why the session refused an edit, once while it shows: another
    /// hand holds a place it writes. Other refusals stay quiet: the view
    /// drew a state the song does not allow, and the next frame redraws
    /// it. Returns whether it said anything.
    fn refused(&mut self, e: &SessionError, now_ms: f64) -> bool {
        let SessionError::Held { holder } = e else {
            return false;
        };
        let said = match holder {
            Actor::User => Text::HeldByFinger,
            Actor::Client(_) => Text::HeldByClient,
        };
        let said = said.name();
        if self.speaker.status(now_ms) == Some(said) {
            return false;
        }
        self.speaker.say(said, now_ms);
        true
    }

    /// Applies one action. A stroke the session refused stays refused,
    /// and quiet, until its view ends it.
    pub(super) fn apply(&mut self, action: Action, now_ms: f64) -> Outcome {
        Outcome::of(match action {
            Action::Edit(command) => self.session.apply(Actor::User, None, command, now_ms),
            Action::Gesture { id, command } => {
                let open = self.pressing.iter().find(|p| p.0 == id).map(|p| p.1);
                let gesture = match open {
                    Some(gesture) => gesture,
                    None => self.next_gesture(),
                };
                self.pressed.push((id, gesture));
                match command {
                    Some(command) => self.session.update(Actor::User, gesture, command, now_ms),
                    None => {
                        self.session.hold(Actor::User, gesture, now_ms);
                        Ok(false)
                    }
                }
            }
            Action::Stroke { key, command } => {
                if self.refusing.contains(&key) {
                    return Outcome::Same;
                }
                let open = self.strokes.iter().find(|s| s.0 == key).map(|s| s.1);
                let gesture = open.unwrap_or_else(|| {
                    let gesture = self.next_gesture();
                    self.strokes.push((key, gesture));
                    gesture
                });
                let done = self.session.update(Actor::User, gesture, command, now_ms);
                if done.is_err() {
                    self.refusing.push(key);
                }
                done
            }
            Action::StrokeEnd(key) => {
                if let Some(gesture) = self.stroke(key) {
                    self.session.end(Actor::User, gesture);
                }
                Ok(false)
            }
            Action::StrokeCancel(key) => match self.stroke(key) {
                Some(gesture) => self.session.cancel(Actor::User, gesture),
                None => Ok(false),
            },
            Action::Undo => {
                self.rest();
                self.session.undo(Actor::User)
            }
            Action::Redo => {
                self.rest();
                self.session.redo(Actor::User)
            }
            Action::Paste => self.session.paste(Actor::User, None, now_ms),
            Action::Clear => self.session.clear(Actor::User, now_ms),
            action => Ok(self.device(action, now_ms)),
        })
    }

    /// Applies an action that leaves the song alone: device state, the
    /// transport, or an edit with its own path. Returns whether anything
    /// changed.
    fn device(&mut self, action: Action, now_ms: f64) -> bool {
        match action {
            Action::Say(said) => {
                self.speaker.say(&said, now_ms);
                true
            }
            Action::Turn { id, command } => self.turn(id, command, now_ms),
            Action::Transport(input) => {
                let effects = self.session.transport_step(input);
                let playhead = self.playhead(now_ms);
                self.link.effects(&effects, playhead, &mut self.out);
                if effects.contains(&Effect::Silence) {
                    self.speaker.say(Text::SoundOff.name(), now_ms);
                }
                !effects.is_empty()
            }
            Action::Home => self.home(now_ms),
            Action::Dismiss => {
                self.notes.dismiss();
                let off = Settings {
                    status: false,
                    ..self.settings.clone()
                };
                self.set(off);
                true
            }
            Action::Full => {
                self.full = true;
                false
            }
            Action::Look => {
                let next = if self.tokens.theme == STAGE {
                    STUDIO
                } else {
                    STAGE
                };
                self.switched = Some(next);
                self.theme(next)
            }
            Action::Zoom(by) => {
                let mut stage = self.stage;
                let centre = (self.window / 2.0).to_pos2();
                stage.zoom_at(stage.zoom() * by, centre, self.window);
                self.view(stage)
            }
            Action::Fit => self.view(self.stage.refit()),
            Action::Set(change) => {
                let gone = match change {
                    Change::Remove(at) => {
                        let mut shown = self.set;
                        shown.change(Change::Show(at));
                        shown
                            .slot()
                            .filter(|&s| s < usize::from(crate::product::DECKS))
                    }
                    _ => None,
                };
                let before = self.set.product();
                if !self.set.change(change) {
                    return false;
                }
                // A PL-1 taken away leaves its place to the next one, fresh.
                if let Some(slot) = gone {
                    self.views.faces.forget(slot);
                }
                let product = self.set.product();
                if product == before {
                    return true;
                }
                self.view(Stage::fit(product.size(), product.reach()))
            }
            Action::Area(area) => {
                // A view picked on a narrow window shows: the drawer shuts.
                let shut = stage::narrow(self.window) && self.views.panels.any();
                if shut {
                    self.views.panels = Panels::default();
                }
                core::mem::replace(&mut self.views.area, area) != area || shut
            }
            Action::Bank(bank) => core::mem::replace(&mut self.views.wheel.bank, bank) != bank,
            Action::Panels(open) => self.open(open),
            Action::Pick => {
                self.views.instrument.pick();
                let open = Panels {
                    instrument: true,
                    ..self.views.panels
                };
                self.open(open);
                true
            }
            Action::Press(press) => {
                let Some(track) = self.session.selection().track() else {
                    return false;
                };
                let shown = self.views.panels.instrument;
                self.views.instrument.press(track, press, shown);
                self.open(Panels {
                    instrument: true,
                    ..self.views.panels
                });
                true
            }
            Action::Cursor(by) => {
                let Some(length) = Focus::of(&self.session).map(|f| f.length()) else {
                    return false;
                };
                let to = match self.cursor() {
                    Some(step) => (step as isize + by).rem_euclid(length as isize) as usize,
                    None => self.session.selection().bar() * PAGE,
                };
                self.views.seq.pinned = true;
                self.session.select(Select::Bar(to / PAGE));
                (self.ctx).memory_mut(|m| m.request_focus(seq::id(to % PAGE)));
                true
            }
            Action::Cue(cue) => self.session.cue_to(cue),
            Action::Select(change) => {
                self.views.seq.pinned |= matches!(change, Select::Bar(_));
                // On the device the pattern chosen is the one that
                // plays; the engine starts it at loop end.
                let cue = self.session.cue();
                let cued = match change {
                    Select::Pattern(pattern) => self.session.cue_to(Cue { pattern, ..cue }),
                    _ => false,
                };
                self.session.select(change) | cued
            }
            Action::Length {
                length,
                every,
                turn,
            } => self.length(length, every, turn, now_ms),
            Action::Copy => self.copy(now_ms),
            Action::Function(function) => self.function(function, now_ms),
            Action::Tap(key) => self.views.seq.keys && self.strike(None, key, now_ms),
            Action::Strike { finger, key, at } => {
                self.strike(Some((finger, [at.x, at.y])), key, now_ms)
            }
            Action::Audition => self.audition(now_ms),
            Action::Sheet(open) => {
                let changed = core::mem::replace(&mut self.sheet, open) != open;
                if changed && open == Some(Sheet::Stats) {
                    self.stats.restart();
                }
                changed
            }
            Action::Settings(settings) => self.set(settings),
            Action::Preview => {
                let transport = self.session.transport();
                if transport.armed() || transport.recording() {
                    return false;
                }
                self.sheet = None;
                self.saver.show(now_ms, true);
                true
            }
            Action::Wake { track, at } => {
                if !self.saver.wake(at, now_ms) {
                    return false;
                }
                let name = (self.session.project().tracks().iter())
                    .find(|t| Some(t.seq) == track)
                    .map(|t| t.name.to_uppercase());
                match track.zip(name) {
                    Some((seq, name)) => {
                        self.session.select(Select::Track(seq));
                        self.speaker
                            .say(&Text::UpFront.with(name).to_uppercase(), now_ms);
                    }
                    // Woken from the keyboard, or beside the Band, the keys
                    // go on from the wheel.
                    None => self.views.wheel.focus = true,
                }
                true
            }
            Action::Bind(command, combo) => {
                let mut settings = self.settings.clone();
                let said = match settings.keys.bind(command, combo) {
                    Err(combo) => Text::KeyKept.with(combo.label()),
                    Ok(taken) => {
                        let set = format!("{}: {}", command.name(), combo.label());
                        match taken {
                            Some(from) => format!("{set}, {}", Text::KeyTaken.with(from.name())),
                            None => set,
                        }
                    }
                };
                self.speaker.say(&said, now_ms);
                self.sheet = Some(Sheet::Keyboard { listening: None });
                self.set(settings);
                true
            }
            Action::Mute { tracks, now } => self.mute(&tracks, false, now, now_ms),
            Action::Solo { tracks, now } => self.mute(&tracks, true, now, now_ms),
            Action::Edit(_)
            | Action::Gesture { .. }
            | Action::Stroke { .. }
            | Action::StrokeEnd(_)
            | Action::StrokeCancel(_)
            | Action::Undo
            | Action::Redo
            | Action::Paste
            | Action::Clear => unreachable!("applied by the session"),
        }
    }

    /// Takes the stroke `key` off the table: its gesture, if it was under
    /// way.
    fn stroke(&mut self, key: u64) -> Option<u64> {
        self.refusing.retain(|&k| k != key);
        let at = self.strokes.iter().position(|s| s.0 == key)?;
        Some(self.strokes.remove(at).1)
    }

    /// What a function key does; a change of mode is said on the dot
    /// display. Returns whether anything changed.
    fn function(&mut self, function: Function, now_ms: f64) -> bool {
        let Some(focus) = Focus::of(&self.session) else {
            return false;
        };
        let track = focus.track;
        let melodic = matches!(track.kind, TrackKind::Melodic { .. });
        let mut live = Vec::new();
        let said = match function {
            Function::Up | Function::Down if self.modes.keys(track) => {
                if !self.modes.octave(function == Function::Up) {
                    return false;
                }
                // Named by its lowest key.
                let low = self.modes.semitone(PAGE - COLUMNS);
                play::name(track, low).map(|name| Text::OctaveSaid.with(name))
            }
            Function::Up | Function::Down => {
                let bar = self.session.selection().bar();
                let bars = focus.length().div_ceil(PAGE).max(1);
                let to = match function {
                    Function::Up => bar.checked_sub(1),
                    _ => Some(bar + 1).filter(|&to| to < bars),
                };
                self.views.seq.pinned = true;
                return to.is_some_and(|to| self.session.select(Select::Bar(to)));
            }
            Function::Hold => {
                self.modes.hold = !self.modes.hold;
                if !self.modes.hold {
                    self.sounding.unlatch(&mut live);
                }
                None
            }
            Function::Chromatic | Function::Chords if !melodic => return false,
            Function::Chromatic => {
                self.modes.chromatic = !self.modes.chromatic;
                let said = if self.modes.chromatic {
                    Text::KeysSaid
                } else {
                    Text::StepsSaid
                };
                Some(said.name().to_owned())
            }
            // Chords plays on the keys: it turns them on.
            Function::Chords => {
                self.modes.chords = !self.modes.chords;
                self.modes.chromatic |= self.modes.chords;
                let said = if self.modes.chords {
                    Text::ChordsOn
                } else {
                    Text::ChordsOff
                };
                Some(said.name().to_owned())
            }
            Function::Velocity(velocity) => {
                self.modes.pick(velocity);
                None
            }
        };
        // The keys play; the pick of steps they hid is let go.
        if self.modes.chromatic && melodic {
            self.session.select(Select::Unpick);
        }
        self.out.notes(&live);
        if let Some(said) = said {
            self.speaker.say(&said, now_ms);
        }
        true
    }
}
