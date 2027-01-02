//! The roll of what plays no notes of its own: a row a track. A drum shows
//! with the drums of its group, a group or the master in hand with its
//! tracks, the first at the bottom, as a kit's sounds lie.
//!
//! A touch on an empty place puts a hit there and a drag from it goes on
//! along its row; a tap on a hit picks it, two take it away, and a drag
//! moves it. The lane is of the track in hand, and the piano's keys are the
//! rows. The fingers down on one track are one undo step.

use confu_song::{BlockId, Chain, Command, Steps, Track, TrackKind};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::epaint::StrokeKind;
use egui::{EventFilter, Key, Modifiers, Stroke, WidgetInfo};

use super::draw::{INSET, NOTE, PAST, brightness, pressable};
use super::*;
use crate::bar::Look;
use crate::pads::DOUBLE_MS;
use crate::seq::{light, mix};
use crate::strip::{group_of, members};
use crate::{chains, keys, kit};

/// The tracks that have a row while `cx` shows them, from the lowest; none
/// while the focused track shows its notes.
fn rows(cx: &Cx) -> Vec<BlockId> {
    let project = cx.session.project();
    let drum = |t: &&Track| matches!(t.kind, TrackKind::Drum { .. });
    let seq = |t: &Track| t.seq;
    if let Some(group) = kit::group(cx.session) {
        return members(project, group).map(seq).collect();
    }
    if chains::current(cx.session) == Some(Chain::Master) {
        return project.tracks().iter().map(seq).collect();
    }
    let Some(track) = Focus::of(cx.session).map(|f| f.track).filter(drum) else {
        return Vec::new();
    };
    let group = group_of(project, track);
    let beside = |t: &&Track| drum(t) && group_of(project, t) == group;
    project.tracks().iter().filter(beside).map(seq).collect()
}

/// What a finger does to a track's hits.
#[derive(Clone, Debug, PartialEq)]
enum Does {
    /// Puts hits on these steps.
    Put(Vec<usize>),
    /// Moves the hit of the first step to the second.
    Move(usize, usize),
    /// Takes the hit away: it was tapped twice.
    Away(usize),
    /// Sets how hard steps play.
    Velocity(Vec<(usize, f64)>),
}

#[derive(Clone, Debug)]
struct Touch {
    /// The finger; none once it lifted while others stay on the track.
    hold: Option<u64>,
    track: BlockId,
    from: Pos2,
    slid: bool,
    /// It landed on a hit that was picked already, or right after a tap on
    /// it.
    again: bool,
    twice: bool,
    does: Does,
}

/// The rows and the fingers on them.
#[derive(Default)]
pub(super) struct Tracks {
    pub(super) rows: Vec<BlockId>,
    /// The lowest row on show, where there are more than [`ROWS`].
    low: i32,
    /// The track last touched, and the steps the ones under fingers had.
    last: Option<BlockId>,
    touches: Vec<Touch>,
    base: Vec<(BlockId, Steps)>,
    /// The hit last tapped, its track and step, and when.
    tapped: Option<(BlockId, usize, f64)>,
}

impl Tracks {
    /// Follows what is in hand, unless a finger is down.
    pub(super) fn follow(&mut self, cx: &Cx) {
        if self.touches.is_empty() {
            self.rows = rows(cx);
        }
        self.low = self.low.clamp(0, self.most());
    }

    /// The lowest row the rows can start on.
    fn most(&self) -> i32 {
        (self.rows.len() as i32 - ROWS).max(0)
    }

    pub(super) fn scroll(&mut self, by: i32) {
        self.low = (self.low + by).clamp(0, self.most());
    }

    /// Whether the rows can move `by`.
    pub(super) fn scrolls(&self, by: i32) -> bool {
        (self.low + by).clamp(0, self.most()) != self.low
    }

    pub(super) fn has(&self, hold: u64) -> bool {
        self.touches.iter().any(|t| t.hold == Some(hold))
    }

    pub(super) fn idle(&self) -> bool {
        self.touches.is_empty()
    }

