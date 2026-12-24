//! What a player is heard to play goes into the song (A3) and plays back
//! as it was heard (`seq.played-hits`).

use crate::common::{compile, send};
use confu_engine::repeat::Pattern;
use confu_engine::status::HeardNotes;
use confu_engine::{Engine, Patch};
use confu_sdk::{EventKind, EventQueue, NoteId, PPQ, ProcessContext, Transport};
use confu_session::{Actor, Heard, Input, Session};
use confu_song::{
    BlockId, Command, Cue, PatternId, Project, SongId, Step, TrackKind, changes, slot_of,
};

/// Frames of a sixteenth at 120 BPM and 48 kHz.
const STEP: u64 = 6_000;
const USER: Actor = Actor::User;

/// A session and the engine that plays it, recording one track.
struct Studio {
    session: Session,
    engine: Engine,
    sent: confu_song::Patch,
    track: BlockId,
    root: f64,
    instrument: usize,
}

impl Studio {
    /// The factory song at 120 BPM with `swing`, recording its first
    /// melodic track, which is empty.
    fn recording(swing: f64) -> Self {
        let mut project = Project::factory();
        let song = SongId(0);
        let found = project.tracks().iter().find_map(|t| match t.kind {
            TrackKind::Melodic { root, .. } => Some((t.seq, t.target, root)),
            TrackKind::Drum { .. } | TrackKind::Kit => None,
        });
        let (track, target, root) = found.expect("a melodic track");
        for command in [
            Command::SetTempo { song, tempo: 120.0 },
            Command::SetSwing { song, swing },
            Command::SetSteps {
                track,
                pattern: PatternId(0),
                steps: Default::default(),
            },
        ] {
            command.apply(&mut project).expect("applied");
        }
        let sent = compile(&project);
        let patch = Patch::from_json(&sent.to_json(), &confu_modules::MODULES).expect("a patch");
        let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 128, &patch);
        let slot = |id| slot_of(&project, id).expect("a slot") as usize;
        let (instrument, seq) = (slot(target), slot(track));
        let mut session = Session::new(project);
        session.set_count_in(0);
        session.transport_step(Input::Arm(true));
        session.transport_step(Input::PlayPause);
        assert!(session.transport().recording());
        engine.hear(Some((instrument, seq)));
        engine.play();
        Self {
            session,
            engine,
            sent,
            track,
            root,
            instrument,
        }
    }

    /// Plays `note`, in semitones from the root, along with what is heard
    /// from `from` to `to`.
    fn play(&mut self, note: i32, velocity: f32, from: u64, to: u64) {
        let pitch = (self.root + f64::from(note) / 12.0) as f32;
        let id = NoteId::live(pitch);
        let late = self.engine.latency() as u64;
        let on = EventKind::NoteOn {
            id,
            pitch,
            velocity,
        };
        assert!(self.engine.live(self.instrument, from + late, on));
        let off = EventKind::NoteOff { id, pitch };
        assert!(self.engine.live(self.instrument, to + late, off));
    }

    /// Runs the engine to `frame`, writing what it hears as it comes.
    fn until(&mut self, frame: u64) {
        let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
        while self.engine.frame() < frame {
            let n = (frame - self.engine.frame()).min(128) as usize;
            self.engine.process(&mut l[..n], &mut r[..n]);
            if self.engine.frame() % 1_600 < 128 {
                self.listen();
            }
        }
        self.listen();
    }

    fn listen(&mut self) {
        let mut heard = HeardNotes::default();
        self.engine.heard(&mut heard);
        for h in heard.notes.as_slice() {
            let heard = Heard {
                pattern: PatternId(h.pattern.into()),
                step: h.step.into(),
                count: h.count,
                made: h.made,
                passed: h.passed,
                free: h.free,
                time: h.time.into(),
                note: ((f64::from(h.pitch) - self.root) * 12.0).round() as i32,
                velocity: h.velocity.into(),
                length: h.length.into(),
            };
            (self.session.hear(USER, self.track, heard, 0.0)).expect("written");
        }
        let now = compile(self.session.project());
        send(&mut self.engine, &changes(&self.sent, &now));
        self.sent = now;
    }

    /// Punches out at `frame` and collects the last notes.
    fn punch_out(&mut self, frame: u64) {
        self.until(frame);
        self.session.transport_step(Input::Arm(false));
        self.engine.hear(None);
        self.until(frame + 4_000);
    }

    fn steps(&self) -> Vec<(usize, Step)> {
        let sequence = self.session.project().sequence(self.track, PatternId(0));
        let steps = sequence.expect("a sequence").steps.iter().enumerate();
        steps.filter_map(|(n, s)| Some((n, s.clone()?))).collect()
    }

    /// What the track's sequencer plays from the start up to `end`: each
    /// note's first frame, semitones from the root and length in frames.
    fn played(&self, end: u64) -> Vec<(u64, i32, u64)> {
        let text = compile(self.session.project()).to_json();
        let patch = Patch::from_json(&text, &confu_modules::MODULES).expect("a patch");
        let slot = slot_of(self.session.project(), self.track).expect("a slot") as usize;
        let mut modules = patch.modules.iter();
        let module = modules.find(|m| m.slot == slot).expect("the sequencer");
        let mut seq = confu_modules::create("confu.seq").expect("a sequencer");
        for (offset, values) in &module.data {
            assert!(seq.write_data(*offset, values));
        }
        let semitones = |pitch: f32| ((f64::from(pitch) - self.root) * 12.0).round() as i32;
        let mut notes: Vec<(NoteId, u64, i32, Option<u64>)> = Vec::new();
        let mut queue = EventQueue::new();
        // Past the end, for the last releases.
        for frame in (0..end + 4 * STEP).step_by(128) {
            let transport = Transport {
                playing: true,
                tempo: 120.0,
                sample_rate: 48_000.0,
                frame,
                restarted: frame == 0,
                ..Transport::default()
            };
            queue.clear();
            seq.process(&mut ProcessContext {
                connected_inputs: 0,
                frames: 128,
                params: &module.params,
                events: &[],
                events_out: &mut queue,
                transport: &transport,
                inputs: &[],
                outputs: &mut [],
            });
            queue.sort();
            for event in queue.as_slice() {
                let at = frame + u64::from(event.offset);
                match event.kind {
                    EventKind::NoteOn { id, pitch, .. } => {
                        notes.push((id, at, semitones(pitch), None))
                    }
                    EventKind::NoteOff { id, .. } => {
                        let mut open = notes.iter_mut().filter(|n| n.0 == id && n.3.is_none());
                        if let Some(note) = open.next() {
                            note.3 = Some(at);
                        }
                    }
                    _ => {}
                }
            }
        }
        notes.retain(|n| n.1 < end);
        notes.sort_by_key(|n| (n.1, n.2));
        let whole = notes
            .iter()
            .map(|n| (n.1, n.2, n.3.expect("released") - n.1));
        whole.collect()
    }
}

