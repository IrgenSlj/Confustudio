//! What the page draws on: the pattern's loop or the sections of the song,
//! the curves there of the focused track and of the mixes, and the edits
//! that make, change and take them.

use confu_engine::status::{PLAYING, Status};
use confu_modules::seq::step_ticks;
use confu_sdk::{Curve, ParamDescriptor};
use confu_session::Session;
use confu_song::automation::{Breakpoint, Curves, Drawing, Every, kept, traced};
use confu_song::modulators::{Modulator, Route};
use confu_song::{Block, BlockId, Chain, Command, PatternId, Project, Row, Song, Span};
use confu_song::{Pages, TopologyEdit, slot_of};
use confu_widgets::strings::Text;

use super::line::{Kind, Line, Shape, WAVE, rests};
use crate::banks::{self, Page};
use crate::chains;
use crate::control::Param;
use crate::pedal;
use crate::seq::Focus;

/// Most LFOs the view gives a track.
const LFOS: usize = 2;
const LFO: &str = "confu.lfo";
const OUT: &str = "out";
/// The control a new curve moves, where the instrument has it.
const FIRST: &str = "cutoff";
/// How deep a new LFO goes.
const DEPTH: f64 = 0.25;

/// A block's control.
pub(super) type Control = (BlockId, &'static str);

/// What a curve goes over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Over {
    /// The loop of the pattern in focus.
    Pattern,
    /// The song: a curve in each of its sections, side by side.
    Song,
}

/// A curve of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Tab {
    /// The curve of this control.
    Lane(Control, Over),
    /// The LFO with this block.
    Lfo(BlockId),
}

/// A piece of what a curve goes over, with points of its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Stretch {
    /// What the song keeps them under; none for an LFO.
    pub(super) span: Option<Span>,
    /// Where it begins on the glass, in steps.
    pub(super) from: f64,
    pub(super) kind: Kind,
}

/// The points of each stretch of a curve.
pub(super) type Points = Vec<Vec<Breakpoint>>;

/// A part of the song whose controls a curve can move: a block, or one
/// channel of the mixer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Part {
    block: BlockId,
    channel: Option<usize>,
}

/// The track in focus and the curves the page shows with it.
pub(super) struct Track<'a> {
    pub(super) session: &'a Session,
    pub(super) focus: Focus<'a>,
    /// The controls that have a curve, and the one picked to get one.
    lanes: Vec<(Param, Over)>,
    pub(super) lfos: Vec<&'a Modulator>,
}

/// Whether `p` goes in steps.
fn stepped(p: &ParamDescriptor) -> bool {
    matches!(p.curve, Curve::Stepped(_))
}

/// The steps of `block`'s own sequencer in a sixteenth.
fn rate(project: &Project, clock: BlockId) -> f64 {
    let rate = project.param(clock, "rate").unwrap_or(1.0);
    step_ticks(1.0) / step_ticks(rate as f32)
}

/// `edits` as one; none if there are none.
fn batch(edits: impl Iterator<Item = Command>) -> Option<Command> {
    let mut edits: Vec<Command> = edits.collect();
    match edits.len() {
        0 | 1 => edits.pop(),
        _ => Some(Command::Batch(edits)),
    }
}

impl<'a> Track<'a> {
    /// The page of the focused track, with the curve `picked`, drawn or not.
    pub(super) fn of(session: &'a Session, picked: Option<Tab>) -> Option<Self> {
        let focus = Focus::of(session)?;
        let lfos = session.project().topology().modulators.iter();
        let mut track = Self {
            session,
            lanes: Vec::new(),
            lfos: lfos
                .filter(|m| m.track == focus.track.seq && m.block.module == LFO)
                .collect(),
            focus,
        };
        track.lanes = track.drawn(picked);
        Some(track)
    }

