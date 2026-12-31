//! Whether the pattern in hand goes along with the song. While the song
//! plays its sections, the console shows what is heard, except where the
//! player works: a pattern they edited or picked stays in hand when the song
//! goes on, until the song comes back to it or stops. Like the selection it
//! is never saved and never undone.

use confu_song::PatternId;

/// How the pattern in hand stands to the song.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Follow {
    /// It goes along.
    #[default]
    Along,
    /// The player edited it while the song played it: it stays when the
    /// song goes on.
    Edited,
    /// The song is elsewhere: it stays until the song comes back.
    Stays,
}

impl Follow {
    /// The player edited the pattern in hand.
    pub(crate) fn edited(&mut self) {
        if *self == Self::Along {
            *self = Self::Edited;
        }
    }

    /// The pattern to take in hand in place of `hand`, while the song's
    /// section plays `plays`; none plays outside song mode or stopped.
    pub(crate) fn next(&mut self, hand: PatternId, plays: Option<PatternId>) -> Option<PatternId> {
        let back = plays == Some(hand);
        match self {
            _ if plays.is_none() => *self = Self::Along,
            Self::Along => return plays.filter(|_| !back),
            Self::Edited if !back => *self = Self::Stays,
            Self::Stays if back => *self = Self::Along,
            Self::Edited | Self::Stays => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use confu_song::{Command, PatternId, Project};

    use crate::{Actor, Select, Session};

    const A: PatternId = PatternId(0);
    const B: PatternId = PatternId(1);
    const C: PatternId = PatternId(2);

    fn session() -> Session {
        let mut session = Session::new(Project::factory());
        for (pattern, at) in [(B, 1), (C, 2)] {
            let name = "New".into();
            let add = Command::AddPattern {
                pattern,
                name,
                copy: None,
                at,
            };
            assert!(session.apply(Actor::User, None, add, 0.0).unwrap());
        }
        session
    }

    /// Follows `plays`; the pattern then in hand.
    fn hand(session: &mut Session, plays: impl Into<Option<PatternId>>) -> PatternId {
        session.follow(plays.into());
        session.selection().pattern()
    }

    fn edit(session: &mut Session, actor: Actor, pattern: PatternId, length: u32) {
        let track = session.selection().track().unwrap();
        let edit = Command::SetLength {
            track,
            pattern,
            length,
        };
        assert!(session.apply(actor, None, edit, 0.0).unwrap());
    }

    /// The pattern in hand goes from section to section with the song and
    /// leaves what is cued; stopped, it stays where it is.
    #[test]
    fn song_follow_the_pattern_in_hand_goes_along_with_the_song() {
        let mut s = session();
        let cue = s.cue();
        assert_eq!(hand(&mut s, None), A);
        assert_eq!(hand(&mut s, B), B);
        assert_eq!(hand(&mut s, C), C);
        assert_eq!(hand(&mut s, None), C, "stopped");
        assert_eq!(s.cue(), cue);
    }

    /// What the player edits stays in hand when the song goes on, until the
    /// song comes back to it. An edit elsewhere, an agent's and what a take
    /// records keep nothing.
    #[test]
    fn song_follow_an_edited_pattern_stays_till_the_song_is_back() {
        let mut s = session();
        assert_eq!(hand(&mut s, A), A);
        edit(&mut s, Actor::User, A, 4);
        assert_eq!(hand(&mut s, A), A);
        assert_eq!(hand(&mut s, B), A, "under the player's hands");
        assert_eq!(hand(&mut s, C), A);
        assert_eq!(hand(&mut s, A), A, "the song is back");
        assert_eq!(hand(&mut s, B), B, "and goes on with it");

        edit(&mut s, Actor::User, C, 4);
        edit(&mut s, Actor::Client(1), B, 4);
        assert_eq!(hand(&mut s, A), A);

        s.undo(Actor::User).unwrap();
        assert_eq!(hand(&mut s, B), B, "undone in another pattern");
        edit(&mut s, Actor::User, B, 8);
        s.undo(Actor::User).unwrap();
        assert_eq!(hand(&mut s, C), B, "an undo here is an edit too");
        assert_eq!(hand(&mut s, None), B);
        assert_eq!(hand(&mut s, C), C, "played anew, it goes along again");
    }

    /// What the player picks stays likewise, and picked steps hold it.
    #[test]
    fn song_follow_a_picked_pattern_stays_till_the_song_is_there() {
        let mut s = session();
        assert_eq!(hand(&mut s, A), A);
        s.select(Select::Pattern(C));
        assert_eq!(hand(&mut s, A), C);
        assert_eq!(hand(&mut s, B), C);
        assert_eq!(hand(&mut s, C), C, "the song is there");
        assert_eq!(hand(&mut s, A), A);

        s.select(Select::Pick(0, true));
        assert_eq!(hand(&mut s, B), A);
        assert!(!s.selection().picks().is_empty());
        s.select(Select::Unpick);
        assert_eq!(hand(&mut s, B), B);
    }
}
