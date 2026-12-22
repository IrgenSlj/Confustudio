//! The bar over the pads (S1): the focused track's length and its bars,
//! and the copy, paste and clear keys over the function column.
//!
//! The step keys move the length by one, the preset keys to the next of
//! [`presets`]; Shift with any of them, or a held preset key, sets every
//! track's. The steps screen between them reads the length and is a
//! slider: dragged up or down it shows a new length and sets it when let
//! go, one edit, and the arrow and page keys and the wheel step it. The
//! dots are the track's bars: a finger on them, or the wheel over them,
//! shows another on the pads. Which bar shows is the selection's, not
//! the song's.
//!
//! While steps are picked, lock boxes take the length's place: each shows
//! a lock of the step held or picked last and turns it on every picked
//! step that plays, as a slider like the steps screen.

use confu_session::Session;
use confu_song::{Command, Pages, STEPS};
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Layer, Rgba, Tokens};
use egui::accesskit::{self, ActionData};
use egui::epaint::{CornerRadius, StrokeKind};
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Color32, EventFilter, FontFamily, FontId, Id, InputState, Key, Modifiers, Painter, Rect,
    Response, Sense, Stroke, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use std::time::Duration;

use crate::app::Action;
use crate::keys;
use crate::locks::{self, Lock};
use crate::pads::{COLUMNS, Grid, KEY_SPACE};
use crate::pull::{self, State};
use crate::seq::{Focus, layer, mix};
use crate::view::{self, Asks};
use crate::wheel;

/// The longest a track plays.
const LONGEST: u32 = STEPS as u32;
/// A preset key held this long sets every track's length, and the gear
/// held this long opens the stats.
pub(crate) const HOLD_S: f64 = 0.5;
/// Points of drag a step on the steps screen.
const DRAG_STEP: f32 = 8.0;

/// The height of a lock box's caption, and the caption's size.
const BOX_CAPTION: f32 = 13.0;
const BOX_CAPTION_SIZE: f32 = 10.0;

/// Around and between the bar's parts, as in the tray beside the pads.
const GAP: f32 = KEY_SPACE;
/// Inside a step box: its caption under the top, its figures from the sides.
const BOX_INSIDE: Vec2 = vec2(5.0, 4.0);
/// Widths: the caption, a preset key, the steps screen.
const CAPTION: f32 = 60.0;
const PRESET: f32 = 64.0;
const SCREEN: f32 = 72.0;
/// The bar's corners and a key's.
const BAR_CORNER: u8 = 8;
const KEY_CORNER: u8 = 5;
/// A step key's sign, larger than a label.
const SIGN: f32 = 24.0;

/// A key's lit edge on top and its shadow under it; a pressed key takes
/// this much of the LED, one that does nothing fades to this.
const KEY_SHADOW: [Layer; 2] = [
    layer(false, [0.0, 1.0], 0.0, 0.0, 0x00_00_00_88),
    layer(true, [0.0, 1.0], 0.0, 0.0, 0xff_ff_ff_14),
];
const PRESSED: f32 = 0.26;
const IDLE: f32 = 0.35;

/// The steps screen's figures glow: their LED copies this far around
/// them, at this opacity.
const GLOW: f32 = 1.5;
const GLOW_OPACITY: f32 = 0.35;

/// A dot's size; a bar past the length is a hole, a bar within it the LED
/// over [`DOT_GROUND`], the shown bar the LED itself, glowing.
const DOT: f32 = 20.0;
const HOLE: Rgba = Rgba::hex(0x0d_0d_0e_ff);
const HOLE_SHADOW: [Layer; 2] = [
    layer(false, [0.0, 1.0], 0.0, 0.0, 0xff_ff_ff_1c),
    layer(true, [0.0, 2.0], 3.0, 0.0, 0x00_00_00_ff),
];
const DOT_GROUND: Rgba = Rgba::hex(0x1a_1a_1a_ff);
const DOT_LIT: f32 = 0.45;
/// The bar playing, when another shows, is brighter.
const DOT_PLAYING: f32 = 0.7;
const DOT_GLOW: f32 = 10.0;
const DOT_SHEEN: Layer = layer(true, [0.0, 1.0], 1.0, 0.0, 0xff_ff_ff_80);

