//! The piano roll: the focused melodic track's bar with a row a note, a
//! lane with each step's velocity, and two octaves of piano keys, under the
//! same bar of keys as the sequencer.
//!
//! The rows open centred on the pattern's notes. The wheel over an empty
//! place scrolls them, over a note it moves that note. The rows and keys of
//! the song's scale are lit, its key note brighter; folded, the roll shows
//! only them, and any other note the pattern plays there.
//!
//! A touch on an empty place writes a note there and a drag from it draws
//! its length; a touch on a note picks it, so the bar's boxes show its
//! values, and a drag moves it. A drag on its end sets its own length. A
//! second tap at once takes the note away, a later one lets the pick go. A
//! step plays one note with its chord, so a note written on a lit step moves
//! what is there. On a kit a row is a sound, by its name: a touch adds one to
//! its step, and moves and takes away the one it is on. Every finger is its own, and the edits of fingers down
//! together are one undo step.
//!
//! A drum, a group and the master have no notes: their rows are
//! [tracks].

use confu_session::{Picks, Select, Session};
use confu_song::{BlockId, Command, PatternId, Scale, Shape, Step, Steps, Track, TrackKind};
use egui::{Id, Pos2, Rect, Ui, pos2, vec2};

use crate::action::Action;
use crate::asks::Asks;
use crate::chassis::SPACE;
use crate::kit;
use crate::locks::Lock;
use crate::mode::{Cx, Finger, Mode};
use crate::pads::{DOUBLE_MS, Grid};
use crate::play::{self, Modes};
use crate::seq::Focus;

mod draw;
mod tracks;
mod typing;

/// The notes the rows span, two octaves; the last note they can start on
/// and the last octave the piano can: the ones that show MIDI's last note.
pub const ROWS: i32 = 24;
const LAST: i32 = 127 - (ROWS - 1);
const LAST_OCTAVE: i32 = 9;
/// The heights of the bar's ruler, the velocity lane and the piano; the
/// widths of the notes' names, up to the ribbon's first screen, and
/// of the octave keys.
const RULER: f32 = 18.0;
const LANE: f32 = 48.0;
const PIANO: f32 = 112.0;
const NAMES: f32 = 61.4;
const OCTAVE: f32 = 56.0;
/// A drawn length falls on quarters of a step, up to the longest.
const SNAP: f64 = 0.25;
const LONGEST: f64 = confu_song::NOTE_LENGTH.1;
/// A note's last points, or a third of a short one, take its length.
const END: f32 = 12.0;
/// The wheel keeps to what it took while the pointer moves less than this.
const STILL: f32 = 4.0;
/// The softest the lane sets a step.
const SOFTEST: f64 = 0.05;
/// What the bar's boxes show of a picked note.
const BOXES: &[Lock] = &[Lock::Note, Lock::Velocity, Lock::Length, Lock::Chord];
/// What they show of a kit's step, which holds sounds and no one note.
const KIT_BOXES: &[Lock] = &[Lock::Velocity, Lock::Chance, Lock::Ratchet];

/// Where the roll's parts lie in the middle.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    /// The ruler over the notes, the notes' names, and the notes' rows.
    ruler: Rect,
    names: Rect,
    rows: Rect,
    /// The velocity lane under the rows, and its name's place.
    lane: Rect,
    lane_name: Rect,
    /// The piano, how many keys from a C share its width, and the octave's
    /// keys beside it.
    piano: Rect,
    keys: i32,
    octave: Rect,
}

impl Layout {
    /// The parts in the middle at `middle`; a `tall` lane is twice as high.
    fn of(middle: Rect, tall: bool) -> Self {
        let bar = Grid::of(middle).bar;
        let room = Rect::from_min_max(pos2(bar.left(), bar.bottom() + SPACE), bar.max)
            .with_max_y(middle.bottom() - SPACE);
        let piano = room.with_min_y(room.bottom() - PIANO);
        let high = if tall { 2.0 * LANE } else { LANE };
        let lane = room
            .with_max_y(piano.top() - SPACE)
            .with_min_y(piano.top() - SPACE - high);
        let glass = room.with_max_y(lane.top() - SPACE);
        let left = room.left() + NAMES + SPACE;
        let body = glass.with_min_y(glass.top() + RULER);
        Self {
            ruler: glass.with_max_y(body.top()).with_min_x(left),
            names: body.with_max_x(left - SPACE),
            rows: body.with_min_x(left),
            lane: lane.with_min_x(left),
            lane_name: lane.with_max_x(left - SPACE),
            piano: piano.with_max_x(piano.right() - OCTAVE - SPACE),
            keys: ROWS,
            octave: piano.with_min_x(piano.right() - OCTAVE),
        }
    }
}

