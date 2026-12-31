//! AUTOMATION in the middle: how the sound moves. One large glass shows a
//! curve of one control, of the focused track or of a mix, over the
//! pattern's loop or over all sections of the song. Under it lie all of
//! them, each in a lane; beside it a black column of what to do with it.
//!
//! A tap on an empty place writes a point, and a drag from there draws a
//! line, tidied into a few points, or a step for each place of the grid. A
//! touch on a point picks and moves it, and a second tap at once takes it
//! away. The ring in the middle of a line bends it. A drag along the ruler
//! picks a range, with four handles; a tap there or on an empty place lets
//! it go. Every finger is its own, and the edits of fingers down together
//! are one undo step.
//!
//! In a take a finger on the glass is a hand on the control: it stands as
//! high as the finger, and the take writes it where the song is.

use confu_session::Session;
use confu_song::automation::Breakpoint;
use confu_song::{BlockId, Command, PatternId};
use egui::{Id, Pos2, Rect, Ui, Vec2, pos2, vec2};

use crate::action::Action;
use crate::asks::Asks;
use crate::black::page::Sure;
use crate::mode::{Cx, Finger, Mode};
use crate::pads::DOUBLE_MS;
use crate::seq::Faces;
use line::{BENT, drawn_on, within};
use page::{Over, Points, Tab, Track};
use place::{FINE, Place, Spot};
use range::{Handle, Range};
use sheet::Sheet;

mod column;
mod curve;
mod dials;
mod draw;
mod lanes;
mod line;
mod page;
mod place;
mod range;
mod ribbon;
mod sheet;

/// The least a step is wide that a finger draws, in steps of the song.
const STEP: f64 = 0.25;
/// And on this part of a wave.
const PART: f64 = 1.0 / 16.0;
/// A finger this near a point has it.
const REACH: f32 = 20.0;
/// A finger that went less far across than this writes a point, no line.
const ACROSS: f32 = 10.0;
/// The grid the page opens with.
const GRID: usize = 2;

/// What a finger has.
#[derive(Clone, Debug, PartialEq)]
enum Grab {
    Point(Spot),
    /// The bend of the line from this point.
    Bend(Spot),
    /// A line of its own: the way it went, and its newest place.
    Line(Vec<Breakpoint>, Pos2),
    /// A handle of this range, and how far it is pulled up.
    Handle(Range, Handle, f64),
    /// The ruler, from this step on.
    Ruler(f64),
    /// An empty place while a range is picked.
    Off,
    /// The control itself, in a take: where of its range it stands, and
    /// where it stood since.
    Hand(f64, Vec<Breakpoint>),
}

/// A finger on the glass.
#[derive(Clone, Debug)]
struct Drag {
    hold: u64,
    /// Where it landed, and from there to what it has.
    from: Pos2,
    grip: Vec2,
    grab: Grab,
    slid: bool,
    /// It landed on the picked point, or right after a tap on the same.
    picked: bool,
    twice: bool,
}

/// The view's own state: kept while another shows, never saved.
pub struct State {
    tab: Option<Tab>,
    /// The picked point.
    picked: Option<Spot>,
    range: Option<Range>,
    /// The track and pattern the picks are for.
    seen: Option<(BlockId, PatternId)>,
    /// Which of the grids points fall on, and whether a finger draws steps.
    grid: usize,
    steps: bool,
    /// What the sixteen pads show in the glass's place, and their page.
    sheet: Option<(Sheet, usize)>,
    faces: Faces,
    /// Whether REMOVE asks to be pressed again.
    sure: Sure<Tab>,
    lanes: lanes::Scroll,
    /// What the last frame drew.
    place: Option<Place>,
    /// The fingers on the glass, and the points they moved so far, without
    /// the lines that are being drawn.
    drags: Vec<Drag>,
    points: Points,
    /// The point last tapped, and when.
    tapped: Option<(Spot, f64)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            tab: None,
            picked: None,
            range: None,
            seen: None,
            grid: GRID,
            steps: false,
            sheet: None,
            faces: Faces::default(),
            sure: Sure::default(),
            lanes: lanes::Scroll::default(),
            place: None,
            drags: Vec::new(),
            points: Points::new(),
            tapped: None,
        }
    }
}