/// Every rate REPEAT and ARP have, straight and swung, plays back on the
/// frames it was heard on, with its notes and their lengths.
#[test]
fn seq_played_hits_every_rate_plays_back_as_it_was_heard() {
    for rate in [1.0, 2.0, 4.0, 6.0, 8.0, 12.0].map(|n| PPQ / n) {
        for swing in [0.0, 0.3] {
            for pattern in [Pattern::Repeat, Pattern::Up, Pattern::Down] {
                let case = format!("rate {rate}, swing {swing}, {pattern:?}");
                let mut studio = Studio::recording(swing);
                let slot = studio.instrument;
                assert!(studio.engine.set_repeat(slot, rate as f32, pattern));
                let chord = [0, 4, 7];
                let end = 12 * STEP;
                for note in chord {
                    studio.play(note, 0.8, 0, end - 100);
                }
                studio.punch_out(end + 1_000);
                // The frame a line sounds on, at 0.04 ticks a frame.
                let frame = |line: u32| (f64::from(line) * rate / 0.04 - 1e-6).ceil() as u64;
                let lines = (1..).take_while(|&n| frame(n) < end - 100);
                let mut heard: Vec<(u64, i32)> = Vec::new();
                for (n, line) in lines.enumerate() {
                    let of = |note| (frame(line), note);
                    match pattern {
                        Pattern::Repeat => heard.extend(chord.map(of)),
                        Pattern::Down => heard.push(of(chord[2 - n % 3])),
                        _ => heard.push(of(chord[n % 3])),
                    }
                }
                // The press itself sounds first.
                let played = studio.played(end);
                let (press, made) = played.split_at(3);
                assert!(press.iter().all(|n| n.0 == 0), "{case}: {press:?}");
                assert_eq!(made.len(), heard.len(), "{case}: {made:?}");
                let whole = frame(1);
                for (played, heard) in made.iter().zip(&heard) {
                    assert_eq!((played.0, played.1), *heard, "{case}");
                    let last = heard.0 + whole >= end - 100;
                    assert!(last || played.2.abs_diff(whole) <= 1, "{case}: {played:?}");
                }
            }
        }
    }
}

