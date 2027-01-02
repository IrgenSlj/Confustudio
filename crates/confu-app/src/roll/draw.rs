//! What the roll draws: its rows, notes, velocity lane and piano, and
//! their keys for the keyboard and assistive tools.

use std::sync::Arc;

use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Colours, Layer, Rgba};
use egui::accesskit;
use egui::emath::GuiRounding;
use egui::epaint::{CornerRadius, StrokeKind};
use egui::{
    Align2, Color32, EventFilter, FontFamily, FontId, Galley, Key, Modifiers, Painter, Response,
    Sense, Stroke, Vec2, WidgetInfo,
};

use confu_song::slot_of;

use super::tracks::{self, Tracks};
use super::*;
use crate::bar::{self, Look};
use crate::black;
use crate::seq::{SCALE_LIGHT, layer, light, mix};
use crate::{dial, keys, kit, wheel};

/// The corners of the middle's well, of a glass on it and of a note.
const WELL: CornerRadius = CornerRadius::same(8);
const GLASS: CornerRadius = CornerRadius::same(4);
pub(super) const NOTE: CornerRadius = CornerRadius::same(2);
/// How much of the ink the rows' lines take: between rows, at a step and
/// at a beat; and how light a white key's row is over a black one's.
const ROW_LINE: f32 = 0.05;
const STEP_LINE: f32 = 0.09;
const BEAT_LINE: f32 = 0.5;
const WHITE_ROW: f32 = 0.04;
/// How much of the LED a note of the scale takes, and its key note, on its
/// row and on a black key of the piano; a white one takes [`SCALE_LIGHT`].
const ROW_LIGHT: [f32; 2] = [0.1, 0.24];
const BLACK_LIGHT: [f32; 2] = [0.36, 0.62];
/// The playhead's column, and the steps past the track's end.
const HEAD: f32 = 0.16;
pub(super) const PAST: f32 = 0.6;
/// How strong a note's light is: softest, and what its velocity adds.
const LEAST: f32 = 0.45;
const HARDER: f32 = 0.55;
/// Between a note and its row's edges.
pub(super) const INSET: f32 = 1.0;
/// A stem of the velocity lane, its head, and the lane's edges.
const STEM: f32 = 4.0;
const HEAD_DOT: f32 = 5.0;
const LANE_INSET: f32 = 7.0;
/// The type of the names beside the rows, and of the captions.
const NAME: f32 = 9.0;
/// The smallest a long name goes, and where the names begin.
const NAME_LEAST: f32 = 6.0;
const NAME_IN: f32 = 5.0;
const CAPTION: f32 = 10.0;
/// A black key's width and height of a white's.
const BLACK: [f32; 2] = [0.62, 0.6];
/// From the top of the piano to the middle of its black keys' names, and
/// from their foot to the white ones'.
const NAME_DOWN: f32 = 11.0;
/// From a key's lower left corner to its letter, in this much of the ink.
const LETTER: Vec2 = vec2(5.0, -7.0);
const LETTER_INK: f32 = 0.72;
/// Between white keys.
const KEY_GAP: f32 = 2.0;
const KEY_SHADOW: [Layer; 1] = [layer(true, [0.0, -4.0], 0.0, 0.0, 0x00_00_00_26)];
const BLACK_SHADOW: [Layer; 2] = [
    layer(false, [0.0, 2.0], 3.0, 0.0, 0x00_00_00_66),
    layer(true, [0.0, -4.0], 0.0, 0.0, 0xff_ff_ff_1f),
];

/// How strong the light of a note that plays at `velocity` is.
pub(super) fn brightness(velocity: f64) -> f32 {
    LEAST + HARDER * velocity as f32
}

/// What the rows and the piano's keys are: the notes of the focused track,
/// or tracks.
#[derive(Clone, Copy)]
enum Keys<'a> {
    Notes(&'a Focus<'a>),
    Tracks(&'a Tracks),
}