/// Where the bar's parts lie: in a row from the left, the caption, the
/// length's keys round the steps screen; the dots at the pads' right
/// edge; the tools over the function column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub bar: Rect,
    caption: Rect,
    less: Rect,
    shorter: Rect,
    screen: Rect,
    longer: Rect,
    more: Rect,
    dots: Rect,
    /// A dot's width in them.
    dot: f32,
    tools: [Rect; 3],
}

impl Layout {
    /// The parts in `grid`'s bar, with a dot for each of `bars`, four at the
    /// least. Every key is as tall as the bar's
    /// inside, a finger's width at the least.
    pub fn of(grid: &Grid, bars: usize) -> Self {
        let row = grid.bar.shrink(GAP);
        let key = row.height();
        let mut x = row.left();
        let mut next = |width: f32| {
            let r = Rect::from_x_y_ranges(x..=x + width, row.y_range());
            x += width + GAP;
            r
        };
        let (caption, less, shorter) = (next(CAPTION), next(PRESET), next(key));
        let (screen, longer, more) = (next(SCREEN), next(key), next(PRESET));
        let end = grid.pads[COLUMNS - 1].right();
        let bars = bars.max(4) as f32;
        let dot = key.min((end - more.right() - GAP) / bars);
        let dots = Rect::from_x_y_ranges(end - bars * dot..=end, row.y_range());
        let column = grid.functions.x_range();
        let width = (column.span() - 2.0 * GAP) / 3.0;
        let tools = core::array::from_fn(|i| {
            let left = column.min + i as f32 * (width + GAP);
            Rect::from_x_y_ranges(left..=left + width, row.y_range())
        });
        Self {
            bar: grid.bar,
            caption,
            less,
            shorter,
            screen,
            longer,
            more,
            dots,
            dot,
            tools,
        }
    }

    /// The `i`th bar's dot, where it takes a finger.
    fn dot(&self, i: usize) -> Rect {
        Rect::from_min_size(
            self.dots.min + vec2(i as f32 * self.dot, 0.0),
            vec2(self.dot, self.dots.height()),
        )
    }
}

/// The edit that sets the focused track's length, or every track's, in
/// the pattern in focus: one track's alone, so a wheel's turn can hold
/// it. None with no track.
pub fn lengths(session: &Session, length: u32, every: bool) -> Option<Command> {
    let selection = session.selection();
    let (focused, pattern) = (selection.track()?, selection.pattern());
    let tracks = (session.project().tracks().iter())
        .map(|t| t.seq)
        .filter(|&t| every || t == focused);
    let mut edits: Vec<Command> = tracks
        .map(|track| Command::SetLength {
            track,
            pattern,
            length,
        })
        .collect();
    match edits.len() {
        1 => edits.pop(),
        _ => Some(Command::Batch(edits)),
    }
}

/// The preset below `length`, and the one above: 4 steps, then one, two and
/// four bars, as many as fit.
fn presets(length: u32, pages: Pages) -> (Option<u32>, Option<u32>) {
    let bars = |n: usize| n.min(STEPS / pages.bar()) * pages.bar();
    let presets = [4, bars(1), bars(2), bars(4)].map(|steps| steps as u32);
    let less = presets.iter().rev().find(|&&p| p < length).copied();
    let more = presets.iter().find(|&&p| p > length).copied();
    (less, more)
}

/// `length` moved `by` steps, within a track's reach.
fn moved(length: u32, by: i32) -> u32 {
    let to = i64::from(length) + i64::from(by);
    u32::try_from(to.clamp(1, i64::from(LONGEST))).unwrap_or(1)
}

/// What the bar draws with: its tokens and the track's LED.
pub(crate) struct Look<'a> {
    pub(crate) tokens: &'a Tokens,
    pub(crate) led: Rgba,
}

/// What the bar shows: the focused track with its LED, the step whose
/// locks the boxes read and which, and the bar that plays.
type Shown<'a> = (
    Option<(&'a Focus<'a>, Rgba)>,
    Option<(usize, &'a [Lock])>,
    Option<usize>,
);

