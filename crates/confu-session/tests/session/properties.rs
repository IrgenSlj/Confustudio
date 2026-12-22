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
use confu_sdk::Signature;
use confu_session::{Actor, History, LEASE_MS, Session, SessionError};
use confu_song::automation::Breakpoint;
use confu_song::modulators::{Modulator, ROUTES};
use confu_song::{
    Block, Command, EngineState, Hit, MAX_CHORD, MAX_LOCKS, PatternId, Project, Row, STEPS, Scale,
    Shape, Slot, SongId, Step, StepEdit, Steps, TopologyEdit, TrackKind, changes,
    condition_is_valid, diff,
};

use crate::common::{compile, send};

/// xorshift64*: tiny, deterministic, good enough to pick edits.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
}

fn random_step(r: &mut Rng, project: &Project, track: usize) -> Step {
    let t = &project.tracks()[track];
    let mut s = match &t.kind {
        TrackKind::Drum { .. } => Step::new(0.05 + 0.95 * r.unit()),
        TrackKind::Melodic { .. } => Step::on_note(r.unit(), r.below(25) as i32 - 12),
    };
    if matches!(t.kind, TrackKind::Melodic { .. }) && r.chance(0.3) {
        // A chord: distinct intervals within an octave either side, sorted.
        for _ in 0..1 + r.below(MAX_CHORD) {
            let c = r.below(25) as i32 - 12;
            if c != 0 && !s.chord.contains(&c) {
                s.chord.push(c);
            }
        }
        s.chord.sort_unstable();
    }
    if s.chord.is_empty() && r.chance(0.2) {
        // Hits as played, ascending.
        let melodic = matches!(t.kind, TrackKind::Melodic { .. });
        for i in 0..1 + r.below(8) {
            s.hits.push(Hit {
                time: (i as f64 + r.unit()) * 0.18 - 0.75,
                note: if melodic { r.below(25) as i32 - 12 } else { 0 },
                velocity: r.unit(),
                length: 0.05 + r.unit(),
            });
        }
    }
    if r.chance(0.5) {
        s.chance = r.unit();
        if s.hits.is_empty() {
            s.ratchet = 1 + r.below(8) as u32;
        }
        s.micro = r.unit() - 0.5;
        s.condition = loop {
            let c = r.below(89) as u32;
            if condition_is_valid(c) {
                break c;
            }
        };
        let params = t.target_descriptor().params;
        for _ in 0..r.below(MAX_LOCKS + 1) {
            let p = &params[r.below(params.len())];
            if s.locks.iter().all(|(id, _)| id != p.id) {
                let v = f64::from(p.min) + r.unit() * f64::from(p.max - p.min);
                s.locks.push((p.id.to_owned(), v));
            }
        }
    }
    s
}

/// A param a user can turn: the mixer's output switches follow the groups.
fn knob(
    r: &mut Rng,
    d: &'static confu_sdk::ModuleDescriptor,
) -> &'static confu_sdk::ParamDescriptor {
    let turnable: Vec<_> = d
        .params
        .iter()
        .filter(|p| !p.id.ends_with("_bus"))
        .collect();
    turnable[r.below(turnable.len())]
}

/// Group, regroup or ungroup tracks.
fn random_group_edit(r: &mut Rng, project: &Project) -> TopologyEdit {
    let routing = project.topology();
    let track = project.tracks()[r.below(project.tracks().len())].seq;
    if !routing.groups.is_empty() && r.chance(0.3) {
        let group = routing.groups[r.below(routing.groups.len())].strip.id;
        return TopologyEdit::Ungroup(group);
    }
    if !routing.groups.is_empty() && r.chance(0.5) {
        let group = routing.groups[r.below(routing.groups.len())].strip.id;
        return TopologyEdit::SetTrackGroup {
            track,
            group: r.chance(0.8).then_some(group),
        };
    }
    if routing.groups.len() == confu_song::MAX_GROUPS {
        return TopologyEdit::Ungroup(routing.groups[0].strip.id);
    }
    let fresh = routing
        .blocks()
        .map(|b| b.id)
        .chain(project.tracks().iter().map(|t| t.seq))
        .max()
        .unwrap()
        + 1;
    let other = project.tracks()[r.below(project.tracks().len())].seq;
    TopologyEdit::GroupTracks {
        tracks: vec![track, other],
        strip: fresh,
        name: "Grp".into(),
    }
}

