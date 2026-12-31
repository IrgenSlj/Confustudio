//! Sound and the transport: playing, auditioning, muting, tempo and the playhead.

use super::*;
use crate::banks::BankId;
use crate::caps::Drawn;
use crate::cuts::Cuts;
use confu_engine::status::Led;

/// The finger that holds a recording tapped to be cut: no real one.
const TAPS: u64 = u64::MAX;

/// The tempo that plays: that of the gear that leads, or the cued song's.
pub(crate) fn tempo(session: &Session, led: Option<Led>) -> f64 {
    if let Some(led) = led.filter(|led| led.on) {
        return led.tempo;
    }
    let song = session.project().song(session.cue().song);
    song.map_or(DEFAULT_TEMPO, |s| s.tempo)
}

impl App {
    /// What the `key`th key plays on the focused track: its note, or its
    /// chord, on the instrument the engine plays the track's MIDI on, and
    /// what the dot display says of it.
    fn played(&self, notes: &[i32]) -> Option<(Sound, String)> {
        let track = Focus::of(&self.session)?.track;
        let route = (self.link.patch()?.midi.iter()).find(|r| r.track == track.seq)?;
        let sound = Sound {
            slot: u16::try_from(route.slot).ok()?,
            pitches: play::pitches(track, notes)?,
        };
        let said = if notes.len() > 1 {
            Text::ChordSaid
        } else {
            Text::NoteSaid
        };
        Some((sound, said.with(play::name(track, *notes.first()?)?)))
    }

    /// Plays the `key`th key, a note or a kit's pad: held by `finger`, or for a tap's length.
    /// Returns whether it played.
    pub(super) fn strike(
        &mut self,
        finger: Option<(u64, [f32; 2])>,
        key: usize,
        now_ms: f64,
    ) -> bool {
        if self.taps.is_some() {
            return self.tap_cut(now_ms);
        }
        if let Some(kit) = Kit::of(&self.session, &self.modes) {
            let Some(pad) = kit.pad(key) else {
                return false;
            };
            let (track, note, said) = (pad.track.seq, pad.note, pad.name.clone());
            if pad.track.kind == TrackKind::Kit {
                self.modes.hand = Some((track, note));
            }
            let sound = self.track_sound(track, note).map(|sound| (sound, said));
            return self.sound_key(finger, key, sound, now_ms);
        }
        let Some(focus) = Focus::of(&self.session) else {
            return false;
        };
        let notes = self.modes.notes(
            focus.track,
            focus.scale,
            self.modes.key(focus.track, focus.scale, key),
        );
        self.sound_key(finger, key, self.played(&notes), now_ms)
    }

    /// Plays `notes` on the roll's key of the first, as [`Self::strike`]; a
    /// kit's pad comes in hand.
    pub(super) fn strike_roll(
        &mut self,
        finger: Option<(u64, [f32; 2])>,
        notes: &[i32],
        now_ms: f64,
    ) -> bool {
        if self.taps.is_some() {
            return self.tap_cut(now_ms);
        }
        let Some((track, &pad)) = Focus::of(&self.session).map(|f| f.track).zip(notes.first())
        else {
            return false;
        };
        let Some(midi) = play::midi(track, pad) else {
            return false;
        };
        if track.kind == TrackKind::Kit {
            self.modes.hand = Some((track.seq, pad));
        }
        self.sound_key(finger, play::roll_key(midi), self.played(notes), now_ms)
    }

    /// Plays the whole recording in hand from its start, held until its end;
    /// a call while it plays cuts it where it is heard.
    pub(super) fn tap_cut(&mut self, now_ms: f64) -> bool {
        let project = self.session.project();
        let track = Focus::of(&self.session).map(|focus| focus.track);
        let cuts = track.and_then(|track| Cuts::of(project, track, &self.modes));
        let Some((track, cuts)) = track.zip(cuts) else {
            return false;
        };
        let Some(study) = self.studies.get(&cuts.file.hash) else {
            return false;
        };
        if let Some(taps) = &mut self.taps {
            taps.hear(now_ms);
            return taps.mark(study, cuts.room());
        }
        let delay = self.stats.pressed().map(|p| p.mean);
        let taps = Taps::new((project, track), (&cuts, study), delay, now_ms);
        let route = (self.link.patch()).and_then(|p| p.midi.iter().find(|r| r.track == track.seq));
        let slot = route.and_then(|r| u16::try_from(r.slot).ok());
        let Some((slot, whole)) = slot.zip(cuts.whole()) else {
            return false;
        };
        let pitches = vec![whole];
        let mut live = Vec::new();
        (self.sounding).press_track(TAPS, Sound { slot, pitches }, &mut live);
        self.out.notes(&live);
        self.speaker.say(Text::CutTap.name(), now_ms);
        self.taps = Some(taps);
        true
    }

