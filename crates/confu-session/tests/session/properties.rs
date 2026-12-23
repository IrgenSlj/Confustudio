//! Property tests over random edit sequences (seeded, so failures replay).
//!
//! - Undo walks back through every state exactly, and redo forward again.
//! - A failed command leaves the song untouched.
//! - Every reachable song survives a JSON round trip and compiles to a patch
//!   the engine accepts.
//! - `diff(a, b)` moves an engine holding `a` to exactly `b` (and
//!   `changes`, within one graph, sends the same records): in the model,
//!   and in a real engine, which then renders bit-identically to one loaded
//!   with `b` from scratch.
//! - Undo restores the original bytes and redo the final ones, one step per
//!   gesture (`song.undo-audit`).
//! - A watcher replaying the session's log holds the same song, and a
//!   client writing against a stale revision is refused (`pattern.C7`).
//! - Gestures of two callers interleaved with edits, undo and leases keep
//!   undo exact; a cancelled one leaves the song as if never made
//!   (`pattern.D2`).

use confu_engine::{Engine, Patch};
use confu_session::{Actor, History, LEASE_MS, Session, SessionError};
use confu_song::{
    Command, EngineState, PatternId, Project, Slot, SongId, Step, Steps, changes, diff,
};

use crate::common::{compile, send};
use crate::random::{Rng, Turn, drag, random_command, random_edit};

#[test]
fn undo_and_redo_walk_every_state_exactly() {
    for seed in 1..=40 {
        let mut r = Rng(seed);
        let mut project = Project::factory();
        let mut history = History::new();
        let mut states = vec![project.clone()];
        for _ in 0..60 {
            let c = random_command(&mut r, &project);
            if history.apply(&mut project, c).unwrap() {
                states.push(project.clone());
            }
        }
        for expected in states.iter().rev().skip(1) {
            assert!(history.undo(&mut project).unwrap());
            assert_eq!(&project, expected, "seed {seed}");
        }
        assert!(!history.undo(&mut project).unwrap());
        for expected in states.iter().skip(1) {
            assert!(history.redo(&mut project).unwrap());
            assert_eq!(&project, expected, "seed {seed}");
        }
        assert!(!history.redo(&mut project).unwrap());
    }
}

#[test]
fn failed_commands_change_nothing() {
    let mut r = Rng(99);
    let mut project = Project::factory();
    for _ in 0..200 {
        let good = random_command(&mut r, &project);
        let bad = Command::SetStep {
            track: 0,
            pattern: PatternId(0),
            step: 0,
            value: Some(Step {
                velocity: 2.0,
                ..Step::new(1.0)
            }),
        };
        let before = project.clone();
        assert!(
            Command::Batch(vec![good.clone(), bad])
                .apply(&mut project)
                .is_err()
        );
        assert_eq!(project, before);
        good.apply(&mut project).unwrap();
    }
}

#[test]
fn every_reachable_song_round_trips_and_loads_in_the_engine() {
    for seed in 1..=20 {
        let mut r = Rng(seed);
        let mut project = Project::factory();
        for _ in 0..40 {
            random_command(&mut r, &project)
                .apply(&mut project)
                .unwrap();
            let text = project.to_json();
            assert_eq!(
                Project::from_json(&text).as_ref(),
                Ok(&project),
                "seed {seed}"
            );
            let patch = compile(&project).to_json();
            if let Err(e) = Patch::from_json(&patch, &confu_modules::MODULES) {
                panic!("seed {seed}: engine refused the patch: {e}");
            }
        }
    }
}

#[test]
fn diff_moves_the_model_exactly() {
    for seed in 1..=30 {
        let mut r = Rng(seed);
        let mut a = Project::factory();
        for _ in 0..40 {
            let mut b = a.clone();
            for _ in 0..1 + r.below(3) {
                random_edit(&mut r, &b).apply(&mut b).unwrap();
            }
            let (pa, pb) = (compile(&a), compile(&b));
            let (sa, sb) = (EngineState::of(&pa), EngineState::of(&pb));
            let ops = diff(&sa, &sb);
            let mut moved = sa.clone();
            moved.apply(&ops);
            assert_eq!(moved, sb, "seed {seed}");
            assert!(diff(&sb, &sb).is_empty());
            assert!(pa.same_graph(&pb), "seed {seed}");
            assert_eq!(
                changes(&pa, &pb),
                ops,
                "seed {seed}: the changed modules alone"
            );
            a = b;
        }
    }
}