/// An edit to what moves the params: a wave added, drawn or removed, or a
/// route set or cut. Routes go from a later wave to an earlier one, so none
/// closes a loop.
fn random_modulation(r: &mut Rng, project: &Project) -> Command {
    let routing = project.topology();
    let waves = &routing.modulators;
    let shape = |r: &mut Rng| {
        let point = |i: usize, value| Breakpoint {
            at: i as f64 / 4.0,
            value,
            tension: 0.0,
        };
        (0..1 + r.below(4))
            .map(|i| point(i, r.unit() * 2.0 - 1.0))
            .collect()
    };
    if waves.is_empty() || (waves.len() < 3 && r.chance(0.3)) {
        let track = &project.tracks()[r.below(project.tracks().len())];
        return Command::Topology(TopologyEdit::AddModulator(Modulator {
            block: Block::new(project.fresh_ids().next().unwrap(), "confu.lfo"),
            track: track.seq,
            shape: shape(r),
        }));
    }
    let at = r.below(waves.len());
    let from = waves[at].block.id;
    if r.chance(0.1) {
        return Command::Topology(TopologyEdit::RemoveBlock(from));
    }
    if r.chance(0.2) {
        return Command::SetShape {
            block: from,
            shape: shape(r),
        };
    }
    let (to, kind) = match at.checked_sub(1) {
        Some(before) if r.chance(0.3) => (waves[before].block.id, "confu.lfo"),
        _ => Slot::FIXED[r.below(Slot::FIXED.len())],
    };
    let mut modules = confu_modules::REGISTRY.iter();
    let param = knob(r, modules.find(|d| d.id == kind).unwrap()).id;
    let full = (routing.routes.iter())
        .filter(|route| route.to == to && route.param == param)
        .count()
        >= ROUTES;
    Command::SetRoute {
        from,
        output: "out",
        to,
        param: param.to_owned(),
        amount: (!full && r.chance(0.8)).then(|| r.unit() * 2.0 - 1.0),
    }
}

/// A valid edit, as a user might make, sometimes a graph edit (grouping or
/// modulation).
fn random_command(r: &mut Rng, project: &Project) -> Command {
    if r.chance(0.08) {
        Command::Topology(random_group_edit(r, project))
    } else if r.chance(0.08) {
        random_modulation(r, project)
    } else {
        random_edit(r, project)
    }
}

/// A pattern of the bank, at random.
fn any_pattern(r: &mut Rng, project: &Project) -> PatternId {
    project.patterns()[r.below(project.patterns().len())].id
}

/// A song of the project, at random.
fn any_song(r: &mut Rng, project: &Project) -> SongId {
    project.songs()[r.below(project.songs().len())].id
}

/// A time signature, at random.
fn any_signature(r: &mut Rng) -> Signature {
    Signature::all().nth(r.below(18)).expect("one of 18")
}

/// A valid edit that keeps the graph: what `diff` moves an engine through.
fn random_edit(r: &mut Rng, project: &Project) -> Command {
    edit_within(r, project, 2)
}

