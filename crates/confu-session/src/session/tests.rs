use super::*;
use confu_song::{PatternId, SongId};

fn tempo(session: &mut Session, bpm: f64) -> bool {
    session
        .apply(
            Actor::User,
            None,
            Command::SetTempo {
                song: SongId(0),
                tempo: bpm,
            },
            0.0,
        )
        .unwrap()
}

#[test]
fn the_log_keeps_its_newest_changes_and_says_when_a_watcher_is_too_far_behind() {
    let mut session = Session::new(Project::factory());
    assert_eq!(session.changes_since(0).unwrap().count(), 0);
    let same = session.project().songs()[0].tempo;
    assert!(!tempo(&mut session, same), "no change, no revision");
    assert_eq!(session.rev(), 0);

    let total = LOG_LIMIT as u64 + 10;
    for n in 0..total {
        assert!(tempo(&mut session, 60.0 + (n % 2) as f64));
    }
    assert_eq!(session.rev(), total);
    assert!(session.changes_since(9).is_none(), "older than the log");
    let kept: alloc::vec::Vec<_> = session.changes_since(10).unwrap().map(|c| c.rev).collect();
    assert_eq!(kept, (11..=total).collect::<alloc::vec::Vec<_>>());
    assert_eq!(session.changes_since(total).unwrap().count(), 0);
    assert!(
        session.changes_since(total + 1).is_none(),
        "newer than the song"
    );
}

#[test]
fn a_stale_write_is_refused_and_a_current_one_applies() {
    let mut session = Session::new(Project::factory());
    tempo(&mut session, 90.0);
    let stale = session.apply(
        Actor::Client(7),
        Some(0),
        Command::SetTempo {
            song: SongId(0),
            tempo: 100.0,
        },
        0.0,
    );
    assert_eq!(stale, Err(SessionError::Stale { base: 0, rev: 1 }));
    assert_eq!(session.project().songs()[0].tempo, 90.0);
    assert!(
        session
            .apply(
                Actor::Client(7),
                Some(1),
                Command::SetTempo {
                    song: SongId(0),
                    tempo: 100.0
                },
                0.0
            )
            .unwrap()
    );
    let last = session.changes_since(1).unwrap().next().unwrap();
    assert_eq!(last.actor, Actor::Client(7));
    assert_eq!(
        last.command,
        Command::SetTempo {
            song: SongId(0),
            tempo: 100.0
        }
    );
}

#[test]
fn undo_logs_the_inverse_it_applied() {
    let mut session = Session::new(Project::factory());
    let before = session.project().songs()[0].tempo;
    tempo(&mut session, 90.0);
    assert!(session.undo(Actor::User).unwrap());
    let undo = session.changes_since(1).unwrap().next().unwrap();
    assert_eq!(
        undo.command,
        Command::SetTempo {
            song: SongId(0),
            tempo: before
        }
    );
    assert!(session.redo(Actor::User).unwrap());
    let redo = session.changes_since(2).unwrap().next().unwrap();
    assert_eq!(
        redo.command,
        Command::SetTempo {
            song: SongId(0),
            tempo: 90.0
        }
    );
    assert!(!session.redo(Actor::User).unwrap());
    assert_eq!(session.rev(), 3);
}

fn set_tempo(bpm: f64) -> Command {
    Command::SetTempo {
        song: SongId(0),
        tempo: bpm,
    }
}

fn set_swing(amount: f64) -> Command {
    Command::SetSwing {
        song: SongId(0),
        swing: amount,
    }
}