impl Keys<'_> {
    /// What row `n` is called: a note, or on a kit the sound it plays, if it
    /// has one.
    fn called(self, cx: &Cx, n: i32) -> String {
        match self {
            Self::Notes(focus) => called(focus, cx, n),
            Self::Tracks(tracks) => {
                (tracks.at(cx, n)).map_or_else(String::new, |f| f.track.name.clone())
            }
        }
    }

    /// Whether `n` can sound, within MIDI's reach or a track, and the light
    /// of its key while it does.
    fn sounds(self, cx: &Cx, n: i32, led: Rgba) -> (bool, Option<Rgba>) {
        match self {
            Self::Notes(focus) => {
                let (within, struck) = sounds(focus, cx, n);
                (within, struck.then_some(led))
            }
            Self::Tracks(tracks) => {
                let Some(track) = tracks.at(cx, n).map(|f| f.track) else {
                    return (false, None);
                };
                let slot = slot_of(cx.session.project(), track.seq);
                let slot = slot.and_then(|slot| u16::try_from(slot).ok());
                let struck = slot.is_some_and(|slot| cx.sounding.plays(slot));
                (true, struck.then(|| light(track, cx.tokens)[1]))
            }
        }
    }

    /// Whether the scale lights `n`, and whether as its key note.
    fn scaled(self, place: Place, n: i32) -> Option<bool> {
        match self {
            Self::Notes(focus) => scaled((focus, place), n),
            Self::Tracks(..) => None,
        }
    }

    /// The face of the row in hand among tracks.
    fn hand(self, cx: &Cx, n: i32) -> Option<Rgba> {
        let Self::Tracks(tracks) = self else {
            return None;
        };
        let (hand, row) = tracks.hand(cx).zip(tracks.at(cx, n))?;
        (hand.track.seq == row.track.seq).then(|| light(row.track, cx.tokens)[1])
    }
}

/// Whether the `n`th key from a C is black.
fn black(n: i32) -> bool {
    matches!(n.rem_euclid(12), 1 | 3 | 6 | 8 | 10)
}

/// Where the stems of `lane` stand: silent at its bottom.
pub(super) fn stems(lane: Rect) -> Rect {
    lane.shrink2(vec2(0.0, LANE_INSET))
}

/// The `n`th of the piano's keys, from the C at its left: as wide as the
/// keys it has leave room for.
fn key_at(layout: &Layout, n: i32) -> Rect {
    let whites = |to: i32| (0..to).filter(|&k| !black(k)).count() as f32;
    let piano = layout.piano;
    // A black key at the end stands half out over a white one that is not
    // there.
    let over = if black(layout.keys - 1) {
        BLACK[0] / 2.0
    } else {
        0.0
    };
    let wide = piano.width() / (whites(layout.keys) + over);
    let whites = whites(n);
    let left = piano.left() + whites * wide;
    if black(n) {
        let size = vec2(wide * BLACK[0], piano.height() * BLACK[1]);
        Rect::from_min_size(pos2(left - size.x / 2.0, piano.top()), size)
    } else {
        let size = vec2(wide - KEY_GAP, piano.height());
        Rect::from_min_size(pos2(left + KEY_GAP / 2.0, piano.top()), size)
    }
}

/// The key a finger at `at` strikes: a black one lies over the white.
pub(super) fn struck(layout: &Layout, at: Pos2) -> Option<i32> {
    let on = |dark: bool| {
        (0..layout.keys).find(|&n| {
            let gap = if dark { 0.0 } else { KEY_GAP / 2.0 };
            black(n) == dark && key_at(layout, n).expand2(vec2(gap, 0.0)).contains(at)
        })
    };
    on(true).or_else(|| on(false))
}