/// The part of the song on show, and where it lies: what a touch means.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    layout: Layout,
    /// The first step on show and how many.
    first: usize,
    steps: usize,
    /// The track's root, a MIDI note; the lowest note of the rows and of
    /// the piano, a C, in semitones from it.
    root: i32,
    low: i32,
    piano: i32,
    /// Which of the [`ROWS`] notes from it have a row, a bit each.
    shown: u32,
    /// The song's scale, whether it is lit and whether the rows are folded
    /// to it.
    scale: Scale,
    lit: bool,
    folded: bool,
}

/// Every note has a row.
const ALL: u32 = (1 << ROWS) - 1;

impl Place {
    fn column(&self) -> f32 {
        self.layout.rows.width() / self.steps as f32
    }

    fn row(&self) -> f32 {
        self.layout.rows.height() / self.shown.count_ones() as f32
    }

    /// Where `step` starts, in points; it may lie outside the rows.
    fn x(&self, step: f64) -> f32 {
        self.layout.rows.left() + (step - self.first as f64) as f32 * self.column()
    }

    /// The step at `x`, in steps from the sequence's start.
    fn at(&self, x: f32) -> f64 {
        self.first as f64 + f64::from((x - self.layout.rows.left()) / self.column())
    }

    /// The step on show at `x`, the nearest if it is past an edge.
    fn step(&self, x: f32) -> usize {
        let last = self.first + self.steps - 1;
        (self.at(x).max(0.0) as usize).clamp(self.first, last)
    }

    /// The notes that have a row, rising.
    fn notes(&self) -> impl DoubleEndedIterator<Item = i32> + use<> {
        let (low, shown) = (self.low, self.shown);
        (0..ROWS)
            .filter(move |n| shown >> n & 1 == 1)
            .map(move |n| low + n)
    }

    /// Whether `note` has a row.
    fn shows(&self, note: i32) -> bool {
        (0..ROWS).contains(&(note - self.low)) && self.shown >> (note - self.low) & 1 == 1
    }

    /// The note of the row at `y`, the nearest if it is past an edge.
    fn note(&self, y: f32) -> i32 {
        let down = ((y - self.layout.rows.top()) / self.row()).max(0.0) as usize;
        let mut notes = self.notes().rev();
        notes.nth(down).unwrap_or_else(|| {
            let lowest = self.notes().next();
            lowest.unwrap_or(self.low)
        })
    }

    /// The top of the row of `note`, which has one.
    fn y(&self, note: i32) -> f32 {
        let above = self.notes().filter(|&n| n > note).count();
        self.layout.rows.top() + above as f32 * self.row()
    }

    /// `own` moved up `by` rows: notes of the scale while folded.
    fn up(&self, track: &Track, own: i32, by: i32) -> i32 {
        let to = if self.folded {
            play::walk(track, self.scale, own, by).unwrap_or(own)
        } else {
            own + by
        };
        let reach = play::reach(track).unwrap_or(own..=own);
        to.clamp(*reach.start(), *reach.end())
    }

    /// Where `note` lies on `step`, playing `length` steps: cut to the bar
    /// on show, none outside it.
    fn bar(&self, step: usize, value: &Step, note: i32, length: f64) -> Option<Rect> {
        let from = step as f64 + value.micro;
        let rows = self.layout.rows;
        let top = if self.shows(note) {
            self.y(note)
        } else {
            rows.top()
        };
        let rect = Rect::from_min_max(
            pos2(self.x(from), top),
            pos2(self.x(from + length), top + self.row()),
        );
        let seen = self.shows(note)
            && rect.right() > rows.left() + 0.5
            && rect.left() < rows.right() - 0.5;
        seen.then(|| {
            Rect::from_x_y_ranges(
                rect.left().max(rows.left())..=rect.right().min(rows.right()),
                rect.y_range(),
            )
        })
    }
}

