//! Track metadata and instrument-specific step defaults.

use confu_modules::kit;

use super::*;
use crate::machine::MIDI_OUT;
use crate::stick::Stick;

/// A sequencer track.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    /// Display name.
    pub name: String,
    /// Stable ID of the sequencer block, also the track's identity.
    pub seq: BlockId,
    /// ID of the instrument the track plays (and its locks address).
    pub target: BlockId,
    /// Registry module of the instrument, derived from the topology.
    pub(crate) target_type: &'static str,
    /// Drum or melodic.
    pub kind: TrackKind,
    /// The owner's colour for the track: a palette name from
    /// [`TRACK_COLOURS`] or `#rrggbb`. `None` takes the colour of the
    /// track's role (drums, bass or lead). Optional, so older songs read.
    pub colour: Option<String>,
    /// The MIDI channel, 1 to [`MIDI_CHANNELS`], the track claims: a note
    /// on it plays this track whatever is selected. `None` follows the
    /// selection.
    pub midi_channel: Option<u8>,
    /// The audio input the track samples, or where the gear it plays
    /// comes back.
    pub input: Option<Input>,
    /// The track's own swing, `0..=1`, on top of its group's and the
    /// song's ([`Project::swing`]).
    pub swing: f64,
    /// Fine tuning of a melodic track's notes in cents, up to
    /// [`confu_sdk::FINE`] either way, on whatever instrument plays them.
    pub fine: f64,
    /// Which pitch each key plays on it; `None` follows the song
    /// ([`Project::tuning`]).
    pub tuning: Option<alloc::sync::Arc<Tuning>>,
    /// What the stick moves on it; `None` starts as its kind does
    /// ([`Track::pushed`]).
    pub stick: Option<Stick>,
}

/// A track's audio input: logical inputs from 1 to [`INPUTS`], which the
/// host's device setup maps to device channels. No song names a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// One input.
    Mono(u8),
    /// Two inputs: left, then right.
    Stereo(u8, u8),
}

impl Input {
    /// Checks each input is one a song can name and a pair is two.
    pub fn check(self) -> Result<(), String> {
        let named = |n: u8| (1..=INPUTS).contains(&n);
        match self {
            Self::Mono(n) if named(n) => Ok(()),
            Self::Stereo(l, r) if named(l) && named(r) && l != r => Ok(()),
            Self::Stereo(l, r) if l == r => Err(format!("input {l} twice")),
            _ => Err(format!("inputs are 1 to {INPUTS}")),
        }
    }

    /// Saved as `[n]` or `[left, right]`.
    pub fn to_value(self) -> Value {
        let n = |n: u8| Value::Number(f64::from(n));
        Value::Array(match self {
            Self::Mono(m) => vec![n(m)],
            Self::Stereo(l, r) => vec![n(l), n(r)],
        })
    }
}

/// Checks a claimed MIDI channel: 1 to [`MIDI_CHANNELS`].
pub fn check_midi_channel(channel: u8) -> Result<(), String> {
    if (1..=MIDI_CHANNELS).contains(&channel) {
        Ok(())
    } else {
        Err(format!(
            "MIDI channel {channel} outside 1..={MIDI_CHANNELS}"
        ))
    }
}

/// The furthest a track is tuned either way, in cents.
pub const FINE: f64 = confu_sdk::FINE as f64;

/// Checks a track's fine tuning.
pub(crate) fn check_fine(cents: f64) -> Result<(), String> {
    if (-FINE..=FINE).contains(&cents) {
        Ok(())
    } else {
        Err(format!("fine tuning {cents} outside -{FINE}..={FINE}"))
    }
}

/// The design palette a track colour can name.
pub const TRACK_COLOURS: [&str; 6] = ["green", "marine", "orange", "ember", "ice", "amber"];

/// Checks a track colour: a palette name or lowercase `#rrggbb`.
pub fn check_colour(colour: &str) -> Result<(), String> {
    let hex = colour.len() == 7
        && colour.starts_with('#')
        && colour[1..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if hex || TRACK_COLOURS.contains(&colour) {
        Ok(())
    } else {
        Err(format!(
            "colour {colour:?} is neither a palette name nor #rrggbb"
        ))
    }
}

/// The id of a param of the drum `note` in `confu.kit`.
fn drum(note: u32, of: fn(&kit::Pad) -> usize) -> Option<&'static str> {
    let pad = kit::PADS.get(usize::try_from(note).ok()?)?;
    Some(kit::DESCRIPTOR.params[of(pad)].id)
}

impl Track {
    /// Create an empty sequencer lane for an existing or newly added instrument.
    /// The document validates the sequencer settings on insertion.
    pub fn empty(seq: BlockId, name: String, target: BlockId, kind: TrackKind) -> Self {
        Self {
            seq,
            name,
            target,
            kind,
            target_type: "confu.synth",
            colour: None,
            midi_channel: None,
            input: None,
            swing: 0.0,
            fine: 0.0,
            tuning: None,
            stick: None,
        }
    }

    /// Whether it plays notes, and not drums or pads: what can be tuned.
    pub fn melodic(&self) -> bool {
        matches!(self.kind, TrackKind::Melodic { .. })
    }

