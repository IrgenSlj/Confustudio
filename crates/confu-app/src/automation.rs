//! AUTOMATION in the middle: how the sound moves. A lane draws one control,
//! of the focused track or of a mix, over the pattern's loop or over a
//! section of the song; an LFO is a wave that repeats and moves one control
//! by a route. A tab a curve stands over the glass that shows it, its tools
//! under it.
//!
//! A tap on an empty place writes a point, and a drag from there draws a
//! line, tidied into a few points. A touch on a point picks and moves it,
//! and a second tap at once takes it away. The dot in the middle of a line
//! bends it. Every finger is its own, and the edits of fingers down together
//! are one undo step.

use confu_session::Session;
use confu_song::automation::Breakpoint;
use confu_song::{BlockId, Command, Span};
use egui::{Id, Pos2, Rect, Ui, pos2, vec2};

use crate::action::Action;
use crate::asks::Asks;
use crate::mode::{Cx, Finger, Mode};
use crate::pads::DOUBLE_MS;
use line::{Kind, drawn_on};
use page::{Control, Tab, Track};
use place::{FINE, Place, moved};

mod draw;
mod line;
mod page;
mod place;
mod tools;

/// The least a point moves on a lane, in steps, and on this part of a wave.
const STEP: f64 = 0.25;
const PART: f64 = 1.0 / 64.0;
/// A finger this near a point has it.
const REACH: f32 = 20.0;
/// A finger that went less far across than this writes a point, no line.
const ACROSS: f32 = 10.0;
/// Where a bend of 1 puts the middle of a line, from its half.
const BENDS: f64 = 0.48;

/// What a finger has.
#[derive(Clone, Debug, PartialEq)]
enum Grab {
    /// The point at this place in the curve.
    Point(usize),
    /// The bend of the line from it.
    Bend(usize),
    /// A line of its own: the way it went, and its newest place.
    Line(Vec<Breakpoint>, Pos2),
}

/// A finger on the glass.
#[derive(Clone, Debug)]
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
    /// The track and place the pick is for.
    seen: Option<(BlockId, Span)>,
    /// The section of the song it draws over; none for the pattern.
    row: Option<usize>,
    /// Which of the grids points fall on.
    grid: usize,
    /// The line last copied, and how it was played.
    copied: Option<(Vec<Breakpoint>, Kind)>,
    /// The control last turned: what a new lane moves.
    touched: Option<Control>,
    /// What the last frame drew.
    place: Option<Place>,
    /// The fingers on the glass, and the points they moved so far, without
    /// the lines that are being drawn.
    drags: Vec<Drag>,
    points: Vec<Breakpoint>,
    /// The point last tapped, and when.
    tapped: Option<(usize, f64)>,
}

impl State {
    /// The edit that takes the picked point away; none with no pick, and
    /// none on a curve's last point.
    pub fn removal(&self, session: &Session) -> Option<Command> {
        let track = Track::of(session, self.section(session))?;
        let tab = self.tab.filter(|tab| track.tabs().contains(tab))?;
        let mut points = track.points(tab);
        let i = self.picked.filter(|&i| i < points.len())?;
        (points.len() > 1).then(|| {
            points.remove(i);
            track.set(tab, points)
        })
    }

    /// Notes that a hand turned what `command` sets: a new lane moves it,
    /// and the page shows the curve it has.
    pub fn touched(&mut self, session: &Session, command: &Command) {
        let Command::SetParam { block, id, .. } = command else {
            return;
        };
        let project = session.project();
        let modulators = &project.topology().modulators;
        let descriptor = project.drawable(*block, id);
        let Some(p) = descriptor.filter(|_| !modulators.iter().any(|m| m.block.id == *block))
        else {
            return;
        };
        let control = (*block, p.id);
        if self.touched.replace(control) != Some(control) && self.tabs.contains(&Tab::Lane(control))
        {
            self.show_tab(Some(Tab::Lane(control)));
        }
    }

    /// The section it draws over, if the song still has it.
    fn section(&self, session: &Session) -> Option<usize> {
        let song = session.project().song(session.selection().song())?;
        self.row.filter(|&row| row < song.rows.len())
    }

