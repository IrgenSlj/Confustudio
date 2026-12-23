//! Recording what the player is heard to play (A3): the engine listens to
//! the selected track while a take is on, and the session writes the notes
//! it reports.

use confu_engine::status::Status;
use confu_session::{Actor, Heard, Session, SessionError, State};
use confu_song::{BlockId, PatternId, Project, Track, TrackKind, slot_of};

use crate::link::{Link, Outbox};

/// Reports without an ear, once one was asked for, that mean the engine
/// lost it: more than can be under way.
const PATIENCE: u8 = 8;

/// The track the engine listens to for the take.
#[derive(Default)]
pub struct Recording {
    /// Its sequencer.
    track: Option<BlockId>,
    /// The engine was told to end, and hands out the last notes.
    ending: bool,
    /// Reports in a row that listened to nothing.
    deaf: u8,
}

impl Recording {
    /// Has the engine listen to the selected track while a take is on or
    /// counting in; another track, or the take's end, lets the last one
    /// finish first.
    pub fn follow(&mut self, session: &Session, link: &Link, out: &mut Outbox) {
        let transport = session.transport();
        let on =
            transport.armed() && matches!(transport.state(), State::Playing | State::CountingIn);
        let wanted = session.selection().track().filter(|_| on);
        match self.track {
            None => {
                if let Some(track) = wanted.and_then(|seq| find(session.project(), seq))
                    && link.hear(Some([track.target, track.seq]), out)
                {
                    *self = Self {
                        track: Some(track.seq),
                        ..Self::default()
                    };
                }
            }
            Some(track) if !self.ending && wanted != Some(track) => {
                link.hear(None, out);
                self.ending = true;
            }
            Some(_) => {}
        }
    }

    /// Writes the notes of `status` into the song. Returns whether that
    /// changed it.
    pub fn heard(
        &mut self,
        session: &mut Session,
        status: &Status,
        now_ms: f64,
    ) -> Result<bool, SessionError> {
        let Some(seq) = self.track else {
            return Ok(false);
        };
        let heard = &status.heard;
        if !heard.hearing {
            self.deaf += 1;
            if self.ending || self.deaf > PATIENCE {
                self.track = None;
            }
            return Ok(false);
        }
        self.deaf = 0;
        let project = session.project();
        let Some(track) = find(project, seq) else {
            return Ok(false);
        };
        if slot_of(project, track.target).map(|s| s as u16) != Some(heard.slot) {
            return Ok(false);
        }
        let kind = track.kind.clone();
        let mut changed = false;
        for h in heard.notes.as_slice() {
            let Some(note) = note(&kind, h.pitch) else {
                continue;
            };
            let heard = Heard {
                pattern: PatternId(h.pattern.into()),
                step: h.step.into(),
                count: h.count,
                made: h.made,
                time: h.time.into(),
                note,
                velocity: h.velocity.into(),
                length: h.length.into(),
            };
            changed |= session.hear(Actor::User, seq, heard, now_ms)?;
        }
        Ok(changed)
    }
}

fn find(project: &Project, seq: BlockId) -> Option<&Track> {
    project.tracks().iter().find(|t| t.seq == seq)
}

/// Semitones from the track's root to `pitch`; for a drum 0, and none for
/// another drum of the kit, which shares its instrument.
fn note(kind: &TrackKind, pitch: f32) -> Option<i32> {
    match *kind {
        TrackKind::Melodic { root, .. } => Some(((f64::from(pitch) - root) * 12.0).round() as i32),
        TrackKind::Drum { note } => {
            ((f64::from(pitch) * 12.0).round() == f64::from(note)).then_some(0)
        }
    }
}