/// D2: a gesture is one step and holds its target; the other caller is
/// refused until it ends, or until its lease runs out unrenewed.
#[test]
fn a_gesture_holds_its_target_for_one_step() {
    let mut s = Session::new(Project::factory());
    let start = s.project().clone();
    let (user, client) = (Actor::User, Actor::Client(1));
    assert!(s.begin(user, 1, Some(0), set_tempo(100.0), 0.0).unwrap());
    assert!(s.update(user, 1, set_tempo(101.0), 50.0).unwrap());
    let rev = s.rev();
    assert_eq!(
        s.apply(client, None, set_tempo(90.0), 60.0),
        Err(SessionError::Held { holder: user })
    );
    assert_eq!(
        s.begin(client, 1, None, set_tempo(90.0), 60.0),
        Err(SessionError::Held { holder: user })
    );
    assert_eq!(s.rev(), rev, "a refusal changes nothing");
    assert!(s.apply(client, None, set_swing(0.3), 60.0).unwrap());
    assert_eq!(
        s.update(user, 1, set_swing(0.1), 70.0),
        Err(SessionError::Retargeted)
    );
    assert_eq!(
        s.begin(user, 2, None, Command::RemoveSong(SongId(0)), 70.0),
        Err(SessionError::Untargeted)
    );

    // A still finger renews the lease; a lost one lets go by itself.
    assert!(s.hold(user, 1, 1_500.0));
    assert!(s.apply(client, None, set_tempo(90.0), 3_000.0).is_err());
    assert!(s.apply(client, None, set_tempo(90.0), 3_500.0).unwrap());
    assert!(!s.end(user, 1), "the lease ended it");
    s.undo(client).unwrap();
    s.undo(client).unwrap();
    assert_eq!(s.project().songs()[0].tempo, 101.0);
    s.undo(client).unwrap();
    assert_eq!(s.project(), &start, "the drag was one step");
    assert!(!s.history().can_undo());
}

/// A finger that lands holds its control before it moves; lifting it
/// unmoved leaves no step.
/// A handle on a curve moves two of its block's params with one
/// finger: one step, and both are held while it does.
#[test]
fn a_gesture_may_hold_several_params_of_one_block() {
    let mut session = Session::new(Project::factory());
    let limiter = session.project().topology().limiter;
    let mixer = session.project().topology().mixer;
    let set = |block, id: &str, value| Command::SetParam {
        block,
        id: id.into(),
        value: Some(value),
    };
    let was = session.project().clone();
    let both = |a, b| {
        Command::Batch(alloc::vec![
            set(mixer, "ch1_gain", a),
            set(mixer, "ch1_pan", b)
        ])
    };
    for (a, b) in [(0.5, 0.4), (0.6, 0.3)] {
        assert_eq!(session.update(Actor::User, 7, both(a, b), 0.0), Ok(true));
    }
    for (block, id, held) in [
        (mixer, "ch1_pan", true),
        (mixer, "ch2_pan", false),
        (limiter, "ceiling", false),
    ] {
        let other = session.apply(Actor::Client(1), None, set(block, id, -0.5), 1.0);
        assert_eq!(other.is_err(), held, "{id}");
    }
    session.end(Actor::User, 7);
    assert_eq!(session.project().param(mixer, "ch1_gain"), Some(0.6));
    let steps = (0..)
        .take_while(|_| session.undo(Actor::User).unwrap())
        .count();
    assert_eq!(steps, 3, "one for the handle, and the client's two");
    assert_eq!(*session.project(), was);
    let apart = Command::Batch(alloc::vec![
        set(mixer, "ch1_gain", 0.5),
        set(limiter, "ceiling", 0.5)
    ]);
    let refused = session.update(Actor::User, 9, apart, 2.0);
    assert_eq!(refused, Err(SessionError::Untargeted), "two blocks");
}

#[test]
fn a_grab_holds_before_the_first_value() {
    let mut s = Session::new(Project::factory());
    let (user, client) = (Actor::User, Actor::Client(1));
    let tempo = Target::Tempo(SongId(0));
    s.grab(user, 1, tempo.clone(), 0.0).unwrap();
    assert_eq!(
        s.apply(client, None, set_tempo(90.0), 10.0),
        Err(SessionError::Held { holder: user })
    );
    assert_eq!(
        s.grab(client, 1, tempo.clone(), 10.0),
        Err(SessionError::Held { holder: user })
    );
    assert!(s.end(user, 1));
    assert_eq!(s.rev(), 0, "an unmoved finger changes nothing");
    assert!(!s.history().can_undo());

    s.grab(user, 2, tempo, 20.0).unwrap();
    assert_eq!(
        s.update(user, 2, set_swing(0.2), 30.0),
        Err(SessionError::Retargeted)
    );
    assert!(s.update(user, 2, set_tempo(100.0), 30.0).unwrap());
    assert!(s.update(user, 2, set_tempo(101.0), 40.0).unwrap());
    s.end(user, 2);
    s.undo(user).unwrap();
    assert!(!s.history().can_undo(), "the whole drag was one step");
}

