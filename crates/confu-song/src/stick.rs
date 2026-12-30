//! What the performance strip's stick moves on a track.
//!
//! Each of its four ways pushes one param of the track's instrument by an
//! amount of its range, for as long as it is pushed. A track that says
//! nothing starts with pitch and vibrato, or a drum's tune and decay; one
//! that does keeps its own four with the song.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;

use confu_json::Value;

use crate::error::ProjectError;
use crate::project::{Reader, Track, TrackKind};
use crate::write;

/// A way the stick is pushed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Away from the player.
    Up,
    /// Toward the player.
    Down,
    /// To the left.
    Left,
    /// To the right.
    Right,
}

impl Way {
    /// Every way, in the order they are saved and listed.
    pub const ALL: [Self; 4] = [Self::Up, Self::Down, Self::Left, Self::Right];

    /// Its name in a save.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

/// What one way of the stick does.
#[derive(Clone, Debug, PartialEq)]
pub struct Push {
    /// The param of the track's instrument it moves.
    pub param: String,
    /// How much of the param's range the whole way moves it, `-1..=1`.
    pub amount: f64,
}

/// What an instrument wobbles its pitch by, and how much of it makes about
/// half a semitone: a vibrato of its own, or its modulation of the
/// oscillators.
const VIBRATOS: [(&str, f64); 3] = [("vibrato", 1.0), ("osc_lfo", 0.45), ("mod_amount", 0.45)];

/// What each [`Way`] does, in [`Way::ALL`]'s order; `None` does nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stick(pub [Option<Push>; 4]);

impl Stick {
    /// As saved: the ways that do something.
    pub fn to_value(&self) -> Value {
        let ways = Way::ALL.into_iter().zip(&self.0);
        let pushes = ways.filter_map(|(way, push)| {
            let push = push.as_ref()?;
            let fields = [
                ("param", Value::from(push.param.as_str())),
                ("amount", Value::Number(push.amount)),
            ];
            Some((way.name(), write::object(fields.into())))
        });
        write::object(pushes.collect())
    }
}

impl Reader<'_> {
    /// A stick; the track it is for checks it ([`Track::check_stick`]).
    pub fn stick(&self) -> Result<Stick, ProjectError> {
        let mut stick = Stick::default();
        for (way, push) in Way::ALL.into_iter().zip(&mut stick.0) {
            if let Some(r) = self.optional(way.name()) {
                *push = Some(Push {
                    param: r.field("param")?.string()?.to_owned(),
                    amount: r.field("amount")?.number_in(-1.0, 1.0)?,
                });
            }
        }
        Ok(stick)
    }
}

impl Track {
    /// Checks a stick made for this track: params of its instrument, by
    /// amounts in range.
    pub fn check_stick(&self, stick: &Stick) -> Result<(), String> {
        let d = self.target_descriptor();
        for push in stick.0.iter().flatten() {
            if d.param_index(&push.param).is_none() {
                return Err(format!("{} has no param `{}`", d.id, push.param));
            }
            if !(-1.0..=1.0).contains(&push.amount) {
                return Err(format!("push {} outside -1..=1", push.amount));
            }
        }
        Ok(())
    }

    /// What pushing the stick `way` moves: a param of the instrument, by how
    /// much of its range.
    pub fn pushed(&self, way: Way) -> Option<(&'static str, f64)> {
        let d = self.target_descriptor();
        let (id, amount) = match &self.stick {
            Some(stick) => {
                let push = stick.0[way as usize].as_ref()?;
                (push.param.as_str(), push.amount)
            }
            None => self.starts(way)?,
        };
        Some((d.params[d.param_index(id)?].id, amount))
    }

