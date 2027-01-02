//! The song as sound: the page renders it beside the music with an engine
//! of its own, and the app says what to render and shows how far it is.

use super::*;
use crate::messages::To;
use crate::mic::Mic;
use confu_engine::protocol::Encoder;
use confu_song::compile;

/// Samples a second in the file.
const RATE: f64 = 48_000.0;
/// Seconds after the end in which echoes and rooms fade.
const TAIL: f64 = 4.0;
/// The longest file in seconds: a browser holds it until it is saved.
const LONGEST: f64 = 1800.0;
/// The most bytes the stems of a song may have together.
const MOST: f64 = 2e9;

impl App {
    /// Asks the page for `ask`; a song too long to export it says so
    /// instead.
    pub(super) fn ask_page(&mut self, ask: Ask, now_ms: f64) {
        if let Ask::ExportSound | Ask::ExportStems = ask {
            let project = self.session.project();
            let seconds = self.arranged().seconds(project) + TAIL;
            let stems = ask == Ask::ExportStems;
            // Stereo, four bytes a sample.
            let bytes = seconds * RATE * 8.0 * project.stems().len() as f64;
            let why = match () {
                () if seconds > LONGEST => Some(Text::SongTooLong),
                () if stems && bytes > MOST => Some(Text::StemsTooLong),
                () => None,
            };
            if let Some(why) = why {
                self.messages.say(why.name(), now_ms);
                return;
            }
            (self.export, self.stems) = (Export::Running(0), stems);
        }
        if let Ask::OurKit(..) | Ask::SampleKit(_) = ask {
            self.drums = drums::Drums::of(self.session.project(), ask);
            if self.drums.is_none() {
                return;
            }
            self.messages.say(Text::SamplingKit.name(), now_ms);
        }
        if let Ask::DeleteCap(own) = ask {
            let Some(cap) = self.caps.delete(own) else {
                return;
            };
            let mut next = self.settings.clone();
            for worn in next.caps.iter_mut().filter(|id| **id == cap.id) {
                worn.clear();
            }
            self.set(next);
            self.messages
                .say(&Text::DeletedSaid.with(&cap.name), now_ms);
        }
        match ask {
            Ask::Share(_) | Ask::Catch(_) => self.share = Share::Waiting,
            Ask::SendTake(_) => self.sheet = None,
            // Once is enough: the page tells of what comes later.
            Ask::Library => self.library = Some(Vec::new()),
            Ask::Sound(sampler) | Ask::LoadSound(sampler, _) => {
                (self.loads, self.sheet) = (Some((sampler, false)), None);
            }
            Ask::LoadScale(tunes) => self.scale_for = Some(tunes),
            Ask::Mic(sampler) => {
                (self.loads, self.mic) = (Some((sampler, true)), Mic::Asked);
                if cx!(self, now_ms).playing().is_some() {
                    self.messages.say(Text::Headphones.name(), now_ms);
                }
            }
            _ => {}
        }
        self.ask = Some(ask);
    }

    /// The page says how far the take is.
    pub fn shared(&mut self, share: Share, now_ms: f64) {
        if self.share.under_way() && matches!(share, Share::Ready { .. }) {
            self.messages
                .tell(To::Set, Text::TakeIsReady.name(), now_ms);
        }
        // The sheet has nothing to send once the take is gone.
        if share == Share::Idle && matches!(self.sheet, Some(Sheet::Take { .. })) {
            self.sheet = None;
        }
        self.share = share;
        self.ctx.request_repaint();
    }

    /// The page says how far the microphone's recording is.
    pub fn listening(&mut self, mic: Mic) {
        self.mic = mic;
        self.ctx.request_repaint();
    }

    /// The page says how far the export is.
    pub fn exported(&mut self, export: Export) {
        self.export = export;
        self.ctx.request_repaint();
    }

    /// The song from its first row, or without rows the pattern cued.
    fn arranged(&self) -> Cue {
        Cue {
            song_mode: true,
            ..self.session.cue()
        }
    }

    /// Everything the page needs to render the song as it is now, the
    /// player's mutes with it: `play, tail, rate: u32` in frames and
    /// samples a second, then its file's name, the engine records that
    /// start and stop it, and its patch, each as a length and bytes. For
    /// its stems, a list of them follows: the slot and channel (−1 for none)
    /// each is heard at, and its file's name as a length and bytes.
    pub fn export_job(&self) -> Vec<u8> {
        let project = self.session.project();
        let cue = self.arranged();
        let patch = self.link.performed(&compile(project, cue)).to_json();
        let song = project.song(cue.song).unwrap_or(&project.songs()[0]);
        let frames = |seconds: f64| (seconds * RATE).round() as u32;
        let long = [frames(cue.seconds(project)), frames(TAIL)];
        if !self.stems {
            return job(&song.name, "wav", long, &patch);
        }
        let folder = format!("{} stems", confu_song::file_name(&song.name));
        let mut out = job(&folder, "zip", long, &patch);
        for stem in project.stems() {
            let Some(point) = stem.tap.point(project) else {
                continue;
            };
            let name = format!("{folder}/{}", stem.name);
            let channel = point.channel.map_or(-1, |n| n as i32);
            out.extend((point.slot as u32).to_le_bytes());
            out.extend(channel.to_le_bytes());
            out.extend((name.len() as u32).to_le_bytes());
            out.extend(name.as_bytes());
        }
        out
    }
}

/// The record that has the page render `patch` to a file of this `kind` named `name`: for
/// `play` frames, and `tail` more once it stopped.
pub(super) fn job(name: &str, kind: &str, [play, tail]: [u32; 2], patch: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for n in [play, tail, RATE as u32] {
        out.extend(n.to_le_bytes());
    }
    let (mut start, mut stop) = (Encoder::default(), Encoder::default());
    start.play();
    stop.stop();
    for part in [
        file_name(name, kind).as_bytes(),
        &start.bytes,
        &stop.bytes,
        patch.as_bytes(),
    ] {
        out.extend((part.len() as u32).to_le_bytes());
        out.extend(part);
    }
    out
}

/// `name` as the name of a file of this `kind`, without what a file system
/// refuses.
pub(super) fn file_name(name: &str, kind: &str) -> String {
    format!("{}.{kind}", confu_song::file_name(name))
}