fn render(engine: &mut Engine, frames: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
    engine.reset();
    engine.play();
    for (bl, br) in l.chunks_mut(128).zip(r.chunks_mut(128)) {
        engine.process(bl, br);
    }
    l.extend(r);
    l
}

#[test]
fn diff_moves_a_real_engine_to_the_same_sound() {
    const RATE: f32 = 48_000.0;
    for seed in 1..=6 {
        let mut r = Rng(seed);
        let mut a = Project::factory();
        for _ in 0..10 {
            random_command(&mut r, &a).apply(&mut a).unwrap();
        }
        let mut b = a.clone();
        for _ in 0..25 {
            random_edit(&mut r, &b).apply(&mut b).unwrap();
        }
        let load =
            |s: &Project| Patch::from_json(&compile(s).to_json(), &confu_modules::MODULES).unwrap();
        let mut moved = Engine::with_patch(&confu_modules::MODULES, RATE, 128, &load(&a));
        let ops = diff(
            &EngineState::of(&compile(&a)),
            &EngineState::of(&compile(&b)),
        );
        send(&mut moved, &ops);
        let mut fresh = Engine::with_patch(&confu_modules::MODULES, RATE, 128, &load(&b));
        // Two seconds: every changed param and the opening steps are heard.
        let frames = 2 * RATE as usize;
        let (x, y) = (render(&mut moved, frames), render(&mut fresh, frames));
        let first = x
            .iter()
            .zip(&y)
            .position(|(p, q)| p.to_bits() != q.to_bits());
        assert_eq!(
            first,
            None,
            "seed {seed}: renders differ ({} ops)",
            ops.len()
        );
    }
}

#[test]
fn a_tape_stop_silences_the_whole_mix_and_release_brings_it_back() {
    const RATE: f32 = 48_000.0;
    let patch = Patch::from_json(
        &compile(&Project::factory()).to_json(),
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, RATE, 128, &patch);
    let punch = Slot::PUNCH as usize;
    let tape = engine
        .descriptor(punch)
        .unwrap()
        .param_index("tape")
        .unwrap();
    engine.reset();
    engine.play();
    let block = |engine: &mut Engine, seconds: f32| {
        let n = (seconds * RATE) as usize;
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        for (bl, br) in l.chunks_mut(128).zip(r.chunks_mut(128)) {
            engine.process(bl, br);
        }
        l.iter().chain(&r).fold(0.0f32, |m, v| m.max(v.abs()))
    };
    assert!(block(&mut engine, 1.0) > 0.1, "the song plays");
    assert!(engine.set_param(punch, tape, 1.0));
    // One beat at 122 BPM is under half a second.
    block(&mut engine, 0.6);
    assert_eq!(
        block(&mut engine, 1.0),
        0.0,
        "silent while held, returns included"
    );
    assert!(engine.set_param(punch, tape, 0.0));
    assert!(block(&mut engine, 1.0) > 0.1, "back on release");
}