/// How long `step` plays on `track`, in steps.
fn length(track: &Track, step: &Step) -> f64 {
    step.length.unwrap_or(match track.kind {
        TrackKind::Melodic { gate, .. } => gate,
        TrackKind::Drum { .. } | TrackKind::Kit => 1.0,
    })
}

/// The notes `step` plays, its own first unless it keeps its hits as they
/// were played, in semitones from the root.
fn notes(step: &Step) -> impl Iterator<Item = i32> + '_ {
    let own = step.note.unwrap_or(0);
    let first = step.hits.is_empty().then_some(own).into_iter();
    let chord = step.chord.iter().map(move |by| own + by);
    first
        .chain(chord)
        .chain(step.hits.iter().map(move |hit| own + hit.note))
}

/// What a finger does to the notes.
#[derive(Clone, Debug, PartialEq)]
enum Grab {
    /// Moves the step `from` to `to`, `by` semitones up.
    Move { from: usize, to: usize, by: i32 },
    /// Sets the length of `step`.
    End { step: usize, length: Option<f64> },
    /// Writes a note on `step`.
    Write {
        step: usize,
        note: i32,
        length: Option<f64>,
    },
    /// Sets how hard steps play.
    Velocity { set: Vec<(usize, f64)> },
}

/// A finger on the notes or the lane.
#[derive(Clone, Debug)]
struct Drag {
    /// The finger; none once it lifted while others stay.
    hold: Option<u64>,
    /// Where it landed, and whether it has gone further than a tap.
    from: Pos2,
    slid: bool,
    /// It landed on a note that was picked already, or right after a tap
    /// on it.
    again: bool,
    twice: bool,
    /// The pad of a kit it landed on, which alone it moves or takes away.
    pad: Option<i32>,
    grab: Grab,
}

/// The steps `base` becomes under `drags`, in the order they landed. A
/// step moved onto another replaces it only while it is there.
fn edited(base: &Steps, drags: &[Drag], track: &Track, modes: &Modes) -> Steps {
    let mut steps = base.clone();
    for drag in drags {
        match drag.grab {
            Grab::Move { from, to, by } => {
                if let Some(pad) = drag.pad {
                    if (to, by) != (from, 0) {
                        let old = steps[from].take();
                        let mut moved = old.clone().unwrap_or_else(|| track.default_step());
                        moved.note = Some(pad + by);
                        (moved.chord, moved.hits) = (Vec::new(), Vec::new());
                        steps[from] = old.and_then(|step| step.without_pad(pad));
                        steps[to] = Some(joined(steps[to].take(), pad + by, || moved));
                    }
                } else if let Some(mut step) = steps[from].take() {
                    step.note = Some(step.note.unwrap_or(0) + by);
                    steps[to] = Some(step);
                }
            }
            Grab::End { step, length } => {
                if let (Some(step), Some(length)) = (&mut steps[step], length) {
                    step.length = Some(length);
                }
            }
            Grab::Write { step, note, length } => {
                let at = &mut steps[step];
                if track.kind == TrackKind::Kit {
                    let fresh = || Step {
                        note: Some(note),
                        ..modes.stamp(track.default_step(), None)
                    };
                    *at = Some(joined(at.take(), note, fresh));
                    continue;
                }
                let mut value =
                    (at.take()).unwrap_or_else(|| modes.stamp(track.default_step(), None));
                value.note = Some(note);
                value.length = length.or(value.length);
                *at = Some(value);
            }
            Grab::Velocity { ref set } => {
                for &(step, velocity) in set {
                    if let Some(step) = &mut steps[step] {
                        step.velocity = velocity;
                    }
                }
            }
        }
    }
    steps
}

/// A kit's step `old` with `pad` on it too, or a `fresh` one that plays it
/// alone. A full step stays as it is.
fn joined(old: Option<Step>, pad: i32, fresh: impl FnOnce() -> Step) -> Step {
    old.map_or_else(fresh, |old| old.clone().with_pad(pad).unwrap_or(old))
}