/// A chord, then a held arpeggio, over a playing pattern: each goes on its
/// steps, what the sequencer plays is not written again, and the punch is
/// one undo.
#[test]
fn pattern_a3_a_punch_keeps_a_chord_and_an_arpeggio_in_one_undo() {
    let mut studio = Studio::recording(0.0);
    let (track, pattern) = (studio.track, PatternId(0));
    let old = Step {
        accent: true,
        locks: vec![("cutoff".into(), 400.0)],
        ..Step::on_note(0.6, 12)
    };
    for step in [2, 14] {
        let command = Command::SetStep {
            track,
            pattern,
            step,
            value: Some(old.clone()),
        };
        assert!(studio.session.apply(USER, None, command, 0.0).unwrap());
    }
    let before = studio.session.project().clone();
    // A chord a little off step 2, one key let go sooner.
    studio.play(0, 0.5, 2 * STEP + 700, 4 * STEP + 700);
    studio.play(3, 0.7, 2 * STEP - 300, 3 * STEP);
    studio.play(7, 0.6, 2 * STEP + 100, 4 * STEP);
    studio.until(7 * STEP);
    let slot = studio.instrument;
    let sixteenth = (PPQ / 4.0) as f32;
    assert!(studio.engine.set_repeat(slot, sixteenth, Pattern::Up));
    for note in [0, 5] {
        studio.play(note, 0.8, 8 * STEP, 20 * STEP);
    }
    // Out while the arpeggio is held: its last note ends there.
    studio.punch_out(11 * STEP + STEP / 2);

    let steps = studio.steps();
    let at: Vec<usize> = steps.iter().map(|s| s.0).collect();
    assert_eq!(at, [2, 8, 9, 10, 11, 14], "{steps:#?}");
    let chord = &steps[0].1;
    assert_eq!((chord.note, &chord.chord[..]), (Some(0), &[3, 7][..]));
    assert!((chord.velocity - 0.7).abs() < 1e-6 && chord.hits.is_empty());
    assert!((chord.length.unwrap() - 2.0).abs() < 1e-3, "{chord:?}");
    assert_eq!((chord.accent, &chord.locks), (true, &old.locks));
    let notes = |n: usize| -> Vec<i32> {
        let step = &steps[n].1;
        let low = step.note.unwrap();
        step.hits.iter().map(|h| low + h.note).collect()
    };
    assert_eq!([notes(2), notes(3), notes(4)], [[0], [5], [0]]);
    let last = &steps[4].1.hits[0];
    assert!((last.length - 0.5).abs() < 0.03, "{last:?}");
    assert_eq!(steps[5].1, old, "what the sequencer plays is not heard");

    assert!(studio.session.undo(USER).unwrap());
    assert_eq!(studio.session.project(), &before, "one undo");
    // A note that comes later than the undo is not written.
    let late = Heard {
        pattern,
        step: 5,
        count: 5,
        made: false,
        passed: false,
        free: false,
        time: 0.0,
        note: 0,
        velocity: 0.5,
        length: 1.0,
    };
    assert!(!studio.session.hear(USER, track, late, 0.0).unwrap());
    assert_eq!(studio.session.project(), &before);
}