#[test]
fn a_short_track_loops_on_its_own_length() {
    const RATE: f32 = 48_000.0;
    // Kick alone. A 3-step track with one hit sounds exactly like a 16-step
    // track with hits every third step, until the 16-step one wraps.
    let mut base = Project::factory();
    let tracks: Vec<_> = base.tracks().iter().map(|t| t.seq).collect();
    for &t in &tracks {
        Command::SetSteps {
            track: t,
            pattern: PatternId(0),
            steps: Steps::default(),
        }
        .apply(&mut base)
        .unwrap();
    }
    let song = SongId(0);
    let swing = Command::SetSwing { song, swing: 0.0 };
    swing.apply(&mut base).unwrap();
    let kick = tracks[0];
    let hit = |step| Command::SetStep {
        track: kick,
        pattern: PatternId(0),
        step,
        value: Some(Step::new(0.9)),
    };
    let mut short = base.clone();
    hit(0).apply(&mut short).unwrap();
    Command::SetLength {
        track: kick,
        pattern: PatternId(0),
        length: 3,
    }
    .apply(&mut short)
    .unwrap();
    let mut long = base.clone();
    for step in (0..16).step_by(3) {
        hit(step).apply(&mut long).unwrap();
    }
    let load = |s: &Project| {
        Engine::with_patch(
            &confu_modules::MODULES,
            RATE,
            128,
            &Patch::from_json(&compile(s).to_json(), &confu_modules::MODULES).unwrap(),
        )
    };
    let step = 60.0 / base.song(song).unwrap().tempo / 4.0;
    let wrap = (16.0 * step * f64::from(RATE)) as usize;
    let frames = wrap + (3.0 * step * f64::from(RATE)) as usize;
    let (a, b) = (
        render(&mut load(&short), frames),
        render(&mut load(&long), frames),
    );
    let left = |x: &[f32]| x[..frames].to_vec();
    let (a, b) = (left(&a), left(&b));
    assert_eq!(
        a[..wrap],
        b[..wrap],
        "identical before the 16-step track wraps"
    );
    assert_ne!(a[wrap..], b[wrap..], "the 3-step track keeps its own loop");
}

/// `song.undo-audit`: random edits and knob gestures, then undo walks back
/// through every saved state byte for byte to the original, and redo
/// forward again to the final bytes. A step exists exactly when the saved
/// song changed; a gesture is one step. History validates the song after
/// every transition in debug builds, so an invalid state fails here too.
#[test]
fn song_undo_audit() {
    for seed in 1..=40 {
        let mut r = Rng(seed);
        let mut session = Session::new(Project::factory());
        let mut states = vec![session.project().to_json()];
        let mut now = 0.0;
        for n in 0..60 {
            now += 10.0;
            if r.chance(0.3) {
                let values = 2 + r.below(6);
                for (k, c) in drag(&mut r, values).into_iter().enumerate() {
                    if k == 0 {
                        session.begin(Actor::User, n, None, c, now).unwrap();
                    } else {
                        session.update(Actor::User, n, c, now).unwrap();
                    }
                }
                session.end(Actor::User, n);
            } else {
                let c = random_command(&mut r, session.project());
                session.apply(Actor::User, None, c, now).unwrap();
            }
            let bytes = session.project().to_json();
            if states.last() != Some(&bytes) {
                states.push(bytes);
            }
        }
        for expected in states.iter().rev().skip(1) {
            assert!(session.undo(Actor::User).unwrap(), "seed {seed}");
            assert_eq!(&session.project().to_json(), expected, "seed {seed}");
        }
        assert!(
            !session.undo(Actor::User).unwrap(),
            "seed {seed}: extra step"
        );
        for expected in states.iter().skip(1) {
            assert!(session.redo(Actor::User).unwrap(), "seed {seed}");
            assert_eq!(&session.project().to_json(), expected, "seed {seed}");
        }
        assert!(!session.redo(Actor::User).unwrap(), "seed {seed}");
    }
}

/// A copy of the song kept current from the session's log alone, as a
/// protocol watch or another screen would.
struct Watcher {
    project: Project,
    rev: u64,
}

impl Watcher {
    fn new(session: &Session) -> Self {
        Self {
            project: session.project().clone(),
            rev: session.rev(),
        }
    }

    /// Replays what changed since the last sync, or re-reads the song when
    /// the log no longer reaches back that far.
    fn sync(&mut self, session: &Session) {
        match session.changes_since(self.rev) {
            Some(changes) => {
                for change in changes {
                    assert_eq!(change.rev, self.rev + 1, "revisions are consecutive");
                    change.command.clone().apply(&mut self.project).unwrap();
                    self.rev = change.rev;
                }
            }
            None => *self = Self::new(session),
        }
        assert_eq!(self.rev, session.rev());
        assert_eq!(self.project.to_json(), session.project().to_json());
    }
}