/// The roll's own state: kept while another view shows, never saved.
#[derive(Default)]
pub struct State {
    /// The MIDI note of the lowest row.
    low: i32,
    /// The velocity lane is tall.
    tall: bool,
    /// The track and pattern the rows were last centred on, and the picked
    /// note last brought into them.
    seen: Option<((BlockId, PatternId), Option<i32>)>,
    /// The letters held on the computer's keyboard.
    letters: Vec<egui::Key>,
    /// Where the wheel started turning, and the note it moves, if any.
    wheel: Option<(Pos2, Option<usize>)>,
    /// What the last frame drew.
    place: Option<Place>,
    /// The fingers on the notes and the lane, and the steps they started
    /// from.
    drags: Vec<Drag>,
    base: Steps,
    /// The step whose note was last tapped, the pad on a kit, and when.
    tapped: Option<(usize, Option<i32>, f64)>,
    /// The rows where a row is a track.
    tracks: tracks::Tracks,
}

/// The parts that take fingers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Part {
    Rows,
    Names,
    Lane,
    Piano,
}

const PARTS: [Part; 4] = [Part::Rows, Part::Names, Part::Lane, Part::Piano];

impl Part {
    fn id(self) -> Id {
        Id::unique(("roll", self))
    }
}

impl Mode for State {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        self.follow(cx, Layout::of(rect, self.tall));
        draw::show(ui, rect, cx, self, asks);
    }

    fn owns(&self, owner: u64) -> bool {
        PARTS.iter().any(|p| p.id().value() == owner)
    }

    fn has(&self, hold: u64) -> bool {
        self.drags.iter().any(|d| d.hold == Some(hold)) || self.tracks.has(hold)
    }

    fn idle(&self) -> bool {
        self.drags.is_empty() && self.tracks.idle()
    }

    fn finger(&mut self, cx: &Cx, (finger, now_ms): (Finger, f64), out: &mut Vec<Action>) {
        let Some((focus, place)) = Focus::of(cx.session).zip(self.place) else {
            return;
        };
        if self.tracks.has(finger.hold()) {
            match finger {
                Finger::Move { hold, at } => self.tracks.moved((cx, place), (hold, at), out),
                Finger::Up { hold } => self.tracks.up(cx, hold, now_ms, out),
                Finger::Cancel { hold } => self.tracks.cancel(hold, out),
                Finger::Down { .. } => {}
            }
            return;
        }
        match finger {
            Finger::Down { hold, owner, at } => {
                let part = PARTS.into_iter().find(|p| p.id().value() == owner);
                match part {
                    Some(part @ (Part::Rows | Part::Lane)) if self.by_track() => {
                        self.tracks.down((cx, place), (part, hold, at), now_ms, out);
                    }
                    Some(Part::Rows) => self.land(cx, (&focus, place), (hold, at), now_ms, out),
                    Some(Part::Lane) => {
                        let grab = Grab::Velocity { set: Vec::new() };
                        self.grab(&focus, hold, at, grab);
                        self.velocity(place, hold, at);
                        if let Some(&(step, _)) = self.drags.last().and_then(|d| match &d.grab {
                            Grab::Velocity { set } => set.first(),
                            _ => None,
                        }) {
                            pick(cx.session, step, out);
                        }
                        self.write(cx, &focus, out);
                    }
                    Some(Part::Names) => self.strike(cx, hold, at, place.note(at.y), out),
                    Some(Part::Piano) => {
                        if let Some(key) = draw::struck(&place.layout, at) {
                            self.strike(cx, hold, at, place.piano + key, out);
                        }
                    }
                    None => {}
                }
            }
            Finger::Move { hold, at } => self.moved(cx, (&focus, place), (hold, at), out),
            Finger::Up { hold } => self.lift(cx.session, &focus, hold, now_ms, out),
            // Calling one off calls off what the others did with it.
            Finger::Cancel { hold } => {
                if self.has(hold) {
                    self.drags.clear();
                    self.tapped = None;
                    out.push(Action::StrokeCancel(stroke()));
                }
            }
        }
    }
}