/// A random edit holding batches at most `depth` deep.
fn edit_within(r: &mut Rng, project: &Project, depth: usize) -> Command {
    let track = r.below(project.tracks().len());
    let pattern = any_pattern(r, project);
    let step = r.below(STEPS);
    match r.below(15) {
        0 | 1 => Command::SetStep {
            track: project.tracks()[track].seq,
            pattern,
            step,
            value: r.chance(0.7).then(|| random_step(r, project, track)),
        },
        2 => Command::SetTempo {
            song: any_song(r, project),
            tempo: (60 + r.below(120)) as f64,
        },
        3 => match (r.below(5), project.topology().groups.first()) {
            (0, Some(group)) => Command::SetGroupSwing {
                group: group.strip.id,
                swing: r.unit(),
            },
            (1, _) => Command::SetTrackSwing {
                track: project.tracks()[track].seq,
                swing: r.unit(),
            },
            (2, _) => Command::SetSignature {
                song: any_song(r, project),
                signature: any_signature(r),
            },
            (3, _) => Command::SetScale {
                song: any_song(r, project),
                scale: r.chance(0.8).then(|| Scale {
                    key: r.below(12) as u8,
                    shape: Shape::ALL[r.below(Shape::ALL.len())],
                }),
            },
            _ => Command::SetSwing {
                song: any_song(r, project),
                swing: r.unit(),
            },
        },
        4 => {
            let (slot, kind) = Slot::FIXED[r.below(Slot::FIXED.len())];
            let d = confu_modules::REGISTRY
                .iter()
                .find(|d| d.id == kind)
                .unwrap();
            let p = knob(r, d);
            let value = f64::from(p.min) + r.unit() * f64::from(p.max - p.min);
            Command::SetParam {
                block: slot,
                id: p.id.to_owned(),
                value: r.chance(0.8).then_some(value),
            }
        }
        5 => {
            let song = any_song(r, project);
            let mut rows = project.song(song).unwrap().rows.clone();
            if rows.is_empty() || (rows.len() < 64 && r.chance(0.6)) {
                rows.push(Row {
                    pattern: any_pattern(r, project),
                    bars: 1 + r.below(8) as u32,
                    signature: r.chance(0.3).then(|| any_signature(r)),
                });
            } else {
                rows.remove(r.below(rows.len()));
            }
            Command::SetRows { song, rows }
        }
        6 => {
            // Paste (a copy of another pattern) or clear.
            let id = project.tracks()[track].seq;
            let source = any_pattern(r, project);
            let steps = if r.chance(0.5) {
                project.sequence(id, source).unwrap().steps.clone()
            } else {
                Steps::default()
            };
            Command::SetSteps {
                track: id,
                pattern,
                steps,
            }
        }
        11 => match project.fresh_pattern_id() {
            // A new pattern, empty or a copy, anywhere in the bank.
            Some(id) => Command::AddPattern {
                pattern: id,
                name: "New".into(),
                copy: r.chance(0.5).then(|| any_pattern(r, project)),
                at: r.below(project.patterns().len() + 1),
            },
            None => Command::MovePattern {
                pattern,
                at: r.below(project.patterns().len()),
            },
        },
        12 if project.patterns().len() > 1 && r.chance(0.3) => Command::RemovePattern(pattern),
        13 => match project.fresh_song_id() {
            Some(id) => Command::AddSong {
                song: id,
                name: "New".into(),
                copy: r.chance(0.5).then(|| any_song(r, project)),
                at: r.below(project.songs().len() + 1),
            },
            None => Command::MoveSong {
                song: any_song(r, project),
                at: r.below(project.songs().len()),
            },
        },
        14 if project.songs().len() > 1 && r.chance(0.3) => {
            Command::RemoveSong(any_song(r, project))
        }
        7 => {
            let mut scene = confu_song::Scene::default();
            for _ in 0..r.below(4) {
                let (slot, kind) = Slot::FIXED[r.below(Slot::FIXED.len())];
                let d = confu_modules::REGISTRY
                    .iter()
                    .find(|d| d.id == kind)
                    .unwrap();
                let p = knob(r, d);
                let v = f64::from(p.min) + r.unit() * f64::from(p.max - p.min);
                scene
                    .params
                    .entry(slot)
                    .or_default()
                    .insert(p.id.to_owned(), v);
            }
            Command::SetScene {
                index: r.below(confu_song::SCENES),
                scene: Box::new(scene),
            }
        }
        9 => {
            let lane = &project.tracks()[track];
            let edit = match r.below(8) {
                0 => StepEdit::Reset,
                1 => StepEdit::Velocity(r.unit()),
                2 => StepEdit::Micro(r.unit() - 0.5),
                3 => StepEdit::Chance(r.unit()),
                4 => StepEdit::Condition([0, 1, 2, 3, 4, 22, 41, 44][r.below(8)]),
                5 => StepEdit::Ratchet(1 + r.below(8) as u32),
                6 if lane.pitch_param().is_some() => StepEdit::Pitch(r.unit() * 24.0 - 12.0),
                _ => StepEdit::Accent(r.chance(0.5)),
            };
            Command::EditStep {
                track: lane.seq,
                pattern,
                step,
                edit,
            }
        }
        8 => Command::SetLength {
            track: project.tracks()[track].seq,
            pattern,
            length: 1 + r.below(STEPS) as u32,
        },
        _ if depth > 0 => {
            // Each edit valid on the song as the ones before it left it.
            let mut scratch = project.clone();
            Command::Batch(
                (0..2 + r.below(3))
                    .map(|_| {
                        let edit = edit_within(r, &scratch, depth - 1);
                        edit.clone().apply(&mut scratch).unwrap();
                        edit
                    })
                    .collect(),
            )
        }
        _ => edit_within(r, project, depth),
    }
}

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

