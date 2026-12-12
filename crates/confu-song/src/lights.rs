//! What a step's pad shows: how it is conditional (each kind flashes in its
//! own rhythm) and whether its condition lets it play on a given loop. The
//! sequencer's own [`seq::Condition`] decides, so the pad never disagrees
//! with what is heard (chance aside, which is rolled per loop).

use alloc::vec::Vec;

use confu_modules::seq;

use crate::project::Track;

/// How a step is conditional.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrigKind {
    /// No step.
    Empty,
    /// Plays every loop.
    Plain,
    /// Depends on the fill button (fill or not fill).
    Fill,
    /// Depends on the loop count (first, not first, a of b).
    Loop,
    /// Plays by chance.
    Chance,
}

impl TrigKind {
    /// Stable name for the UI.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Plain => "plain",
            Self::Fill => "fill",
            Self::Loop => "loop",
            Self::Chance => "chance",
        }
    }
}

/// One pad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepLight {
    /// How the step is conditional.
    pub kind: TrigKind,
    /// Whether the condition passes on this loop with this fill state.
    pub plays: bool,
}

/// Lights for the first `track.length` steps of `pattern` on loop `lap`.
pub fn step_lights(track: &Track, pattern: usize, lap: u64, fill: bool) -> Vec<StepLight> {
    let steps = track
        .patterns
        .get(pattern)
        .map(|p| &p[..track.length as usize]);
    steps
        .into_iter()
        .flatten()
        .map(|step| match step {
            None => StepLight {
                kind: TrigKind::Empty,
                plays: false,
            },
            Some(s) => {
                let condition = seq::Condition::from_code(s.condition as f32);
                let kind = match condition {
                    seq::Condition::Always if s.chance < 1.0 => TrigKind::Chance,
                    seq::Condition::Always => TrigKind::Plain,
                    seq::Condition::Fill | seq::Condition::NotFill => TrigKind::Fill,
                    _ => TrigKind::Loop,
                };
                StepLight {
                    kind,
                    plays: condition.passes(lap, fill),
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Project, StepEdit};

    #[test]
    fn lights_follow_the_sequencer_conditions() {
        let mut project = Project::factory();
        let kick = project.tracks()[0].seq;
        let edit = |project: &mut Project, step, edit| {
            Command::EditStep {
                track: kick,
                pattern: 0,
                step,
                edit,
            }
            .apply(project)
            .unwrap();
        };
        edit(&mut project, 1, StepEdit::Condition(1)); // fill
        edit(&mut project, 2, StepEdit::Condition(42)); // 2nd of 4
        edit(&mut project, 3, StepEdit::Chance(0.5));
        let lights = |lap, fill| step_lights(&project.tracks()[0], 0, lap, fill);
        let l = lights(0, false);
        assert_eq!(l.len(), 16);
        assert_eq!(
            l[0],
            StepLight {
                kind: TrigKind::Plain,
                plays: true
            }
        );
        assert_eq!(
            l[1],
            StepLight {
                kind: TrigKind::Fill,
                plays: false
            }
        );
        assert_eq!(
            l[2],
            StepLight {
                kind: TrigKind::Loop,
                plays: false
            }
        );
        assert_eq!(l[3].kind, TrigKind::Chance);
        assert_eq!(l[4].kind, TrigKind::Plain);
        assert_eq!(l[5].kind, TrigKind::Empty);
        assert!(lights(0, true)[1].plays);
        assert!(lights(1, false)[2].plays);
        assert!(lights(5, false)[2].plays);
        assert!(!lights(2, false)[2].plays);
        // The factory kick's last step plays every 2nd of 2 loops.
        assert_eq!(
            l[15],
            StepLight {
                kind: TrigKind::Loop,
                plays: false
            }
        );
    }
}