pub(super) fn show(ui: &mut Ui, middle: Rect, cx: &Cx, state: &mut State, asks: &mut Asks) {
    let (session, tokens) = (cx.session, cx.tokens);
    let c = &tokens.colours;
    paint::rounded_box(ui.painter(), middle, WELL, c.recess, &tokens.shadows.well);
    let focus = Focus::of(session);
    let lit = focus.as_ref().map(|f| (f, light(f.track, tokens)[1]));
    let picks = session.selection().picks();
    let by_track = state.by_track();
    let held = (focus.as_ref())
        .filter(|_| state.place.is_some())
        .and_then(|f| picks.iter().find(|&s| f.step(s).is_some()));
    let playing = cx.playing();
    let page = (focus.as_ref().zip(playing)).map(|(f, step)| f.pages.page(step));
    let kit = (focus.as_ref()).is_some_and(|f| f.track.kind == TrackKind::Kit);
    let shown = bar::Shown {
        focus: lit,
        held: held.map(|step| (step, if kit || by_track { KIT_BOXES } else { BOXES })),
        playing: page,
        notes: state.place.is_some() && !kit && !by_track,
    };
    bar::show(ui, &Grid::of(middle), cx, shown, asks);
    let layout = Layout::of(middle, state.tall);
    let Some(((focus, led), place)) = lit.zip(state.place) else {
        return;
    };
    for (part, rect) in [
        (Part::Rows, layout.rows),
        (Part::Names, layout.names),
        (Part::Lane, layout.lane),
        (Part::Piano, layout.piano),
    ] {
        asks.zones.push((part.id().value(), rect));
    }
    let look = Look {
        tokens,
        led,
        ribbon: layout.lane_name,
    };
    if by_track {
        let keys = Keys::Tracks(&state.tracks);
        rows(ui, (focus, keys, place), playing, &look);
        names(ui, (keys, place), cx, &look);
        tracks::each(ui, (&state.tracks, place), (cx, &look), asks);
        if let Some(hand) = state.tracks.hand(cx) {
            let status = cx.engine;
            let playing = status.and_then(|e| hand.playing(session.project(), e));
            let own = hand.track.seq == focus.track.seq;
            let picks = if own { picks } else { Picks::default() };
            let look = Look {
                led: light(hand.track, tokens)[1],
                ..look
            };
            lane(ui, (&hand, place, &hand.steps()), playing, picks, &look);
        }
        piano(ui, (focus, keys, place), cx, &look, asks);
    } else {
        let (keys, steps) = (Keys::Notes(focus), focus.steps());
        rows(ui, (focus, keys, place), playing, &look);
        names(ui, (keys, place), cx, &look);
        each(ui, (focus, place, &steps), playing, cx, &look, asks);
        lane(ui, (focus, place, &steps), playing, picks, &look);
        piano(ui, (focus, keys, place), cx, &look, asks);
    }
    lane_key(ui, layout.lane_name, state, &look);
    if !by_track || state.scrolls(12) || state.scrolls(-12) {
        octave(ui, place, state, &look);
    }
    let r = ui.interact(layout.rows, Part::Rows.id(), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Group, true, Text::RollNotes.name()));
    let by = wheel::upright(ui, &r);
    if let Some(at) = r.hover_pos().filter(|_| by != 0 && state.idle()) {
        state.turned(focus, at, by, &mut asks.actions);
    }
}

fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// The rows' glass: a line a step and a beat, the ruler with each beat's
/// number, and the playhead.
fn rows(ui: &Ui, (focus, keys, place): (&Focus, Keys, Place), playing: Option<usize>, look: &Look) {
    let c = &look.tokens.colours;
    let (layout, painter) = (&place.layout, ui.painter());
    let by_track = matches!(keys, Keys::Tracks(_));
    let glass = layout.ruler.union(layout.rows);
    painter.rect_filled(glass, GLASS, colour(c.screen));
    let painter = &painter.with_clip_rect(glass);
    let ink = |share: f32| colour(c.screen_ink).gamma_multiply(share);
    for note in place.notes() {
        let top = place.y(note);
        let rect = Rect::from_min_size(
            pos2(layout.rows.left(), top),
            vec2(layout.rows.width(), place.row()),
        );
        // The scale's rows light in the place of the white keys'.
        if let Some(key) = keys.scaled(place, note) {
            let light = colour(look.led).gamma_multiply(ROW_LIGHT[usize::from(key)]);
            painter.rect_filled(rect, 0.0, light);
        } else if !place.lit && !black(note + place.root) {
            painter.rect_filled(rect, 0.0, ink(WHITE_ROW));
        }
        painter.hline(rect.x_range(), top, Stroke::new(1.0, ink(ROW_LINE)));
    }
    let amber = colour(c.led);
    for step in place.first..place.first + place.steps {
        let x = place.x(step as f64);
        let column = Rect::from_x_y_ranges(x..=x + place.column(), layout.rows.y_range());
        if playing == Some(step) {
            let head = column.with_min_y(glass.top());
            painter.rect_filled(head, 0.0, colour(look.led).gamma_multiply(HEAD));
        }
        // Among tracks each row says where its own loop ends.
        let past = !by_track && step >= focus.length();
        match focus.pages.beat(step) {
            Some((bar, beat)) => {
                let line = Stroke::new(1.0, amber.gamma_multiply(BEAT_LINE));
                painter.vline(x + 0.5, glass.y_range(), line);
                let at = pos2(x + 4.0, layout.ruler.center().y);
                let shown = amber.gamma_multiply(if past { BEAT_LINE } else { 1.0 });
                let text = format!("{bar}.{beat}");
                painter.text(at, Align2::LEFT_CENTER, text, mono(CAPTION), shown);
            }
            None => {
                painter.vline(
                    x + 0.5,
                    layout.rows.y_range(),
                    Stroke::new(1.0, ink(STEP_LINE)),
                );
                let at = pos2(x + 0.5, layout.ruler.center().y);
                painter.circle_filled(at, 1.0, amber.gamma_multiply(BEAT_LINE));
            }
        }
        if past {
            painter.rect_filled(column, 0.0, colour(c.recess).gamma_multiply(PAST));
        }
    }
    // Where the track loops.
    let end = focus.length();
    if !by_track && (place.first + 1..=place.first + place.steps).contains(&end) {
        let x = place.x(end as f64) - 1.0;
        painter.vline(x, glass.y_range(), Stroke::new(2.0, amber));
    }
}

/// The notes' names beside their rows, as a piano's keys end on.
fn names(ui: &Ui, (keys, place): (Keys, Place), cx: &Cx, look: &Look) {
    let c = &look.tokens.colours;
    let painter = ui.painter();
    let side = place.layout.names;
    painter.rect_filled(side, 0.0, colour(c.screen));
    let size = NAME.max(place.row() * 0.62).min(CAPTION + 2.0);
    for note in place.notes() {
        // Edges on whole pixels keep every gap one pixel wide.
        let dense = ui.ctx().pixels_per_point();
        let edge = |note| place.y(note).round_to_pixels(dense);
        let gap = 1.0 / dense;
        let rect = Rect::from_x_y_ranges(side.x_range(), edge(note)..=edge(note - 1) - gap);
        let (face, ink) = caps(c, black(note + place.root));
        let (within, struck) = keys.sounds(cx, note, look.led);
        let hand = keys.hand(cx, note);
        let ink = if hand.is_some() { c.ink_950 } else { ink };
        let face = struck.or(hand).unwrap_or(face);
        let painter = &faded(painter, within);
        painter.rect_filled(rect, 0.0, colour(face));
        let at = rect.left_center() + vec2(NAME_IN, 0.0);
        let room = rect.right() - at.x - 1.0;
        let name = fitted(painter, &keys.called(cx, note), size, room);
        let at = at - vec2(0.0, name.size().y / 2.0);
        painter.galley_with_override_text_color(at, name, colour(ink));
    }
}

/// `name` within `room`: whole, else its first words as their initials,
/// else smaller too.
fn fitted(painter: &Painter, name: &str, size: f32, room: f32) -> Arc<Galley> {
    let lay = |name: String, size| painter.layout_no_wrap(name, mono(size), Color32::WHITE);
    let whole = lay(name.to_owned(), size);
    if whole.size().x <= room {
        return whole;
    }
    let mut words: Vec<&str> = name.split(' ').collect();
    let last = words.pop().unwrap_or_default();
    let first = words.iter().filter_map(|w| w.chars().next());
    let short: String = first.flat_map(|c| [c, '.']).chain(last.chars()).collect();
    let galley = lay(short.clone(), size);
    let wide = galley.size().x;
    if wide <= room {
        return galley;
    }
    lay(short, (size * room / wide).max(NAME_LEAST))
}

