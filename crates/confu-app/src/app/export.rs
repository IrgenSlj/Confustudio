//! The song as sound: the page renders it beside the music with an engine
//! of its own, and the app says what to render and shows how far it is.

use super::*;
use crate::mic::Mic;
use confu_engine::protocol::Encoder;
use confu_song::compile;

/// Samples a second in the file.
const RATE: f64 = 48_000.0;
/// Seconds after the end in which echoes and rooms fade.
const TAIL: f64 = 4.0;
/// The longest file in seconds: a browser holds it until it is saved.
const LONGEST: f64 = 1800.0;

/// How far an export is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Export {
    /// None is under way.
    #[default]
    Idle,
    /// Rendering, this many percent done.
    Running(u32),
    /// Rendered, and waiting to be saved.
    Ready,
}

impl App {
    /// Asks the page for `ask`; a song too long to export it says so
    /// instead.
    pub(super) fn ask_page(&mut self, ask: Ask, now_ms: f64) {
        if ask == Ask::ExportSound {
            let cue = self.arranged();
            if cue.seconds(self.session.project()) + TAIL > LONGEST {
                self.speaker.say(Text::SongTooLong.name(), now_ms);
                return;
            }
            self.export = Export::Running(0);
        }
        if let Ask::OurKit(..) | Ask::SampleKit(_) = ask {
            self.drums = drums::Drums::of(self.session.project(), ask);
            if self.drums.is_none() {
                return;
            }
            self.speaker.say(Text::SamplingKit.name(), now_ms);
        }
        match ask {
            Ask::Share(_) | Ask::Catch(_) => self.share = Share::Waiting,
            Ask::SendTake(_) => self.sheet = None,
            Ask::Sound(sampler) => self.loads = Some((sampler, false)),
            Ask::Mic(sampler) => {
                (self.loads, self.mic) = (Some((sampler, true)), Mic::Asked);
                if cx!(self, now_ms).playing().is_some() {
                    self.speaker.say(Text::Headphones.name(), now_ms);
                }
            }
            _ => {}
        }
        self.ask = Some(ask);
    }

    /// The page says how far the take is.
    pub fn shared(&mut self, share: Share, now_ms: f64) {
        if self.share.under_way() && matches!(share, Share::Ready { .. }) {
            self.speaker.say(Text::TakeIsReady.name(), now_ms);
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
    /// start and stop it, and its patch, each as a length and bytes.
    pub fn export_job(&self) -> Vec<u8> {
        let project = self.session.project();
        let cue = self.arranged();
        let patch = self.link.performed(&compile(project, cue)).to_json();
        let song = project.song(cue.song).unwrap_or(&project.songs()[0]);
        let frames = |seconds: f64| (seconds * RATE).round() as u32;
        let long = [frames(cue.seconds(project)), frames(TAIL)];
        job(&song.name, long, &patch)
    }
}

/// The record that has the page render `patch` to a file named `name`: for
/// `play` frames, and `tail` more once it stopped.
pub(super) fn job(name: &str, [play, tail]: [u32; 2], patch: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for n in [play, tail, RATE as u32] {
        out.extend(n.to_le_bytes());
    }
    let (mut start, mut stop) = (Encoder::default(), Encoder::default());
    start.play();
    stop.stop();
    for part in [
        file_name(name, "wav").as_bytes(),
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
    let safe = |c: char| if r#"/\:*?"<>|"#.contains(c) { '-' } else { c };
    let name: String = name.chars().map(safe).collect();
    format!("{}.{kind}", name.trim_matches(['.', ' ']))
}