    /// Where the rows lie at `layout`, over the `shown` steps. The tracks'
    /// keys share the piano's width, and where all of them fit, the octave's
    /// place too.
    pub(super) fn place(&self, mut layout: Layout, shown: core::ops::Range<usize>) -> Place {
        let rows = (self.rows.len() as i32 - self.low).min(ROWS);
        let piano = self.low / 12 * 12;
        layout.keys = (self.rows.len() as i32 - piano).clamp(1, ROWS);
        if self.most() == 0 {
            layout.piano = layout.piano.union(layout.octave);
        }
        Place {
            layout,
            first: shown.start,
            steps: shown.len().max(1),
            root: 0,
            low: self.low,
            piano,
            shown: ((1_u64 << rows) - 1) as u32,
            scale: Scale::default(),
            lit: false,
            folded: false,
        }
    }

    /// The track of row `n`, in the pattern in focus.
    pub(super) fn at<'a>(&self, cx: &Cx<'a>, n: i32) -> Option<Focus<'a>> {
        Focus::on(cx.session, *self.rows.get(usize::try_from(n).ok()?)?)
    }

    /// The track the lane is of: the focused one, or in a group the one
    /// last touched.
    pub(super) fn hand<'a>(&self, cx: &Cx<'a>) -> Option<Focus<'a>> {
        let of = |id: &BlockId| self.rows.contains(id);
        let focused = cx.session.selection().track().filter(of);
        let last = self.last.filter(of);
        let id = if own(cx) {
            focused
        } else {
            last.or(focused).or_else(|| self.rows.first().copied())
        };
        Focus::on(cx.session, id?)
    }

    /// A finger on the rows or the lane.
    pub(super) fn down(
        &mut self,
        (cx, place): (&Cx, Place),
        (part, hold, at): (Part, u64, Pos2),
        now_ms: f64,
        out: &mut Vec<Action>,
    ) {
        let step = place.step(at.x);
        let focus = match part {
            Part::Lane => self.hand(cx),
            _ => self.at(cx, place.note(at.y)),
        };
        let Some(focus) = focus.filter(|f| step < f.length()) else {
            return;
        };
        let id = focus.track.seq;
        let on = focus.lit(step, cx.modes).is_some();
        let does = match part {
            Part::Lane => Does::Velocity(Vec::new()),
            _ if on => Does::Move(step, step),
            _ => Does::Put(vec![step]),
        };
        if !self.base.iter().any(|b| b.0 == id) {
            self.base.push((id, focus.steps()));
        }
        let selection = cx.session.selection();
        let tapped = self.tapped.take();
        self.touches.push(Touch {
            hold: Some(hold),
            track: id,
            from: at,
            slid: false,
            again: selection.track() == Some(id) && selection.picks().contains(step),
            twice: tapped
                .is_some_and(|(of, on, when)| (of, on) == (id, step) && now_ms - when <= DOUBLE_MS),
            does,
        });
        self.last = Some(id);
        // A drum touched is the one in hand; a group stays in hand.
        if own(cx)
            && cx.session.selection().track() != Some(id)
            && matches!(focus.track.kind, TrackKind::Drum { .. })
        {
            out.push(Action::Select(Select::Track(id)));
        }
        if part == Part::Lane {
            self.press(place, hold, at);
            self.write(cx, id, out);
            if on {
                pick(cx, id, step, out);
            }
            return;
        }
        if !on {
            self.write(cx, id, out);
        }
        pick(cx, id, step, out);
        out.push(Action::TapTrack(id, None));
    }

    pub(super) fn moved(
        &mut self,
        (cx, place): (&Cx, Place),
        (hold, at): (u64, Pos2),
        out: &mut Vec<Action>,
    ) {
        let Some(touch) = self.touches.iter_mut().find(|t| t.hold == Some(hold)) else {
            return;
        };
        let id = touch.track;
        let Some(focus) = Focus::on(cx.session, id) else {
            return;
        };
        touch.slid |= (at - touch.from).length() >= cx.slop;
        if !touch.slid {
            return;
        }
        let last = focus.length().saturating_sub(1);
        let base = self.base.iter().find(|b| b.0 == id).map(|b| &b.1);
        let free = |s: usize| base.is_some_and(|b| b[s].is_none());
        let before = touch.does.clone();
        match &mut touch.does {
            Does::Put(steps) => {
                let to = place.step(at.x).min(last);
                let from = steps.last().copied().unwrap_or(to);
                // One frame can cross several.
                for step in from.min(to)..=from.max(to) {
                    if free(step) && !steps.contains(&step) {
                        steps.push(step);
                    }
                }
            }
            Does::Move(from, to) => {
                let across = ((at.x - touch.from.x) / place.column()).round() as isize;
                *to = from.saturating_add_signed(across).min(last);
            }
            Does::Velocity(_) => {
                self.press(place, hold, at);
                self.write(cx, id, out);
                return;
            }
            Does::Away(_) => {}
        }
        if touch.does != before {
            self.write(cx, id, out);
            out.push(Action::TapTrack(id, None));
        }
    }

    /// The finger `hold` on the lane sets the hit under it.
    fn press(&mut self, place: Place, hold: u64, at: Pos2) {
        let step = place.step(at.x);
        let Some(touch) = self.touches.iter_mut().find(|t| t.hold == Some(hold)) else {
            return;
        };
        let base = self.base.iter().find(|b| b.0 == touch.track);
        let on = base.is_some_and(|b| b.1.get(step).is_some_and(Option::is_some));
        let Does::Velocity(set) = &mut touch.does else {
            return;
        };
        if on {
            let velocity = hardness(place.layout.lane, at.y);
            set.retain(|s| s.0 != step);
            set.push((step, velocity));
        }
    }

    /// The finger `hold` lifted: a second tap takes its hit away, and one on
    /// a picked hit lets the pick go.
    pub(super) fn up(&mut self, cx: &Cx, hold: u64, now_ms: f64, out: &mut Vec<Action>) {
        let Some(at) = self.touches.iter().position(|t| t.hold == Some(hold)) else {
            return;
        };
        let touch = &mut self.touches[at];
        let id = touch.track;
        touch.hold = None;
        match touch.does {
            Does::Move(step, _) if !touch.slid => {
                let (again, twice) = (touch.again, touch.twice);
                if twice {
                    touch.does = Does::Away(step);
                    self.write(cx, id, out);
                } else {
                    self.tapped = Some((id, step, now_ms));
                }
                if (again || twice) && cx.session.selection().track() == Some(id) {
                    out.push(Action::Select(Select::Unpick));
                }
            }
            Does::Move(from, to) if from != to => pick(cx, id, to, out),
            _ => {}
        }
        if self
            .touches
            .iter()
            .all(|t| t.track != id || t.hold.is_none())
        {
            self.forget(id);
            out.push(Action::StrokeEnd(stroke(id)));
        }
    }

    /// Calling a finger off calls off what the others did on its track.
    pub(super) fn cancel(&mut self, hold: u64, out: &mut Vec<Action>) {
        let of = self.touches.iter().find(|t| t.hold == Some(hold));
        if let Some(id) = of.map(|t| t.track) {
            self.tapped = None;
            self.forget(id);
            out.push(Action::StrokeCancel(stroke(id)));
        }
    }

    fn forget(&mut self, id: BlockId) {
        self.touches.retain(|t| t.track != id);
        self.base.retain(|b| b.0 != id);
    }

    /// Sets the sequence of `id` to what its fingers make of it.
    fn write(&self, cx: &Cx, id: BlockId, out: &mut Vec<Action>) {
        let base = self.base.iter().find(|b| b.0 == id);
        let Some((focus, (_, base))) = Focus::on(cx.session, id).zip(base) else {
            return;
        };
        let mut steps = base.clone();
        for touch in self.touches.iter().filter(|t| t.track == id) {
            change(&mut steps, &touch.does, &focus, cx.modes);
        }
        out.push(Action::Stroke {
            key: stroke(id),
            command: Command::SetSteps {
                track: id,
                pattern: focus.pattern,
                steps,
            },
        });
    }
}