/// What `note`'s row is called: on a kit the sound it plays, if it has one.
fn called(focus: &Focus, cx: &Cx, note: i32) -> String {
    let name = if focus.track.kind == TrackKind::Kit {
        kit::name(cx.session.project(), focus.track, note)
    } else {
        play::name(focus.track, note)
    };
    name.unwrap_or_default()
}

/// Whether the scale lights `note`, and whether as its key note.
fn scaled((focus, place): (&Focus, Place), note: i32) -> Option<bool> {
    let lit = place.lit && play::on_scale(focus.track, place.scale, note);
    lit.then(|| play::is_key(focus.track, place.scale, note))
}

/// A white or a black key's face and ink.
fn caps(c: &Colours, dark: bool) -> (Rgba, Rgba) {
    if dark {
        (c.ink_900, c.milk_100)
    } else {
        (c.milk_100, c.ink_950)
    }
}

/// Whether `note` lies within MIDI, and whether its key sounds.
fn sounds(focus: &Focus, cx: &Cx, note: i32) -> (bool, bool) {
    let within = play::reach(focus.track).is_some_and(|r| r.contains(&note))
        && (focus.track.kind != TrackKind::Kit || !called(focus, cx, note).is_empty());
    let key = play::midi(focus.track, note).map(play::roll_key);
    let struck = key.is_some_and(|key| cx.sounding.struck(key));
    (within, within && struck)
}

/// `painter`, faint for what lies out of MIDI's reach.
fn faded(painter: &Painter, within: bool) -> Painter {
    let mut painter = painter.clone();
    if !within {
        painter.multiply_opacity(1.0 - PAST);
    }
    painter
}

/// The notes on show, each a key of its own for the keyboard.
fn each(
    ui: &Ui,
    (focus, place, steps): (&Focus, Place, &Steps),
    playing: Option<usize>,
    cx: &Cx,
    look: &Look,
    asks: &mut Asks,
) {
    let picks = cx.session.selection().picks();
    let c = &look.tokens.colours;
    for (step, value) in lit(focus, steps) {
        let long = length(focus.track, value);
        for (n, note) in notes(value).enumerate() {
            let Some(rect) = place.bar(step, value, note, long) else {
                continue;
            };
            let rect = rect.shrink2(vec2(0.0, INSET));
            let picked = picks.contains(step);
            let share = brightness(value.velocity);
            let sounds = playing.is_some_and(|at| {
                let at = at as f64;
                (step as f64..step as f64 + long.max(1.0)).contains(&at)
            });
            let fill = if sounds {
                mix(look.led, c.milk_50, 0.6)
            } else {
                mix(c.screen, look.led, share)
            };
            ui.painter().rect_filled(rect, NOTE, colour(fill));
            if picked {
                let line = Stroke::new(1.5, colour(c.milk_50));
                (ui.painter()).rect_stroke(rect, NOTE, line, StrokeKind::Outside);
            }
            // The step's own note takes the keys for all of its chord.
            if n == 0 {
                let on = (step, value, picked);
                control(ui, rect, (focus, place), on, (cx, look), asks);
            }
        }
    }
}

/// A part that fingers reach through the kernel, as a key for the keyboard
/// and assistive tools; and whether they pressed it.
pub(super) fn pressable(
    ui: &Ui,
    (rect, id): (Rect, Id),
    info: &dyn Fn() -> WidgetInfo,
) -> (Response, bool) {
    let r = ui.interact(rect, id, Sense::focusable_noninteractive());
    r.widget_info(info);
    let click = accesskit::Action::Click;
    ui.ctx()
        .accesskit_node_builder(id, |node| node.add_action(click));
    let mut presses = ui.input(|i| i.num_accesskit_action_requests(id, click));
    if r.has_focus() {
        presses += ui.input_mut(keys::presses);
    }
    (r, presses > 0)
}