/// Edits the gesture's step does not commute with seal it: the values
/// after go to a new step, so undo stays exact. Values alone (a MIDI
/// knob) begin a gesture by themselves.
#[test]
fn an_edit_in_the_way_seals_the_gestures_step() {
    let mut s = Session::new(Project::factory());
    let user = Actor::User;
    s.update(user, 7, set_tempo(100.0), 0.0).unwrap();
    s.update(user, 7, set_tempo(110.0), 10.0).unwrap();
    tempo(&mut s, 90.0);
    s.update(user, 7, set_tempo(95.0), 20.0).unwrap();
    s.undo(user).unwrap();
    assert_eq!(s.project().songs()[0].tempo, 90.0);
    s.redo(user).unwrap();

    // Undo seals too: the next value is a step of its own.
    s.update(user, 7, set_tempo(96.0), 30.0).unwrap();
    s.undo(user).unwrap();
    assert_eq!(s.project().songs()[0].tempo, 95.0);
    s.update(user, 7, set_tempo(97.0), 40.0).unwrap();
    s.undo(user).unwrap();
    assert_eq!(s.project().songs()[0].tempo, 95.0);

    // Cancel takes back only what the gesture wrote since its seal.
    s.update(user, 7, set_tempo(140.0), 50.0).unwrap();
    assert!(s.cancel(user, 7).unwrap());
    assert_eq!(s.project().songs()[0].tempo, 95.0);
    assert!(!s.cancel(user, 7).unwrap());
    assert!(s.held().next().is_none());
}

/// C8: a live take is one undo step, however many notes and patterns
/// it writes. It opens when recording starts (after the count-in) and
/// closes when it stops; notes outside it are steps of their own.
#[test]
fn pattern_c8_a_take_is_one_undo_step() {
    use crate::{Clock, Input};
    use confu_song::StepEdit;
    let mut project = Project::factory();
    for id in 1..3 {
        let add = Command::AddPattern {
            pattern: PatternId(id),
            name: "New".into(),
            copy: None,
            at: id as usize,
        };
        add.apply(&mut project).unwrap();
    }
    let mut session = Session::new(project);
    let original = session.project().clone();
    let track = original.tracks()[0].seq;
    let hit = |pattern, step| Command::EditStep {
        track,
        pattern: PatternId(pattern),
        step,
        edit: StepEdit::Velocity(0.5),
    };
    let play = |session: &mut Session, frame| {
        session.transport_step(Input::Clock(Clock {
            frame,
            rate: 48_000.0,
            tempo: 120.0,
            playing: true,
        }))
    };

    session.transport_step(Input::Arm(true));
    session.transport_step(Input::PlayPause);
    assert!(!session.transport().recording());
    assert!(session.record(Actor::User, hit(0, 1), 0.0).unwrap());
    let counted = session.project().clone();
    play(&mut session, 1);
    assert!(session.transport().recording());
    for (n, (pattern, step)) in [(0, 2), (0, 3), (1, 0), (0, 5)].into_iter().enumerate() {
        assert!(
            session
                .record(Actor::User, hit(pattern, step), n as f64)
                .unwrap()
        );
    }
    assert!(!session.record(Actor::User, hit(0, 2), 9.0).unwrap());
    let taken = session.project().clone();
    session.transport_step(Input::Stop);
    assert!(!session.transport().recording() && session.transport().armed());
    assert!(session.record(Actor::User, hit(0, 7), 10.0).unwrap());
    assert_eq!(session.rev(), 6, "the log keeps every note");

    session.undo(Actor::User).unwrap();
    assert_eq!(session.project(), &taken);
    session.undo(Actor::User).unwrap();
    assert_eq!(session.project(), &counted, "the whole take at once");
    session.undo(Actor::User).unwrap();
    assert_eq!(session.project(), &original);
    assert!(!session.history().can_undo());
    session.redo(Actor::User).unwrap();
    session.redo(Actor::User).unwrap();
    assert_eq!(session.project(), &taken);

    session.transport_step(Input::PlayPause);
    play(&mut session, 2);
    session.record(Actor::User, hit(2, 0), 20.0).unwrap();
    session.undo(Actor::User).unwrap();
    assert_eq!(session.project(), &taken, "a new take is a step of its own");
}
