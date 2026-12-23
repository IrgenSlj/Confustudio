//! The crash journal (`pattern.C10`): whatever byte the writing stopped at,
//! the song comes back as it was after the last whole frame, and undo with
//! it.

use confu_session::{Actor, Input, LEASE_MS, Session, SessionError, State};
use confu_song::{Command, Project};

use crate::random::{Rng, Turn, random_command, random_step};

const USER: Actor = Actor::User;

/// What a host keeps: a session, its segments, and the song after each write.
struct Host {
    session: Session,
    segments: Vec<Vec<u8>>,
    /// Segment, its length, and the song a reader finds there.
    durable: Vec<(usize, usize, String)>,
    /// Notes recorded into a take.
    takes: usize,
}

impl Host {
    fn new(project: Project) -> Self {
        let mut host = Self {
            session: Session::new(project),
            segments: Vec::new(),
            durable: Vec::new(),
            takes: 0,
        };
        host.session.set_count_in(0);
        host.checkpoint();
        host
    }

    fn checkpoint(&mut self) {
        let first = self.session.checkpoint();
        self.segments.push(first);
        self.note();
    }

    fn write(&mut self) {
        let bytes = self.session.journal();
        if !bytes.is_empty() {
            self.segments.last_mut().unwrap().extend(bytes);
            self.note();
        }
    }

    fn note(&mut self) {
        let last = self.segments.len() - 1;
        let song = self.session.project().to_json();
        (self.durable).push((last, self.segments[last].len(), song));
    }

    /// Edits, two fingers' gestures that end, cancel or lapse, takes, and
    /// undo and redo in runs, with a checkpoint now and then.
    fn play(&mut self, r: &mut Rng, turns: u64) {
        let mut open: [Option<Turn>; 2] = [None; 2];
        let mut now = 0.0;
        for _ in 0..turns {
            now += 100.0;
            let project = self.session.project().clone();
            let session = &mut self.session;
            let finger = r.below(2);
            match r.below(14) {
                0 | 1 => {
                    let edit = random_command(r, &project);
                    session.apply(USER, None, edit, now).unwrap();
                }
                2..=4 => {
                    let turn = open[finger].unwrap_or_else(|| Turn::any(r, &project));
                    let value = turn.value(r, &project);
                    // An edit since may have taken its target away.
                    let done = session.update(USER, finger as u64, value, now);
                    open[finger] = done.ok().map(|_| turn);
                }
                5 | 6 => {
                    open[finger] = None;
                    if r.chance(0.5) {
                        session.end(USER, finger as u64);
                    } else {
                        session.cancel(USER, finger as u64).unwrap();
                    }
                }
                7 | 8 => {
                    for _ in 0..=r.below(3) {
                        session.undo(USER).unwrap();
                    }
                }
                9 => {
                    for _ in 0..=r.below(2) {
                        session.redo(USER).unwrap();
                    }
                }
                10 => {
                    session.transport_step(Input::Arm(!session.transport().recording()));
                    if session.transport().state() != State::Playing {
                        session.transport_step(Input::PlayPause);
                    }
                }
                11 | 12 => {
                    let track = r.below(project.tracks().len());
                    let command = Command::SetStep {
                        track: project.tracks()[track].seq,
                        pattern: project.patterns()[0].id,
                        step: r.below(16),
                        value: Some(random_step(r, &project, track)),
                    };
                    self.takes += usize::from(session.transport().recording());
                    // Another finger may hold the step.
                    let _ = session.record(USER, command, now);
                }
                _ => {
                    now += LEASE_MS;
                    session.expire(now);
                    open = [None; 2];
                }
            }
            if r.chance(0.7) {
                self.write();
            }
            if r.chance(0.08) {
                self.write();
                self.checkpoint();
            }
        }
        self.write();
    }

    fn slices(&self) -> Vec<&[u8]> {
        self.segments.iter().map(Vec::as_slice).collect()
    }
}

/// The songs undo walks back through, the present one first, and then the
/// ones redo walks forward through.
fn walk(session: &Session) -> (Vec<String>, Vec<String>) {
    let mut back = vec![session.project().to_json()];
    let mut s = session.clone();
    while s.undo(USER).unwrap() {
        back.push(s.project().to_json());
    }
    let mut on = Vec::new();
    let mut s = session.clone();
    while s.redo(USER).unwrap() {
        on.push(s.project().to_json());
    }
    (back, on)
}