/// Does what a finger `does` to `steps`; of a kit, to the pad in hand.
fn change(steps: &mut Steps, does: &Does, focus: &Focus, modes: &Modes) {
    match does {
        Does::Put(on) => {
            for &step in on {
                steps[step] = focus.put(steps[step].as_ref(), true, modes);
            }
        }
        &Does::Away(step) => steps[step] = focus.put(steps[step].as_ref(), false, modes),
        &Does::Move(from, to) if from != to => {
            let old = steps[from].take();
            if focus.track.kind == TrackKind::Kit {
                steps[from] = focus.put(old.as_ref(), false, modes);
                steps[to] = focus.put(steps[to].as_ref(), true, modes);
            } else {
                steps[to] = old;
            }
        }
        Does::Move(..) => {}
        Does::Velocity(set) => {
            for &(step, velocity) in set {
                if let Some(step) = &mut steps[step] {
                    step.velocity = velocity;
                }
            }
        }
    }
}

/// Whether the rows are the focused drum's and those beside it, rather
/// than a group's or all.
fn own(cx: &Cx) -> bool {
    matches!(chains::current(cx.session), Some(Chain::Voice(_)))
}

/// Picks `step` of the track `id`, if that is the one in hand.
fn pick(cx: &Cx, id: BlockId, step: usize, out: &mut Vec<Action>) {
    if own(cx) || cx.session.selection().track() == Some(id) {
        out.push(Action::Select(Select::Unpick));
        out.push(Action::Select(Select::Pick(step, true)));
    }
}

