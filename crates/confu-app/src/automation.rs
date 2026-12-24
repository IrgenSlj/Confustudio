//! AUTOMATION in the middle: how the focused track's sound moves. A lane
//! draws one control over the track's loop; an LFO is a wave that repeats
//! and moves one control by a route. A tab a curve stands over the glass
//! that shows it, its dials and its waves under it.
//!
//! A touch on an empty place writes a point and a drag from it moves it; a
//! touch on a point picks it, and a second tap at once takes it away. The
//! dot in the middle of a line bends it. Every finger is its own, and the
//! edits of fingers down together are one undo step.

use confu_sdk::curve::{self, Point};
use confu_sdk::{Curve, ParamDescriptor};
use confu_session::Session;
use confu_song::automation::{Breakpoint, CURVE_POINTS, Knot, MAX_POINTS, kept, traced};
use confu_song::modulators::{Modulator, Route};
use confu_song::{Block, BlockId, Command, PatternId, TopologyEdit};
use egui::{Id, Pos2, Rect, Ui, pos2, vec2};

use crate::app::Action;
use crate::control::Param;
use crate::mode::{Cx, Finger, Mode};
use crate::pads::DOUBLE_MS;
use crate::seq::Focus;
use crate::view::Asks;

mod draw;

/// Most LFOs the view gives a track.
const LFOS: usize = 2;
/// Most curves it draws for a track, as a take does.
pub const LANES: usize = 4;
const LFO: &str = "confu.lfo";
const OUT: &str = "out";
/// The control a new curve moves, where the instrument has it.
const FIRST: &str = "cutoff";
/// How far a new lane rises, and how deep a new LFO goes.
const RISE: f64 = 0.3;
const DEPTH: f64 = 0.25;
/// A point falls on quarters of a step, and on this part of a wave.
const STEP: f64 = 0.25;
const PART: f64 = 1.0 / 64.0;
/// What the smallest move of a finger or an arrow key changes a value.
const FINE: f64 = 0.01;
/// A finger this near a point has it.
const REACH: f32 = 20.0;
/// A line shorter than this has no bend to drag, nor one this level.
const LONG: f32 = 44.0;
const STEEP: f64 = 0.04;
/// Where a bend of 1 puts the middle of a line, from its half.
const BENDS: f64 = 0.48;

/// A curve of the track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Tab {
    /// The curve of this param.
    Lane(&'static str),
    /// The LFO with this block.
    Lfo(BlockId),
}

/// The track in focus with its curves.
struct Track<'a> {
    session: &'a Session,
    focus: Focus<'a>,
    lanes: Vec<(&'static ParamDescriptor, Vec<Breakpoint>)>,
    lfos: Vec<&'a Modulator>,
}

impl<'a> Track<'a> {
    fn of(session: &'a Session) -> Option<Self> {
        let focus = Focus::of(session)?;
        let project = session.project();
        let block = focus.track.target;
        let pattern = project.pattern(focus.pattern);
        let curves = pattern.and_then(|p| p.curves.get(&block));
        let drawn = |(id, knots): (&String, &Vec<Knot>)| {
            let p = project.drawable(block, id)?;
            Some((p, traced(p, knots)))
        };
        let lfos = project.topology().modulators.iter();
        Some(Self {
            session,
            lanes: curves.into_iter().flatten().filter_map(drawn).collect(),
            lfos: lfos
                .filter(|m| m.track == focus.track.seq && m.block.module == LFO)
                .collect(),
            focus,
        })
    }

    fn tabs(&self) -> Vec<Tab> {
        let lanes = self.lanes.iter().map(|(p, _)| Tab::Lane(p.id));
        lanes
            .chain(self.lfos.iter().map(|m| Tab::Lfo(m.block.id)))
            .collect()
    }

    /// The curve's points.
    fn points(&self, tab: Tab) -> &[Breakpoint] {
        match tab {
            Tab::Lane(id) => {
                let lane = self.lanes.iter().find(|(p, _)| p.id == id);
                lane.map_or(&[], |(_, points)| points)
            }
            Tab::Lfo(id) => {
                let lfo = self.lfos.iter().find(|m| m.block.id == id);
                lfo.map_or(&[], |m| &m.shape)
            }
        }
    }

