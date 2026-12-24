//! Cuts tapped while a recording plays: the piece in hand sounds, each tap
//! marks where it is heard, and all of them cut it at the end. A cut while
//! it sounds would start it over.

use confu_assets::study::Study;
use confu_song::{BlockId, Project, Track};

use crate::cuts::Cuts;

/// How long after a press its sound is taken to be heard, in milliseconds,
/// until the page has measured it.
const DELAY: f64 = 20.0;
/// How near a hit takes a tap to itself, in milliseconds.
const NEAR: f64 = 70.0;

/// A piece that plays to be cut.
#[derive(Clone, Debug)]
pub struct Taps {
    track: BlockId,
    recording: String,
    /// How it was cut as it began.
    starts: Vec<u32>,
    /// The frame it plays first, how many a millisecond it goes on by, and
    /// how many it plays; backwards, it goes down.
    from: f64,
    speed: f64,
    lasts: f64,
    /// When it was struck, and how much later that was heard.
    struck: f64,
    delay: f64,
    /// The frame heard now, as [`Taps::hear`] last had it.
    pub at: Option<u32>,
    /// Where it was tapped, in order.
    pub marks: Vec<u32>,
}

impl Taps {
    /// The piece in hand of `track`'s recording, struck at `now_ms` and
    /// heard `delay` milliseconds later, if the page has measured that.
    pub fn new(
        (project, track): (&Project, &Track),
        (cuts, study): (&Cuts, &Study),
        delay: Option<f32>,
        now_ms: f64,
    ) -> Self {
        let set = |id| {
            let descriptor = track.target_descriptor();
            let rest = descriptor.param_index(id).map(|i| &descriptor.params[i]);
            (project.param(track.target, id))
                .or_else(|| Some(f64::from(rest?.default)))
                .unwrap_or_default()
        };
        let piece = cuts.pieces[cuts.hand];
        let (first, end) = (piece.start, piece.end.unwrap_or(study.frames));
        let whole = f64::from(end - first);
        let skipped = whole * set("start");
        let lasts = (whole - skipped) * set("length");
        let octaves = (set("tune") + piece.tune) / 12.0;
        let speed = f64::from(study.rate) / 1000.0 * octaves.exp2();
        let backwards = set("reverse") >= 0.5;
        Self {
            track: track.seq,
            recording: cuts.file.hash.clone(),
            starts: cuts.starts(),
            from: if backwards {
                f64::from(end) - skipped
            } else {
                f64::from(first) + skipped
            },
            speed: if backwards { -speed } else { speed },
            lasts,
            struck: now_ms,
            delay: delay.map_or(DELAY, f64::from),
            at: None,
            marks: Vec::new(),
        }
    }

    /// Whether `track` still plays what it began with, cut the same.
    pub fn stands(&self, track: &Track, cuts: &Cuts) -> bool {
        self.track == track.seq && self.recording == cuts.file.hash && self.starts == cuts.starts()
    }

    /// Goes on to `now_ms`. Whether it still plays.
    pub fn hear(&mut self, now_ms: f64) -> bool {
        let gone = (now_ms - self.struck - self.delay).max(0.0) * self.speed;
        self.at = Some((self.from + gone).max(0.0) as u32);
        gone.abs() < self.lasts
    }

    /// Marks a cut where it is heard now, or at the hit next to that. A tap
    /// on a cut there already is does nothing; `room` is how many pieces
    /// there may be.
    pub fn mark(&mut self, study: &Study, room: usize) -> bool {
        let Some(at) = self.at.filter(|_| self.cuts().len() < room) else {
            return false;
        };
        let near = (NEAR * self.speed.abs()) as u32;
        let hits = study.hits.iter().map(|h| h.0);
        let hit = hits.min_by_key(|h| h.abs_diff(at));
        let at = hit.filter(|h| h.abs_diff(at) <= near).unwrap_or(at);
        let least = study.rate / crate::cuts::SHORTEST;
        let cuts = self.cuts();
        if cuts.iter().any(|c| c.abs_diff(at) < least) || study.frames.saturating_sub(at) < least {
            return false;
        }
        let place = self.marks.partition_point(|&m| m < at);
        self.marks.insert(place, at);
        true
    }

    /// The cuts there were and those tapped, in order.
    pub fn cuts(&self) -> Vec<u32> {
        let mut all = self.starts.clone();
        for &mark in &self.marks {
            all.insert(all.partition_point(|&c| c < mark), mark);
        }
        all
    }
}