impl State {
    /// Lays the bar on show at `layout`: centred on the notes of a track or
    /// pattern new to it, and with a note newly picked in the rows.
    fn follow(&mut self, cx: &Cx, layout: Layout) {
        let session = cx.session;
        let last = self.place.take();
        self.tracks.follow(cx);
        let Some(focus) = Focus::of(session) else {
            return;
        };
        let shown = focus.pages.steps(session.selection().bar());
        if self.by_track() {
            self.place = Some(self.tracks.place(layout, shown));
            return;
        }
        let Some(root) = play::midi(focus.track, 0) else {
            return;
        };
        let picks = session.selection().picks();
        let lit = |step: usize| focus.step(step).map(|s| s.note.unwrap_or(0));
        let picked = picks.iter().find_map(lit);
        let seen = ((focus.track.seq, focus.pattern), picked);
        if self.idle() && self.seen != Some(seen) {
            if self.seen.is_none_or(|s| s.0 != seen.0) {
                self.low = centred(&focus, root);
            }
            if let Some(note) = picked {
                self.reveal(root + note);
            }
            self.seen = Some(seen);
        }
        let low = self.low - root;
        // A kit's sounds lie on no scale.
        let kit = focus.track.kind == TrackKind::Kit;
        let folded = !kit && cx.modes.folded(focus.scale);
        // The rows stay as they are under a finger.
        let rows = match last.filter(|p| !self.idle() && p.low == low) {
            Some(last) => last.shown,
            // Of a kit only the rows with a sound show, if any lies here.
            None if kit => {
                let played = played(&focus);
                let here = |n: &i32| sound(cx, &focus, low + n) || played.contains(&(low + n));
                let rows = (0..ROWS).filter(here).fold(0, |shown, n| shown | 1 << n);
                if rows == 0 { ALL } else { rows }
            }
            None if folded => folded_to(&focus, low),
            None => ALL,
        };
        self.place = Some(Place {
            layout,
            first: shown.start,
            steps: shown.len().max(1),
            root,
            low,
            piano: self.octave() * 12 - root,
            shown: rows,
            scale: focus.scale,
            // On every note the rows tell the white keys from the black.
            lit: !kit
                && focus.scale.shape != Shape::Chromatic
                && cx.modes.lit(focus.scale).is_some(),
            folded,
        });
    }

    /// The octave the piano starts on, from MIDI's lowest: the one nearest
    /// the lowest row.
    fn octave(&self) -> i32 {
        ((self.low + 6) / 12).clamp(0, LAST_OCTAVE)
    }

    /// Whether a row is a track.
    fn by_track(&self) -> bool {
        !self.tracks.rows.is_empty()
    }

    /// Whether the rows can move `by`.
    fn scrolls(&self, by: i32) -> bool {
        if self.by_track() {
            return self.tracks.scrolls(by);
        }
        (self.low + by).clamp(0, LAST) != self.low
    }

    /// Plays the key of row `note` while `hold` is on it: a note, with its
    /// chord if the Chords key is on, or a track.
    fn strike(&self, cx: &Cx, hold: u64, at: Pos2, note: i32, out: &mut Vec<Action>) {
        if self.by_track() {
            let track = self.tracks.at(cx, note);
            out.extend(track.map(|f| Action::TapTrack(f.track.seq, Some(hold))));
        } else if let Some(focus) = Focus::of(cx.session) {
            out.push(Action::Key {
                finger: Some((hold, at)),
                notes: cx.modes.notes(focus.track, focus.scale, note),
            });
        }
    }

    /// Scrolls the rows up by `semitones`, or as many tracks.
    fn scroll(&mut self, semitones: i32) {
        if self.by_track() {
            return self.tracks.scroll(semitones);
        }
        self.low = (self.low + semitones).clamp(0, LAST);
    }

    /// Scrolls the rows to show the MIDI note `midi`, no further than it
    /// takes.
    fn reveal(&mut self, midi: i32) {
        self.low = (self.low.clamp(midi - (ROWS - 1), midi)).clamp(0, LAST);
    }