/// Draws the bar, its keys for `focus` if a track is focused, and asks for
/// what they do; the boxes for `held`'s locks while steps are picked; the
/// dot of the bar `playing` brighter.
pub fn show(
    ui: &Ui,
    grid: &Grid,
    session: &Session,
    (focus, held, playing): Shown<'_>,
    tokens: &Tokens,
    asks: &mut Asks,
) {
    let pages = session.selection().pages(session.project());
    let layout = Layout::of(grid, pages.count(STEPS));
    let c = &tokens.colours;
    let corners = CornerRadius::same(BAR_CORNER);
    paint::rounded_box(ui.painter(), layout.bar, corners, c.key_bar, &[]);
    let Some((focus, led)) = focus else {
        return;
    };
    let look = Look { tokens, led };
    let label = &tokens.styles.label_11;
    let picks = session.selection().picks();
    let caption = match (held, picks.iter().count()) {
        (None, _) | (_, 0) => Text::Length.name().to_owned(),
        (Some((step, _)), 1) => Text::StepPicked.with(step + 1),
        (Some(_), n) => Text::StepsPicked.with(n),
    };
    let caption = caption.to_uppercase();
    let ink = colour(c.dark_key_ink);
    let painter = ui.painter();
    let job = word(
        &caption,
        FontFamily::Proportional,
        label.size,
        label.tracking,
        ink,
    );
    let galley = painter.layout_job(job);
    let at = pos2(
        layout.caption.left(),
        layout.caption.center().y - galley.size().y / 2.0,
    );
    painter.galley(at, galley, ink);

    match held.filter(|_| !picks.is_empty()) {
        Some((held, locks)) => boxes(ui, &layout, session, (focus, held, locks), &look, asks),
        None => length(ui, &layout, focus, &look, asks),
    }
    dots(ui, &layout, session, (focus, playing), &look, asks);

    let tools = [
        (Text::Copy, Action::Copy, true),
        (Text::Paste, Action::Paste, session.clip().is_some()),
        (Text::Clear, Action::Clear, true),
    ];
    for ((text, action, enabled), rect) in tools.into_iter().zip(layout.tools) {
        let face = text.name().to_uppercase();
        let r = key(
            ui,
            (rect, Id::unique("tools").with(text)),
            (text, &face),
            enabled,
            &look,
        );
        if r.clicked() {
            asks.actions.push(action);
        }
    }
}

/// The length's keys round the steps screen.
fn length(ui: &Ui, layout: &Layout, focus: &Focus<'_>, look: &Look<'_>, asks: &mut Asks) {
    let length = focus.length() as u32;
    let shift = ui.input(|i| i.modifiers.shift);
    let id = Id::unique("length");
    let (less, more) = presets(length, focus.pages);
    let presets = [
        (layout.less, Text::LengthShorter, "‹ BAR", less),
        (layout.more, Text::LengthLonger, "BAR ›", more),
    ];
    for (rect, text, face, to) in presets {
        if let Some(every) = preset(ui, (rect, id.with(text)), (text, face), to.is_some(), look)
            && let Some(to) = to
        {
            asks.actions.push(Action::Length {
                length: to,
                every: every || shift,
                turn: None,
            });
        }
    }
    let steps = [
        (layout.shorter, Text::StepShorter, "−", -1),
        (layout.longer, Text::StepLonger, "+", 1),
    ];
    for (rect, text, face, by) in steps {
        let to = moved(length, by);
        let r = key(ui, (rect, id.with(text)), (text, face), to != length, look);
        if r.clicked() {
            asks.actions.push(Action::Length {
                length: to,
                every: shift,
                turn: None,
            });
        }
    }
    screen(
        ui,
        (layout.screen, id.with(Text::Steps)),
        (length, focus.pages.bar()),
        look,
        asks,
    );
}