impl State {
    /// Whether a point or a range is picked.
    pub fn works(&self) -> bool {
        self.picked.is_some() || self.range.is_some()
    }

    /// The edit that takes the picked point away, or what is in the range;
    /// none with no pick, and none on a curve's last point.
    pub fn removal(&self, session: &Session) -> Option<Command> {
        let track = Track::of(session, self.tab)?;
        let tab = self.tab?;
        let mut points = track.all(tab);
        let Some((n, i)) = self.picked.filter(|&spot| has(&points, spot)) else {
            let less = self.range?.removed(&track.stretches(tab), &points);
            return track.set(tab, less.into_iter().enumerate().collect());
        };
        (points.iter().map(Vec::len).sum::<usize>() > 1).then_some(())?;
        points[n].remove(i);
        track.set(tab, vec![(n, points.swap_remove(n))])
    }

    /// Notes that a hand turned what `command` sets: the page shows the
    /// curve it has or, while it shows a control with none, this one.
    pub fn touched(&mut self, session: &Session, command: &Command) {
        let Command::SetParam { block, id, .. } = command else {
            return;
        };
        let Some(track) = Track::of(session, None) else {
            return;
        };
        let of = |tab: &Tab| matches!(tab, Tab::Lane((b, i), _) if b == block && i == id);
        if self.tab.as_ref().is_some_and(of) {
            return;
        }
        let drawn = track.tabs().into_iter().find(of);
        let empty = self.tab.is_none_or(|tab| !track.has(tab));
        let new = || {
            let param = session.project().drawable(*block, id)?;
            let control = (*block, param.id);
            track
                .shows(control)
                .then_some(Tab::Lane(control, Over::Pattern))
        };
        if let Some(tab) = drawn.or_else(|| empty.then(new).flatten()) {
            self.show_tab(Some(tab));
        }
    }