    /// Follows the focus: the pick goes with its track, and a curve that is
    /// gone gives way to the first.
    fn follow(&mut self, track: &Track) {
        let seen = Some((track.focus.track.seq, track.over));
        let tabs = track.tabs();
        if self.seen != seen || self.tab.is_none_or(|tab| !tabs.contains(&tab)) {
            // A curve that went to another control is the one that is new.
            let same = self.seen == seen && self.tabs.len() == tabs.len();
            let new = tabs.iter().find(|tab| same && !self.tabs.contains(tab));
            // The same control's, over another place.
            let kept = self.tab.filter(|tab| tabs.contains(tab));
            self.show_tab(new.copied().or(kept).or(tabs.first().copied()));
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
    /// none, where it writes a point or draws a line.
    fn land(&mut self, track: &Track, place: Place, hold: u64, at: Pos2, now_ms: f64) -> bool {
        if self.drags.is_empty() {
            self.points = track.points(place.tab);
        }
        let seen = |i: &usize| self.points[*i].at < place.kind.end;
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
        let (grab, spot) = match (nearest, bender) {
            (Some((far, i)), b) if b.is_none_or(|b| far <= b.0) => {
                (Grab::Point(i), place.at(self.points[i]))
            }
            (_, Some((_, i))) => (Grab::Bend(i), at),
            _ => (Grab::Line(vec![place.through(at)], at), at),
        };
        // Two fingers never share a point.
        if self.drags.iter().any(|d| d.grab == grab) {
            return false;
        }
        let on = match &grab {
            Grab::Point(i) | Grab::Bend(i) => Some(*i),
            Grab::Line(..) => None,
        };
        let twice = matches!(grab, Grab::Point(_))
            && (self.tapped).is_some_and(|(i, when)| on == Some(i) && now_ms - when <= DOUBLE_MS);
        self.tapped = None;
        self.picked = on;
        self.drags.push(Drag {
            hold,
            from: at,
            grip: spot - at,
            grab,
            slid: on.is_none(),
            twice,
        });
        if on.is_none() {
            self.pick_written(&place);
        }
        on.is_none()
    }

    /// The curve with the lines the fingers are drawing.
    fn written(&self, place: &Place) -> Vec<Breakpoint> {
        let mut points = self.points.clone();
        for drag in &self.drags {
            self.lay(&mut points, drag, place);
        }
        points
    }

    /// Puts what `drag` drew over `points`.
    fn lay(&self, points: &mut Vec<Breakpoint>, drag: &Drag, place: &Place) {
        let Grab::Line(path, now) = &drag.grab else {
            return;
        };
        if path.len() > 1 {
            *points = place.kind.laid(points, path);
            return;
        }
        let new = place.under(*now);
        let i = points.partition_point(|p| p.at < new.at);
        if points.get(i).is_some_and(|p| p.at == new.at) {
            points[i].value = new.value;
        } else if points.len() < place.kind.most() {
            points.insert(i, new);
        }
    }

    /// Picks the point the newest finger wrote.
    fn pick_written(&mut self, place: &Place) {
        let Some(Grab::Line(path, now)) = self.drags.last().map(|d| &d.grab) else {
            return;
        };
        let at = place.under(*now).at;
        let point = path.len() == 1;
        let points = self.written(place);
        self.picked = points.iter().position(|p| p.at == at).filter(|_| point);
    }

    /// The finger moved to `at`: whether the curve changed.
    fn drag(&mut self, place: Place, hold: u64, at: Pos2, slop: f32) -> bool {
        let Some(n) = self.drags.iter().position(|d| d.hold == hold) else {
            return false;
        };
        let drag = &mut self.drags[n];
        drag.slid |= (at - drag.from).length() >= slop;
        if !drag.slid {
            return false;
        }
        let (from, grip) = (drag.from, drag.grip);
        match &mut drag.grab {
            Grab::Point(i) => {
                let (i, before) = (*i, self.points.clone());
                moved(&mut self.points, i, place.under(at + grip), &place);
                self.points != before
            }
            Grab::Bend(i) => {
                let i = *i;
                let was = self.points[i].tension;
                let (from, to) = (self.points[i].value, self.points[i + 1].value);
                // The line's middle follows the finger.
                let share = (place.value(at.y) - from) / (to - from);
                if share.is_finite() {
                    let bend = ((0.5 - share) / BENDS).clamp(-1.0, 1.0);
                    self.points[i].tension = (bend / FINE).round() * FINE;
                }
                self.points[i].tension != was
            }
            Grab::Line(path, now) => {
                let last = place.through(*now);
                let changed = *now != at;
                *now = at;
                if path.len() > 1 || (at.x - from.x).abs() >= ACROSS {
                    let last = if path.len() > 1 { last } else { path[0] };
                    drawn_on(path, last, place.through(at));
                }
                self.pick_written(&place);
                changed
            }
        }
    }

    /// The finger `n` let go: what it drew is the curve's, and the other
    /// fingers keep their points where those are still there.
    fn lift(&mut self, n: usize, place: &Place) -> Drag {
        let drag = self.drags.remove(n);
        if matches!(drag.grab, Grab::Line(..)) {
            let mut points = self.points.clone();
            self.lay(&mut points, &drag, place);
            let before = core::mem::replace(&mut self.points, points);
            let now = &self.points;
            self.drags.retain_mut(|d| {
                let bends = matches!(d.grab, Grab::Bend(_));
                let (Grab::Point(i) | Grab::Bend(i)) = &mut d.grab else {
                    return true;
                };
                let same = now.iter().position(|p| *p == before[*i]);
                *i = same.unwrap_or(0);
                same.is_some() && (!bends || *i + 1 < now.len())
            });
        }
        drag
    }
}

impl Mode for State {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        self.row = self.section(cx.session);
        let track = Track::of(cx.session, self.row);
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
        let Some((track, place)) = Track::of(cx.session, self.row).zip(self.place) else {
            return;
        };
        let changed = match finger {
            Finger::Down { hold, at, .. } => self.land(&track, place, hold, at, now_ms),
            Finger::Move { hold, at } => self.drag(place, hold, at, cx.slop),
            Finger::Up { hold } => {
                let Some(at) = self.drags.iter().position(|d| d.hold == hold) else {
                    return;
                };
                let drag = self.lift(at, &place);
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
                command: track.set(place.tab, self.written(&place)),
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