/// The boxes over the length's place, one for each of `locks`, showing
/// `held`'s.
fn boxes(
    ui: &Ui,
    layout: &Layout,
    session: &Session,
    (focus, held, locks): (&Focus<'_>, usize, &[Lock]),
    look: &Look<'_>,
    asks: &mut Asks,
) {
    let (left, right) = (layout.less.left(), layout.more.right());
    let n = locks.len() as f32;
    let width = (right - left - GAP * (n - 1.0)) / n;
    let id = Id::unique("locks");
    for (i, &lock) in locks.iter().enumerate() {
        let x = left + i as f32 * (width + GAP);
        let rect = Rect::from_x_y_ranges(x..=x + width, layout.screen.y_range());
        let at = (rect, id.with(lock));
        lock_box(ui, at, session, (focus, held), lock, look, asks);
    }
}

/// Points of drag on a lock box that turn it a unit.
fn drag_unit(lock: Lock) -> f32 {
    match lock {
        Lock::Note | Lock::Pitch => 8.0,
        Lock::Velocity | Lock::Chance => 2.0,
        Lock::Micro => 3.0,
        Lock::Condition | Lock::Ratchet | Lock::Length | Lock::Chord => 14.0,
    }
}

/// A lock box: the held step's lock on a screen under its caption, and a
/// slider. Dragged up or down it turns the picked steps live, one
/// gesture; the wheel, the arrows (with Shift, by a stride) and assistive
/// tools turn them an edit at a time. Faded, showing dashes, while the
/// held step is dark.
fn lock_box(
    ui: &Ui,
    (rect, id): (Rect, Id),
    session: &Session,
    (focus, held): (&Focus<'_>, usize),
    lock: Lock,
    look: &Look<'_>,
    asks: &mut Asks,
) {
    let (project, track) = (session.project(), focus.track);
    let step = focus.step(held);
    let value = step.map(|s| lock.value(project, track, s));
    let (name, caption) = lock.text();
    let sense = if value.is_some() {
        Sense::drag()
    } else {
        Sense::hover()
    };
    let r = view::tip(ui.interact(rect, id, sense), name);
    let range = lock.range(track);
    let within = |v: i32| v.clamp(*range.start(), *range.end());
    if let (Some(step), Some(value)) = (step, value) {
        let turn = |to: i32| {
            let picks = session.selection().picks();
            let at = (track, focus.pattern);
            locks::turn(project, at, (step, picks.iter()), lock, to)
        };
        let pull = pull::of(ui, &r);
        if let Some(pull) = pull {
            if pull.began {
                ui.data_mut(|d| d.insert_temp(id, value));
            }
            let from: i32 = ui.data(|d| d.get_temp(id)).unwrap_or(value);
            let by = locks::quickened(-pull.gone.y) / drag_unit(lock);
            let key = r.id.value();
            let step = turn(within(from + by.round() as i32));
            asks.actions.extend(match pull.state {
                State::Cancelled => None,
                _ => step.map(|command| Action::Stroke { key, command }),
            });
            asks.actions.extend(match pull.state {
                State::Held => None,
                State::Dropped => Some(Action::StrokeEnd(key)),
                State::Cancelled => Some(Action::StrokeCancel(key)),
            });
        }
        let turned = wheel::steps(ui, &r);
        if turned != 0
            && pull.is_none()
            && let Some(command) = turn(within(value + turned))
        {
            asks.actions.push(Action::Turn {
                id: r.id.value(),
                command,
            });
        }
        let mut by = 0;
        if r.has_focus() {
            let filter = EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..EventFilter::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
            // Shift first: a plain key takes Shift with it.
            by += ui.input_mut(|i| {
                arrows(i, Modifiers::SHIFT) * lock.stride() + arrows(i, Modifiers::NONE)
            });
        }
        let set = ui.input(|i| {
            let asked = |action| i.num_accesskit_action_requests(r.id, action);
            by += view::count(
                asked(accesskit::Action::Increment),
                asked(accesskit::Action::Decrement),
            );
            (i.accesskit_action_requests(r.id, accesskit::Action::SetValue))
                .filter_map(|request| match request.data {
                    Some(ActionData::NumericValue(v)) => Some(v.round() as i32),
                    _ => None,
                })
                .last()
        });
        let to = set.or((by != 0).then_some(value + by)).map(within);
        if let Some(command) = to.and_then(turn) {
            asks.actions.push(Action::Edit(command));
        }
    }

    let shown = value.map(|v| lock.shown(track, v));
    let info = f64::from(value.unwrap_or(0));
    r.widget_info(|| WidgetInfo::slider(value.is_some(), info, name.name()));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_min_numeric_value(f64::from(*range.start()));
        node.set_max_numeric_value(f64::from(*range.end()));
        node.set_numeric_value_step(1.0);
        if let (Some(value), Some((_, spoken))) = (value, &shown) {
            node.set_value(spoken.as_str());
            node.add_action(accesskit::Action::SetValue);
            if value < *range.end() {
                node.add_action(accesskit::Action::Increment);
            }
            if value > *range.start() {
                node.add_action(accesskit::Action::Decrement);
            }
        }
    });

    let (c, s) = (&look.tokens.colours, &look.tokens.sizes);
    let corners = screen_corners(s.radius_edge as u8, s.radius_step as u8);
    let mut painter = ui.painter().clone();
    if value.is_none() {
        painter.multiply_opacity(IDLE);
    }
    paint::rounded_box(
        &painter,
        rect,
        corners,
        c.screen,
        &look.tokens.shadows.screen,
    );
    let family = FontFamily::Name(view::DISPLAY.into());
    let display = &look.tokens.styles.display_28;
    let ink = colour(c.screen_ink);
    let top = rect.top() + BOX_INSIDE.y;
    let band = Rect::from_x_y_ranges(rect.x_range(), top..=top + BOX_CAPTION);
    let words = caption.name().to_uppercase();
    let job = word(&words, family, BOX_CAPTION_SIZE, display.tracking, ink);
    centred(&painter, band, job, ink);
    let figure = Rect::from_x_y_ranges(rect.x_range(), band.bottom()..=rect.bottom());
    let text = shown.map_or_else(|| "--".to_owned(), |(text, _)| text);
    figures(
        &painter,
        figure.shrink2(vec2(BOX_INSIDE.x, 0.0)),
        &text,
        look,
    );
    ring(ui, &r, corners, look);
}