/// The next time round, what is played on a step replaces it; a note that
/// comes in from the lap before does not.
#[test]
fn pattern_a3_the_last_lap_wins() {
    let mut studio = Studio::recording(0.0);
    let track = studio.track;
    let mut hear = |step, count, note| {
        let heard = Heard {
            pattern: PatternId(0),
            step,
            count,
            made: false,
            passed: false,
            free: false,
            time: 0.2,
            note,
            velocity: 0.5,
            length: 1.0,
        };
        studio.session.hear(USER, track, heard, 0.0).unwrap()
    };
    assert!(hear(3, 3, 0) && hear(3, 3, 7), "two keys are a chord");
    assert!(hear(3, 19, 5));
    assert!(!hear(3, 3, 9), "from the lap before");
    assert!(!hear(63, 63, 0), "no such step");
    let steps = studio.steps();
    assert_eq!(steps.len(), 1);
    assert_eq!((steps[0].1.note, steps[0].1.chord.len()), (Some(5), 0));
}

/// Keys too far apart for a chord stay together as hits; a drum keeps one
/// hit of its own length.
#[test]
fn pattern_a3_keys_no_chord_can_hold_become_hits() {
    let mut studio = Studio::recording(0.0);
    let kit = studio.session.project().tracks().iter();
    let drum = kit.clone().find(|t| t.voice().is_some()).expect("a drum");
    let (drum, track) = (drum.seq, studio.track);
    let heard = |note, velocity| Heard {
        pattern: PatternId(0),
        step: 1,
        count: 1,
        made: false,
        passed: false,
        free: false,
        time: 0.3,
        note,
        velocity,
        length: 2.0,
    };
    for (note, velocity) in [(-12, 0.4), (19, 0.8)] {
        assert!(
            (studio.session)
                .hear(USER, track, heard(note, velocity), 0.0)
                .unwrap()
        );
    }
    let step = &studio.steps()[0].1;
    let hits: Vec<_> = step
        .hits
        .iter()
        .map(|h| (h.time, h.note, h.velocity))
        .collect();
    assert_eq!(step.note, Some(-12));
    assert_eq!(hits, [(0.0, 0, 0.5), (0.0, 31, 1.0)]);
    assert!(studio.session.hear(USER, drum, heard(0, 0.9), 0.0).unwrap());
    let project = studio.session.project();
    let step = project.sequence(drum, PatternId(0)).unwrap().steps[1].clone();
    let step = step.expect("written");
    assert_eq!((step.velocity, step.note, step.length), (0.9, None, None));
    assert!(step.hits.is_empty());
}

/// A held key clears the steps it passes over, but never a note of the
/// same lap; a note that comes to such a step finds its locks, one held
/// since before is not lost, and a pad held on a drum clears nothing.
#[test]
fn perform_record_button_a_held_key_replaces_what_it_passes_over() {
    let mut studio = Studio::recording(0.0);
    let kit = studio.session.project().tracks().iter();
    let drum = kit.clone().find(|t| t.voice().is_some()).expect("a drum");
    let (drum, track) = (drum.seq, studio.track);
    let pattern = PatternId(0);
    let old = Step {
        accent: true,
        locks: vec![("cutoff".into(), 400.0)],
        ..Step::on_note(0.6, 12)
    };
    for (track, value) in [(track, old), (drum, Step::new(0.6))] {
        for step in 0..8 {
            let command = Command::SetStep {
                track,
                pattern,
                step,
                value: Some(value.clone()),
            };
            assert!(studio.session.apply(USER, None, command, 0.0).unwrap());
        }
    }
    let heard = |count: u32, passed, made| Heard {
        pattern,
        step: count as usize % 16,
        count,
        made,
        passed,
        free: false,
        time: 0.0,
        note: 5,
        velocity: 0.8,
        length: 1.0,
    };
    let mut hear = |track, h| studio.session.hear(USER, track, h, 0.0).unwrap();
    // A short note on 2 while the key from 1 is held to 4, then one on 3.
    assert!(hear(track, heard(2, false, false)));
    assert!(!hear(track, heard(2, true, false)), "this lap wrote it");
    assert!(hear(track, heard(3, true, false)) && hear(track, heard(4, true, false)));
    assert!(!hear(track, heard(4, true, false)), "empty already");
    assert!(hear(track, heard(3, false, false)));
    // Another key passes over step 1 a lap later, while its own is held.
    assert!(hear(track, heard(17, true, false)));
    assert!(hear(track, heard(1, false, false)));
    // The next lap passes over what the last one wrote.
    assert!(hear(track, heard(18, true, false)));
    // Drums: a pad held passes nothing, its repeats do.
    assert!(!hear(drum, heard(5, true, false)));
    assert!(hear(drum, heard(5, true, true)));
    let steps = studio.steps();
    let places: Vec<_> = steps.iter().map(|s| (s.0, s.1.note)).collect();
    let kept = [0, 5, 6, 7].map(|n| (n, Some(12)));
    let played = [1, 3].map(|n| (n, Some(5)));
    assert_eq!(places, [&kept[..1], &played, &kept[1..]].concat());
    for (n, step) in &steps {
        assert!(step.accent && step.locks.len() == 1, "step {n}: {step:?}");
    }
}