    /// The LFO's first route.
    fn route(&self, lfo: BlockId) -> Option<&'a Route> {
        let routes = &self.session.project().topology().routes;
        routes.iter().find(|r| r.from == lfo)
    }

    /// The control the curve moves.
    fn target(&self, tab: Tab) -> Option<Param> {
        let project = self.session.project();
        match tab {
            Tab::Lane(id) => Param::of(project, self.focus.track.target, id),
            Tab::Lfo(id) => {
                let route = self.route(id)?;
                Param::of(project, route.to, &route.param)
            }
        }
    }

    /// The controls the curve `tab`, or a new lane, can move: those of the
    /// track's instrument that turn smoothly and that no other lane has.
    fn targets(&self, tab: Option<Tab>) -> Vec<&'static str> {
        let lane = !matches!(tab, Some(Tab::Lfo(_)));
        let taken = |id: &'static str| {
            let mut lanes = self.lanes.iter().map(|(p, _)| Tab::Lane(p.id));
            lane && lanes.any(|l| l == Tab::Lane(id) && tab != Some(l))
        };
        let params = self.focus.track.target_descriptor().params.iter();
        params
            .filter(|p| !matches!(p.curve, Curve::Stepped(_)) && !taken(p.id))
            .map(|p| p.id)
            .collect()
    }

    /// The control a new curve moves.
    fn first(&self, tab: Option<Tab>) -> Option<&'static str> {
        let all = self.targets(tab);
        let known = all.iter().find(|id| **id == FIRST);
        known.or(all.first()).copied()
    }

    /// The edit that draws the control `id` as `points`, or not at all.
    fn draw(&self, id: &str, points: Option<&[Breakpoint]>) -> Command {
        let block = self.focus.track.target;
        let p = self.session.project().drawable(block, id);
        Command::SetCurve {
            block,
            param: id.to_owned(),
            over: self.focus.pattern.into(),
            points: points.zip(p).map(|(points, p)| kept(p, points)),
        }
    }

    /// The edit that gives the curve these points.
    fn set(&self, tab: Tab, points: Vec<Breakpoint>) -> Command {
        match tab {
            Tab::Lane(id) => self.draw(id, Some(&points)),
            Tab::Lfo(block) => Command::SetShape {
                block,
                shape: points,
            },
        }
    }

    /// The edit that joins the LFO to `param` of the track's instrument by
    /// `amount`, in its old route's place.
    fn join(&self, lfo: BlockId, param: &str, amount: f64) -> Command {
        let route = |to: BlockId, param: &str, amount| Command::SetRoute {
            from: lfo,
            output: OUT,
            to,
            param: param.to_owned(),
            amount,
        };
        let new = route(self.focus.track.target, param, Some(amount));
        match self.route(lfo) {
            Some(old) => Command::Batch(vec![route(old.to, &old.param, None), new]),
            None => new,
        }
    }

    /// The edit that makes the curve move the control `param`.
    fn aim(&self, tab: Tab, param: &str) -> Command {
        match tab {
            // The same line, over the other control's range.
            Tab::Lane(id) => Command::Batch(vec![
                self.draw(id, None),
                self.draw(param, Some(self.points(tab))),
            ]),
            Tab::Lfo(id) => self.join(id, param, self.route(id).map_or(DEPTH, |r| r.amount)),
        }
    }

    /// A new lane from where its control stands, and its tab.
    fn add_lane(&self) -> Option<(Tab, Command)> {
        let id = self.first(None).filter(|_| self.lanes.len() < LANES)?;
        let project = self.session.project();
        let from = Param::of(project, self.focus.track.target, id)?.travel(project);
        let to = if from + RISE > 1.0 {
            from - RISE
        } else {
            from + RISE
        };
        let half = (self.focus.length() as f64 / 2.0).max(STEP);
        let points = [point(0.0, from), point(half, to)];
        Some((Tab::Lane(id), self.draw(id, Some(&points))))
    }

    /// A new LFO on the track, joined to a control, and its tab.
    fn add_lfo(&self) -> Option<(Tab, Command)> {
        let id = self.session.project().fresh_ids().next();
        let id = id.filter(|_| self.lfos.len() < LFOS)?;
        let param = self.first(Some(Tab::Lfo(id)))?;
        let add = TopologyEdit::AddModulator(Modulator {
            block: Block::new(id, LFO),
            track: self.focus.track.seq,
            shape: Wave::Sine.shape(),
        });
        let batch = vec![Command::Topology(add), self.join(id, param, DEPTH)];
        Some((Tab::Lfo(id), Command::Batch(batch)))
    }

    /// The edit that takes the curve away.
    fn remove(&self, tab: Tab) -> Command {
        match tab {
            Tab::Lane(id) => self.draw(id, None),
            Tab::Lfo(id) => Command::Topology(TopologyEdit::RemoveBlock(id)),
        }
    }
}