/// The note of `step` for the keyboard: Enter picks it, the arrows move
/// it, Shift with them by an octave or its length.
fn control(
    ui: &Ui,
    rect: Rect,
    (focus, place): (&Focus, Place),
    (step, value, picked): (usize, &Step, bool),
    (cx, look): (&Cx, &Look),
    asks: &mut Asks,
) {
    let id = |step: usize| Id::unique(("roll note", step));
    let own = value.note.unwrap_or(0);
    let name = if focus.track.kind == TrackKind::Kit {
        let pads = value.pads();
        let names: Vec<_> = pads.iter().map(|&pad| called(focus, cx, pad)).collect();
        names.join(", ")
    } else {
        called(focus, cx, own)
    };
    let label = Text::NoteOnStep
        .with(name)
        .replace("{step}", &(step + 1).to_string());
    let info = || WidgetInfo::selected(egui::Role::Button, true, picked, &label);
    let (r, pressed) = pressable(ui, (rect, id(step)), &info);
    if r.has_focus() {
        let filter = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        let stroke = Stroke::new(2.0, colour(look.tokens.colours.focus));
        (ui.painter()).rect_stroke(rect.expand(1.0), NOTE, stroke, StrokeKind::Outside);
        let taken = |m: Modifiers, up: Key, down: Key| {
            ui.input_mut(|i| keys::take(i, m, up) as i32 - keys::take(i, m, down) as i32)
        };
        let up = taken(Modifiers::NONE, Key::ArrowUp, Key::ArrowDown);
        let octaves = taken(Modifiers::SHIFT, Key::ArrowUp, Key::ArrowDown);
        let on = taken(Modifiers::NONE, Key::ArrowRight, Key::ArrowLeft);
        let longer = taken(Modifiers::SHIFT, Key::ArrowRight, Key::ArrowLeft);
        let to = step.saturating_add_signed(on as isize);
        let to = to.min(focus.length().saturating_sub(1));
        let reach = play::reach(focus.track).unwrap_or(own..=own);
        let note = place.up(focus.track, own, up) + 12 * octaves;
        let note = note.clamp(*reach.start(), *reach.end());
        let mut moved = value.clone();
        if note != own {
            moved.note = Some(note);
        }
        if longer != 0 {
            let long = length(focus.track, value) + f64::from(longer) * SNAP;
            moved.length = Some(((long / SNAP).round() * SNAP).clamp(SNAP, LONGEST));
        }
        // A note does not step onto another.
        let free = to == step || focus.step(to).is_none();
        if (moved != *value || to != step) && free {
            let mut steps = focus.steps();
            steps[step] = None;
            steps[to] = Some(moved);
            hear(focus, &steps, to, None, &mut asks.actions);
            asks.actions.push(Action::Edit(Command::SetSteps {
                track: focus.track.seq,
                pattern: focus.pattern,
                steps,
            }));
            ui.memory_mut(|m| m.request_focus(id(to)));
        }
    }
    if pressed {
        asks.actions.push(Action::Select(Select::Unpick));
        if !picked {
            asks.actions.push(Action::Select(Select::Pick(step, true)));
        }
    }
}