    /// What `way` moves on a track that says nothing: two semitones of pitch
    /// and all of the vibrato, or a drum's tune by half an octave and its
    /// decay.
    fn starts(&self, way: Way) -> Option<(&'static str, f64)> {
        // A kit's sounds have no param in common to bend.
        if self.kind == TrackKind::Kit {
            return None;
        }
        let drum = matches!(self.kind, TrackKind::Drum { .. });
        match way {
            Way::Up if drum => Some((self.pitch_param()?, 0.25)),
            Way::Down if drum => Some((self.pitch_param()?, -0.25)),
            Way::Left if drum => Some((self.decay_param()?, -0.5)),
            Way::Right if drum => Some((self.decay_param()?, 0.5)),
            Way::Up => Some(("bend", 0.5)),
            Way::Down => Some(("bend", -0.5)),
            Way::Left | Way::Right => {
                let d = self.target_descriptor();
                (VIBRATOS.into_iter()).find(|(id, _)| d.param_index(id).is_some())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Project, TopologyEdit};

    fn stick(param: &str, amount: f64) -> Stick {
        let push = Push {
            param: param.to_owned(),
            amount,
        };
        Stick([Some(push), None, None, None])
    }

    fn track<'a>(project: &'a Project, name: &str) -> &'a Track {
        let mut tracks = project.tracks().iter();
        tracks.find(|t| t.name == name).unwrap()
    }

    #[test]
    fn perform_stick_routes_a_track_starts_with_pitch_and_vibrato_or_its_drum() {
        let project = Project::factory();
        let ways = |name| Way::ALL.map(|way| track(&project, name).pushed(way));
        let bend = [Some(("bend", 0.5)), Some(("bend", -0.5))];
        assert_eq!(ways("Lead")[..2], bend);
        assert_eq!(ways("Lead")[2..], [Some(("vibrato", 1.0)); 2]);
        assert_eq!(
            ways("Kick"),
            [
                Some(("kick_tune", 0.25)),
                Some(("kick_tune", -0.25)),
                Some(("kick_decay", -0.5)),
                Some(("kick_decay", 0.5)),
            ]
        );
        assert_eq!(ways("Clap")[0], None, "a clap has no tune");
        assert_eq!(ways("Clap")[3], Some(("clap_decay", 0.5)));
    }

    #[test]
    fn midi_expression_the_wheel_is_the_stick_to_the_right_whatever_plays() {
        let mut project = Project::factory();
        let (lead, block) = {
            let lead = track(&project, "Lead");
            (lead.seq, lead.target)
        };
        for (module, wheel) in [
            ("confu.synth", Some("vibrato")),
            ("confu.strings", Some("vibrato")),
            ("confu.poly", Some("osc_lfo")),
            ("confu.mono", Some("mod_amount")),
            ("confu.piano", None),
        ] {
            if module != "confu.synth" {
                let replace = TopologyEdit::ReplaceInstrument { block, module };
                Command::Topology(replace).apply(&mut project).unwrap();
            }
            let patch = crate::compile(&project, crate::Cue::first(&project));
            let route = patch.midi.iter().find(|r| r.track == lead).unwrap();
            assert_eq!(route.wheel.map(|w| w.0), wheel, "{module}");
            assert_eq!(route.wheel, track(&project, "Lead").pushed(Way::Right));
        }
    }

    #[test]
    fn perform_stick_routes_a_tracks_own_four_are_saved_undone_and_checked() {
        let mut project = Project::factory();
        let lead = track(&project, "Lead").seq;
        let before = project.clone();
        let set = |stick| Command::SetStick { track: lead, stick };
        let undo = set(Some(stick("cutoff", -0.5)))
            .apply(&mut project)
            .unwrap();
        let ways = Way::ALL.map(|way| track(&project, "Lead").pushed(way));
        assert_eq!(ways, [Some(("cutoff", -0.5)), None, None, None]);
        let saved = project.to_json();
        assert_eq!(Project::from_json(&saved).as_ref(), Ok(&project));
        assert!(saved.contains(r#""minReader":22"#), "older ones refuse it");
        let set_so = project.clone();
        for bad in [stick("kick_tune", 0.5), stick("cutoff", 1.5)] {
            assert!(set(Some(bad)).apply(&mut project).is_err());
            assert_eq!(project, set_so);
        }
        // Another instrument has other params.
        let replace = Command::Topology(TopologyEdit::ReplaceInstrument {
            block: track(&project, "Lead").target,
            module: "confu.poly",
        });
        let back = replace.apply(&mut project).unwrap();
        assert_eq!(track(&project, "Lead").stick, None);
        project.validate().unwrap();
        back.apply(&mut project).unwrap();
        assert_eq!(project, set_so);
        undo.apply(&mut project).unwrap();
        assert_eq!(project, before);
    }
}