/// `text` set in `family` at `size`, spaced by `tracking` of it.
pub(crate) fn word(
    text: &str,
    family: FontFamily,
    size: f32,
    tracking: f32,
    ink: Color32,
) -> LayoutJob {
    LayoutJob::single_section(
        text.to_owned(),
        TextFormat {
            font_id: FontId::new(size, family),
            extra_letter_spacing: tracking * size,
            color: ink,
            ..TextFormat::default()
        },
    )
}

/// Paints `job` centred in `rect`: the spacing after its last letter
/// does not count.
pub(crate) fn centred(painter: &Painter, rect: Rect, job: LayoutJob, ink: Color32) {
    let trail = job
        .sections
        .first()
        .map_or(0.0, |s| s.format.extra_letter_spacing);
    let galley = painter.layout_job(job);
    let at = rect.center() - (galley.size() - vec2(trail, 0.0)) / 2.0;
    painter.galley(at, galley, ink);
}

/// A dark key on the bar named `text`, showing `face`: lit by the LED
/// while pressed, faded while it does nothing.
pub(crate) fn key(
    ui: &Ui,
    (rect, id): (Rect, Id),
    (text, face): (Text, &str),
    on: bool,
    look: &Look<'_>,
) -> Response {
    let sense = if on { Sense::click() } else { Sense::hover() };
    let r = view::tip(ui.interact(rect, id, sense), text);
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, on, text.name()));
    let (c, s) = (&look.tokens.colours, &look.tokens.styles);
    let mut painter = ui.painter().clone();
    if !on {
        painter.multiply_opacity(IDLE);
    }
    let pressed = r.is_pointer_button_down_on();
    let fill = if pressed {
        mix(c.dark_key, look.led, PRESSED)
    } else {
        c.dark_key
    };
    let corners = CornerRadius::same(KEY_CORNER);
    paint::rounded_box(&painter, rect, corners, fill, &KEY_SHADOW);
    let ink = colour(c.dark_key_ink);
    let job = if face.chars().count() == 1 {
        word(face, FontFamily::Proportional, SIGN, 0.0, ink)
    } else {
        word(
            face,
            FontFamily::Proportional,
            s.label_11.size,
            s.label_11.tracking,
            ink,
        )
    };
    centred(&painter, rect, job, ink);
    ring(ui, &r, corners, look);
    r
}