    fn project(&self) -> &'a Project {
        self.session.project()
    }

    /// The controls with a curve: the track's, then the mixes', each part's
    /// in the order of its keys.
    fn drawn(&self, picked: Option<Tab>) -> Vec<(Param, Over)> {
        let (project, song) = (self.project(), self.song());
        let pattern = project.curves(self.focus.pattern.into());
        let has = |over: Over, p: &Param| {
            let on =
                |c: &Curves| (c.get(&p.block)).is_some_and(|of| of.contains_key(p.descriptor.id));
            match over {
                Over::Pattern => pattern.is_some_and(on),
                Over::Song => song.is_some_and(|s| s.rows.iter().any(|r| on(&r.curves))),
            }
        };
        let overs = |p: Param| {
            [Over::Pattern, Over::Song]
                .into_iter()
                .filter_map(move |over| {
                    let tab = Tab::Lane((p.block, p.descriptor.id), over);
                    (picked == Some(tab) || has(over, &p)).then_some((p, over))
                })
        };
        let of = |part: Part| self.controls(part).flat_map(overs);
        self.parts().into_iter().flat_map(of).collect()
    }

    /// The song, if it has sections.
    pub(super) fn song(&self) -> Option<&'a Song> {
        let song = self.project().song(self.session.selection().song())?;
        (!song.rows.is_empty()).then_some(song)
    }

    /// The bars of the pattern, or of the song's sections.
    pub(super) fn pages(&self, over: Over) -> Pages {
        match self.song().filter(|_| over == Over::Song) {
            Some(song) => Pages::of(song.signature),
            None => self.focus.pages,
        }
    }

    pub(super) fn tabs(&self) -> Vec<Tab> {
        let lanes =
            (self.lanes.iter()).map(|(p, over)| Tab::Lane((p.block, p.descriptor.id), *over));
        lanes
            .chain(self.lfos.iter().map(|m| Tab::Lfo(m.block.id)))
            .collect()
    }

    /// Whether the curve has a point.
    pub(super) fn has(&self, tab: Tab) -> bool {
        self.stretches(tab)
            .iter()
            .any(|s| !self.points(tab, s).is_empty())
    }

    /// The pieces the curve goes over, side by side, and how each is played.
    pub(super) fn stretches(&self, tab: Tab) -> Vec<Stretch> {
        let lane = |control: Control, end| Kind {
            cycle: false,
            stepped: self.param(control).is_some_and(|p| stepped(p.descriptor)),
            end,
            low: 0.0,
        };
        match tab {
            Tab::Lfo(_) => vec![Stretch {
                span: None,
                from: 0.0,
                kind: WAVE,
            }],
            Tab::Lane(control, Over::Pattern) => {
                let pattern = self.focus.pattern;
                vec![Stretch {
                    span: Some(pattern.into()),
                    from: 0.0,
                    kind: lane(control, self.round(control, pattern, self.every(tab))),
                }]
            }
            Tab::Lane(control, Over::Song) => {
                let Some(song) = self.song() else {
                    return Vec::new();
                };
                let mut from = 0.0;
                let mut stretch = |(row, r): (usize, &Row)| {
                    let kind = lane(control, r.ticks(song) / step_ticks(1.0));
                    let span = Some(Span::Section { song: song.id, row });
                    let at = from;
                    from += kind.end;
                    Stretch {
                        span,
                        from: at,
                        kind,
                    }
                };
                song.rows.iter().enumerate().map(&mut stretch).collect()
            }
        }
    }

    /// The sequencer whose loop `control`'s curve goes by in `pattern`, and
    /// that loop's steps.
    fn loops(&self, (block, id): Control, pattern: PatternId) -> (BlockId, f64) {
        let project = self.project();
        let clock = project.clock(block, id, pattern);
        let clock = clock.unwrap_or(self.focus.track.seq);
        let steps = project.sequence(clock, pattern).map(|s| s.length as usize);
        (clock, steps.unwrap_or(self.focus.length()) as f64)
    }

    /// The steps after which its curve in `pattern` starts over.
    fn round(&self, control: Control, pattern: PatternId, every: Every) -> f64 {
        let end = self.loops(control, pattern).1;
        let song = self.project().song(self.session.selection().song());
        let round = song.and_then(|s| s.round(pattern, every));
        round.map_or(end, |steps| f64::from(steps).min(end))
    }

    /// What is drawn on the curve's stretch over `span`.
    fn drawing(&self, tab: Tab, span: Option<Span>) -> Option<&'a Drawing> {
        let Tab::Lane((block, id), _) = tab else {
            return None;
        };
        self.project().curve(span?, block, id)
    }

    /// How often the curve goes round.
    pub(super) fn every(&self, tab: Tab) -> Every {
        let Tab::Lane(_, Over::Pattern) = tab else {
            return Every::Loop;
        };
        let drawing = self.drawing(tab, Some(self.focus.pattern.into()));
        drawing.map_or(Every::Loop, |d| d.every)
    }

    /// Whether all that is drawn of the curve is off.
    pub(super) fn off(&self, tab: Tab) -> bool {
        let stretches = self.stretches(tab);
        let mut drawn = stretches.iter().filter_map(|s| self.drawing(tab, s.span));
        let first = drawn.next();
        first.is_some_and(|d| d.off) && drawn.all(|d| d.off)
    }

    /// The edit that turns the curve off, or on again.
    pub(super) fn switch(&self, tab: Tab) -> Option<Command> {
        let off = !self.off(tab);
        let stretches = self.stretches(tab);
        batch(stretches.iter().filter_map(|s| {
            let drawing = self.drawing(tab, s.span)?.clone();
            self.draw(tab, s.span?, Some(Drawing { off, ..drawing }))
        }))
    }

    /// The edit that has the pattern's curve go round `every` so often: the
    /// same shape, as long as that.
    pub(super) fn go_round(&self, tab: Tab, every: Every) -> Option<Command> {
        let Tab::Lane(control, Over::Pattern) = tab else {
            return None;
        };
        let stretch = self.stretches(tab).pop()?;
        let old = self.drawing(tab, stretch.span)?;
        let end = self.round(control, self.focus.pattern, every);
        let kind = Kind {
            end,
            ..stretch.kind
        };
        let descriptor = self.target(tab)?.descriptor;
        let points = kind.stretching(&traced(descriptor, &old.points), stretch.kind);
        let drawing = Drawing {
            points: kept(descriptor, &points),
            every,
            off: old.off,
        };
        self.draw(tab, stretch.span?, Some(drawing))
    }

    /// The points of all its stretches.
    pub(super) fn all(&self, tab: Tab) -> Points {
        let stretches = self.stretches(tab);
        stretches.iter().map(|s| self.points(tab, s)).collect()
    }

    /// The curve's points on `stretch`. One that lets go stands where the
    /// control does then.
    fn points(&self, tab: Tab, stretch: &Stretch) -> Vec<Breakpoint> {
        let control = match tab {
            Tab::Lane(control, _) => control,
            Tab::Lfo(id) => {
                let lfo = self.lfos.iter().find(|m| m.block.id == id);
                return lfo.map_or(Vec::new(), |m| m.shape.clone());
            }
        };
        let drawing = self.drawing(tab, stretch.span);
        let Some((p, drawing)) = self.param(control).zip(drawing) else {
            return Vec::new();
        };
        let mut points = traced(p.descriptor, &drawing.points);
        if points.iter().any(rests) {
            let under = self.beneath(tab, stretch);
            for p in points.iter_mut().filter(|p| rests(p)) {
                p.value = under(p.at);
            }
        }
        points
    }

    /// Where the control stands at each place of `stretch` when nothing is
    /// drawn there: in a section on the pattern's curve, else where its knob
    /// does.
    pub(super) fn beneath(&self, tab: Tab, stretch: &Stretch) -> impl Fn(f64) -> f64 {
        let project = self.project();
        let param = self.target(tab);
        let knob = param.map_or(0.0, |p| p.travel(project));
        let row = match stretch.span {
            Some(Span::Section { row, .. }) => self.song().and_then(|s| s.rows.get(row)),
            _ => None,
        };
        let under = row.zip(param).and_then(|(row, p)| {
            let (track, control) = (self.focus.track, (p.block, p.descriptor.id));
            let pattern = if project.owns(track, control.0, control.1) {
                row.plays(track.seq)
            } else {
                row.pattern
            };
            let drawing = project.curve(pattern.into(), control.0, control.1)?;
            if drawing.off {
                return None;
            }
            let (clock, whole) = self.loops(control, pattern);
            let end = self.round(control, pattern, drawing.every);
            let mut points = traced(p.descriptor, &drawing.points);
            points.retain(|p| p.at < end);
            let kind = Kind {
                end,
                ..stretch.kind
            };
            Some((Line::of(&points, kind), (whole, end), rate(project, clock)))
        });
        move |at| {
            let line = under.as_ref();
            line.and_then(|(line, (whole, end), rate)| {
                line.read((at * rate).rem_euclid(*whole).rem_euclid(*end))
            })
            .unwrap_or(knob)
        }
    }

    /// Where the song is on the curve, as the engine's `status` says; none
    /// while it is elsewhere.
    pub(super) fn playing(&self, tab: Tab, status: &Status) -> Option<f64> {
        let Tab::Lane(control, over) = tab else {
            return None;
        };
        if status.flags & PLAYING == 0 {
            return None;
        }
        let project = self.project();
        if over == Over::Song {
            let cue = self.session.cue();
            let (row, at) = cue.section(project, status.ticks)?;
            let stretch = self.stretches(tab).get(row).copied()?;
            return (cue.song == self.song()?.id).then_some(stretch.from + at.floor());
        }
        let (clock, end) = self.loops(control, self.focus.pattern);
        let slot = u16::try_from(slot_of(project, clock)?).ok()?;
        let head = status.playheads.of(slot)?;
        let here = u32::from(head.pattern) == self.focus.pattern.0;
        let round = self.stretches(tab).first()?.kind.end;
        let at = Some(f64::from(head.step)).filter(|&at| here && at < end);
        at.map(|at| at.rem_euclid(round))
    }

    fn param(&self, (block, id): Control) -> Option<Param> {
        let descriptor = self.project().drawable(block, id)?;
        Some(Param {
            block,
            descriptor,
            lock: None,
        })
    }

    /// The LFO's first route.
    pub(super) fn route(&self, lfo: BlockId) -> Option<&'a Route> {
        let routes = &self.project().topology().routes;
        routes.iter().find(|r| r.from == lfo)
    }

    /// The control the curve moves.
    pub(super) fn target(&self, tab: Tab) -> Option<Param> {
        match tab {
            Tab::Lane(control, _) => self.param(control),
            Tab::Lfo(id) => {
                let route = self.route(id)?;
                Param::of(self.project(), route.to, &route.param)
            }
        }
    }

    /// The parts a curve here can move: the track's from its instrument to
    /// its channel and its LFOs, then the mixes'.
    pub(super) fn parts(&self) -> Vec<Part> {
        let topology = self.project().topology();
        let part = |block| Part {
            block,
            channel: None,
        };
        let on = |b: &Block| part(b.id);
        let mut all = vec![part(self.focus.track.target)];
        if let Some(voice) = topology.voice(self.focus.track.target) {
            all.extend(voice.effects.iter().map(on));
            all.push(Part {
                block: topology.mixer,
                channel: Some(voice.channel),
            });
        }
        all.extend(self.lfos.iter().map(|m| part(m.block.id)));
        for group in &topology.groups {
            all.push(part(group.strip.id));
            all.extend(group.effects.iter().map(on));
        }
        all.extend(topology.returns.iter().flat_map(|r| &r.effects).map(on));
        all.push(part(topology.bus));
        all.extend(topology.master.iter().map(on));
        all.extend([part(topology.limiter), part(topology.mixer)]);
        // Punch FX on a track are a mix's; a pedal this build doesn't know
        // has no controls.
        all.retain(|p| self.controls(*p).next().is_some());
        all
    }

    /// The part that has `control`.
    pub(super) fn part(&self, (block, id): Control) -> Part {
        let own = self.project().owns(self.focus.track, block, id);
        let voice = self.project().topology().voice(self.focus.track.target);
        let mixer = own && block == self.project().topology().mixer;
        Part {
            block,
            channel: voice.filter(|_| mixer).map(|v| v.channel),
        }
    }

    /// A part's controls.
    fn controls(&self, part: Part) -> impl Iterator<Item = Param> {
        let project = self.project();
        let mixer = part.block == project.topology().mixer;
        let descriptor = project.block_descriptor(part.block);
        let params = descriptor.map_or(&[][..], |d| d.params).iter();
        let channel = part.channel.map(|n| format!("ch{}_", n + 1));
        let fill = Some(confu_song::FILL).filter(|_| mixer && part.channel.is_none());
        let fill = fill.and_then(|id| project.drawable(part.block, id));
        params
            .filter(move |p| match &channel {
                Some(prefix) => p.id.starts_with(prefix),
                None => !mixer || !p.id.starts_with("ch"),
            })
            .chain(fill)
            .map(move |descriptor| Param {
                block: part.block,
                descriptor,
                lock: None,
            })
    }

    /// What a part is called.
    pub(super) fn named(&self, part: Part) -> String {
        let project = self.project();
        let topology = project.topology();
        if part.block == topology.mixer {
            return Text::ShowMixer.name().to_owned();
        }
        if part.block == topology.bus {
            return Text::Master.name().to_owned();
        }
        if let Some(n) = self.lfos.iter().position(|m| m.block.id == part.block) {
            return format!("LFO {}", n + 1);
        }
        if let Some(group) = topology.group(part.block) {
            return group.name.clone();
        }
        let Some(block) = topology.blocks().find(|b| b.id == part.block) else {
            return String::new();
        };
        let name = pedal::called(topology, &block);
        match topology.chain_of(part.block) {
            Some(chain @ (Chain::Group(_) | Chain::Return(_))) => {
                let of = chains::title(self.session, chain).unwrap_or_default();
                format!("{of}: {name}")
            }
            _ => name,
        }
    }

    /// What `param` is called among its part's.
    pub(super) fn control_name(param: &Param) -> &'static str {
        let name = param.descriptor.name;
        let own = name.strip_prefix("Ch ").and_then(|n| n.split_once(' '));
        own.map_or(name, |(_, name)| name)
    }

    /// The short name of the control a curve moves, as the screen has it.
    pub(super) fn short(&self, tab: Tab) -> String {
        let Some(param) = self.target(tab) else {
            return "--".to_owned();
        };
        let pages = [Page::Sound, Page::Filter, Page::Amp, Page::Mix];
        let mut own = (pages.into_iter())
            .flat_map(|page| banks::sliders(self.project(), self.focus.track, page));
        let own = own.find(|s| {
            (s.target.param())
                .is_some_and(|p| p.block == param.block && p.descriptor.id == param.descriptor.id)
        });
        let name = own.map_or_else(|| Self::control_name(&param).to_owned(), |s| s.label);
        name.to_uppercase()
    }

    /// What the curve moves, in words: its part too, but for the
    /// instrument's own.
    pub(super) fn said(&self, tab: Tab) -> String {
        let Some(param) = self.target(tab) else {
            return "--".to_owned();
        };
        let name = Self::control_name(&param);
        if param.block == self.focus.track.target {
            return name.to_owned();
        }
        let part = self.part((param.block, param.descriptor.id));
        format!("{}, {name}", self.named(part))
    }

    /// The controls a curve can move, with their parts: a lane any of them,
    /// an LFO those that sound and turn smoothly.
    pub(super) fn targets(&self, lfo: bool) -> Vec<(Part, Param)> {
        let mixer = self.project().topology().mixer;
        let fits = |part: &Part| {
            let own = self.lfos.iter().any(|m| m.block.id == part.block);
            !lfo || (!own && (part.channel.is_some() || part.block != mixer))
        };
        let of = |part: Part| self.controls(part).map(move |p| (part, p));
        let all = self.parts().into_iter().filter(fits).flat_map(of);
        all.filter(|(_, p)| !lfo || !stepped(p.descriptor))
            .collect()
    }

    /// The control a curve starts on if none is picked.
    pub(super) fn first(&self) -> Option<Param> {
        let all = self.targets(true);
        let own = all
            .iter()
            .find(|(_, p)| p.block == self.focus.track.target && p.descriptor.id == FIRST);
        own.or(all.first()).map(|(_, p)| *p)
    }

    /// The edit that gives the curve these points on its stretch `n`, or
    /// takes them away.
    fn put(&self, tab: Tab, n: usize, points: Vec<Breakpoint>) -> Option<Command> {
        if let Tab::Lfo(block) = tab {
            return Some(Command::SetShape {
                block,
                shape: points,
            });
        }
        let descriptor = self.target(tab)?.descriptor;
        let span = self.stretches(tab).get(n)?.span;
        let old = self.drawing(tab, span);
        let drawing = (!points.is_empty()).then(|| Drawing {
            points: kept(descriptor, &points),
            every: old.map_or(Every::Loop, |d| d.every),
            off: old.is_some_and(|d| d.off),
        });
        self.draw(tab, span?, drawing)
    }

    fn draw(&self, tab: Tab, over: Span, points: Option<Drawing>) -> Option<Command> {
        let Tab::Lane((block, id), _) = tab else {
            return None;
        };
        Some(Command::SetCurve {
            block,
            param: id.to_owned(),
            over,
            points,
        })
    }

    /// The edit that gives the curve these points on the stretches named, or
    /// takes them away; none if there is none to make.
    pub(super) fn set(&self, tab: Tab, all: Vec<(usize, Vec<Breakpoint>)>) -> Option<Command> {
        let now = self.all(tab);
        let changes = all
            .into_iter()
            .filter(|(n, points)| now.get(*n) != Some(points));
        batch(changes.filter_map(|(n, points)| self.put(tab, n, points)))
    }

    /// The same as a finger's move: over every stretch, as each of a
    /// gesture's moves takes the place of the one before.
    pub(super) fn stroke(&self, tab: Tab, all: Points) -> Option<Command> {
        let all = all.into_iter().enumerate();
        batch(all.filter_map(|(n, points)| self.put(tab, n, points)))
    }

    /// The edit that joins the LFO to `param` by `amount`, in its old
    /// route's place.
    fn join(&self, lfo: BlockId, param: &Param, amount: f64) -> Command {
        let route = |to: BlockId, param: &str, amount| Command::SetRoute {
            from: lfo,
            output: OUT,
            to,
            param: param.to_owned(),
            amount,
        };
        let new = route(param.block, param.descriptor.id, Some(amount));
        match self.route(lfo) {
            Some(old) => Command::Batch(vec![route(old.to, &old.param, None), new]),
            None => new,
        }
    }

    /// The edit that has the LFO move `param`.
    pub(super) fn aim(&self, lfo: BlockId, param: &Param) -> Command {
        let depth = self.route(lfo).map_or(DEPTH, |r| r.amount);
        self.join(lfo, param, depth)
    }

    /// Whether the page shows a curve of `control` if it has one.
    pub(super) fn shows(&self, (block, id): Control) -> bool {
        let project = self.project();
        let own = project.owns(self.focus.track, block, id);
        let mixes = || !(project.tracks().iter()).any(|t| project.owns(t, block, id));
        project.drawable(block, id).is_some() && (own || mixes())
    }

    /// A new LFO on the track, joined to a control, and its tab.
    pub(super) fn add_lfo(&self) -> Option<(Tab, Command)> {
        let id = self.project().fresh_ids().next();
        let id = id.filter(|_| self.lfos.len() < LFOS)?;
        let param = self.first()?;
        let add = TopologyEdit::AddModulator(Modulator {
            block: Block::new(id, LFO),
            track: self.focus.track.seq,
            shape: WAVE.shape(Shape::Wave, 0),
        });
        let batch = vec![Command::Topology(add), self.join(id, &param, DEPTH)];
        Some((Tab::Lfo(id), Command::Batch(batch)))
    }

    /// The edit that takes the curve away.
    pub(super) fn remove(&self, tab: Tab) -> Option<Command> {
        match tab {
            Tab::Lane(..) => {
                let none = (0..self.stretches(tab).len()).map(|n| (n, Vec::new()));
                self.set(tab, none.collect())
            }
            Tab::Lfo(id) => Some(Command::Topology(TopologyEdit::RemoveBlock(id))),
        }
    }
}