/// `pattern.C7`: the user and a client edit, undo, redo and open songs in
/// one session. Every change makes exactly one revision; a watcher that
/// replays the log holds the session's song byte for byte; a client that
/// writes against a revision it has not caught up with is refused and
/// changes nothing.
#[test]
fn pattern_c7_watchers_replay_the_log_and_stale_writes_are_refused() {
    let (mut accepted, mut refused) = (0, 0);
    for seed in 1..=20 {
        let mut r = Rng(seed);
        let mut session = Session::new(Project::factory());
        let mut watcher = Watcher::new(&session);
        // The client keeps its own copy and writes against its revision.
        let mut client = Watcher::new(&session);
        let mut now = 0.0;
        for _ in 0..80 {
            now += 1_000.0;
            let rev = session.rev();
            let bytes = session.project().to_json();
            let changed = match r.below(10) {
                0..=3 => {
                    let c = random_command(&mut r, session.project());
                    session.apply(Actor::User, None, c, now).unwrap()
                }
                4..=6 => {
                    let c = random_command(&mut r, &client.project);
                    match session.apply(Actor::Client(1), Some(client.rev), c, now) {
                        Ok(changed) => {
                            accepted += 1;
                            client.sync(&session);
                            changed
                        }
                        Err(SessionError::Stale { base, rev: current }) => {
                            assert_eq!((base, current), (client.rev, rev), "seed {seed}");
                            assert_eq!(session.project().to_json(), bytes, "seed {seed}");
                            client.sync(&session);
                            refused += 1;
                            false
                        }
                        Err(e) => panic!("seed {seed}: {e}"),
                    }
                }
                7 => session.undo(Actor::User).unwrap(),
                8 => session.redo(Actor::Client(1)).unwrap(),
                _ => {
                    if r.chance(0.2) {
                        session.load(Actor::User, Project::factory());
                        true
                    } else {
                        client.sync(&session);
                        false
                    }
                }
            };
            assert_eq!(session.rev(), rev + u64::from(changed), "seed {seed}");
            if !changed {
                assert_eq!(session.project().to_json(), bytes, "seed {seed}");
            }
            if r.chance(0.3) {
                watcher.sync(&session);
            }
        }
        watcher.sync(&session);
        client.sync(&session);
    }
    assert!(
        accepted > 50 && refused > 50,
        "{accepted} accepted, {refused} refused"
    );
}

/// `pattern.D2`: two callers drive gestures that interleave with each
/// other, with plain edits, undo, redo and lapsing leases. A refusal
/// changes nothing; held targets never overlap; every change is one
/// revision a watcher replays; and once all gestures end, undo walks back
/// to the original bytes and redo forward to the final ones.
#[test]
fn pattern_d2_interleaved_gestures_keep_undo_exact() {
    let (mut held, mut gestures) = (0, 0);
    for seed in 1..=40 {
        let mut r = Rng(seed);
        let mut session = Session::new(Project::factory());
        let mut watcher = Watcher::new(&session);
        let original = session.project().to_json();
        let mut open: Vec<(Actor, u64, Turn)> = Vec::new();
        let mut now = 0.0;
        for id in 0..150 {
            now += 100.0;
            let actor = if r.chance(0.5) {
                Actor::User
            } else {
                Actor::Client(1)
            };
            let (rev, bytes) = (session.rev(), session.project().to_json());
            let pick = r.below(open.len().max(1));
            let result = match r.below(13) {
                0..=2 => {
                    let turn = Turn::any(&mut r, session.project());
                    let value = turn.value(&mut r, session.project());
                    let result = session.begin(actor, id, Some(rev), value, now);
                    if result.is_ok() {
                        open.push((actor, id, turn));
                        gestures += 1;
                    }
                    result
                }
                3..=5 if !open.is_empty() => {
                    let (actor, id, turn) = open[pick];
                    let value = turn.value(&mut r, session.project());
                    session.update(actor, id, value, now)
                }
                6 if !open.is_empty() => {
                    let (actor, id, _) = open.swap_remove(pick);
                    session.end(actor, id);
                    Ok(false)
                }
                7 if !open.is_empty() => {
                    let (actor, id, _) = open.swap_remove(pick);
                    session.cancel(actor, id)
                }
                8 | 9 => {
                    let c = random_command(&mut r, session.project());
                    session.apply(actor, None, c, now)
                }
                10 => session.undo(actor),
                11 => session.redo(actor),
                _ => {
                    now += LEASE_MS;
                    session.expire(now);
                    Ok(false)
                }
            };
            match result {
                Ok(changed) => {
                    assert_eq!(session.rev(), rev + u64::from(changed), "seed {seed}");
                    if !changed {
                        assert_eq!(session.project().to_json(), bytes, "seed {seed}");
                    }
                }
                Err(e) => {
                    if matches!(e, SessionError::Held { .. }) {
                        held += 1;
                    }
                    assert_eq!(
                        (session.rev(), session.project().to_json()),
                        (rev, bytes),
                        "seed {seed}: {e}"
                    );
                }
            }
            let targets: Vec<_> = session.held().map(|(_, _, t)| t.clone()).collect();
            for (n, a) in targets.iter().enumerate() {
                for b in &targets[n + 1..] {
                    assert!(!a.overlaps(b), "seed {seed}: {a:?} and {b:?} both held");
                }
            }
            if r.chance(0.3) {
                watcher.sync(&session);
            }
        }
        session.expire(now + LEASE_MS);
        assert!(session.held().next().is_none());
        while session.redo(Actor::User).unwrap() {}
        watcher.sync(&session);
        let last = session.project().to_json();
        while session.undo(Actor::User).unwrap() {}
        assert_eq!(session.project().to_json(), original, "seed {seed}");
        while session.redo(Actor::User).unwrap() {}
        assert_eq!(session.project().to_json(), last, "seed {seed}");
        watcher.sync(&session);
    }
    assert!(
        held > 20 && gestures > 1_000,
        "{held} held, {gestures} gestures"
    );
}