/// The focus ring round `r` while the keys move it.
fn ring(ui: &Ui, r: &Response, corners: CornerRadius, look: &Look<'_>) {
    if r.has_focus() {
        let s = &look.tokens.sizes;
        let stroke = Stroke::new(s.stroke_bold, colour(look.tokens.colours.focus));
        ui.painter()
            .rect_stroke(r.rect, corners, stroke, StrokeKind::Outside);
    }
}

/// A preset key: a tap or Enter asks for its preset on this track, a
/// hold, once, on every track. Returns whether every track.
fn preset(ui: &Ui, at: (Rect, Id), face: (Text, &str), on: bool, look: &Look<'_>) -> Option<bool> {
    let r = key(ui, at, face, on, look);
    let held: bool = ui.data(|d| d.get_temp(r.id)).unwrap_or(false);
    let down = r.is_pointer_button_down_on();
    if held && !down {
        ui.data_mut(|d| d.remove::<bool>(r.id));
    }
    // The click that ends a hold was the hold's.
    if held {
        return None;
    }
    if down {
        let since = ui.input(|i| i.pointer.press_start_time().map(|t| i.time - t));
        let since = since.unwrap_or(0.0);
        if since >= HOLD_S {
            ui.data_mut(|d| d.insert_temp(r.id, true));
            return Some(true);
        }
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(HOLD_S - since));
    }
    r.clicked().then_some(false)
}

/// The steps screen: the length in the display face, a slider for keys,
/// drags and assistive tools.
fn screen(
    ui: &Ui,
    (rect, id): (Rect, Id),
    (length, bar): (u32, usize),
    look: &Look<'_>,
    asks: &mut Asks,
) {
    let r = ui.interact(rect, id, Sense::drag());
    let r = view::tip(r, Text::Steps);
    let shift = ui.input(|i| i.modifiers.shift);
    // A drag shows where it would set the length; letting go sets it.
    let pull = pull::of(ui, &r);
    let shown = (pull.filter(|p| p.state != State::Cancelled)).map_or(length, |p| {
        moved(length, (-p.gone.y / DRAG_STEP).round() as i32)
    });
    if shown != length && pull.is_some_and(|p| p.state == State::Dropped) {
        asks.actions.push(Action::Length {
            length: shown,
            every: shift,
            turn: None,
        });
    }

    let mut to = Vec::new();
    if r.has_focus() {
        let filter = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        // Shift first: a plain key takes Shift with it.
        let (every, one) = ui.input_mut(|i| {
            (
                keyed(i, Modifiers::SHIFT, bar as i32),
                keyed(i, Modifiers::NONE, bar as i32),
            )
        });
        to.extend(
            [(every, true), (one, false)]
                .into_iter()
                .filter(|k| k.0 != 0)
                .map(|(by, every)| (moved(length, by), every)),
        );
    }
    let set = ui.input(|i| {
        let asked = |action| i.num_accesskit_action_requests(r.id, action);
        let by = view::count(
            asked(accesskit::Action::Increment),
            asked(accesskit::Action::Decrement),
        );
        let value = (i.accesskit_action_requests(r.id, accesskit::Action::SetValue))
            .filter_map(|request| match request.data {
                Some(ActionData::NumericValue(v)) => Some(v),
                _ => None,
            })
            .last();
        let value = value.map(|v| v.round().clamp(1.0, f64::from(LONGEST)) as u32);
        value.or((by != 0).then(|| moved(length, by)))
    });
    to.extend(set.map(|length| (length, false)));
    for (length, every) in to {
        asks.actions.push(Action::Length {
            length,
            every,
            turn: None,
        });
    }
    // The wheel steps the focused track's, a turn at a time.
    let turned = wheel::steps(ui, &r);
    if turned != 0 && pull.is_none() {
        asks.actions.push(Action::Length {
            length: moved(length, turned),
            every: false,
            turn: Some(r.id.value()),
        });
    }

    r.widget_info(|| WidgetInfo::slider(true, f64::from(shown), Text::Steps.name()));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_min_numeric_value(1.0);
        node.set_max_numeric_value(f64::from(LONGEST));
        node.set_numeric_value_step(1.0);
        node.add_action(accesskit::Action::SetValue);
        if length < LONGEST {
            node.add_action(accesskit::Action::Increment);
        }
        if length > 1 {
            node.add_action(accesskit::Action::Decrement);
        }
    });

    let (c, s) = (&look.tokens.colours, &look.tokens.sizes);
    let corners = screen_corners(s.radius_edge as u8, s.radius_step as u8);
    let painter = ui.painter();
    paint::rounded_box(
        painter,
        rect,
        corners,
        c.screen,
        &look.tokens.shadows.screen,
    );
    figures(painter, rect, &shown.to_string(), look);
    ring(ui, &r, corners, look);
}