/// The velocity lane: a stem a lit step, as high as it plays hard.
fn lane(
    ui: &Ui,
    (focus, place, steps): (&Focus, Place, &Steps),
    playing: Option<usize>,
    picks: Picks,
    look: &Look,
) {
    let c = &look.tokens.colours;
    let (layout, painter) = (&place.layout, ui.painter());
    painter.rect_filled(layout.lane, GLASS, colour(c.screen));
    let room = stems(layout.lane);
    for step in place.first..place.first + place.steps {
        let x = place.x(step as f64);
        if focus.pages.beat(step).is_some() {
            let line = Stroke::new(1.0, colour(c.led).gamma_multiply(BEAT_LINE));
            painter.vline(x + 0.5, layout.lane.y_range(), line);
        }
        let Some(value) = steps[step].as_ref().filter(|_| step < focus.length()) else {
            continue;
        };
        let head = pos2(
            x + HEAD_DOT + 4.0,
            egui::lerp(room.bottom()..=room.top(), value.velocity as f32),
        );
        let ink: Color32 = if playing == Some(step) {
            colour(mix(look.led, c.milk_50, 0.6))
        } else {
            colour(look.led)
        };
        let foot = layout.lane.bottom() - 2.0;
        painter.vline(head.x, head.y..=foot, Stroke::new(STEM, ink));
        painter.circle_filled(head, HEAD_DOT, ink);
        if picks.contains(step) {
            painter.circle_stroke(head, HEAD_DOT, Stroke::new(1.5, colour(c.milk_50)));
        }
    }
}

/// The lane's name is a key, on while the lane is tall: it makes it so
/// and small again.
fn lane_key(ui: &Ui, rect: Rect, state: &mut State, look: &Look) {
    let at = (rect, Id::unique("roll lane"));
    let face = Text::VelocityBox.name().to_uppercase();
    let says = (Text::VelocityLane, face.as_str());
    let r = black::switch(ui, at, says, (true, state.tall), look);
    let name = Text::VelocityLane.name();
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, state.tall, name));
    if r.clicked() {
        state.tall = !state.tall;
    }
}

/// The piano's octave between the keys that turn it and the rows: up on
/// top, down at the bottom.
fn octave(ui: &Ui, place: Place, state: &mut State, look: &Look) {
    let rect = place.layout.octave;
    let tall = (rect.height() - 2.0 * SPACE) / 3.0;
    let part = |n: f32| {
        let top = rect.top() + n * (tall + SPACE);
        Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), tall))
    };
    let id = Id::unique("roll octave");
    for (n, text, face, by) in [
        (0.0, Text::RollUp, "+", 12),
        (2.0, Text::RollDown, "−", -12),
    ] {
        let on = state.scrolls(by);
        let look = Look {
            ribbon: part(n),
            ..*look
        };
        if black::key(ui, (part(n), id.with(text)), (text, face), on, &look).clicked() {
            state.scroll(by);
        }
    }
    // MIDI's lowest C is C-1; tracks count from one.
    let first = if state.by_track() { 1 } else { -1 };
    let shown = ((place.piano + place.root) / 12 + first).to_string();
    let shadow = &look.tokens.shadows.screen;
    let (at, corners) = (part(1.0), dial::corners(look));
    paint::rounded_box(
        ui.painter(),
        at,
        corners,
        look.tokens.colours.screen,
        shadow,
    );
    bar::figures(ui.painter(), at, &shown, look);
    let r = ui.interact(at, id, Sense::hover());
    r.widget_info(|| {
        let mut info = WidgetInfo::labeled(egui::Role::Label, true, Text::RollOctave.name());
        info.current_text_value = Some(shown.clone());
        info
    });
}

/// The feet of the piano's keys.
const ROUND: CornerRadius = CornerRadius {
    nw: 0,
    ne: 0,
    sw: 3,
    se: 3,
};

/// A key's cap in `face`, faint when it sounds nothing: a black one lies on
/// the faint white of `under` then, and the line between the keys it covers
/// never shows through.
fn cap(painter: &Painter, rect: Rect, (dark, within): (bool, bool), (face, under): (Rgba, Rgba)) {
    if dark && !within {
        painter.rect_filled(rect, ROUND, colour(under));
    }
    let shadow: &[Layer] = if dark { &BLACK_SHADOW } else { &KEY_SHADOW };
    paint::rounded_box(&faded(painter, within), rect, ROUND, face, shadow);
}

