//! The crash journal (C10): the song as bytes that only grow, so that what
//! was last written is never more than the last few edits behind.
//!
//! - A segment is a checkpoint, the whole song, and then a frame for every
//!   change since. A frame is `length: u32, checksum: u32` (CRC-32,
//!   little-endian), then that many bytes of JSON.
//! - Reading stops at the first frame that is torn or damaged: every whole
//!   frame before it counts, nothing after it does.
//! - A frame holds the command as it was applied and the undo step it went
//!   to. Replay computes the inverses afresh, so undo still works.
//! - A checkpoint equal to the song replayed so far keeps the history:
//!   reading the segment before the newest one as well gives its undo
//!   steps too.
//!
//! The host stores the bytes; nothing here does I/O.

use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_media::zip::crc32;
use confu_song::{Command, Project, ProjectError};

use crate::Session;
use crate::history::Mark;

/// Bytes before a frame's payload.
const HEAD: usize = 8;

/// The frames written since the host last took them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Journal {
    bytes: Vec<u8>,
    /// Undo steps begun, and bytes written, since the checkpoint.
    steps: usize,
    size: usize,
}

impl Journal {
    /// Writes down that `command` went to step `serial` as `mark` says.
    pub fn change(&mut self, serial: u64, mark: Mark, command: &Command) {
        let (kind, take) = match mark {
            Mark::Step(take) => ("step", take),
            Mark::More(take) => ("more", take),
            Mark::Undo => ("undo", None),
            Mark::Redo => ("redo", None),
            Mark::Drop { joined: false } => ("drop", None),
            Mark::Drop { joined: true } => ("join", None),
        };
        self.steps += usize::from(matches!(mark, Mark::Step(_)));
        let mut fields = vec![
            ("do".into(), Value::from(kind)),
            ("at".into(), Value::Number(serial as f64)),
        ];
        fields.extend(take.map(|t| ("take".into(), Value::Number(t as f64))));
        fields.push(("command".into(), command.to_value()));
        self.size += frame(&mut self.bytes, &Value::Object(fields));
    }

    /// Writes down that a gesture closed step `serial` where it began.
    pub fn close(&mut self, serial: u64) {
        let fields = vec![
            ("do".into(), Value::from("close")),
            ("at".into(), Value::Number(serial as f64)),
        ];
        self.size += frame(&mut self.bytes, &Value::Object(fields));
    }
}

/// A song read back from its journal.
#[derive(Debug)]
pub struct Recovered {
    /// The song, with the undo steps its journal holds.
    pub session: Session,
    /// Whether every byte was read. A torn last frame is what a crash
    /// leaves; the host starts a new segment either way.
    pub whole: bool,
}

impl Session {
    /// Starts a segment: its first frame, the song as it is now. From here
    /// on every change is written down for [`Self::journal`]; take what it
    /// still holds for the segment before first.
    pub fn checkpoint(&mut self) -> Vec<u8> {
        self.journal = Some(Journal::default());
        first(self.project())
    }

    /// The frames written since the last call, to append to the segment.
    pub fn journal(&mut self) -> Vec<u8> {
        let journal = self.journal.as_mut();
        journal.map_or_else(Vec::new, |j| core::mem::take(&mut j.bytes))
    }

    /// Undo steps begun and bytes written since the last checkpoint. `None`
    /// when this song has none yet, as after [`Self::load`].
    pub fn journaled(&self) -> Option<(usize, usize)> {
        self.journal.as_ref().map(|j| (j.steps, j.size))
    }

    /// Reads `segments`, oldest first, up to the last whole frame of each.
    /// `open` reads a checkpoint's song, of this format or an older one. A
    /// damaged checkpoint loses its own segment only; a song this build
    /// cannot read is the error, so that nobody writes over it. `None` when
    /// no checkpoint is left.
    pub fn recover(
        segments: &[&[u8]],
        open: impl Fn(&str) -> Result<Project, ProjectError>,
    ) -> Result<Option<Recovered>, ProjectError> {
        let mut found: Option<Session> = None;
        let mut whole = true;
        for bytes in segments {
            let mut rest = *bytes;
            let Some(head) = next(&mut rest) else {
                whole = false;
                continue;
            };
            let song = head
                .get("song")
                .ok_or_else(|| ProjectError::Json("a journal starts with a song".into()))?;
            let song = open(&song.to_string())?;
            let mut session = match found.take() {
                Some(session) if *session.project() == song => session,
                _ => Session::new(song),
            };
            while !rest.is_empty() {
                let read = next(&mut rest).and_then(|frame| session.replay(&frame));
                if read.is_none() {
                    whole = false;
                    break;
                }
            }
            found = Some(session);
        }
        Ok(found.map(|session| Recovered {
            // What surrounds the song starts afresh on it.
            session: session.reopened(),
            whole,
        }))
    }

