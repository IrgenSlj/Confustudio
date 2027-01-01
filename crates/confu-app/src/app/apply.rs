//! Applying actions: keys, acts, the device, strokes and functions.

use super::*;

impl App {
    /// What a key command asks of the session, if anything here.
    pub(super) fn keyed(&self, command: keys::Command) -> Option<Action> {
        use keys::Command as K;
        if self.set.product() != Product::Gb1 && !command.shared() {
            return None;
        }
        Some(match command {
            K::PlayPause => Action::Transport(Input::PlayPause),
            K::Restart => Action::Transport(Input::Restart),
            K::Arm => Action::Transport(Input::Arm(!self.session.transport().armed())),
            K::Capture => Action::Capture,
            K::Metronome => {
                let mut settings = self.settings.clone();
                settings.metronome.on = !settings.metronome.on;
                Action::Settings(settings)
            }
            K::Undo => Action::Undo,
            K::Redo => Action::Redo,
            K::ZoomIn => Action::Zoom(stage::STEP),
            K::ZoomOut => Action::Zoom(1.0 / stage::STEP),
            K::Fit => Action::Fit,
            K::Show(keys::View::Sequencer) => Action::Area(Area::Sequencer),
            K::Show(keys::View::Mixer) => Action::Area(Area::Mixer),
            K::Show(keys::View::Roll) => Action::Area(Area::Roll),
            K::Show(keys::View::Project) => Action::Area(Area::Project),
            K::Show(keys::View::Automation) => Action::Area(Area::Automation),
            K::Show(keys::View::Instrument) => Action::Panels(Panels {
                instrument: !self.views.panels.instrument,
                ..self.views.panels
            }),
            K::Show(keys::View::Effects) => Action::Panels(Panels {
                effects: !self.views.panels.effects,
                ..self.views.panels
            }),
            K::Show(keys::View::Settings) => match self.sheet {
                Some(Sheet::Settings(_)) => Action::Sheet(None),
                _ => Action::Sheet(Some(Sheet::Settings(Page::General))),
            },
            K::AddTrack => Action::Pick,
            K::Track(n) => {
                let at = usize::from(n).checked_sub(1)?;
                Action::Select(Select::Track(self.session.project().tracks().get(at)?.seq))
            }
            K::Mute if self.locking.is_some() => Action::MuteScenes,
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
            K::MoveTrackLeft | K::MoveTrackRight => self.step_key(command == K::MoveTrackRight)?,
            K::Hints => match self.sheet {
                Some(Sheet::Settings(Page::Keyboard { .. })) => Action::Sheet(None),
                _ => Action::Sheet(Some(Sheet::Settings(Page::KEYBOARD))),
            },
            // The rest edit what a sheet would cover.
            _ if self.sheet.is_some() => return None,
            K::PreviousStep | K::NextStep | K::ToggleStep => {
                let focus = Focus::of(&self.session)?;
                if self.views.area != Area::Sequencer || self.plays() {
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
                if !self.plays() {
                    return None;
                }
                Action::Function(match command {
                    K::OctaveUp => Function::Up,
                    _ => Function::Down,
                })
            }
            K::Rename => Action::Press(Press::Rename),
            K::Delete if self.locking.is_some() => Action::Clear,
            // The picked steps, else the cursor's, else the track, which
            // asks once more.
            K::Delete => match self.views.area {
                Area::Sequencer | Area::Roll if !self.session.selection().picks().is_empty() => {
                    Action::Clear
                }
                Area::Sequencer | Area::Mixer => match self.cursor() {
                    Some(step) => {
                        let focus = Focus::of(&self.session)?;
                        focus.step(step)?;
                        Action::Edit(focus.reset(step, &self.modes))
                    }
                    None if self.views.area == Area::Mixer => {
                        let asked = self.views.mixer.asked(&self.session);
                        Action::Delete(asked.map_or(Delete::Ask, |_| Delete::Confirm))
                    }
                    None => Action::Press(Press::Delete),
                },
                Area::Automation => Action::Edit(self.views.automation.removal(&self.session)?),
                _ => return None,
            },
            K::Master => Action::MixKey(StripKey::Master),
            K::Group => Action::MixKey(StripKey::Gather),
            K::Export => Action::Page(Ask::SaveSong(None)),
            // The song keeps itself, and the page knows whether it could.
            K::Save => match &self.locked {
                Some(why) => Action::Sheet(Some(*why)),
                None => Action::Page(Ask::Kept),
            },
        })
    }

    /// Applies the views' actions, then ends the presses the frame no
    /// longer reports. Returns whether anything changed.
    pub(super) fn act(&mut self, actions: Vec<Action>, now_ms: f64) -> bool {
        let changed = self.run(actions, now_ms) | self.follow();
        self.session.expire(now_ms);
        self.insert.expire(now_ms);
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
    /// hand holds a place it writes, or another tab has the song. Other
    /// refusals stay quiet: the view drew a state the song does not allow,
    /// and the next frame redraws it. Returns whether it said anything.
    pub(super) fn refused(&mut self, e: &SessionError, now_ms: f64) -> bool {
        if *e == SessionError::ReadOnly && self.sheet.is_none() {
            self.sheet.clone_from(&self.locked);
            return true;
        }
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
        if let Action::Edit(command)
        | Action::Turn { command, .. }
        | Action::Stroke { command, .. } = &action
        {
            self.views.automation.touched(&self.session, command);
        }
        Outcome::of(match action {
            Action::Edit(command) if insert::owns(&command) => {
                (self.insert.session()).apply(Actor::User, None, command, now_ms)
            }
            Action::Edit(mut command) => {
                let hands = self.takes(None, &mut command, now_ms);
                let command = (self.trips).mend(self.session.project(), command, now_ms);
                let done = match self.joins(&command) {
                    Some(hold) => self.session.update(Actor::User, hold, command, now_ms),
                    None => self.session.apply(Actor::User, None, command, now_ms),
                };
                if done.is_ok() {
                    self.hands.take(hands);
                }
                done
            }
            Action::Load(command) => {
                let session = self.document(insert::owns(&command));
                session.apply(Actor::User, None, command, now_ms)
            }
            Action::FitSound(command, before) => {
                self.studies.keep(before);
                self.session.apply(Actor::User, None, command, now_ms)
            }
            Action::Stroke { key, command } => {
                if self.refusing.contains(&key) {
                    return Outcome::Same;
                }
                let gesture = self.open_stroke(key);
                let session = self.document(insert::owns(&command));
                let done = session.update(Actor::User, gesture, command, now_ms);
                if done.is_err() {
                    self.refusing.push(key);
                }
                done
            }
            Action::Write { key, command } => {
                let gesture = self.open_stroke(key);
                let (done, picked) = self.drive(gesture, command.clone(), now_ms);
                // It stands under the finger, not where the curve had it.
                match picked {
                    true => self.drive(gesture, command, now_ms).0,
                    false => done,
                }
            }
            Action::StrokeEnd(key) => {
                let gesture = self.stroke(key);
                Ok(gesture.is_some_and(|gesture| self.finish(gesture, now_ms)))
            }
            Action::StrokeCancel(key) => match self.stroke(key) {
                Some(gesture) => self.call_off(gesture),
                None => Ok(false),
            },
            Action::Undo => {
                self.rest();
                self.history(Session::undo)
            }
            Action::Redo => {
                self.rest();
                self.history(Session::redo)
            }
            Action::Capture => {
                self.rest();
                self.session.capture(Actor::User, now_ms)
            }
            Action::Paste => self.paste(now_ms),
            Action::Clear => self.clear(now_ms),
            Action::Assign(scene) => self.assign(scene, now_ms),
            action => Ok(self.device(action, now_ms)),
        })
    }

    /// Applies an action that leaves the song alone: device state, the
    /// transport, or an edit with its own path. Returns whether anything
    /// changed.
    fn device(&mut self, action: Action, now_ms: f64) -> bool {
        match action {
            // Those that always change something.
            Action::Say(said) => self.speaker.say(&said, now_ms),
            Action::GoOnInLight => self.go_on_in_light(now_ms),
            Action::Dismiss => self.notes.dismiss(),
            Action::LoadTake(player, ask) => {
                self.asked = Some(player);
                self.ask_page(ask, now_ms);
            }
            Action::AutoCue(player, how) => self.views.faces.pick_auto(player, how),
            Action::Feed(strip) => self.feed(strip),
            Action::DropCue(player, cue) => self.views.faces.drop_cue(player, cue),
            Action::Page(ask) => self.ask_page(ask, now_ms),
            Action::Pick => self.pick_instrument(),
            Action::Shift => self.views.mixer.turn(),
            Action::MuteScenes => self.mute_scenes(now_ms),
            Action::TrackPadMode => self.strip.toggle_play(),
            Action::Throw(mix, throw) => self.pick_throw(mix, throw),
            Action::Preset(answer) => self.answer(answer),
            Action::FindSound(sampler) => self.find_sound(sampler, now_ms),
            Action::Bind(command, combo) => self.bind(command, combo, now_ms),
            // Those that tell whether they did.
            Action::Turn { id, command } => return self.turn(id, command, now_ms),
            Action::Back => return self.hands.back(),
            Action::TapTempo => return self.tap_tempo(now_ms, now_ms),
            Action::Transport(input) => return self.roll(input, now_ms),
            Action::Home => return self.home(now_ms),
            Action::Full => {
                self.full = true;
                return false;
            }
            Action::Look => return self.switch_look(),
            Action::Pan(by) => return self.pan(by),
            Action::Zoom(by) => return self.zoom(by),
            Action::Fit => return self.view(self.stage.refit()),
            Action::SwitchBench(shows) => return self.switch_bench(shows),
            Action::Set(change) => return self.change_set(change),
            Action::Area(area) => return self.show_area(area),
            Action::Bank(bank) => {
                return core::mem::replace(&mut self.views.wheel.bank, bank) != bank;
            }
            Action::Tone => {
                self.views.wheel.tone ^= true;
                return true;
            }
            Action::Scale(tunes) => {
                return self.views.wheel.tunes.replace(tunes) != Some(tunes);
            }
            Action::Panels(open) => return self.open(open),
            Action::Return(send) => return self.open_return(send, now_ms),
            Action::Master => return self.take_master(now_ms),
            Action::MixKey(key) => return self.mix_key(key, now_ms),
            Action::Fold(strip) => return self.fold(strip, now_ms),
            Action::Unpick => return self.strip.unpick(),
            Action::Delete(step) => return self.delete(step, now_ms),
            Action::Remove { target, recordings } => {
                return self.remove(target, recordings, now_ms);
            }
            Action::Press(press) => return self.press_action(press),
            Action::Cursor(by) => return self.move_cursor(by),
            Action::Cue(cue) => return self.session.cue_to(cue),
            Action::Select(change) => return self.select(change),
            Action::Length {
                length,
                every,
                turn,
            } => return self.length(length, every, turn, now_ms),
            Action::Copy => return self.copy_scene(now_ms) || self.copy(now_ms),
            Action::Function(function) => return self.function(function, now_ms),
            Action::Tap(key) => return self.views.seq.keys && self.strike(None, key, now_ms),
            Action::Strike { finger, key, at } => {
                return self.strike(Some((finger, [at.x, at.y])), key, now_ms);
            }
            Action::Key { finger, notes } => {
                let finger = finger.map(|(hold, at)| (hold, [at.x, at.y]));
                return self.strike_roll(finger, &notes, now_ms);
            }
            Action::TapCut => return self.tap_cut(now_ms),
            Action::TapsDone => return self.taps_done(now_ms),
            Action::Lift(finger) => return self.lift(finger),
            Action::Audition => return self.audition(now_ms),
            Action::TapTrack(track, finger) => return self.play_track(track, 0, finger, now_ms),
            Action::Sheet(open) => return self.open_sheet(open, now_ms),
            Action::Settings(settings) => return self.set(settings),
            Action::Preview => return self.preview(now_ms),
            Action::Wake { track, at } => return self.wake(track, at, now_ms),
            Action::Slide(by) => return self.slide(by),
            Action::ClearClips => return self.views.mixer.meters.clear(),
            Action::Mute { tracks, now } => return self.mute(&tracks, false, now, now_ms),
            Action::Solo { tracks, now } => return self.mute(&tracks, true, now, now_ms),
            Action::Edit(_)
            | Action::Load(_)
            | Action::FitSound(..)
            | Action::Stroke { .. }
            | Action::Write { .. }
            | Action::StrokeEnd(_)
            | Action::StrokeCancel(_)
            | Action::Undo
            | Action::Redo
            | Action::Capture
            | Action::Paste
            | Action::Clear
            | Action::Assign(_) => unreachable!("applied by the session"),
        }
        true
    }

    /// The gesture of the stroke `key`, or a new one for it.
    fn open_stroke(&mut self, key: u64) -> u64 {
        if let Some(open) = self.strokes.iter().find(|s| s.0 == key) {
            return open.1;
        }
        let gesture = self.next_gesture();
        self.strokes.push((key, gesture));
        gesture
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
        let kit = Kit::of(&self.session, &self.modes).map(|kit| (kit.turn, kit.turns));
        let mut live = Vec::new();
        let said = match function {
            Function::Up | Function::Down if let Some((turn, turns)) = kit => {
                let to = match function {
                    Function::Up => Some(turn + 1).filter(|&to| to < turns),
                    _ => turn.checked_sub(1),
                };
                self.modes.kit = to.unwrap_or(turn);
                return to.is_some();
            }
            Function::Up | Function::Down if self.modes.keys(track) => {
                if !self.modes.octave(function == Function::Up) {
                    return false;
                }
                // Named by its lowest key.
                let low = self.modes.key(track, focus.scale, PAGE - COLUMNS);
                play::name(track, low).map(|name| Text::OctaveSaid.with(name))
            }
            Function::Up | Function::Down => {
                let bar = self.session.selection().bar();
                let bars = focus.pages.count(focus.length());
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
            Function::Fold { held } => {
                self.modes.guide = self.modes.guide.next(held);
                let said = match self.modes.guide {
                    Guide::On => Text::ScaleOnSaid,
                    Guide::Off => Text::ScaleOffSaid,
                    Guide::Folded => Text::ScaleFoldedSaid,
                };
                Some(said.name().to_owned())
            }
            Function::Chromatic if !melodic && !kit::ready(&self.session) => {
                return false;
            }
            // Tracks make no chords.
            Function::Chords | Function::Voicing { .. } if !melodic || kit.is_some() => {
                return false;
            }
            Function::Voicing { at, on } => {
                self.modes.voicing = at;
                self.modes.chords = on;
                self.modes.chromatic |= on;
                Some(play::voicing(at).1)
            }
            Function::Chromatic => {
                self.modes.chromatic = !self.modes.chromatic;
                self.modes.kit = 0;
                // A kit's steps are those of one pad: its name says which.
                let hand = self.modes.in_hand(track);
                let hand = hand.and_then(|pad| kit::name(self.session.project(), track, pad));
                Some(match hand {
                    _ if self.modes.chromatic => Text::KeysSaid.name().to_owned(),
                    Some(pad) => pad,
                    None => Text::StepsSaid.name().to_owned(),
                })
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
            Function::Velocity => {
                self.modes.next_velocity();
                None
            }
            Function::Dice => {
                let roll = Roll {
                    track: track.seq,
                    pattern: focus.pattern,
                    pad: self.modes.in_hand(track),
                    scale: focus.scale,
                    deal: dice::start(focus.dice(), track.seq),
                };
                self.sheet = Some(Sheet::Dice(roll));
                return true;
            }
        };
        // The keys play; the pick of steps they hid is let go.
        if self.plays() {
            self.session.select(Select::Unpick);
        }
        self.out.notes(&live);
        if let Some(said) = said {
            self.speaker.say(&said, now_ms);
        }
        true
    }

    /// Takes the master in hand.
    fn take_master(&mut self, now_ms: f64) -> bool {
        self.views.effects.leave();
        let bus = self.session.project().topology().bus;
        self.session.select(Select::Block(bus));
        self.speaker.say(Text::Master.name(), now_ms);
        true
    }

    /// The strip's key of the master, a return or a group: the first tap
    /// takes that mix in hand, and another on the master's shows the
    /// returns before it or hides them, on a group's its tracks.
    pub(super) fn mix_key(&mut self, key: StripKey, now_ms: f64) -> bool {
        match key {
            StripKey::Gather => return self.gather(now_ms),
            StripKey::Group(strip, _) => return self.group_key(strip, now_ms),
            _ => {}
        }
        let topology = self.session.project().topology();
        if let StripKey::Return(send) = key {
            let pedal = (topology.return_on(send)).and_then(|back| back.effects.first());
            let Some(pedal) = pedal.map(|pedal| pedal.id) else {
                return false;
            };
            self.views.effects.leave();
            self.session.select(Select::Block(pedal));
            let said = Text::SlReturn.with(chains::letter(send));
            self.speaker.say(&said, now_ms);
            return true;
        }
        if chains::current(&self.session) != Some(confu_song::Chain::Master) {
            return self.take_master(now_ms);
        }
        if topology.returns.is_empty() {
            return false;
        }
        self.strip.open = !self.strip.open;
        let said = if self.strip.open {
            Text::ReturnsShown
        } else {
            Text::ReturnsHidden
        };
        self.speaker.say(said.name(), now_ms);
        true
    }

    /// Turns the effects rack to the return on `send`: its pedal is
    /// selected, or the pedal list opens while it has none. In the mixer
    /// its fader takes the focus.
    fn open_return(&mut self, send: usize, now_ms: f64) -> bool {
        self.strip.open = true;
        let project = self.session.project();
        let pedal = (project.topology().return_on(send))
            .and_then(|back| back.effects.first())
            .map(|pedal| pedal.id);
        let fader = pedal.map(|_| mixer::return_fader(project, send));
        self.views.effects.open(send, pedal.is_none());
        if let Some(pedal) = pedal {
            self.session.select(Select::Block(pedal));
            self.views.mixer.focus = fader.filter(|_| self.views.area == Area::Mixer);
        }
        let open = Panels {
            effects: true,
            ..self.views.panels
        };
        self.open(open);
        let said = Text::SlReturn.with(chains::letter(send));
        self.speaker.say(&said, now_ms);
        true
    }

    /// The mixer's Delete key: it asks first, then takes away what was
    /// asked about, or resets the mix, in one undo step.
    fn delete(&mut self, step: Delete, now_ms: f64) -> bool {
        let target = match step {
            Delete::Ask => {
                let project = self.session.project();
                let target = crate::clear::target(&self.session);
                if let Some(target) = target.filter(|t| !t.recordings(project).is_empty()) {
                    self.sheet = Some(Sheet::Delete(target));
                    return true;
                }
                let asks = self.views.mixer.ask(&self.session);
                if asks {
                    self.speaker.say(Text::SlideLeftToUndo.name(), now_ms);
                }
                return asks;
            }
            Delete::Cancel => return self.views.mixer.unask(),
            Delete::Confirm => self.views.mixer.asked(&self.session),
        };
        let Some(target) = target else {
            return false;
        };
        self.views.mixer.unask();
        self.remove(target, false, now_ms)
    }

    /// Takes `target` away, with the `recordings` only it plays or without,
    /// or resets the mix, in one undo step.
    fn remove(&mut self, target: Target, recordings: bool, now_ms: f64) -> bool {
        self.sheet = None;
        let project = self.session.project();
        let mutes = self.session.mutes();
        let live = (project.tracks().iter()).any(|t| mutes.silenced(t.seq));
        let (name, mut command) = (target.name(project), target.command(project));
        if let Some(Command::Batch(commands)) = &mut command
            && recordings
        {
            commands.extend(project.forget_recordings(&target.recordings(project)));
        }
        let reset = target == Target::Mix;
        if command.is_none() && !(reset && live) {
            self.speaker.say(Text::MixFresh.name(), now_ms);
            return true;
        }
        if let Some(command) = command
            && let Outcome::Refused(e) = self.apply(Action::Load(command), now_ms)
        {
            return self.refused(&e, now_ms);
        }
        if reset {
            self.session.unmute();
            self.silence(None);
            self.speaker.say(Text::MixReset.name(), now_ms);
            return true;
        }
        // The track in hand now, as after any other delete.
        self.views.effects.leave();
        if let Some(track) = self.session.selection().track() {
            self.session.select(Select::Track(track));
        }
        self.speaker.say(&Text::DeletedSaid.with(name), now_ms);
        true
    }
}