/// The song's own way from pattern to pattern stays in one take; a pattern
/// the person cues begins another. A note held over the change goes to the
/// pattern it began in and cuts nothing.
#[test]
fn perform_record_button_a_cued_pattern_is_another_take() {
    for (song_mode, takes) in [(true, 1), (false, 2)] {
        let mut studio = Studio::recording(0.0);
        let add = Command::AddPattern {
            pattern: PatternId(1),
            name: "P2".into(),
            copy: None,
            at: 1,
        };
        assert!(studio.session.apply(USER, None, add, 0.0).unwrap());
        let before = studio.session.project().clone();
        let cue = Cue {
            song_mode,
            ..studio.session.cue()
        };
        studio.session.cue_to(cue);
        for (pattern, count) in [(0, 3), (1, 17), (0, 15), (1, 18)] {
            let heard = Heard {
                pattern: PatternId(pattern),
                step: count as usize % 16,
                count,
                made: false,
                passed: false,
                free: false,
                time: 0.0,
                note: 0,
                velocity: 0.5,
                length: 1.0,
            };
            assert!(studio.session.hear(USER, studio.track, heard, 0.0).unwrap());
        }
        for left in (0..takes).rev() {
            assert_ne!(studio.session.project(), &before);
            assert!(studio.session.undo(USER).unwrap());
            assert_eq!(studio.session.project() == &before, left == 0);
        }
    }
}

/// A note `from` steps after the song's start, or by its time alone.
fn heard(free: bool, from: f64, note: i32, length: f64) -> Heard {
    let count = if free { from.floor() } else { from.round() };
    Heard {
        pattern: PatternId(0),
        step: if free { 0 } else { count as usize % 16 },
        count: count as u32,
        made: false,
        passed: false,
        free,
        time: from - count,
        note,
        velocity: 0.8,
        length,
    }
}