    /// The wheel turned `by` over the rows at `at`: it moves the note under
    /// it, else scrolls the rows. What it took first it keeps until the
    /// pointer moves.
    fn turned(&mut self, focus: &Focus, at: Pos2, by: i32, out: &mut Vec<Action>) {
        let Some(place) = self.place else {
            return;
        };
        if self.by_track() {
            return self.scroll(by);
        }
        let same = self.wheel.filter(|(from, _)| (at - *from).length() < STILL);
        let on = same.map_or_else(|| hit(focus, &place, at, 0.0).map(|h| h.step), |(_, on)| on);
        self.wheel = Some((same.map_or(at, |s| s.0), on));
        // A kit's rows are its sounds: the wheel moves none to another.
        let Some(step) = on.filter(|_| focus.track.kind != TrackKind::Kit) else {
            self.scroll(by);
            return;
        };
        let Some(mut value) = focus.step(step).cloned() else {
            return;
        };
        let own = value.note.unwrap_or(0);
        let note = place.up(focus.track, own, by);
        if note == own {
            return;
        }
        value.note = Some(note);
        self.reveal(place.root + note);
        let mut steps = focus.steps();
        steps[step] = Some(value.clone());
        hear(focus, &steps, step, None, out);
        out.push(Action::Turn {
            id: Id::unique(("roll wheel", step)).value(),
            command: Command::SetStep {
                track: focus.track.seq,
                pattern: focus.pattern,
                step,
                value: Some(value),
            },
        });
    }

    /// The drags' start: the first finger's steps are what all of them
    /// edit.
    fn grab(&mut self, focus: &Focus, hold: u64, at: Pos2, grab: Grab) {
        if self.drags.is_empty() {
            self.base = focus.steps();
        }
        self.drags.push(Drag {
            hold: Some(hold),
            from: at,
            slid: false,
            again: false,
            twice: false,
            pad: None,
            grab,
        });
    }

    /// A finger landed on the rows: on a note's end, a note, or none.
    fn land(
        &mut self,
        cx: &Cx,
        (focus, place): (&Focus, Place),
        (hold, at): (u64, Pos2),
        now_ms: f64,
        out: &mut Vec<Action>,
    ) {
        let kit = focus.track.kind == TrackKind::Kit;
        // A kit's sounds often share a step: the next row is a sound of its own.
        let slop = if kit { 0.0 } else { cx.slop };
        let Some(Under { step, note, end }) = hit(focus, &place, at, slop) else {
            let step = place.step(at.x);
            let note = place.note(at.y);
            let within = play::reach(focus.track).is_some_and(|r| r.contains(&note));
            let within = within && (!kit || sound(cx, focus, note));
            if step >= focus.length() || !within {
                return;
            }
            let length = None;
            self.grab(focus, hold, at, Grab::Write { step, note, length });
            self.tapped = None;
            self.write(cx, focus, out);
            pick(cx.session, step, out);
            hear(
                focus,
                &edited(&self.base, &self.drags, focus.track, cx.modes),
                step,
                kit.then_some(note),
                out,
            );
            return;
        };
        // A drum rings as long as it does.
        let pad = kit.then_some(note);
        let grab = if end && !kit {
            Grab::End { step, length: None }
        } else {
            Grab::Move {
                from: step,
                to: step,
                by: 0,
            }
        };
        self.grab(focus, hold, at, grab);
        if let Some(drag) = self.drags.last_mut() {
            drag.again = cx.session.selection().picks().contains(step);
            drag.twice = (self.tapped).is_some_and(|(on, of, when)| {
                (on, of) == (step, pad) && now_ms - when <= DOUBLE_MS
            });
            drag.pad = pad;
        }
        self.tapped = None;
        pick(cx.session, step, out);
        hear(focus, &self.base, step, pad, out);
    }