    /// Follows the focus: the pick goes with its track, and a curve that is
    /// not of this one gives way to its first, or to a control that has none.
    fn follow<'a>(&mut self, session: &'a Session) -> Option<Track<'a>> {
        let mut track = Track::of(session, self.tab)?;
        let seen = Some((track.focus.track.seq, track.focus.pattern));
        if self.seen != seen {
            self.seen = seen;
            self.picked = None;
            self.range = None;
        }
        let tabs = track.tabs();
        if self.tab.is_none_or(|tab| !tabs.contains(&tab)) {
            let first = track.first();
            let first = first.map(|p| Tab::Lane((p.block, p.descriptor.id), Over::Pattern));
            self.show_tab(tabs.first().copied().or(first));
            track = Track::of(session, self.tab)?;
        }
        let points = self.tab.map_or(Points::new(), |tab| track.all(tab));
        self.picked = self.picked.filter(|&spot| has(&points, spot));
        if self.range.is_some() {
            let stretches = self.tab.map_or(Vec::new(), |tab| track.stretches(tab));
            let end: f64 = stretches.iter().map(|s| s.kind.end).sum();
            self.range = self.range.filter(|r| r.to <= end);
        }
        Some(track)
    }

    /// Has the pads show `sheet`, or the glass come back.
    fn open(&mut self, sheet: Sheet) {
        let same = self.sheet.is_some_and(|(now, _)| now == sheet);
        self.sheet = (!same).then_some((sheet, 0));
        self.picked = None;
    }

    fn show_tab(&mut self, tab: Option<Tab>) {
        self.tab = tab;
        self.picked = None;
        self.range = None;
        self.tapped = None;
    }

    /// The width of a step a finger draws, if it draws steps: a switch has
    /// no lines.
    fn wide(&self, place: &Place) -> Option<f64> {
        let least = if place.kind().cycle { PART } else { STEP };
        (self.steps || place.kind().stepped).then(|| place.snap.max(least))
    }

    /// A finger landed on the glass: on the ruler, a point, a line's ring, a
    /// handle, or on none, where it writes a point or draws a line, or lets
    /// the range go.
    fn land(&mut self, track: &Track, place: &Place, hold: u64, at: Pos2, now_ms: f64) -> bool {
        if self.drags.is_empty() {
            self.points = track.all(place.tab);
        }
        if range::ruled(place, at) {
            let ruler = Grab::Ruler(place.across(at));
            // The range stands while a finger works on the curve.
            if self.drags.is_empty() {
                self.picked = None;
                self.hold((hold, at, Vec2::ZERO), ruler);
            }
            return false;
        }
        let recording = track.session.transport().recording();
        if recording && matches!(place.tab, Tab::Lane(..)) {
            if self.writes().is_none() {
                self.picked = None;
                let hand = Grab::Hand(place.value(at.y), Vec::new());
                self.hold((hold, at, Vec2::ZERO), hand);
            }
            return false;
        }
        let near = |spot: Pos2| (at - spot).length();
        let nearer = |a: &(f32, Spot), b: &(f32, Spot)| a.0.total_cmp(&b.0);
        let seen = |&(n, i): &Spot| self.points[n][i].at < place.stretches[n].kind.end;
        let of = |(n, i): Spot| (near(place.at(n, self.points[n][i])), (n, i));
        let nearest = (spots(&self.points).filter(seen).map(of))
            .min_by(nearer)
            .filter(|n| n.0 <= REACH);
        let bender = spots(&self.points)
            .filter_map(|(n, i)| Some((near(place.bender(n, &self.points[n], i)?), (n, i))))
            .min_by(nearer)
            .filter(|n| n.0 <= REACH);
        let handle = self.handle(place, at);
        let other = [nearest, bender].into_iter().flatten().map(|n| n.0);
        if let Some((far, range, handle)) = handle
            && other.fold(f32::INFINITY, f32::min) > far
        {
            let same = |d: &Drag| matches!(d.grab, Grab::Handle(_, h, _) if h == handle);
            if !self.drags.iter().any(same) {
                self.picked = None;
                self.hold((hold, at, Vec2::ZERO), Grab::Handle(range, handle, 0.0));
            }
            return false;
        }
        let (grab, spot) = match (nearest, bender) {
            (Some((far, (n, i))), b) if b.is_none_or(|b| far <= b.0) => {
                (Grab::Point((n, i)), place.at(n, self.points[n][i]))
            }
            (_, Some((_, spot))) => (Grab::Bend(spot), at),
            _ if self.range.is_some() => (Grab::Off, at),
            _ => (Grab::Line(vec![place.through(at)], at), at),
        };
        // Two fingers never share a point.
        if self.drags.iter().any(|d| d.grab == grab) {
            return false;
        }
        let on = match &grab {
            Grab::Point(spot) | Grab::Bend(spot) => Some(*spot),
            _ => None,
        };
        let line = matches!(grab, Grab::Line(..));
        let twice = matches!(grab, Grab::Point(_))
            && (self.tapped).is_some_and(|(i, when)| on == Some(i) && now_ms - when <= DOUBLE_MS);
        self.tapped = None;
        let picked = on.is_some() && self.picked == on;
        self.picked = on;
        self.drags.push(Drag {
            hold,
            from: at,
            grip: spot - at,
            grab,
            slid: line,
            picked,
            twice,
        });
        if line {
            self.pick_written(place);
        }
        line
    }

    /// The finger `hold` has `grab`, `grip` away from where it landed.
    fn hold(&mut self, (hold, from, grip): (u64, Pos2, Vec2), grab: Grab) {
        self.tapped = None;
        self.drags.push(Drag {
            hold,
            from,
            grip,
            grab,
            slid: false,
            picked: false,
            twice: false,
        });
    }

    /// The finger that writes in a take: where it is, and where it was.
    fn writes(&self) -> Option<(f64, &[Breakpoint])> {
        self.drags.iter().find_map(|d| match &d.grab {
            Grab::Hand(value, path) => Some((*value, &path[..])),
            _ => None,
        })
    }

    /// Notes for that finger that the song is at `at` now: one time round.
    fn follows(&mut self, at: f64) {
        for drag in &mut self.drags {
            if let Grab::Hand(value, path) = &mut drag.grab {
                if path.last().is_some_and(|p| p.at > at) {
                    path.clear();
                }
                path.push(line::point(at, *value));
                path.dedup_by(|b, a| {
                    let same = a.at == b.at;
                    a.value = if same { b.value } else { a.value };
                    same
                });
            }
        }
    }

    /// The range's handle under a finger at `at`, and how far its middle is.
    fn handle(&self, place: &Place, at: Pos2) -> Option<(f32, Range, Handle)> {
        let range = self.range?;
        if self.points.iter().all(Vec::is_empty) {
            return None;
        }
        let handles = range.handles(place);
        let all = handles.map(|(h, _, rect)| ((at - rect.center()).length(), range, h));
        let nearest = all.min_by(|a, b| a.0.total_cmp(&b.0));
        nearest.filter(|n| n.0 <= (range::TOUCH * place.u).max(REACH))
    }

    /// The curve with the lines the fingers are drawing.
    fn written(&self, place: &Place) -> Points {
        let mut points = self.points.clone();
        for drag in &self.drags {
            self.lay(&mut points, drag, place);
        }
        points
    }

    /// Puts what `drag` drew over `points`: over each stretch its part.
    fn lay(&self, points: &mut Points, drag: &Drag, place: &Place) {
        let (path, now) = match &drag.grab {
            Grab::Line(path, now) => (path, now),
            Grab::Handle(range, handle, by) if *by != 0.0 => {
                *points = range.pulled(&place.stretches, points, (*handle, *by));
                return;
            }
            _ => return,
        };
        if path.len() > 1 {
            for (stretch, points) in place.stretches.iter().zip(points) {
                let part = within(path, stretch.from, stretch.kind.end);
                if !part.is_empty() {
                    *points = stretch.kind.laid(points, &part, self.wide(place));
                }
            }
            return;
        }
        let (n, new) = place.under(*now);
        let points = &mut points[n];
        let i = points.partition_point(|p| p.at < new.at);
        if points.get(i).is_some_and(|p| p.at == new.at) {
            points[i].value = new.value;
        } else if points.len() < place.kind().most() {
            points.insert(i, new);
        }
    }

    /// Picks the point the newest finger wrote.
    fn pick_written(&mut self, place: &Place) {
        let Some(Grab::Line(path, now)) = self.drags.last().map(|d| &d.grab) else {
            return;
        };
        let (n, new) = place.under(*now);
        let point = path.len() == 1;
        let points = self.written(place);
        let i = points[n].iter().position(|p| p.at == new.at);
        self.picked = i.filter(|_| point).map(|i| (n, i));
    }

    /// The finger moved to `at`: whether the curve changed.
    fn drag(&mut self, place: &Place, hold: u64, at: Pos2, slop: f32) -> bool {
        let Some(n) = self.drags.iter().position(|d| d.hold == hold) else {
            return false;
        };
        let drag = &mut self.drags[n];
        // The hand in a take is followed at once.
        let hand = matches!(drag.grab, Grab::Hand(..));
        drag.slid |= hand || (at - drag.from).length() >= slop;
        if !drag.slid {
            return false;
        }
        let (from, grip) = (drag.from, drag.grip);
        if drag.grab == Grab::Off {
            drag.grab = Grab::Line(vec![place.through(from)], from);
            self.range = None;
        }
        match &mut drag.grab {
            Grab::Point((n, i)) => {
                let (n, i) = (*n, *i);
                let before = self.points[n][i];
                place.moved(&mut self.points, (n, i), place.on(n, at + grip));
                self.points[n][i] != before
            }
            Grab::Bend((n, i)) => {
                let (points, i) = (&mut self.points[*n], *i);
                let was = points[i].tension;
                let (from, to) = (points[i].value, points[i + 1].value);
                // The line's middle follows the finger.
                let share = (place.value(at.y) - from) / (to - from);
                if share.is_finite() {
                    let bend = ((0.5 - share) / BENT).clamp(-1.0, 1.0);
                    points[i].tension = (bend / FINE).round() * FINE;
                }
                points[i].tension != was
            }
            Grab::Line(path, now) => {
                let last = place.through(*now);
                let changed = *now != at;
                *now = at;
                if path.len() > 1 || (at.x - from.x).abs() >= ACROSS {
                    let last = if path.len() > 1 { last } else { path[0] };
                    drawn_on(path, last, place.through(at));
                }
                self.pick_written(place);
                changed
            }
            Grab::Handle(.., by) => {
                let was = *by;
                let up = f64::from((from.y - at.y) / place.glass.height());
                *by = (up / FINE).round() * FINE;
                *by != was
            }
            Grab::Ruler(start) => {
                self.range = Some(Range::between(place, *start, place.across(at)));
                false
            }
            Grab::Hand(value, _) => {
                *value = place.value(at.y);
                false
            }
            Grab::Off => false,
        }
    }

    /// The finger `n` let go: what it drew is the curve's, and the other
    /// fingers keep their points where those are still there.
    fn lift(&mut self, n: usize, place: &Place) -> Drag {
        let drag = self.drags.remove(n);
        if matches!(drag.grab, Grab::Line(..) | Grab::Handle(..)) {
            let mut points = self.points.clone();
            self.lay(&mut points, &drag, place);
            let before = core::mem::replace(&mut self.points, points);
            let now = &self.points;
            self.drags.retain_mut(|d| {
                let bends = matches!(d.grab, Grab::Bend(_));
                let (Grab::Point((n, i)) | Grab::Bend((n, i))) = &mut d.grab else {
                    return true;
                };
                let same = now[*n].iter().position(|p| *p == before[*n][*i]);
                *i = same.unwrap_or(0);
                same.is_some() && (!bends || *i + 1 < now[*n].len())
            });
        }
        drag
    }
}