/// Of more notes than are kept, the last phrase is written and nothing
/// else: on its own steps when the song played, from the first step of the
/// selected pattern when it stood. One undo takes it back.
#[test]
fn perform_capture_notes_writes_the_last_phrase_in_one_undo() {
    for free in [false, true] {
        let mut session = Studio::recording(0.0).session;
        session.transport_step(Input::Arm(false));
        let track = Studio::recording(0.0).track;
        session.select(confu_session::Select::Track(track));
        let add = Command::AddPattern {
            pattern: PatternId(1),
            name: "P2".into(),
            copy: None,
            at: 1,
        };
        let old = |pattern, step| Command::SetStep {
            track,
            pattern: PatternId(pattern),
            step,
            value: Some(Step::on_note(0.6, 12)),
        };
        // Under the held note, and away from the phrase.
        let olds = [(0, 11), (0, 15), (1, 5), (1, 15)].map(|(p, s)| old(p, s));
        for command in [add].into_iter().chain(olds) {
            session.apply(USER, None, command, 0.0).unwrap();
        }
        session.select(confu_session::Select::Pattern(PatternId(u32::from(free))));
        let before = session.project().clone();
        assert!(!session.can_capture() && !session.capture(USER, 0.0).unwrap());

        // Half a step apart, right up to a bar before the phrase.
        let wraps = 5_000;
        for n in 0..wraps {
            session.keep(track, heard(free, f64::from(n) / 2.0, 1, 0.5));
        }
        let start = f64::from(wraps) / 2.0 + 20.0 + 0.25;
        assert_eq!(start as u32 % 16, 8);
        let phrase = [(0.0, 0, 1.0), (0.1, 4, 1.0), (2.0, 7, 3.0), (6.1, 9, 1.0)];
        for (from, note, length) in phrase {
            if (note, free) == (7, false) {
                let passed = |n| Heard {
                    passed: true,
                    ..heard(false, start + n, 7, 0.0)
                };
                session.keep(track, passed(3.0));
                session.keep(track, passed(4.0));
            }
            session.keep(track, heard(free, start + from, note, length));
        }
        assert!(session.can_capture());
        assert!(session.capture(USER, 0.0).unwrap());
        assert!(!session.can_capture(), "written once");
        let sequence = session
            .project()
            .sequence(track, PatternId(u32::from(free)));
        let steps = sequence.unwrap().steps.iter().enumerate();
        let steps: Vec<_> = steps
            .filter_map(|(n, s)| s.as_ref().map(|s| (n, s.note.unwrap(), s.chord.clone())))
            .collect();
        let expected: &[(usize, i32, &[i32])] = if free {
            // Step 3 and 4 were held over: 5 stays, and so does 15.
            &[
                (0, 0, &[4]),
                (2, 7, &[]),
                (5, 12, &[]),
                (6, 9, &[]),
                (15, 12, &[]),
            ]
        } else {
            &[(8, 0, &[4]), (10, 7, &[]), (14, 9, &[]), (15, 12, &[])]
        };
        let steps: Vec<_> = steps.iter().map(|(n, k, c)| (*n, *k, &c[..])).collect();
        assert_eq!(steps, expected, "free: {free}");
        assert!(session.undo(USER).unwrap());
        assert_eq!(session.project(), &before, "one undo");
    }
}

/// The phrase ends where the song stopped, at another track, and at what
/// its pattern holds; a take begun forgets it.
#[test]
fn perform_capture_notes_keeps_one_phrase_of_one_track() {
    let mut studio = Studio::recording(0.0);
    let (track, kit) = (studio.track, studio.session.project().tracks()[0].seq);
    let session = &mut studio.session;
    session.transport_step(Input::Arm(false));
    session.select(confu_session::Select::Track(track));
    let written = |session: &mut Session| -> Vec<usize> {
        assert!(session.capture(USER, 0.0).unwrap());
        let sequence = session.project().sequence(track, PatternId(0)).unwrap();
        let steps = sequence.steps.iter().enumerate();
        let places = steps.filter_map(|(n, s)| s.as_ref().map(|_| n)).collect();
        assert!(session.undo(USER).unwrap());
        places
    };
    session.keep(track, heard(false, 1.0, 0, 1.0));
    session.transport_step(Input::PlayPause);
    session.transport_step(Input::PlayPause);
    session.keep(track, heard(false, 3.0, 0, 1.0));
    assert_eq!(written(session), [3], "of this run");
    session.keep(track, heard(false, 1.0, 0, 1.0));
    session.keep(kit, heard(false, 2.0, 0, 1.0));
    assert!(!session.can_capture(), "another track's");
    session.keep(track, heard(false, 3.0, 0, 1.0));
    assert_eq!(written(session), [3], "of this track");
    // Step 0 again a lap later: the first lap's 0 and 1 are too old.
    for from in [0.0, 1.0, 6.0, 12.0, 17.0] {
        session.keep(track, heard(false, from, 0, 1.0));
    }
    assert_eq!(written(session), [1, 6, 12], "a pattern long");
    session.keep(track, heard(false, 1.0, 0, 1.0));
    session.transport_step(Input::Arm(true));
    assert!(session.transport().recording() && !session.can_capture());
    session.transport_step(Input::Arm(false));
    assert!(!session.can_capture(), "a take was begun since");
}