/// A screen's corners: rounded like the device, most at the lower right.
fn screen_corners(edge: u8, step: u8) -> CornerRadius {
    CornerRadius {
        nw: edge,
        ne: edge,
        sw: edge,
        se: step,
    }
}

/// `text` in the display face, glowing in the LED, centred in `rect`:
/// smaller than its size if it would not fit across.
pub(crate) fn figures(painter: &Painter, rect: Rect, text: &str, look: &Look<'_>) {
    let display = &look.tokens.styles.display_28;
    let family = FontFamily::Name(view::DISPLAY.into());
    let ink = colour(look.tokens.colours.screen_ink);
    let wide = (painter.layout_job(word(
        text,
        family.clone(),
        display.size,
        display.tracking,
        ink,
    )))
    .size()
    .x;
    let size = display.size * (rect.width() / wide).min(1.0);
    let glow = colour(look.led).gamma_multiply(GLOW_OPACITY);
    for d in [
        vec2(-GLOW, 0.0),
        vec2(GLOW, 0.0),
        vec2(0.0, -GLOW),
        vec2(0.0, GLOW),
    ] {
        let job = word(text, family.clone(), size, display.tracking, glow);
        centred(painter, rect.translate(d), job, glow);
    }
    centred(
        painter,
        rect,
        word(text, family, size, display.tracking, ink),
        ink,
    );
}

/// Steps the focused screen's keys move the length with `modifiers`: the
/// arrows one, the page keys a `bar`.
fn keyed(i: &mut InputState, modifiers: Modifiers, bar: i32) -> i32 {
    let mut n = |key| i32::try_from(keys::take(i, modifiers, key)).unwrap_or(0);
    let pages = n(Key::PageUp) - n(Key::PageDown);
    arrows(i, modifiers) + pages * bar
}

/// Units the arrows with `modifiers` turn a focused slider: up and right
/// one more, down and left one less.
fn arrows(i: &mut InputState, modifiers: Modifiers) -> i32 {
    let mut n = |key| i32::try_from(keys::take(i, modifiers, key)).unwrap_or(0);
    let up = n(Key::ArrowUp) + n(Key::ArrowRight);
    let down = n(Key::ArrowDown) + n(Key::ArrowLeft);
    up - down
}

