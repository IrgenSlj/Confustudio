//! What the page draws on: the pattern's loop or a section of the song, the
//! curves there of the focused track and of the mixes, and the edits that
//! make, move and take them.

use confu_engine::status::{PLAYING, Status};
use confu_modules::seq::step_ticks;
use confu_sdk::{Curve, ParamDescriptor};
use confu_session::Session;
use confu_song::automation::{Breakpoint, kept, traced};
use confu_song::modulators::{Modulator, Route};
use confu_song::{Block, BlockId, Chain, Command, PatternId, Project, Row, Song, Span};
use confu_song::{Pages, TopologyEdit, slot_of};
use confu_widgets::strings::Text;

use super::line::{Kind, Line, Wave, point, rests};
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
/// How far a new lane rises, and how deep a new LFO goes.
const RISE: f64 = 0.3;
const DEPTH: f64 = 0.25;

/// A block's control.
pub(super) type Control = (BlockId, &'static str);

/// A curve of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Tab {
    /// The curve of this control.
    Lane(Control),
    /// The LFO with this block.
    Lfo(BlockId),
}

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
    pub(super) over: Span,
    /// The controls that have a curve there.
    pub(super) lanes: Vec<Param>,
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

impl<'a> Track<'a> {
    /// The page over the pattern in focus, or over the song's section `row`.
    pub(super) fn of(session: &'a Session, row: Option<usize>) -> Option<Self> {
        let focus = Focus::of(session)?;
        let song = session.selection().song();
        let over = match row {
            Some(row) => Span::Section { song, row },
            None => focus.pattern.into(),
        };
        let lfos = session.project().topology().modulators.iter();
        let mut track = Self {
            session,
            lanes: Vec::new(),
            lfos: lfos
                .filter(|m| m.track == focus.track.seq && m.block.module == LFO)
                .collect(),
            focus,
            over,
        };
        track.lanes = track.drawn();
        Some(track)
    }

