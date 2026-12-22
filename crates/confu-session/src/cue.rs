//! The cue (C1): the song and the pattern the engine is asked to play,
//! apart from the ones being edited, so one pattern can be edited while
//! another plays. Like the selection it is never saved and never undone,
//! and after every change the session fits it to the project: a cued song
//! or pattern that goes gives way to its neighbour.

use confu_song::{Cue, PatternId, Project, SongId};

use crate::selection::Focus;

/// The cue. See the module documentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cued {
    song: Focus<SongId>,
    pattern: Focus<PatternId>,
    song_mode: bool,
}

impl Cued {
    /// The first song and pattern of `project`.
    pub(crate) fn new(project: &Project) -> Self {
        let first = Cue::first(project);
        Self {
            song: Focus::of(first.song, songs(project)).unwrap_or_default(),
            pattern: Focus::of(first.pattern, patterns(project)).unwrap_or_default(),
            song_mode: false,
        }
    }

    /// What plays.
    pub(crate) fn cue(&self) -> Cue {
        Cue {
            song: self.song.id,
            pattern: self.pattern.id,
            song_mode: self.song_mode,
        }
    }

    /// Cues `cue`'s song and pattern, each if `project` has it, and its
    /// song mode. Returns whether the cue changed.
    pub(crate) fn set(&mut self, project: &Project, cue: Cue) -> bool {
        let before = *self;
        self.song_mode = cue.song_mode;
        if let Some(song) = Focus::of(cue.song, songs(project)) {
            self.song = song;
        }
        if let Some(pattern) = Focus::of(cue.pattern, patterns(project)) {
            self.pattern = pattern;
        }
        *self != before
    }

    /// Fits the cue to `project` after it changed.
    pub(crate) fn fit(&mut self, project: &Project) {
        self.song.fit(songs(project));
        self.pattern.fit(patterns(project));
    }
}

fn songs(project: &Project) -> impl ExactSizeIterator<Item = SongId> + Clone + '_ {
    project.songs().iter().map(|s| s.id)
}

fn patterns(project: &Project) -> impl ExactSizeIterator<Item = PatternId> + Clone + '_ {
    project.patterns().iter().map(|p| p.id)
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use confu_song::{Command, Cue, PatternId, Project, Row, SongId, compile};

    use crate::{Actor, Select, Session};

    fn edit(session: &mut Session, command: Command) {
        assert!(session.apply(Actor::User, None, command, 0.0).unwrap());
    }

    /// C1: the pattern being edited and the one playing are apart. Editing
    /// another pattern leaves the cue; a removed cued pattern gives way to
    /// its neighbour, a moved one stays cued, and neither undo nor a load
    /// keeps a cue the song lacks.
    #[test]
    fn song_c1_the_cue_is_apart_from_the_pattern_edited() {
        let mut session = Session::new(Project::factory());
        let (a, track) = (session.cue().pattern, session.selection().track().unwrap());
        let (b, c) = (PatternId(1), PatternId(2));
        for (pattern, at) in [(b, 1), (c, 2)] {
            let name = "New".into();
            edit(
                &mut session,
                Command::AddPattern {
                    pattern,
                    name,
                    copy: None,
                    at,
                },
            );
        }
        let cue = session.cue();
        assert!(
            !session.cue_to(Cue {
                pattern: PatternId(9),
                ..cue
            }),
            "no such pattern"
        );
        assert!(session.cue_to(Cue { pattern: b, ..cue }));
        assert!(!session.cue_to(Cue { pattern: b, ..cue }), "already cued");
        assert!(session.select(Select::Pattern(c)));
        edit(
            &mut session,
            Command::SetLength {
                track,
                pattern: c,
                length: 4,
            },
        );
        assert_eq!(
            session.cue().pattern,
            b,
            "editing another pattern leaves the cue"
        );
        assert_eq!(session.selection().pattern(), c);
        edit(&mut session, Command::MovePattern { pattern: b, at: 2 });
        assert_eq!(session.cue().pattern, b, "a moved pattern stays cued");
        edit(&mut session, Command::RemovePattern(b));
        assert_eq!(session.cue().pattern, c, "the one before takes its place");
        session.undo(Actor::User).unwrap();
        assert_eq!(session.cue().pattern, c, "undo does not move the cue");
        session.load(Actor::User, Project::factory());
        assert_eq!(session.cue().pattern, a, "a load cues the first");
    }

    /// C12: the engine plays the cued song's tempo, whichever song is being
    /// arranged, and a removed cued song gives way to its neighbour.
    #[test]
    fn song_c12_the_engine_plays_the_cued_songs_tempo() {
        let mut session = Session::new(Project::factory());
        let first = session.cue().song;
        let tempo = |s: &Session| compile(s.project(), s.cue()).tempo;
        let before = tempo(&session);
        let song = SongId(1);
        edit(
            &mut session,
            Command::AddSong {
                song,
                name: "B".into(),
                copy: None,
                at: 1,
            },
        );
        edit(
            &mut session,
            Command::SetTempo {
                song,
                tempo: before + 20.0,
            },
        );
        assert!(session.select(Select::Song(song)));
        assert_eq!(tempo(&session), before, "arranging a song does not play it");
        assert!(session.cue_to(Cue {
            song,
            ..session.cue()
        }));
        assert_eq!(tempo(&session), before + 20.0);
        edit(&mut session, Command::RemoveSong(song));
        assert_eq!(session.cue().song, first);
        assert_eq!(tempo(&session), before);
    }

    /// C11: song mode plays the cued song's rows while it has any; a load
    /// leaves it.
    #[test]
    fn song_c11_song_mode_plays_the_rows_while_the_song_has_any() {
        let mut session = Session::new(Project::factory());
        let modes = |s: &Session| -> Vec<Option<f64>> {
            let patch = compile(s.project(), s.cue());
            (patch.modules.iter())
                .filter(|m| m.kind == "confu.seq")
                .map(|m| m.params.get("song").copied())
                .collect()
        };
        assert!(modes(&session).iter().all(Option::is_none));
        let cue = session.cue();
        assert!(session.cue_to(Cue {
            song_mode: true,
            ..cue
        }));
        assert!(session.cue().song_mode);
        assert!(modes(&session).iter().all(Option::is_none), "no rows yet");
        let rows = vec![Row {
            pattern: cue.pattern,
            bars: 2,
            signature: None,
        }];
        edit(
            &mut session,
            Command::SetRows {
                song: cue.song,
                rows,
            },
        );
        assert!(!modes(&session).is_empty());
        assert!(modes(&session).iter().all(|m| *m == Some(1.0)));
        session.load(Actor::User, Project::factory());
        assert!(!session.cue().song_mode, "a load leaves song mode");
    }
}