#[test]
fn pattern_c10_a_journal_gives_the_song_and_its_undo_back() {
    let (mut steps, mut parts, mut takes) = (0, 0, 0);
    for seed in 1..=150 {
        let mut host = Host::new(Project::factory());
        host.play(&mut Rng(seed), 45);
        takes += host.takes;
        let slices = host.slices();
        let (back, on) = walk(&host.session);

        let all = Session::recover(&slices, Project::from_json).unwrap();
        let all = all.expect("a checkpoint");
        assert!(all.whole, "seed {seed}");
        assert!(
            walk(&all.session) == (back.clone(), on.clone()),
            "seed {seed}"
        );
        steps += back.len();

        // From any checkpoint on: the same song, and as much of its undo as
        // was done since.
        for from in 1..slices.len() {
            let some = Session::recover(&slices[from..], Project::from_json).unwrap();
            let (b, o) = walk(&some.expect("a checkpoint").session);
            assert!(back.starts_with(&b), "seed {seed} from {from}");
            assert!(on.starts_with(&o), "seed {seed} from {from}");
            parts += b.len();
        }

        // What comes back goes on: more edits, their own segment.
        let mut next = Host {
            session: all.session,
            segments: host.segments.clone(),
            durable: Vec::new(),
            takes: 0,
        };
        next.checkpoint();
        next.play(&mut Rng(seed + 1_000), 15);
        let again = Session::recover(&next.slices(), Project::from_json).unwrap();
        assert!(
            walk(&again.expect("a checkpoint").session) == walk(&next.session),
            "seed {seed}"
        );
    }
    assert!(
        steps > 1_000 && parts > 1_000 && takes > 300,
        "{steps} steps, {parts} parts, {takes} notes in takes"
    );
}

/// Stopped at every single byte, or with a byte gone wrong.
#[test]
fn pattern_c10_a_torn_journal_gives_the_last_whole_frame() {
    for seed in 1..=3 {
        let mut host = Host::new(Project::factory());
        let mut r = Rng(seed);
        host.play(&mut r, 12);
        host.checkpoint();
        host.play(&mut r, 12);
        let last = host.segments.len() - 1;
        let before = host.slices()[..last].to_vec();
        let bytes = &host.segments[last];
        // Every byte of the checkpoint and what follows it.
        let ends: Vec<_> = host.durable.iter().filter(|d| d.0 == last).collect();
        let earlier = &host.durable.iter().rfind(|d| d.0 < last).unwrap().2;
        for cut in (0..bytes.len()).filter(|&n| n % 97 == 0 || n + 400 > ends[0].1) {
            let mut slices = before.clone();
            slices.push(&bytes[..cut]);
            let found = Session::recover(&slices, Project::from_json).unwrap();
            let found = found.expect("the segment before");
            // Several frames may go out in one write.
            let least = ends.iter().rposition(|d| d.1 <= cut);
            let song = found.session.project().to_json();
            match least {
                Some(n) if ends[n].1 == cut => {
                    assert!(found.whole);
                    assert_eq!(song, ends[n].2, "seed {seed} cut {cut}");
                }
                None => {
                    assert!(!found.whole);
                    assert_eq!(&song, earlier, "seed {seed} cut {cut}");
                }
                Some(_) => {}
            }
        }
        for _ in 0..60 {
            let mut wrong = bytes.clone();
            let at = r.below(wrong.len());
            wrong[at] ^= 1 << r.below(8);
            let mut slices = before.clone();
            slices.push(&wrong);
            let found = Session::recover(&slices, Project::from_json).unwrap();
            assert!(!found.expect("the segment before").whole, "byte {at}");
        }
    }
    assert!(Session::recover(&[], Project::from_json).unwrap().is_none());
    assert!(
        Session::recover(&[b"torn"], Project::from_json)
            .unwrap()
            .is_none()
    );
}

/// A song of a newer build is refused rather than lost, and without a host
/// that asks, nothing is written down.
#[test]
fn pattern_c10_a_newer_song_is_refused_and_no_host_costs_nothing() {
    let mut session = Session::new(Project::factory());
    let bytes = session.checkpoint();
    let newer = |_: &str| Err(confu_song::ProjectError::Newer("99".into()));
    assert!(Session::recover(&[&bytes], newer).is_err());

    session.load(USER, Project::factory());
    assert_eq!(session.journaled(), None);
    let edit = random_command(&mut Rng(3), session.project());
    session.apply(USER, None, edit, 0.0).unwrap();
    assert!(session.journal().is_empty());
}

/// While another writer has the song, no way in changes it, a gesture under
/// way ends, and it can be written again after.
#[test]
fn a_read_only_song_refuses_every_edit() {
    let mut r = Rng(5);
    let mut session = Session::new(Project::factory());
    let tempo = |tempo| Command::SetTempo {
        song: confu_song::SongId(0),
        tempo,
    };
    session.apply(USER, None, tempo(90.0), 0.0).unwrap();
    session.update(USER, 1, tempo(100.0), 0.0).unwrap();
    session.read_only(true);
    assert!(session.held().next().is_none());
    let (rev, song) = (session.rev(), session.project().clone());
    let refused = [
        session.apply(USER, None, random_command(&mut r, &song), 0.0),
        session.begin(USER, 2, None, tempo(80.0), 0.0),
        session.update(USER, 1, tempo(80.0), 0.0),
        session.record(USER, tempo(80.0), 0.0),
        session.undo(USER),
        session.redo(USER),
    ];
    assert!(refused.iter().all(|r| *r == Err(SessionError::ReadOnly)));
    assert_eq!((session.rev(), session.project()), (rev, &song));
    session.read_only(false);
    assert!(session.undo(USER).unwrap());
}