fn point(at: f64, value: f64) -> Breakpoint {
    Breakpoint {
        at,
        value,
        tension: 0.0,
    }
}

/// The waves a curve can start from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wave {
    Sine,
    Triangle,
    Saw,
    Square,
    Steps,
}

impl Wave {
    const ALL: [Self; 5] = [
        Self::Sine,
        Self::Triangle,
        Self::Saw,
        Self::Square,
        Self::Steps,
    ];

    /// One cycle: phase, value and bend.
    fn points(self) -> Vec<[f64; 3]> {
        match self {
            Self::Sine => vec![
                [0.0, 0.0, -0.6],
                [0.25, 1.0, 0.6],
                [0.5, 0.0, -0.6],
                [0.75, -1.0, 0.6],
            ],
            Self::Triangle => vec![[0.0, -1.0, 0.0], [0.5, 1.0, 0.0]],
            Self::Saw => vec![[0.0, 1.0, 0.0], [0.999, -1.0, 0.0]],
            Self::Square => vec![
                [0.0, 1.0, 0.0],
                [0.499, 1.0, 0.0],
                [0.5, -1.0, 0.0],
                [0.999, -1.0, 0.0],
            ],
            Self::Steps => [0.6, -0.2, 1.0, -0.8, 0.2, -1.0, 0.8, -0.4]
                .into_iter()
                .enumerate()
                .flat_map(|(i, v)| {
                    let from = i as f64 / 8.0;
                    [[from, v, 0.0], [from + 0.124, v, 0.0]]
                })
                .collect(),
        }
    }

    /// The wave as an LFO's shape.
    fn shape(self) -> Vec<Breakpoint> {
        let points = self.points().into_iter();
        let shape = points.map(|[at, value, tension]| Breakpoint { at, value, tension });
        shape.collect()
    }

    /// The wave once over a lane `length` steps long. A lane holds its last
    /// value where a wave runs on to its first, so those that would show it
    /// come back at the end.
    fn lane(self, length: f64) -> Vec<Breakpoint> {
        let mut points = self.shape();
        if matches!(self, Self::Sine | Self::Triangle) {
            points.push(point(0.999, points[0].value));
        }
        for p in &mut points {
            p.at *= length;
            p.value = (p.value + 1.0) / 2.0;
        }
        points
    }
}

/// Where the curve on show lies and what it spans.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    tab: Tab,
    /// The glass from the curve's highest value to its lowest.
    glass: Rect,
    /// Where it ends: the loop's length in steps, or 1 for a wave.
    end: f64,
    /// Its lowest value.
    low: f64,
    /// What a point's place falls on.
    snap: f64,
}

impl Place {
    fn at(&self, p: Breakpoint) -> Pos2 {
        self.spot(p.at, p.value)
    }

    fn spot(&self, at: f64, value: f64) -> Pos2 {
        let across = (at / self.end) as f32;
        let up = ((value - self.low) / (1.0 - self.low)) as f32;
        pos2(
            self.glass.left() + across * self.glass.width(),
            self.glass.bottom() - up * self.glass.height(),
        )
    }

    /// The point a finger at `p` writes, on the grid.
    fn under(&self, p: Pos2) -> Breakpoint {
        let across = f64::from((p.x - self.glass.left()) / self.glass.width());
        let at = (across * self.end / self.snap).round() * self.snap;
        point(at.clamp(0.0, self.end - self.snap), self.value(p.y))
    }

    fn value(&self, y: f32) -> f64 {
        let up = f64::from((self.glass.bottom() - y) / self.glass.height());
        let value = self.low + up * (1.0 - self.low);
        ((value / FINE).round() * FINE).clamp(self.low, 1.0)
    }

    /// The curve's value at `at`, as the engine plays it.
    fn reads(&self, points: &[Breakpoint], at: f64) -> f64 {
        let points: Vec<Point> = (points.iter())
            .map(|p| Point {
                at: p.at,
                value: p.value as f32,
                tension: p.tension as f32,
            })
            .collect();
        f64::from(match self.tab {
            _ if points.is_empty() => 0.0,
            Tab::Lane(_) => curve::held_at(&points, at).unwrap_or_default(),
            Tab::Lfo(_) => curve::cycle_at(&points, at),
        })
    }