    /// A finger moved to `at`: past a tap's shake it takes hold.
    fn moved(
        &mut self,
        cx: &Cx,
        (focus, place): (&Focus, Place),
        (hold, at): (u64, Pos2),
        out: &mut Vec<Action>,
    ) {
        let last = focus.length().saturating_sub(1);
        let reach = play::reach(focus.track).unwrap_or(0..=0);
        let kit = focus.track.kind == TrackKind::Kit;
        let base = &self.base;
        let Some(drag) = self.drags.iter_mut().find(|d| d.hold == Some(hold)) else {
            return;
        };
        drag.slid |= (at - drag.from).length() >= cx.slop;
        if !drag.slid {
            return;
        }
        let before = drag.grab.clone();
        let by = at - drag.from;
        let up = (-by.y / place.row()).round() as i32;
        let drawn = |step: usize| {
            let long = (place.at(at.x) - step as f64) / SNAP;
            (long.round() * SNAP).clamp(SNAP, LONGEST)
        };
        let mut heard = None;
        match &mut drag.grab {
            Grab::Move { from, to, by: rise } => {
                let own = (base[*from].as_ref()).map_or(0, |s| s.note.unwrap_or(0));
                let own = drag.pad.unwrap_or(own);
                let across = (by.x / place.column()).round() as isize;
                *to = from.saturating_add_signed(across).min(last);
                let risen = place.up(focus.track, own, up) - own;
                heard = (risen != *rise).then_some((*to, own + risen));
                *rise = risen;
            }
            Grab::End { step, length } => *length = Some(drawn(*step)),
            Grab::Write { step, note, length } => {
                let to = place.note(at.y).clamp(*reach.start(), *reach.end());
                heard = (to != *note).then_some((*step, to));
                *note = to;
                // Down or up alone, it keeps the track's length.
                if !kit && (length.is_some() || by.x.abs() >= cx.slop) {
                    *length = Some(drawn(*step));
                }
            }
            Grab::Velocity { .. } => {}
        }
        let changed = drag.grab != before;
        let lane = matches!(drag.grab, Grab::Velocity { .. });
        if lane {
            self.velocity(place, hold, at);
        }
        if changed || lane {
            self.write(cx, focus, out);
        }
        if let Some((step, note)) = heard {
            let steps = edited(&self.base, &self.drags, focus.track, cx.modes);
            hear(focus, &steps, step, kit.then_some(note), out);
        }
    }

    /// The finger `hold` on the lane sets the lit step under it.
    fn velocity(&mut self, place: Place, hold: u64, at: Pos2) {
        let step = place.step(at.x);
        if self.base.get(step).is_none_or(Option::is_none) {
            return;
        }
        let Some(drag) = self.drags.iter_mut().find(|d| d.hold == Some(hold)) else {
            return;
        };
        let Grab::Velocity { set } = &mut drag.grab else {
            return;
        };
        let velocity = hardness(place.layout.lane, at.y);
        match set.iter_mut().find(|s| s.0 == step) {
            Some(at) => at.1 = velocity,
            None => set.push((step, velocity)),
        }
    }

    /// The finger lifted: a tap takes a note away or lets its pick go, and
    /// the last to lift ends the stroke.
    fn lift(
        &mut self,
        session: &Session,
        focus: &Focus,
        hold: u64,
        now_ms: f64,
        out: &mut Vec<Action>,
    ) {
        let Some(at) = self.drags.iter().position(|d| d.hold == Some(hold)) else {
            return;
        };
        let drag = &mut self.drags[at];
        drag.hold = None;
        let (tap, again, twice, pad) = (!drag.slid, drag.again, drag.twice, drag.pad);
        let on = match drag.grab {
            Grab::Move { from: step, .. } | Grab::End { step, .. } => Some(step),
            _ => None,
        };
        if let Grab::Move { from, to, .. } = drag.grab
            && from != to
        {
            pick(session, to, out);
        }
        if self.drags.iter().all(|d| d.hold.is_none()) {
            self.drags.clear();
            out.push(Action::StrokeEnd(stroke()));
        }
        let Some(step) = on.filter(|_| tap) else {
            return;
        };
        if twice {
            out.push(Action::Select(Select::Unpick));
            out.push(Action::Edit(Command::SetStep {
                track: focus.track.seq,
                pattern: focus.pattern,
                step,
                // On a kit the sound tapped goes, and the others stay.
                value: pad.and_then(|pad| focus.step(step)?.clone().without_pad(pad)),
            }));
        } else {
            self.tapped = Some((step, pad, now_ms));
            if again {
                out.push(Action::Select(Select::Unpick));
            }
        }
    }

    /// Sets the sequence to what the drags make of it, in one stroke.
    fn write(&self, cx: &Cx, focus: &Focus, out: &mut Vec<Action>) {
        out.push(Action::Stroke {
            key: stroke(),
            command: Command::SetSteps {
                track: focus.track.seq,
                pattern: focus.pattern,
                steps: edited(&self.base, &self.drags, focus.track, cx.modes),
            },
        });
    }
}