/// The bars' dots. A press on them, and each place it slides to, shows
/// the bar under it; the wheel over them steps through the bars. Each dot
/// is a key for the keyboard and assistive tools.
fn dots(
    ui: &Ui,
    layout: &Layout,
    session: &Session,
    (focus, playing): (&Focus<'_>, Option<usize>),
    look: &Look<'_>,
    asks: &mut Asks,
) {
    let pages = focus.pages;
    let bars = pages.count(focus.length());
    let shown = session.selection().bar();
    let id = Id::unique("bars");
    let strip = ui.interact(layout.dots, id, Sense::CLICK | Sense::DRAG);
    strip.widget_info(|| WidgetInfo::labeled(egui::Role::Group, true, Text::Bars.name()));
    let strip = view::tip(strip, Text::Bars);
    let mut to = None;
    if let Some(pull) = pull::of(ui, &strip) {
        let i = ((pull.at.x - layout.dots.left()) / layout.dot).floor();
        to = Some((i.max(0.0) as usize).min(bars - 1));
    }
    let by = wheel::pages(ui, &strip);
    if by != 0 {
        to = Some(shown.saturating_add_signed(by as isize).min(bars - 1));
    }
    let (c, s) = (&look.tokens.colours, &look.tokens.sizes);
    for i in 0..pages.count(STEPS) {
        let rect = layout.dot(i);
        let within = i < bars;
        let sense = if within {
            Sense::focusable_noninteractive()
        } else {
            Sense::hover()
        };
        let r = ui.interact(rect, id.with(i), sense);
        let label = Text::Bar.with(pages.name(i));
        r.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, within, i == shown, &label));
        let mut asked = 0;
        if within {
            ui.ctx()
                .accesskit_node_builder(r.id, |node| node.add_action(accesskit::Action::Click));
            asked += ui.input(|i| i.num_accesskit_action_requests(r.id, accesskit::Action::Click));
            if r.has_focus() {
                asked += ui.input_mut(keys::presses);
            }
        }
        if asked > 0 {
            to = Some(i);
        }
        let dot = Rect::from_center_size(rect.center(), Vec2::splat(DOT));
        let round = CornerRadius::same((DOT / 2.0) as u8);
        let glow = Layer {
            inset: false,
            offset: [0.0, 0.0],
            blur: DOT_GLOW,
            spread: 0.0,
            colour: look.led,
        };
        let painter = ui.painter();
        match (within, i == shown) {
            (false, _) => paint::rounded_box(painter, dot, round, HOLE, &HOLE_SHADOW),
            (true, false) => {
                let share = if playing == Some(i) {
                    DOT_PLAYING
                } else {
                    DOT_LIT
                };
                let lit = mix(DOT_GROUND, look.led, share);
                paint::rounded_box(painter, dot, round, lit, &[]);
            }
            (true, true) => paint::rounded_box(painter, dot, round, look.led, &[glow, DOT_SHEEN]),
        }
        if r.has_focus() {
            let stroke = Stroke::new(s.stroke_bold, colour(c.focus));
            painter.circle_stroke(dot.center(), DOT / 2.0 + s.stroke_bold * 2.0, stroke);
        }
    }
    if let Some(bar) = to.filter(|&bar| bar != shown) {
        asks.actions
            .push(Action::Select(confu_session::Select::Bar(bar)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> Grid {
        Grid::of(Rect::from_min_size(pos2(26.0, 612.0), vec2(928.0, 602.0)))
    }

    #[test]
    fn the_bar_keeps_every_key_a_finger_wide_and_its_parts_apart() {
        let (g, l) = (grid(), Layout::of(&grid(), 4));
        let keys = [
            l.less,
            l.shorter,
            l.screen,
            l.longer,
            l.more,
            l.dot(0),
            l.tools[0],
        ];
        for key in keys {
            assert!(key.height() >= 48.0 && key.width() >= 48.0, "{key:?}");
            assert!(g.bar.contains_rect(key), "{key:?}");
        }
        assert!(l.more.right() < l.dots.left(), "the dots stand clear");
        assert_eq!(l.dots.right(), g.pads[COLUMNS - 1].right());
        assert_eq!(l.tools[0].left(), g.functions.left());
        assert!((l.tools[2].right() - g.functions.right()).abs() < 0.01);
        // The bar stands in line with the pads, its keys inside it as the
        // function keys are inside their tray.
        assert_eq!(g.bar.left(), g.pads[0].left());
        assert_eq!(l.caption.left(), g.bar.left() + GAP);
        assert_eq!(l.caption.top(), g.bar.top() + GAP);
    }

    #[test]
    fn the_presets_and_steps_stay_within_a_tracks_reach() {
        let presets = |length| presets(length, Pages::default());
        assert_eq!(presets(16), (Some(4), Some(32)));
        assert_eq!(presets(20), (Some(16), Some(32)));
        assert_eq!(presets(4), (None, Some(16)));
        assert_eq!(presets(64), (Some(32), None));
        assert_eq!(presets(1), (None, Some(4)));
        assert_eq!(moved(1, -1), 1);
        assert_eq!(moved(64, 16), 64);
        assert_eq!(moved(60, -16), 44);
    }
}