/// Every point of `points`.
fn spots(points: &Points) -> impl Iterator<Item = Spot> {
    let on = |(n, points): (usize, &Vec<Breakpoint>)| (0..points.len()).map(move |i| (n, i));
    points.iter().enumerate().flat_map(on)
}

fn has(points: &Points, (n, i): Spot) -> bool {
    points.get(n).is_some_and(|points| i < points.len())
}

impl Mode for State {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        self.place = None;
        let track = self.follow(cx.session);
        draw::show(ui, rect, (cx, track.as_ref()), self, asks);
        self.sure.settle(ui);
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
        let Some((track, place)) = Track::of(cx.session, self.tab).zip(self.place.clone()) else {
            return;
        };
        let newest = match finger {
            Finger::Down { hold, .. } | Finger::Move { hold, .. } => Some(hold),
            _ => None,
        };
        let changed = match finger {
            Finger::Down { hold, at, .. } => self.land(&track, &place, hold, at, now_ms),
            Finger::Move { hold, at } => self.drag(&place, hold, at, cx.slop),
            Finger::Up { hold } => {
                let Some(at) = self.drags.iter().position(|d| d.hold == hold) else {
                    return;
                };
                let drag = self.lift(at, &place);
                if matches!(drag.grab, Grab::Hand(..)) {
                    out.push(Action::StrokeEnd(hand()));
                }
                if self.drags.is_empty() {
                    out.push(Action::StrokeEnd(stroke()));
                }
                if !drag.slid && matches!(drag.grab, Grab::Ruler(_) | Grab::Off) {
                    self.range = None;
                }
                if let Grab::Point(i) = drag.grab
                    && !drag.slid
                {
                    if drag.twice && self.drags.is_empty() {
                        out.extend(self.removal(cx.session).map(Action::Edit));
                        self.picked = None;
                    } else {
                        self.tapped = Some((i, now_ms));
                        // A tap on the picked point lets it go.
                        self.picked = self.picked.filter(|_| !drag.picked);
                    }
                }
                false
            }
            // Calling one off calls off what the others did with it.
            Finger::Cancel { hold } => {
                if self.has(hold) {
                    if self.writes().is_some() {
                        out.push(Action::StrokeCancel(hand()));
                    }
                    self.drags.clear();
                    self.tapped = None;
                    out.push(Action::StrokeCancel(stroke()));
                }
                false
            }
        };
        let writes = self.drags.iter().find(|d| Some(d.hold) == newest);
        if let Some(Grab::Hand(value, _)) = writes.map(|d| &d.grab)
            && cx.session.transport().recording()
            && let Some(param) = track.target(place.tab)
        {
            let value = param.descriptor.from_normalized(*value as f32);
            out.push(Action::Write {
                key: hand(),
                command: Command::SetParam {
                    block: param.block,
                    id: param.descriptor.id.to_owned(),
                    value: Some(value.into()),
                },
            });
        }
        if changed {
            let command = track.stroke(place.tab, self.written(&place));
            out.extend(command.map(|command| Action::Stroke {
                key: stroke(),
                command,
            }));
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

/// The stroke of the finger that writes in a take.
fn hand() -> u64 {
    Id::unique("automation hand").value()
}