    /// The dot that bends the line from the point `i`: none on the last,
    /// a short or a level one.
    fn bender(&self, points: &[Breakpoint], i: usize) -> Option<Pos2> {
        let (from, to) = (points[i], *points.get(i + 1)?);
        let wide = self.at(to).x - self.at(from).x;
        let bends = (-1.0..=1.0).contains(&from.tension);
        let steep = (to.value - from.value).abs() >= STEEP;
        let seen = bends && to.at < self.end && wide >= LONG && steep;
        let half = (from.at + to.at) / 2.0;
        seen.then(|| self.spot(half, self.reads(points, half)))
    }
}

/// Moves the point `i` to where `to` stands, no nearer its neighbours than
/// they are apart on the grid. Its bend stays.
fn moved(points: &mut [Breakpoint], i: usize, to: Breakpoint, place: &Place) {
    let gap = place.snap;
    let least = (i.checked_sub(1)).map_or(0.0, |before| points[before].at + gap);
    let most = (points.get(i + 1)).map_or(place.end - gap, |after| after.at - gap);
    let p = &mut points[i];
    if least <= most {
        p.at = to.at.clamp(least, most);
    }
    p.value = to.value;
}

/// What a finger has.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    /// The point at this place in the curve.
    Point(usize),
    /// The bend of the line from it.
    Bend(usize),
}

/// A finger on the glass.
#[derive(Clone, Copy, Debug)]
struct Drag {
    hold: u64,
    /// Where it landed, and from there to what it has.
    from: Pos2,
    grip: egui::Vec2,
    grab: Grab,
    slid: bool,
    /// It landed right after a tap on the same point.
    twice: bool,
}

/// The view's own state: kept while another shows, never saved.
#[derive(Default)]
pub struct State {
    tab: Option<Tab>,
    /// The curves the last frame had.
    tabs: Vec<Tab>,
    /// The picked point's place in the curve.
    picked: Option<usize>,
    /// The track and pattern the pick is for.
    seen: Option<(BlockId, PatternId)>,
    /// What the last frame drew.
    place: Option<Place>,
    /// The fingers on the glass, and the points they made so far.
    drags: Vec<Drag>,
    points: Vec<Breakpoint>,
    /// The point last tapped, and when.
    tapped: Option<(usize, f64)>,
}

impl State {
    /// The edit that takes the picked point away; none with no pick, and
    /// none on a curve's last point.
    pub fn removal(&self, session: &Session) -> Option<Command> {
        let track = Track::of(session)?;
        let tab = self.tab.filter(|tab| track.tabs().contains(tab))?;
        let mut points = track.points(tab).to_vec();
        let i = self.picked.filter(|&i| i < points.len())?;
        (points.len() > 1).then(|| {
            points.remove(i);
            track.set(tab, points)
        })
    }

    /// Follows the focus: the pick goes with its track, and a curve that is
    /// gone gives way to the first.
    fn follow(&mut self, track: &Track) {
        let seen = Some((track.focus.track.seq, track.focus.pattern));
        let tabs = track.tabs();
        if self.seen != seen || self.tab.is_none_or(|tab| !tabs.contains(&tab)) {
            // A curve that went to another control is the one that is new.
            let same = self.seen == seen && self.tabs.len() == tabs.len();
            let new = tabs.iter().find(|tab| same && !self.tabs.contains(tab));
            self.show_tab(new.or(tabs.first()).copied());
            self.seen = seen;
        }
        self.tabs = tabs;
        let count = self.tab.map_or(0, |tab| track.points(tab).len());
        self.picked = self.picked.filter(|&i| i < count);
    }

    fn show_tab(&mut self, tab: Option<Tab>) {
        self.tab = tab;
        self.picked = None;
        self.tapped = None;
    }