/// The values of one knob dragged through `values` places.
fn drag(r: &mut Rng, values: usize) -> Vec<Command> {
    let (slot, kind) = Slot::FIXED[r.below(Slot::FIXED.len())];
    let d = confu_modules::REGISTRY
        .iter()
        .find(|d| d.id == kind)
        .unwrap();
    let p = knob(r, d);
    (0..values)
        .map(|_| Command::SetParam {
            block: slot,
            id: p.id.to_owned(),
            value: Some(f64::from(p.min) + r.unit() * f64::from(p.max - p.min)),
        })
        .collect()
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

/// What a gesture turns: one target, many values.
#[derive(Clone, Copy, Debug)]
enum Turn {
    Tempo(SongId),
    Swing(SongId),
    Knob(u32, &'static confu_sdk::ParamDescriptor),
    Step(usize, PatternId, usize),
}

impl Turn {
    fn any(r: &mut Rng, project: &Project) -> Self {
        match r.below(4) {
            0 => Self::Tempo(any_song(r, project)),
            1 => Self::Swing(any_song(r, project)),
            2 => {
                let (slot, kind) = Slot::FIXED[r.below(Slot::FIXED.len())];
                let d = confu_modules::REGISTRY
                    .iter()
                    .find(|d| d.id == kind)
                    .unwrap();
                Self::Knob(slot, knob(r, d))
            }
            _ => Self::Step(
                r.below(project.tracks().len()),
                any_pattern(r, project),
                r.below(STEPS),
            ),
        }
    }

    fn value(self, r: &mut Rng, project: &Project) -> Command {
        match self {
            Self::Tempo(song) => Command::SetTempo {
                song,
                tempo: 60.0 + r.unit() * 120.0,
            },
            Self::Swing(song) => Command::SetSwing {
                song,
                swing: r.unit(),
            },
            Self::Knob(block, p) => Command::SetParam {
                block,
                id: p.id.to_owned(),
                value: Some(f64::from(p.min) + r.unit() * f64::from(p.max - p.min)),
            },
            Self::Step(track, pattern, step) => Command::SetStep {
                track: project.tracks()[track].seq,
                pattern,
                step,
                value: r.chance(0.8).then(|| random_step(r, project, track)),
            },
        }
    }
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