    /// Whether [`Self::fine`] is heard: a pitch is a key number for the gear
    /// a MIDI port plays.
    pub fn tunes(&self) -> bool {
        self.melodic() && self.target_type != MIDI_OUT
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        let valid_kind = match &self.kind {
            TrackKind::Drum { note } => *note <= 127,
            TrackKind::Melodic { root, rows, gate } => {
                (-8.0..=8.0).contains(root)
                    && !rows.is_empty()
                    && rows.iter().all(|row| (-128.0..=128.0).contains(row))
                    && (0.05..=64.0).contains(gate)
            }
            TrackKind::Kit => true,
        };
        if !valid_kind {
            return Err(format!("invalid sequencer settings for track {}", self.seq));
        }
        if let Some(channel) = self.midi_channel {
            check_midi_channel(channel)?;
        }
        if let Some(input) = self.input {
            input.check()?;
        }
        check_fine(self.fine)?;
        if let Some(tuning) = &self.tuning {
            tuning.check()?;
        }
        if let Some(stick) = &self.stick {
            self.check_stick(stick)?;
        }
        Ok(())
    }

    /// What a fresh or reset step holds: normal velocity, and on a melodic
    /// track the root, on a kit its first pad.
    pub fn default_step(&self) -> Step {
        match &self.kind {
            TrackKind::Drum { .. } => Step::new(DEFAULT_VELOCITY),
            TrackKind::Melodic { .. } | TrackKind::Kit => Step::on_note(DEFAULT_VELOCITY, 0),
        }
    }

    /// The instrument param a per-step pitch lock moves, if the track's
    /// voice has one (drum voices; a melodic track changes its row instead).
    pub fn pitch_param(&self) -> Option<&'static str> {
        match (&self.kind, self.target_type) {
            (TrackKind::Drum { note }, "confu.drums") => match note {
                0 => Some("kick_tune"),
                1 => Some("snare_tune"),
                2 | 3 => Some("hat_tone"),
                _ => None,
            },
            (TrackKind::Drum { note }, "confu.kit") => drum(*note, |pad| pad.pitch),
            _ => None,
        }
    }

    /// The instrument param that sets how long the track's drum rings.
    pub(crate) fn decay_param(&self) -> Option<&'static str> {
        match (&self.kind, self.target_type) {
            (TrackKind::Drum { note }, "confu.drums") => match note {
                0 => Some("kick_decay"),
                1 => Some("snare_decay"),
                2 => Some("hat_decay"),
                3 => Some("open_decay"),
                4 => Some("clap_decay"),
                _ => None,
            },
            (TrackKind::Drum { note }, "confu.kit") => drum(*note, |pad| pad.decay),
            _ => None,
        }
    }

    /// Engine pitch of a step, in octaves relative to C4.
    pub fn pitch(&self, step: &Step) -> f64 {
        match self.kind.notes() {
            None => self.voice().expect("a drum track has a voice"),
            Some((root, _)) => root + f64::from(step.note.unwrap_or(0)) / 12.0,
        }
    }

    /// The fixed pitch of a drum track's voice, in octaves relative to C4;
    /// `None` for a track whose steps have notes. On a MIDI out the drum's
    /// number is the key it plays, 60 for C4.
    pub fn voice(&self) -> Option<f64> {
        let zero = if self.target_type == MIDI_OUT {
            60.0
        } else {
            0.0
        };
        match self.kind {
            TrackKind::Drum { note } => Some((f64::from(note) - zero) / 12.0),
            TrackKind::Melodic { .. } | TrackKind::Kit => None,
        }
    }

    /// Gate length in steps.
    pub fn gate(&self) -> f64 {
        match &self.kind {
            TrackKind::Drum { .. } | TrackKind::Kit => 0.5,
            TrackKind::Melodic { gate, .. } => *gate,
        }
    }

    /// The descriptor of the instrument this track plays.
    pub fn target_descriptor(&self) -> &'static ModuleDescriptor {
        descriptor(self.target_type).expect("validated when the song was built")
    }

    /// `step` as this track can play it, for a step copied from another
    /// track. On a drum the notes and chord go. A note that leaves the
    /// range of this track moves by whole octaves until it, its chord and
    /// its hits fit. A lock on a param this instrument lacks goes, and a value
    /// beyond the param's range takes the bound the engine would play.
    /// Whatever else is wrong with the step is left for the check to
    /// refuse.
    pub fn fit(&self, mut step: Step) -> Step {
        match self.kind.notes() {
            None => {
                step.note = None;
                step.chord.clear();
                step.hits.iter_mut().for_each(|hit| hit.note = 0);
                step.hits.dedup_by_key(|hit| hit.time);
            }
            Some((_, (least, most))) => {
                let note = step.note.unwrap_or(0);
                let at = |offset: i32| f64::from(note + offset);
                let played = step.hits.iter().map(|hit| hit.note);
                let (low, high) = (step.chord.iter().copied().chain(played))
                    .fold((0, 0), |(lo, hi), c| (lo.min(c), hi.max(c)));
                let octaves = |semitones: f64| (semitones / 12.0).ceil() as i32 * 12;
                let mut shift = 0;
                if at(high) > most {
                    shift -= octaves(at(high) - most);
                }
                if at(low + shift) < least {
                    shift += octaves(least - at(low + shift));
                }
                if shift != 0 {
                    step.note = Some(note + shift);
                }
            }
        }
        let d = self.target_descriptor();
        step.locks = core::mem::take(&mut step.locks)
            .into_iter()
            .filter_map(|(id, value)| {
                let p = &d.params[d.param_index(&id)?];
                let v = value as f32;
                let value = if v < p.min {
                    f64::from(p.min)
                } else if v > p.max {
                    f64::from(p.max)
                } else {
                    value
                };
                Some((id, value))
            })
            .collect();
        step
    }
}