/// `pattern.D2`: a gesture cancelled amid the other caller's gestures and
/// edits on other targets leaves the song exactly as a twin session that
/// never saw it, and one that ends where it began leaves no step.
#[test]
fn pattern_d2_a_cancelled_gesture_leaves_no_trace() {
    for seed in 1..=60 {
        let mut r = Rng(seed);
        let mut project = Project::factory();
        for _ in 0..10 {
            let c = random_edit(&mut r, &project);
            let _ = c.apply(&mut project);
        }
        let (mut with, mut without) = (Session::new(project.clone()), Session::new(project));
        let (user, client) = (Actor::User, Actor::Client(1));
        let turn = Turn::any(&mut r, with.project());
        let first = turn.value(&mut r, with.project());
        let target = first.target().unwrap();
        let Ok(_) = with.begin(user, 0, None, first.clone(), 0.0) else {
            continue;
        };
        let mut now = 0.0;
        for id in 1..40 {
            now += 50.0;
            let value = turn.value(&mut r, with.project());
            with.update(user, 0, value, now).unwrap();
            let c = random_edit(&mut r, with.project());
            match c.places() {
                // Structural: it would seal the step, and the twins part.
                None => continue,
                Some(p) if p.iter().any(|p| p.overlaps(&target)) => {
                    let bytes = with.project().to_json();
                    assert_eq!(
                        with.apply(client, None, c, now),
                        Err(SessionError::Held { holder: user }),
                        "seed {seed}"
                    );
                    assert_eq!(with.project().to_json(), bytes);
                    continue;
                }
                Some(_) => {}
            }
            let ours = if r.chance(0.5) {
                with.apply(client, None, c.clone(), now)
                    .map(|_| without.apply(client, None, c, now))
            } else {
                with.begin(client, id, None, c.clone(), now)
                    .map(|_| without.begin(client, id, None, c, now))
            };
            if let Ok(theirs) = ours {
                theirs.unwrap();
            }
        }
        assert!(with.cancel(user, 0).unwrap() || with.project() == without.project());
        assert_eq!(
            with.project().to_json(),
            without.project().to_json(),
            "seed {seed}"
        );

        // Back where it began: no step.
        let steps = |s: &Session| {
            let mut s = s.clone();
            let mut n = 0;
            while s.undo(user).unwrap() {
                n += 1;
            }
            n
        };
        with.expire(now + LEASE_MS);
        let before = steps(&with);
        let song = &with.project().songs()[0];
        let (away, back) = (
            Command::SetTempo {
                song: song.id,
                tempo: 61.0,
            },
            Command::SetTempo {
                song: song.id,
                tempo: song.tempo,
            },
        );
        with.begin(user, 99, None, away, now).unwrap();
        with.update(user, 99, back, now).unwrap();
        with.end(user, 99);
        assert_eq!(steps(&with), before, "seed {seed}");
    }
}