/// The piano: two octaves from a C near the lowest row, a finger a note.
fn piano(
    ui: &Ui,
    (focus, keys, place): (&Focus, Keys, Place),
    cx: &Cx,
    look: &Look,
    asks: &mut Asks,
) {
    let c = &look.tokens.colours;
    // A faint white key, on the plate.
    let under = mix(c.recess, c.milk_100, 1.0 - PAST);
    let (whites, blacks): (Vec<i32>, Vec<i32>) = (0..place.layout.keys).partition(|&n| !black(n));
    for n in whites.into_iter().chain(blacks) {
        let (rect, note, dark) = (key_at(&place.layout, n), place.piano + n, black(n));
        let (within, struck) = keys.sounds(cx, note, look.led);
        let (face, ink) = caps(c, dark);
        let light = if dark { BLACK_LIGHT } else { SCALE_LIGHT };
        let face = match (struck, keys.scaled(place, note)) {
            (Some(led), _) => led,
            (_, Some(key)) => mix(face, look.led, light[usize::from(key)]),
            (_, None) => face,
        };
        let painter = &faded(ui.painter(), within);
        cap(ui.painter(), rect, (dark, within), (face, under));
        let name = keys.called(cx, note);
        // The right octave's names, clear of the black keys' feet.
        if n >= 12 {
            let foot = if dark { 0.0 } else { rect.height() * BLACK[1] };
            let at = rect.center_top() + vec2(0.0, foot + NAME_DOWN);
            let letter = play::letter(n);
            painter.text(
                at,
                Align2::CENTER_CENTER,
                letter,
                mono(CAPTION),
                colour(ink),
            );
        }
        if let Some(letter) = typing::letter(n) {
            let at = rect.left_bottom() + LETTER;
            let ink = colour(ink).gamma_multiply(LETTER_INK);
            painter.text(at, Align2::LEFT_BOTTOM, letter, mono(CAPTION), ink);
        }
        let id = Part::Piano.id().with(n);
        let label = Text::PianoKey.with(&name);
        let info = || WidgetInfo::labeled(egui::Role::Button, within, &label);
        if !within {
            ui.interact(rect, id, Sense::hover()).widget_info(info);
            continue;
        }
        let (r, pressed) = pressable(ui, (rect, id), &info);
        if r.has_focus() {
            let line = Stroke::new(2.0, colour(c.focus));
            (ui.painter()).rect_stroke(rect, ROUND, line, StrokeKind::Inside);
        }
        if pressed {
            asks.actions.push(match keys {
                Keys::Notes(_) => Action::Key {
                    finger: None,
                    notes: cx.modes.notes(focus.track, focus.scale, note),
                },
                Keys::Tracks(tracks) => match tracks.at(cx, note) {
                    Some(row) => Action::TapTrack(row.track.seq, None),
                    None => continue,
                },
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row's name keeps to its column: whole, by initials, then smaller.
    #[test]
    fn a_long_name_fits_its_column() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let fit = |name: &str, room: f32| fitted(ui.painter(), name, NAME, room);
            let wide = |name: &str| fit(name, f32::INFINITY).size().x;
            let shown = |name: &str, room: f32| fit(name, room).text().to_owned();
            assert_eq!(shown("Rim", wide("Rim")), "Rim");
            assert_eq!(shown("Closed Hat", wide("Closed Hat")), "Closed Hat");
            assert_eq!(shown("Closed Hat", wide("C.Hat")), "C.Hat");
            let small = fit("Cowbell", wide("Cowbell") * 0.9);
            assert_eq!(small.text(), "Cowbell");
            assert!(small.size().x <= wide("Cowbell") * 0.92);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn a_faint_black_key_hides_the_line_between_the_white_ones() {
        let rect = Rect::from_min_size(egui::pos2(10.0, 0.0), vec2(20.0, 40.0));
        for within in [false, true] {
            let ctx = egui::Context::default();
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let inks = (Rgba::hex(0x1313_14ff), Rgba::hex(0xfcfb_f9ff));
                cap(ui.painter(), rect, (true, within), inks);
            });
            output.textures_delta.clear();
            let solid = output.shapes.iter().any(|s| match &s.shape {
                egui::Shape::Rect(r) => r.rect == rect && r.fill.is_opaque(),
                _ => false,
            });
            assert!(solid, "within: {within}");
        }
    }
}