    /// Goes on with the tapping: it ends with the recording, and is
    /// forgotten when that is cut or left some other way.
    pub(super) fn hear_taps(&mut self, now_ms: f64) {
        let Some(taps) = &mut self.taps else { return };
        let track = Focus::of(&self.session).map(|focus| focus.track);
        let cuts = track.and_then(|t| Cuts::of(self.session.project(), t, &self.modes));
        if !(track.zip(cuts)).is_some_and(|(track, cuts)| taps.stands(track, &cuts)) {
            self.taps = None;
            self.lift_taps();
        } else if !taps.hear(now_ms) {
            self.taps_done(now_ms);
        }
        self.ctx.request_repaint();
    }

    fn lift_taps(&mut self) {
        let mut live = Vec::new();
        self.sounding.lift(TAPS, false, &mut live);
        self.out.notes(&live);
    }

    /// Cuts the recording at every tap, as one edit.
    pub(super) fn taps_done(&mut self, now_ms: f64) -> bool {
        let Some(taps) = self.taps.take() else {
            return false;
        };
        self.lift_taps();
        let track = Focus::of(&self.session).map(|focus| focus.track);
        let cuts = track.and_then(|t| Cuts::of(self.session.project(), t, &self.modes));
        let cut = cuts.filter(|_| !taps.marks.is_empty());
        if let Some(command) = cut.and_then(|cuts| cuts.cut(&taps.cuts())) {
            self.apply(Action::Load(command), now_ms);
        }
        true
    }

    /// Strikes the `key`th key with its sound, if it has one, and says it.
    fn sound_key(
        &mut self,
        finger: Option<(u64, [f32; 2])>,
        key: usize,
        sound: Option<(Sound, String)>,
        now_ms: f64,
    ) -> bool {
        let Some((sound, said)) = sound else {
            return false;
        };
        let velocity = self.modes.played() as f32;
        let mut live = Vec::new();
        match finger {
            Some(finger) => (self.sounding).press(finger, key, sound, velocity, &mut live),
            None => (self.sounding).tap(key, sound, velocity, now_ms, &mut live),
        }
        self.out.notes(&live);
        self.speaker.say(&said, now_ms);
        true
    }

    /// A track's MIDI route, with the drum voice or a note from its root.
    fn track_sound(&self, seq: BlockId, semis: i32) -> Option<Sound> {
        let track = self
            .session
            .project()
            .tracks()
            .iter()
            .find(|t| t.seq == seq)?;
        let route = (self.link.patch()?.midi.iter()).find(|r| r.track == track.seq)?;
        let pitches = match track.voice() {
            Some(voice) => vec![voice as f32],
            None => play::pitches(track, &[semis])?,
        };
        Some(Sound {
            slot: u16::try_from(route.slot).ok()?,
            pitches,
        })
    }

    /// Ends what `finger` sounds.
    pub(super) fn lift(&mut self, finger: u64) -> bool {
        let mut live = Vec::new();
        (self.sounding).lift(finger, self.modes.hold, &mut live);
        self.out.notes(&live);
        !live.is_empty()
    }

    /// Plays the focused track for a tap's length. Returns whether it
    /// played.
    pub(super) fn audition(&mut self, now_ms: f64) -> bool {
        let Some(focus) = Focus::of(&self.session) else {
            return false;
        };
        let picked = self.session.selection().picks().iter().next();
        let note = picked.and_then(|step| focus.step(step)?.note);
        self.play_track(focus.track.seq, note.unwrap_or(0), None, now_ms)
    }