fn stroke(id: BlockId) -> u64 {
    Id::unique(("roll track", id)).value()
}

/// Draws the hits on their rows, each a key for the keyboard and assistive
/// tools that takes its hit away.
pub(super) fn each(
    ui: &Ui,
    (tracks, place): (&Tracks, Place),
    (cx, look): (&Cx, &Look),
    asks: &mut Asks,
) {
    let c = &look.tokens.colours;
    let project = cx.session.project();
    let selected = cx.session.selection();
    for row in place.notes() {
        let Some(focus) = tracks.at(cx, row) else {
            continue;
        };
        // Past its loop's end a row rests.
        let end = place.x(focus.length() as f64);
        let rows = place.layout.rows;
        if end < rows.right() - 0.5 {
            let top = place.y(row);
            let rest = Rect::from_min_max(
                pos2(end.max(rows.left()), top),
                pos2(rows.right(), top + place.row()),
            );
            let shade = colour(c.recess).gamma_multiply(PAST);
            ui.painter().rect_filled(rest, 0.0, shade);
        }
        let led = light(focus.track, look.tokens)[1];
        let playing = cx.engine.and_then(|e| focus.playing(project, e));
        let picks = (selected.track() == Some(focus.track.seq)).then(|| selected.picks());
        let steps = focus.steps();
        for (step, value) in lit(&focus, &steps) {
            let long = length(focus.track, value);
            let Some(rect) = place.bar(step, value, row, long) else {
                continue;
            };
            let rect = rect.shrink2(vec2(0.0, INSET));
            let sounds = playing.is_some_and(|at| {
                (step as f64..step as f64 + long.max(1.0)).contains(&(at as f64))
            });
            // Of a kit the pad in hand is bright, the others are not.
            let full = focus.lit(step, cx.modes).is_some();
            let share = brightness(value.velocity) * if full { 1.0 } else { 0.5 };
            let fill = if sounds {
                mix(led, c.milk_50, 0.6)
            } else {
                mix(c.screen, led, share)
            };
            ui.painter().rect_filled(rect, NOTE, colour(fill));
            let picked = picks.is_some_and(|p| p.contains(step));
            if picked {
                let line = Stroke::new(1.5, colour(c.milk_50));
                (ui.painter()).rect_stroke(rect, NOTE, line, StrokeKind::Outside);
            }
            let label = Text::NoteOnStep
                .with(&focus.track.name)
                .replace("{step}", &(step + 1).to_string());
            let info = || WidgetInfo::selected(egui::Role::Button, true, picked, &label);
            let id = |step: usize| Id::unique(("roll hit", focus.track.seq, step));
            let (r, pressed) = pressable(ui, (rect, id(step)), &info);
            if r.has_focus() {
                let line = Stroke::new(2.0, colour(c.focus));
                (ui.painter()).rect_stroke(rect.expand(1.0), NOTE, line, StrokeKind::Outside);
                let filter = EventFilter {
                    horizontal_arrows: true,
                    ..EventFilter::default()
                };
                ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
                let taken = |key| ui.input_mut(|i| keys::take(i, Modifiers::NONE, key) as isize);
                let on = taken(Key::ArrowRight) - taken(Key::ArrowLeft);
                let to = step.saturating_add_signed(on);
                let to = to.min(focus.length().saturating_sub(1));
                // A hit does not step onto another.
                if full && to != step && focus.lit(to, cx.modes).is_none() {
                    let mut steps = steps.clone();
                    change(&mut steps, &Does::Move(step, to), &focus, cx.modes);
                    asks.actions.push(Action::Edit(Command::SetSteps {
                        track: focus.track.seq,
                        pattern: focus.pattern,
                        steps,
                    }));
                    ui.memory_mut(|m| m.request_focus(id(to)));
                }
            }
            if pressed {
                asks.actions
                    .push(Action::Edit(focus.toggle(step, cx.modes)));
            }
        }
    }
}
