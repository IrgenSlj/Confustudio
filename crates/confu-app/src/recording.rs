//! Recording what the player is heard to play (A3): the engine listens to
//! the selected track, and the session writes the notes it reports while a
//! take is on, or keeps them for CAPTURE.

use confu_engine::status::Status;
use confu_session::{Actor, Heard, Session, SessionError, State};
use confu_song::{BlockId, PatternId, Project, Track, TrackKind, slot_of};

use crate::link::{Link, Outbox};

/// Reports without an ear, once one was asked for, that mean the engine
/// lost it: more than can be under way.
const PATIENCE: u8 = 8;

/// The track the engine listens to.
#[derive(Default)]
pub struct Recording {
    /// Its sequencer.
    track: Option<BlockId>,
    /// What it hears goes into a take; else it is kept for CAPTURE.
    rolling: bool,
    /// The engine was told to end, and hands out the last notes.
    ending: bool,
    /// Reports in a row that listened to nothing.
    deaf: u8,
    /// The number of the engine's ear in its newest report, and the one it
    /// had before it was last told to listen: what bears that is old.
    ear: u16,
    stale: u16,
}

impl Recording {
    /// Has the engine listen to the selected track, for a take while one is
    /// on or counting in. Another track, or the take's end, lets the last
    /// take finish first; a take begins at once. Each time it listens for
    /// one, another take begins: one take is one track's.
    pub fn follow(&mut self, session: &mut Session, link: &Link, out: &mut Outbox) {
        let transport = session.transport();
        let rolling =
            transport.armed() && matches!(transport.state(), State::Playing | State::CountingIn);
        let wanted = session.selection().track();
        if self.ending || (self.track.is_some() && (self.track, self.rolling) == (wanted, rolling))
        {
            return;
        }
        if self.rolling && self.track.is_some() {
            link.hear(None, out);
            self.ending = true;
            return;
        }
        let track = wanted.and_then(|seq| find(session.project(), seq));
        let slots = track.map(|t| [t.target, t.seq]);
        self.track = slots.filter(|_| link.hear(slots, out)).map(|[_, seq]| seq);
        if self.track.is_some() {
            (self.rolling, self.deaf, self.stale) = (rolling, 0, self.ear);
            if rolling {
                session.cut_take();
            }
        }
    }

    /// Writes the notes of `status` into the song, or keeps them. Returns
    /// whether that changed the song, or whether a phrase waits.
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
        self.ear = heard.ear;
        if heard.ear == 0 {
            self.deaf += 1;
            if self.ending || self.deaf > PATIENCE {
                *self = Self::default();
            }
            return Ok(false);
        }
        if heard.ear == self.stale {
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
        let waited = session.can_capture();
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
                passed: h.passed,
                free: h.free,
                time: h.time.into(),
                note,
                velocity: h.velocity.into(),
                length: h.length.into(),
            };
            if self.rolling {
                changed |= session.hear(Actor::User, seq, heard, now_ms)?;
            } else {
                session.keep(seq, heard);
            }
        }
        Ok(changed || session.can_capture() != waited)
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
        TrackKind::Kit => Some((f64::from(pitch) * 12.0).round() as i32),
        TrackKind::Drum { note } => {
            ((f64::from(pitch) * 12.0).round() == f64::from(note)).then_some(0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The key that writes a phrase shows with the phrase's first note, not
    /// at the next touch: that note, and no later one, asks for a frame.
    #[test]
    fn perform_capture_notes_first_note_asks_for_a_frame() {
        let mut session = Session::new(Project::factory());
        let track = session.project().tracks()[0].clone();
        session.select(confu_session::Select::Track(track.seq));
        let TrackKind::Drum { note } = track.kind else {
            panic!("the first track is a drum");
        };
        let mut recording = Recording {
            track: Some(track.seq),
            ..Recording::default()
        };
        let mut status = Status::default();
        status.heard.ear = 1;
        status.heard.slot = slot_of(session.project(), track.target).unwrap() as u16;
        let mut hear = |status: &Status| recording.heard(&mut session, status, 0.0).unwrap();
        assert!(!hear(&status), "nothing was played");
        status.heard.notes.push(confu_engine::status::Heard {
            pitch: note as f32 / 12.0,
            length: 1.0,
            ..Default::default()
        });
        assert!(hear(&status));
        assert!(!hear(&status));
    }
}