    /// Plays a track's note while a finger holds it, or for a tap.
    pub(super) fn play_track(
        &mut self,
        seq: BlockId,
        semis: i32,
        finger: Option<u64>,
        now_ms: f64,
    ) -> bool {
        let Some(sound) = self.track_sound(seq, semis) else {
            return false;
        };
        let mut live = Vec::new();
        if let Some(finger) = finger {
            self.sounding.press_track(finger, sound, &mut live);
        } else {
            self.sounding.audition(sound, now_ms, &mut live);
        }
        self.out.notes(&live);
        true
    }

    /// Brings the keys to `now_ms`: taps end on time, and another track
    /// turns Hold off. Returns whether a key let go.
    pub(super) fn sound(&mut self, now_ms: f64) -> bool {
        let mut live = Vec::new();
        let track = self.session.selection().track();
        if core::mem::replace(&mut self.moded, track) != track && self.modes.hold {
            self.modes.hold = false;
            self.sounding.unlatch(&mut live);
        }
        let due = self.sounding.due().is_some_and(|t| t <= now_ms);
        self.sounding.tick(now_ms, self.modes.hold, &mut live);
        self.out.notes(&live);
        due || !live.is_empty()
    }

    /// Sets the focused track's length, or every track's, and says so.
    pub(super) fn length(
        &mut self,
        length: u32,
        every: bool,
        turn: Option<u64>,
        now_ms: f64,
    ) -> bool {
        let edit = bar::lengths(&self.session, length, every);
        let changed = edit.is_some_and(|edit| match turn {
            Some(id) => self.turn(id, edit, now_ms),
            None => (self.session.apply(Actor::User, None, edit, now_ms)).unwrap_or(false),
        });
        if changed {
            let said = if every {
                Text::AllLengths
            } else {
                Text::LengthSaid
            };
            self.speaker.say(&said.with(length), now_ms);
        }
        changed
    }

    /// Mutes `tracks`, or solos them, or lets them play (see
    /// [`confu_session::Mutes`]): at the next bar while the music plays,
    /// unless `now`. Says it for one track.
    pub(super) fn mute(&mut self, tracks: &[BlockId], solo: bool, now: bool, now_ms: f64) -> bool {
        if tracks.is_empty() {
            return false;
        }
        if solo {
            self.session.solo(tracks);
        } else {
            self.session.mute(tracks);
        }
        let tick = if now { None } else { self.next_bar(now_ms) };
        self.silence(tick);
        let project = self.session.project();
        if let [seq] = *tracks
            && let Some(track) = project.tracks().iter().find(|t| t.seq == seq)
        {
            let mutes = self.session.mutes();
            let said = match (solo, mutes.soloed(seq), mutes.muted(seq)) {
                (true, true, _) => Text::SoloSaid,
                (false, _, true) => Text::MuteSaid,
                _ => Text::OnSaid,
            };
            self.speaker.say(&said.with(&track.name), now_ms);
        }
        true
    }

    /// Tells the engine which sequencers are silent, from `tick` when
    /// given, else at once.
    pub(super) fn silence(&mut self, tick: Option<f64>) {
        let mutes = self.session.mutes();
        let silent = (self.session.project().tracks().iter())
            .map(|t| t.seq)
            .filter(|&seq| mutes.silenced(seq))
            .collect();
        self.link.silence(&silent, tick, &mut self.out);
    }

    /// Where the engine's playhead is at `now_ms` while it plays: its last
    /// status brought forward at the song's tempo.
    pub(super) fn playhead(&self, now_ms: f64) -> Option<f64> {
        let (status, at) = self
            .engine
            .filter(|&(s, at)| s.flags & PLAYING != 0 && now_ms - at < STALE_MS)?;
        Some(status.ticks + (now_ms - at).max(0.0) / 60_000.0 * self.tempo() * PPQ)
    }

    /// Where the next bar starts on the engine's transport while it plays.
    fn next_bar(&self, now_ms: f64) -> Option<f64> {
        let meter = self.session.cue().meter(self.session.project());
        Some(meter.bar_at(self.playhead(now_ms)?).end())
    }