/// The lowest row that centres the rows on the average of the notes
/// `focus` plays, or on its `root` with none; a kit's first sound no higher
/// than the lowest row: MIDI notes.
fn centred(focus: &Focus, root: i32) -> i32 {
    let played = played(focus);
    let average = played.iter().sum::<i32>() as f32 / played.len().max(1) as f32;
    let low = root as f32 + average - (ROWS - 1) as f32 / 2.0;
    let least = if focus.track.kind == TrackKind::Kit {
        root
    } else {
        0
    };
    (low.round() as i32).clamp(least, LAST)
}

/// The rows from `low` that the scale's notes take, with those any step
/// plays, a bit each.
fn folded_to(focus: &Focus, low: i32) -> u32 {
    let played = played(focus);
    let keeps =
        |note: i32| play::on_scale(focus.track, focus.scale, note) || played.contains(&note);
    let rows = (0..ROWS).filter(|n| keeps(low + n));
    rows.fold(0, |shown, n| shown | 1 << n)
}

/// What a touch on the rows lies on: a step, its note there, in semitones
/// from the root, and whether on the note's end.
#[derive(Clone, Copy)]
struct Under {
    step: usize,
    note: i32,
    end: bool,
}

/// The note under `at`: the last drawn first, and within `slop` of it, but never past the next step's
/// column.
fn hit(focus: &Focus, place: &Place, at: Pos2, slop: f32) -> Option<Under> {
    let steps = focus.steps();
    let mut near: Option<(f32, Under)> = None;
    for (step, value) in lit(focus, &steps) {
        for note in notes(value) {
            let Some(rect) = place.bar(step, value, note, length(focus.track, value)) else {
                continue;
            };
            let end = END.min(rect.width() / 3.0);
            let reach = rect.expand2(vec2(slop.min(place.column() / 4.0), slop / 2.0));
            let off = rect.distance_to_pos(at);
            if reach.contains(at) && near.is_none_or(|n| off <= n.0) {
                let end = at.x > rect.right() - end;
                near = Some((off, Under { step, note, end }));
            }
        }
    }
    near.map(|(_, under)| under)
}

/// Every note the steps play.
fn played(focus: &Focus) -> Vec<i32> {
    let steps = focus.steps();
    lit(focus, &steps).flat_map(|(_, s)| notes(s)).collect()
}

/// The steps that play, within the track's length.
fn lit<'a>(focus: &Focus, steps: &'a Steps) -> impl Iterator<Item = (usize, &'a Step)> {
    let steps = steps.iter().enumerate().take(focus.length());
    steps.filter_map(|(i, s)| Some((i, s.as_ref()?)))
}

/// Whether the kit in focus has a sound on the pad `note`.
fn sound(cx: &Cx, focus: &Focus, note: i32) -> bool {
    kit::name(cx.session.project(), focus.track, note).is_some()
}

/// Picks `step` alone.
fn pick(session: &Session, step: usize, out: &mut Vec<Action>) {
    if !session.selection().picks().iter().eq([step]) {
        out.push(Action::Select(Select::Unpick));
        out.push(Action::Select(Select::Pick(step, true)));
    }
}

/// Plays what `step` plays in `steps`, of a kit the `pad` alone, for a
/// tap's length.
fn hear(focus: &Focus, steps: &Steps, step: usize, pad: Option<i32>, out: &mut Vec<Action>) {
    if let Some(value) = &steps[step] {
        let reach = play::reach(focus.track);
        let within = |n: &i32| reach.as_ref().is_some_and(|r| r.contains(n));
        out.push(Action::Key {
            finger: None,
            notes: pad.map_or_else(|| notes(value).filter(within).collect(), |pad| vec![pad]),
        });
    }
}

/// How hard a step plays that is set at `y` on the `lane`.
fn hardness(lane: Rect, y: f32) -> f64 {
    let lane = draw::stems(lane);
    let share = f64::from((lane.bottom() - y) / lane.height());
    (share.clamp(SOFTEST, 1.0) * 100.0).round() / 100.0
}

/// The fingers' one stroke.
fn stroke() -> u64 {
    Id::unique("roll stroke").value()
}
