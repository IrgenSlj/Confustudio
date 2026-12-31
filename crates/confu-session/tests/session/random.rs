//! Random edits, seeded so a failure replays.

use confu_sdk::Signature;
use confu_song::automation::{Breakpoint, Drawing, Every, Knot, Then};
use confu_song::modulators::{Modulator, ROUTES};
use confu_song::*;

/// xorshift64*: tiny, deterministic, good enough to pick edits.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
}

pub fn random_step(r: &mut Rng, project: &Project, track: usize) -> Step {
    let t = &project.tracks()[track];
    let mut s = match &t.kind {
        TrackKind::Drum { .. } => Step::new(0.05 + 0.95 * r.unit()),
        TrackKind::Melodic { .. } => Step::on_note(r.unit(), r.below(25) as i32 - 12),
        TrackKind::Kit => Step::on_note(r.unit(), 24 + r.below(16) as i32),
    };
    let notes = t.kind.notes().is_some();
    if notes && r.chance(0.3) {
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
        for i in 0..1 + r.below(8) {
            s.hits.push(Hit {
                time: (i as f64 + r.unit()) * 0.18 - 0.75,
                note: if notes { r.below(25) as i32 - 12 } else { 0 },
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
pub fn knob(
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
pub fn random_group_edit(r: &mut Rng, project: &Project) -> TopologyEdit {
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
pub fn random_modulation(r: &mut Rng, project: &Project) -> Command {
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

/// A curve drawn on any control of any block, or taken away.
pub fn random_curve(r: &mut Rng, project: &Project) -> Command {
    let blocks: Vec<Block> = project.topology().blocks().collect();
    let block = blocks[r.below(blocks.len())].id;
    let params = project.block_descriptor(block).unwrap().params;
    let param = &params[r.below(params.len())];
    let mut at = 0.0;
    let knots = (0..1 + r.below(4)).map(|_| {
        let value = f64::from(param.from_normalized(r.unit() as f32));
        let bend = r.unit() * 2.0 - 1.0;
        let then = match r.below(4) {
            0 => Then::Hold(value),
            1 => Then::Rest,
            _ => Then::Line { value, bend },
        };
        at += 0.25 + 12.0 * r.unit();
        Knot {
            at: at - 0.25,
            then,
        }
    });
    let knots: Vec<Knot> = knots.collect();
    let song = any_song(r, project);
    let rows = project.song(song).unwrap().rows.len();
    let over = if rows > 0 && r.chance(0.4) {
        let row = r.below(rows);
        Span::Section { song, row }
    } else {
        any_pattern(r, project).into()
    };
    let every = match over {
        Span::Pattern(_) if r.chance(0.3) => [Every::Bar, Every::Beat][r.below(2)],
        _ => Every::Loop,
    };
    Command::SetCurve {
        block,
        param: param.id.to_owned(),
        over,
        points: r.chance(0.8).then_some(Drawing {
            points: knots,
            every,
            off: r.chance(0.2),
        }),
    }
}

/// A valid edit, as a user might make, sometimes a graph edit (grouping or
/// modulation) or a curve.
pub fn random_command(r: &mut Rng, project: &Project) -> Command {
    if r.chance(0.08) {
        Command::Topology(random_group_edit(r, project))
    } else if r.chance(0.08) {
        random_modulation(r, project)
    } else if r.chance(0.12) {
        random_curve(r, project)
    } else {
        random_edit(r, project)
    }
}

/// A pattern of the bank, at random.
pub fn any_pattern(r: &mut Rng, project: &Project) -> PatternId {
    project.patterns()[r.below(project.patterns().len())].id
}

/// A song of the project, at random.
pub fn any_song(r: &mut Rng, project: &Project) -> SongId {
    project.songs()[r.below(project.songs().len())].id
}

/// A time signature, at random.
pub fn any_signature(r: &mut Rng) -> Signature {
    Signature::all().nth(r.below(18)).expect("one of 18")
}

/// A valid edit that keeps the graph: what `diff` moves an engine through.
pub fn random_edit(r: &mut Rng, project: &Project) -> Command {
    edit_within(r, project, 2)
}

/// A random edit holding batches at most `depth` deep.
pub fn edit_within(r: &mut Rng, project: &Project, depth: usize) -> Command {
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
                let own = |r: &mut Rng| {
                    let track = &project.tracks()[r.below(project.tracks().len())];
                    (track.seq, any_pattern(r, project))
                };
                rows.push(Row {
                    signature: r.chance(0.3).then(|| any_signature(r)),
                    tracks: (0..r.below(3)).map(|_| own(r)).collect(),
                    ..Row::new(any_pattern(r, project), 1 + r.below(8) as u32)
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

/// The values of one knob dragged through `values` places.
pub fn drag(r: &mut Rng, values: usize) -> Vec<Command> {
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

/// What a gesture turns: one target, many values.
#[derive(Clone, Copy, Debug)]
pub enum Turn {
    Tempo(SongId),
    Swing(SongId),
    Knob(u32, &'static confu_sdk::ParamDescriptor),
    Step(usize, PatternId, usize),
}

impl Turn {
    pub fn any(r: &mut Rng, project: &Project) -> Self {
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

    pub fn value(self, r: &mut Rng, project: &Project) -> Command {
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