    /// The song's tempo, as the engine plays it.
    pub(super) fn tempo(&self) -> f64 {
        tempo(&self.session, self.engine.as_ref().map(|e| e.0.led))
    }

    /// Copies into the device's clipboard, not the system's: the key on
    /// the device leaves what the person copied elsewhere alone. Says
    /// what it copied.
    pub(super) fn copy(&mut self, now_ms: f64) -> bool {
        if self.session.copy().is_none() {
            return false;
        }
        let said = match self.session.clip() {
            Some(Clip::Steps(steps)) if steps.len() == 1 => Text::StepCopied.name().to_owned(),
            Some(Clip::Steps(steps)) => Text::StepsCopied.with(steps.len()),
            _ => {
                let selection = self.session.selection();
                let pages = selection.pages(self.session.project());
                Text::BarCopied.with(pages.name(selection.bar()))
            }
        };
        self.speaker.say(&said, now_ms);
        true
    }

    /// Takes `settings` and, when they changed, keeps their text for the
    /// page.
    pub(super) fn set(&mut self, settings: Settings) -> bool {
        let changed = self.settings != settings;
        if changed {
            self.kept = Some(settings.write());
            let recoloured = settings.colours != self.settings.colours;
            self.settings = settings;
            if recoloured {
                self.theme(&self.tokens().theme.clone());
            }
        }
        changed
    }

    /// The page hands over a cap for the knobs. One whose file was just
    /// chosen goes on where the sheet has its caps.
    pub fn cap(&mut self, cap: Drawn) {
        if let (true, Some(Sheet::Knobs(place, _))) = (cap.fresh, self.sheet) {
            let mut next = self.settings.clone();
            cap.id.clone_into(&mut next.caps[place as usize]);
            self.set(next);
        }
        self.caps.take(&self.ctx, cap);
        self.ctx.request_repaint();
    }

    /// The page tells where the audio goes, and what else it could go to.
    pub fn outputs(&mut self, outputs: Outputs) {
        self.outputs = outputs;
        self.ctx.request_repaint();
    }

    /// The page lists the MIDI `ports` there are: each time a device comes
    /// or goes.
    pub fn ports(&mut self, ports: Vec<Port>) {
        let midi = self.rig.list(ports, &self.settings.midi);
        self.set(Settings {
            midi,
            ..self.settings.clone()
        });
        let names: Vec<&str> = (self.rig.devices())
            .filter(|d| d.input.is_some())
            .map(|d| self.rig.name(d.key))
            .collect();
        let line = if names.is_empty() {
            String::new()
        } else {
            Text::MidiIs.with(names.join(", "))
        };
        self.note(crate::wire::note::MIDI.into(), line);
        self.ctx.request_repaint();
    }

    /// Brings the device home at `now_ms`: fitted, the groups open, the
    /// strip at its first key, the sliders on the first bank, a synth's
    /// cutoff, the focus let go and a greeting said, dealt from the stopped or the playing deck. The song
    /// and the sound stay as they are.
    pub(super) fn home(&mut self, now_ms: f64) -> bool {
        self.view(self.stage.refit());
        self.views.area = Area::default();
        self.views.mixer.unask();
        self.views.panels = Panels::default();
        self.views.wheel.bank = BankId::default();
        self.strip.home();
        let text = self.greetings[usize::from(self.rolls())].deal(now_ms);
        self.speaker.say(text.name(), now_ms);
        self.ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        true
    }

    /// Whether the music rolls: counting in or playing.
    fn rolls(&self) -> bool {
        matches!(
            self.session.transport().state(),
            State::CountingIn | State::Playing
        )
    }

    /// Brings the dot display to `now_ms`: it says the tempo when the
    /// music starts or stops, wherever that came from, and the idle lines
    /// while it rests.
    pub(super) fn listen(&mut self, now_ms: f64) {
        let rolling = self.rolls();
        if rolling != self.rolling {
            self.rolling = rolling;
            let say = if rolling { Text::PlayAt } else { Text::StopAt };
            self.speaker.say(&say.with(self.tempo().round()), now_ms);
        }
        self.speaker.tick(now_ms, !rolling);
    }
}