    /// A finger landed on the glass: on a point, on a line's dot, or on
    /// none, where it writes a point.
    fn land(&mut self, track: &Track, place: Place, hold: u64, at: Pos2, now_ms: f64) -> bool {
        if self.drags.is_empty() {
            self.points = track.points(place.tab).to_vec();
        }
        let seen = |i: &usize| self.points[*i].at < place.end;
        let near = |spot: Pos2| (at - spot).length();
        let of = |i: usize| (near(place.at(self.points[i])), i);
        let nearest = (0..self.points.len())
            .filter(seen)
            .map(of)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|n| n.0 <= REACH);
        let bender = (0..self.points.len())
            .filter_map(|i| Some((near(place.bender(&self.points, i)?), i)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|n| n.0 <= REACH);
        let mut wrote = false;
        let (grab, spot) = match (nearest, bender) {
            (Some((far, i)), b) if b.is_none_or(|b| far <= b.0) => {
                (Grab::Point(i), place.at(self.points[i]))
            }
            (_, Some((_, i))) => (Grab::Bend(i), at),
            _ => {
                let new = place.under(at);
                let i = self.points.partition_point(|p| p.at < new.at);
                let taken = self.points.get(i).is_some_and(|p| p.at == new.at);
                let most = match place.tab {
                    Tab::Lane(_) => CURVE_POINTS,
                    Tab::Lfo(_) => MAX_POINTS,
                };
                if taken || self.points.len() >= most {
                    return false;
                }
                self.points.insert(i, new);
                // The other fingers keep theirs.
                for drag in &mut self.drags {
                    match &mut drag.grab {
                        Grab::Point(n) | Grab::Bend(n) if *n >= i => *n += 1,
                        _ => {}
                    }
                }
                wrote = true;
                (Grab::Point(i), at)
            }
        };
        // Two fingers never share a point.
        if self.drags.iter().any(|d| d.grab == grab) {
            return false;
        }
        let on = match grab {
            Grab::Point(i) | Grab::Bend(i) => i,
        };
        let twice = grab == Grab::Point(on)
            && (self.tapped).is_some_and(|(i, when)| i == on && now_ms - when <= DOUBLE_MS);
        self.tapped = None;
        self.picked = Some(on);
        self.drags.push(Drag {
            hold,
            from: at,
            grip: spot - at,
            grab,
            slid: wrote,
            twice,
        });
        wrote
    }

    /// The finger moved to `at`: whether the curve changed.
    fn drag(&mut self, place: Place, hold: u64, at: Pos2, slop: f32) -> bool {
        let Some(drag) = self.drags.iter_mut().find(|d| d.hold == hold) else {
            return false;
        };
        drag.slid |= (at - drag.from).length() >= slop;
        if !drag.slid {
            return false;
        }
        let before = self.points.clone();
        match drag.grab {
            Grab::Point(i) => moved(&mut self.points, i, place.under(at + drag.grip), &place),
            Grab::Bend(i) => {
                let (from, to) = (self.points[i].value, self.points[i + 1].value);
                // The line's middle follows the finger.
                let share = (place.value(at.y) - from) / (to - from);
                if share.is_finite() {
                    let bend = ((0.5 - share) / BENDS).clamp(-1.0, 1.0);
                    self.points[i].tension = (bend / FINE).round() * FINE;
                }
            }
        }
        self.points != before
    }
}

impl Mode for State {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        let track = Track::of(cx.session);
        self.place = None;
        if let Some(track) = &track {
            self.follow(track);
        }
        draw::show(ui, rect, (cx, track.as_ref()), self, asks);
    }

    fn owns(&self, owner: u64) -> bool {
        owner == zone().value()
    }

    fn has(&self, hold: u64) -> bool {
        self.drags.iter().any(|d| d.hold == hold)
    }

    fn idle(&self) -> bool {
        self.drags.is_empty()
    }

    fn finger(&mut self, cx: &Cx, (finger, now_ms): (Finger, f64), out: &mut Vec<Action>) {
        let Some((track, place)) = Track::of(cx.session).zip(self.place) else {
            return;
        };
        let changed = match finger {
            Finger::Down { hold, at, .. } => self.land(&track, place, hold, at, now_ms),
            Finger::Move { hold, at } => self.drag(place, hold, at, cx.slop),
            Finger::Up { hold } => {
                let Some(at) = self.drags.iter().position(|d| d.hold == hold) else {
                    return;
                };
                let drag = self.drags.remove(at);
                if self.drags.is_empty() {
                    out.push(Action::StrokeEnd(stroke()));
                }
                if let Grab::Point(i) = drag.grab
                    && !drag.slid
                {
                    if drag.twice && self.drags.is_empty() {
                        out.extend(self.removal(cx.session).map(Action::Edit));
                        self.picked = None;
                    } else {
                        self.tapped = Some((i, now_ms));
                    }
                }
                false
            }
            // Calling one off calls off what the others did with it.
            Finger::Cancel { hold } => {
                if self.has(hold) {
                    self.drags.clear();
                    self.tapped = None;
                    out.push(Action::StrokeCancel(stroke()));
                }
                false
            }
        };
        if changed {
            out.push(Action::Stroke {
                key: stroke(),
                command: track.set(place.tab, self.points.clone()),
            });
        }
    }
}

/// The glass's zone, and the fingers' one stroke on it.
fn zone() -> Id {
    Id::unique("automation curve")
}

fn stroke() -> u64 {
    Id::unique("automation stroke").value()
}