    /// Does again what one frame says. `None` when it cannot.
    fn replay(&mut self, frame: &Value) -> Option<()> {
        let count = |key| frame.get(key)?.as_f64().map(|n| n as u64);
        let serial = count("at")?;
        let take = count("take");
        let mark = match frame.get("do")?.as_str()? {
            "step" => Mark::Step(take),
            "more" => Mark::More(take),
            "undo" => Mark::Undo,
            "redo" => Mark::Redo,
            "drop" => Mark::Drop { joined: false },
            "join" => Mark::Drop { joined: true },
            "close" => {
                self.history.forget(serial);
                return Some(());
            }
            _ => return None,
        };
        let command = Command::from_log(frame.get("command")?).ok()?;
        self.takes = self.takes.max(take.unwrap_or(0));
        (self.history)
            .replay(&mut self.project, serial, mark, command)
            .ok()
    }
}

/// The segments an older build kept, oldest first, as this one would have
/// written them, so that [`Session::recover`] reads them and undo still
/// works. `open` reads a checkpoint's song, and `command` says what an old
/// command is today, for the song it was applied to. As in `recover`, a
/// segment ends at its first damaged frame.
pub fn upgraded(
    segments: &[&[u8]],
    open: impl Fn(&str) -> Result<Project, ProjectError>,
    command: impl Fn(&Value, &Project) -> Value,
) -> Result<Vec<Vec<u8>>, ProjectError> {
    let upgrade = |bytes: &&[u8]| {
        let mut rest = *bytes;
        let Some(song) = next(&mut rest).and_then(|head| head.get("song").cloned()) else {
            return Ok(Vec::new());
        };
        let mut project = open(&song.to_string())?;
        let mut out = first(&project);
        while let Some(mut read) = next(&mut rest) {
            // Every command written down was applied, an undo's too.
            if let Value::Object(fields) = &mut read
                && let Some((_, old)) = fields.iter_mut().find(|(key, _)| key == "command")
            {
                *old = command(old, &project);
                let today = Command::from_log(old);
                if today.and_then(|c| c.apply(&mut project)).is_err() {
                    break;
                }
            }
            frame(&mut out, &read);
        }
        Ok(out)
    };
    segments.iter().map(upgrade).collect()
}

/// A segment's first frame: the song as it is.
fn first(project: &Project) -> Vec<u8> {
    let mut bytes = Vec::new();
    let song = project.to_value();
    frame(&mut bytes, &Value::Object(vec![("song".into(), song)]));
    bytes
}

/// Appends `value` as a frame. Returns its length.
fn frame(out: &mut Vec<u8>, value: &Value) -> usize {
    let text = value.to_string();
    let length = u32::try_from(text.len()).expect("a frame under 4 GB");
    out.extend_from_slice(&length.to_le_bytes());
    out.extend_from_slice(&crc32(text.as_bytes()).to_le_bytes());
    out.extend_from_slice(text.as_bytes());
    HEAD + text.len()
}

/// The frame at the start of `bytes`, which moves past it. `None`, moving
/// nothing, when it is torn or damaged.
fn next(bytes: &mut &[u8]) -> Option<Value> {
    let word = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let (length, sum) = (word(0)? as usize, word(4)?);
    let payload = bytes.get(HEAD..HEAD.checked_add(length)?)?;
    if crc32(payload) != sum {
        return None;
    }
    let value = confu_json::parse(core::str::from_utf8(payload).ok()?).ok()?;
    *bytes = &bytes[HEAD + length..];
    Some(value)
}