    fn project(&self) -> &'a Project {
        self.session.project()
    }

    /// The controls with a curve here: the track's, then the mixes', each
    /// part's in the order of its keys.
    fn drawn(&self) -> Vec<Param> {
        let curves = self.project().curves(self.over);
        let drawn = |part: Part| {
            let of = curves.and_then(|c| c.get(&part.block));
            let has = move |p: &Param| of.is_some_and(|of| of.contains_key(p.descriptor.id));
            self.controls(part).filter(has)
        };
        self.parts().into_iter().flat_map(drawn).collect()
    }

    /// The song's row the page is over.
    pub(super) fn row(&self) -> Option<(&'a Song, &'a Row)> {
        let Span::Section { song, row } = self.over else {
            return None;
        };
        let song = self.project().song(song)?;
        Some((song, song.rows.get(row)?))
    }

    /// The bars the page's ruler shows.
    pub(super) fn pages(&self) -> Pages {
        self.row().map_or(self.focus.pages, |(song, row)| {
            Pages::of(row.signature.unwrap_or(song.signature))
        })
    }

    pub(super) fn tabs(&self) -> Vec<Tab> {
        let lanes = (self.lanes.iter()).map(|p| Tab::Lane((p.block, p.descriptor.id)));
        lanes
            .chain(self.lfos.iter().map(|m| Tab::Lfo(m.block.id)))
            .collect()
    }

    /// How the curve is played.
    pub(super) fn kind(&self, tab: Tab) -> Kind {
        let Tab::Lane(control) = tab else {
            return Kind {
                cycle: true,
                stepped: false,
                end: 1.0,
                low: -1.0,
            };
        };
        let end = match self.row() {
            Some((song, row)) => row.ticks(song) / step_ticks(1.0),
            None => self.loops(control, self.focus.pattern).1,
        };
        Kind {
            cycle: false,
            stepped: self.param(control).is_some_and(|p| stepped(p.descriptor)),
            end,
            low: 0.0,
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

    /// The curve's points. One that lets go stands where the control does
    /// then.
    pub(super) fn points(&self, tab: Tab) -> Vec<Breakpoint> {
        let control = match tab {
            Tab::Lane(control) => control,
            Tab::Lfo(id) => {
                let lfo = self.lfos.iter().find(|m| m.block.id == id);
                return lfo.map_or(Vec::new(), |m| m.shape.clone());
            }
        };
        let knots = self.project().curve(self.over, control.0, control.1);
        let Some((p, knots)) = self.param(control).zip(knots) else {
            return Vec::new();
        };
        let mut points = traced(p.descriptor, knots);
        if points.iter().any(rests) {
            let under = self.beneath(control);
            for p in points.iter_mut().filter(|p| rests(p)) {
                p.value = under(p.at);
            }
        }
        points
    }

    /// Where `control` stands at each place when nothing is drawn there: in
    /// a section on the pattern's curve, else where its knob does.
    pub(super) fn beneath(&self, control: Control) -> impl Fn(f64) -> f64 {
        let project = self.project();
        let param = self.param(control);
        let knob = param.map_or(0.0, |p| p.travel(project));
        let under = self.row().zip(param).and_then(|((_, row), p)| {
            let track = self.focus.track;
            let pattern = if project.owns(track, control.0, control.1) {
                row.plays(track.seq)
            } else {
                row.pattern
            };
            let knots = project.curve(pattern.into(), control.0, control.1)?;
            let (clock, end) = self.loops(control, pattern);
            let mut points = traced(p.descriptor, knots);
            points.retain(|p| p.at < end);
            let kind = Kind {
                cycle: false,
                stepped: false,
                end,
                low: 0.0,
            };
            Some((Line::of(&points, kind), end, rate(project, clock)))
        });
        move |at| {
            let line = under.as_ref();
            line.and_then(|(line, end, rate)| line.read((at * rate).rem_euclid(*end)))
                .unwrap_or(knob)
        }
    }

    /// Where the song is on the curve, as the engine's `status` says; none
    /// while it is elsewhere.
    pub(super) fn playing(&self, tab: Tab, status: &Status) -> Option<f64> {
        let Tab::Lane(control) = tab else {
            return None;
        };
        if status.flags & PLAYING == 0 {
            return None;
        }
        let project = self.project();
        if let Span::Section { song, row } = self.over {
            let cue = self.session.cue();
            let (plays, at) = cue.section(project, status.ticks)?;
            return (cue.song == song && plays == row).then_some(at.floor());
        }
        let (clock, end) = self.loops(control, self.focus.pattern);
        let slot = u16::try_from(slot_of(project, clock)?).ok()?;
        let head = status.playheads.of(slot)?;
        let here = u32::from(head.pattern) == self.focus.pattern.0;
        Some(f64::from(head.step)).filter(|&at| here && at < end)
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
            Tab::Lane(control) => self.param(control),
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

    /// The controls of `part` that the curve `tab`, or a new lane, can move:
    /// an LFO those that turn smoothly, a lane any that no other has.
    pub(super) fn targets(&self, tab: Option<Tab>, part: Part) -> Vec<Param> {
        let free = |p: &Param| {
            let control = (p.block, p.descriptor.id);
            match tab {
                Some(Tab::Lfo(_)) => !stepped(p.descriptor),
                Some(Tab::Lane(own)) if own == control => true,
                _ => !(self.lanes.iter()).any(|l| (l.block, l.descriptor.id) == control),
            }
        };
        self.controls(part).filter(free).collect()
    }

    /// The parts with a control for the curve, and its own.
    pub(super) fn homes(&self, tab: Tab) -> Vec<Part> {
        let mut all = self.parts();
        all.retain(|&part| {
            // An LFO moves what sounds; only a lane moves an LFO.
            let lfo = self.lfos.iter().any(|m| m.block.id == part.block);
            let plain = part.channel.is_some() || part.block != self.project().topology().mixer;
            let fits = matches!(tab, Tab::Lane(_)) || (!lfo && plain);
            fits && !self.targets(Some(tab), part).is_empty()
        });
        all
    }

    /// The control a new curve moves in `part`.
    pub(super) fn first(&self, tab: Option<Tab>, part: Part) -> Option<Param> {
        let all = self.targets(tab, part);
        let known = all.iter().find(|p| p.descriptor.id == FIRST);
        let smooth = || all.iter().find(|p| !stepped(p.descriptor));
        known.or_else(smooth).or(all.first()).copied()
    }

    /// The edit that draws `control` as `points`, or not at all.
    fn draw(&self, (block, id): Control, points: Option<&[Breakpoint]>) -> Command {
        let p = self.project().drawable(block, id);
        Command::SetCurve {
            block,
            param: id.to_owned(),
            over: self.over,
            points: points.zip(p).map(|(points, p)| kept(p, points)),
        }
    }

    /// The edit that gives the curve these points.
    pub(super) fn set(&self, tab: Tab, points: Vec<Breakpoint>) -> Command {
        match tab {
            Tab::Lane(control) => self.draw(control, Some(&points)),
            Tab::Lfo(block) => Command::SetShape {
                block,
                shape: points,
            },
        }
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

    /// The edit that makes the curve move `param`.
    pub(super) fn aim(&self, tab: Tab, param: &Param) -> Command {
        match tab {
            // The same line, over the other control's range.
            Tab::Lane(control) => Command::Batch(vec![
                self.draw(control, None),
                self.draw((param.block, param.descriptor.id), Some(&self.points(tab))),
            ]),
            Tab::Lfo(id) => self.join(id, param, self.route(id).map_or(DEPTH, |r| r.amount)),
        }
    }

    /// Whether the page shows a curve of `control` if it has one.
    fn shows(&self, (block, id): Control) -> bool {
        let project = self.project();
        let own = project.owns(self.focus.track, block, id);
        own || !(project.tracks().iter()).any(|t| project.owns(t, block, id))
    }

    /// A new lane from where its control stands, and its tab: the control
    /// `touched` last, or the instrument's first.
    pub(super) fn add_lane(&self, touched: Option<Control>) -> Option<(Tab, Command)> {
        let has = |&c: &Control| (self.lanes.iter()).any(|l| (l.block, l.descriptor.id) == c);
        let touched = touched.filter(|c| self.shows(*c) && !has(c));
        let next = || (self.parts().into_iter()).find_map(|part| self.first(None, part));
        let param = touched.and_then(|c| self.param(c)).or_else(next)?;
        let control = (param.block, param.descriptor.id);
        let from = param.travel(self.project());
        let to = match stepped(param.descriptor) {
            true if from > 0.5 => 0.0,
            true => 1.0,
            false if from + RISE > 1.0 => from - RISE,
            false => from + RISE,
        };
        let half = (self.kind(Tab::Lane(control)).end / 2.0).max(super::STEP);
        let points = [point(0.0, from), point(half, to)];
        Some((Tab::Lane(control), self.draw(control, Some(&points))))
    }

    /// A new LFO on the track, joined to a control, and its tab.
    pub(super) fn add_lfo(&self) -> Option<(Tab, Command)> {
        let id = self.project().fresh_ids().next();
        let id = id.filter(|_| self.lfos.len() < LFOS)?;
        let tab = Tab::Lfo(id);
        let mut parts = self.homes(tab).into_iter();
        let param = parts.find_map(|part| self.first(Some(tab), part))?;
        let add = TopologyEdit::AddModulator(Modulator {
            block: Block::new(id, LFO),
            track: self.focus.track.seq,
            shape: Wave::Sine.shape(),
        });
        let batch = vec![Command::Topology(add), self.join(id, &param, DEPTH)];
        Some((tab, Command::Batch(batch)))
    }

    /// The edit that takes the curve away.
    pub(super) fn remove(&self, tab: Tab) -> Command {
        match tab {
            Tab::Lane(control) => self.draw(control, None),
            Tab::Lfo(id) => Command::Topology(TopologyEdit::RemoveBlock(id)),
        }
    }
}
