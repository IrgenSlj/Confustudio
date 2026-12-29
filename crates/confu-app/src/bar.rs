//! The ribbon over the pads and the roll (S1), the same in both: the key
//! that folds to the scale, the song's key and scale, the focused track's
//! length and its bars, and the copy, paste and clear keys over the
//! function column. Paste shows only once something is copied; till then
//! the other two share its place. While a phrase was played that nothing
//! recorded, a key that writes it comes beside the dots.
//!
//! The step keys move the length by one, the preset keys to the next of
//! [`presets`]; Shift with any of them, or a held preset key, sets every
//! track's. The steps screen between them reads the length and is a
//! slider: dragged up or down it shows a new length and sets it when let
//! go, one edit, and the arrow and page keys and the wheel step it. The
//! dots are the track's bars: a finger on them, or the wheel over them,
//! shows another below. Which bar shows is the selection's, not the
//! song's.
//!
//! While steps are picked, lock boxes take the length's place: each shows
//! a lock of the step held or picked last and turns it on every picked
//! step that plays, as a slider like the steps screen.

use confu_session::{Clip, Session};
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

use crate::action::Action;
use crate::asks;
use crate::asks::Asks;
use crate::asks::HOLD_S;
use crate::asks::near;
use crate::dial::{self, Dial, arrows};
use crate::fonts;
use crate::functions;
use crate::keys;
use crate::locks::{self, Lock};
use crate::mode::Cx;
use crate::pads::{COLUMNS, Grid, KEY_SPACE};
use crate::pull::{self, State};
use crate::reach;
use crate::seq::{Focus, layer, mix};
use crate::tune;
use crate::wheel;

/// The longest a track plays.
const LONGEST: u32 = STEPS as u32;
/// Points of drag a step on the steps screen.
const DRAG_STEP: f32 = 8.0;

/// Around and between the bar's parts, as in the tray beside the pads.
const GAP: f32 = KEY_SPACE;
/// Widths: the fold key, the key's and the scale's screens, a preset key,
/// the steps screen, the capture key.
const FOLD: f32 = 56.0;
const KEY: f32 = 52.0;
const SCALE: f32 = 68.0;
const PRESET: f32 = 64.0;
const SCREEN: f32 = 72.0;
const CAPTURE: f32 = 76.0;
/// The bar's corners and a key's.
const BAR_CORNER: u8 = 8;
const KEY_CORNER: u8 = 5;
/// The least a label leaves free at each side of its key.
pub(crate) const BESIDE_LABEL: f32 = 6.0;
/// A label that has to fit its key is no smaller than this.
const SMALLEST: f32 = 7.0;
/// Between a key's LED and its label, at the most.
const LAMP_GAP: f32 = 6.0;
/// A step key's sign, larger than a label.
const SIGN: f32 = 24.0;

/// A key's lit edge on top and its shadow under it; a pressed key takes
/// this much of the LED, one that does nothing fades to this.
const KEY_SHADOW: [Layer; 2] = [
    layer(false, [0.0, 1.0], 0.0, 0.0, 0x00_00_00_88),
    layer(true, [0.0, 1.0], 0.0, 0.0, 0xff_ff_ff_14),
];
const PRESSED: f32 = 0.26;
pub(crate) const IDLE: f32 = 0.35;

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

/// Where the bar's parts lie: in a row from the left, the fold key, the key
/// and the scale, and the length's keys round the steps screen; the dots at
/// the pads' right edge; the tools over the function column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub bar: Rect,
    fold: Rect,
    key: Rect,
    scale: Rect,
    less: Rect,
    shorter: Rect,
    screen: Rect,
    longer: Rect,
    more: Rect,
    dots: Rect,
    /// A dot's width in them.
    dot: f32,
    /// Between the dots and the tools, while a phrase waits.
    capture: Option<Rect>,
    tools: Rect,
}

impl Layout {
    /// The parts in `grid`'s bar, with a dot for each of `bars`, four at the
    /// least, and room for the capture key if a phrase `waits`. Every key is as tall as the bar's
    /// inside, a finger's width at the least.
    pub fn of(grid: &Grid, bars: usize, waits: bool) -> Self {
        let row = grid.bar.shrink(GAP);
        let key = row.height();
        let mut x = row.left();
        let mut next = |width: f32| {
            let r = Rect::from_x_y_ranges(x..=x + width, row.y_range());
            x += width + GAP;
            r
        };
        let (fold, tonic, scale) = (next(FOLD), next(KEY), next(SCALE));
        let (less, shorter) = (next(PRESET), next(key));
        let (screen, longer, more) = (next(SCREEN), next(key), next(PRESET));
        let right = grid.pads[COLUMNS - 1].right();
        let capture = waits.then(|| Rect::from_x_y_ranges(right - CAPTURE..=right, row.y_range()));
        let end = capture.map_or(right, |r| r.left() - GAP);
        let bars = bars.max(4) as f32;
        let dot = key.min((end - more.right() - GAP) / bars);
        let dots = Rect::from_x_y_ranges(end - bars * dot..=end, row.y_range());
        let tools = Rect::from_x_y_ranges(grid.functions.x_range(), row.y_range());
        Self {
            bar: grid.bar,
            fold,
            key: tonic,
            scale,
            less,
            shorter,
            screen,
            longer,
            more,
            dots,
            dot,
            capture,
            tools,
        }
    }

    /// The `i`th of `n` tools, which share their place.
    fn tool(&self, i: usize, n: usize) -> Rect {
        let width = (self.tools.width() - (n - 1) as f32 * GAP) / n as f32;
        let left = self.tools.left() + i as f32 * (width + GAP);
        Rect::from_x_y_ranges(left..=left + width, self.tools.y_range())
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

/// What the bar shows.
pub(crate) struct Shown<'a> {
    /// The focused track with its LED.
    pub focus: Option<(&'a Focus<'a>, Rgba)>,
    /// The step whose locks the boxes read, and which.
    pub held: Option<(usize, &'a [Lock])>,
    /// The bar that plays.
    pub playing: Option<usize>,
    /// Notes show under it, for the scale to fold.
    pub notes: bool,
}

/// Draws the bar, its keys if a track is focused, and asks for what they
/// do; the boxes for the held step's locks while steps are picked; the dot
/// of the bar playing brighter.
pub(crate) fn show(ui: &Ui, grid: &Grid, cx: &Cx, shown: Shown<'_>, asks: &mut Asks) {
    let (session, tokens) = (cx.session, cx.tokens);
    let pages = session.selection().pages(session.project());
    let layout = Layout::of(grid, pages.count(STEPS), session.can_capture());
    let corners = CornerRadius::same(BAR_CORNER);
    let fill = tokens.colours.key_bar;
    paint::rounded_box(ui.painter(), layout.bar, corners, fill, &[]);
    let Some((focus, led)) = shown.focus else {
        return;
    };
    let look = Look { tokens, led };
    let picks = session.selection().picks();
    let at = (focus.scale, shown.notes);
    tune::fold(ui, layout.fold, at, cx.modes, &look, asks);
    let at = [layout.key, layout.scale];
    tune::dials(ui, at, session, cx.modes, &look, asks);

    let (held, playing) = (shown.held, shown.playing);
    match held.filter(|_| !picks.is_empty()) {
        Some((held, locks)) => boxes(ui, &layout, session, (focus, held, locks), &look, asks),
        None => length(ui, &layout, focus, &look, asks),
    }
    dots(ui, &layout, session, (focus, playing), &look, asks);

    if let Some(rect) = layout.capture {
        let face = Text::Capture.name().to_uppercase();
        let at = (rect, Id::unique("capture"));
        if key(ui, at, (Text::Capture, &face), true, &look).clicked() {
            asks.actions.push(Action::Capture);
        }
    }
    let paste = session
        .clip()
        .is_some_and(|clip| matches!(clip, Clip::Scene(_)) == cx.scene.is_some())
        .then_some((Text::Paste, Action::Paste));
    let tools = [
        Some((Text::Copy, Action::Copy)),
        paste,
        Some((Text::Clear, Action::Clear)),
    ];
    let n = tools.iter().flatten().count();
    for (i, (text, action)) in tools.into_iter().flatten().enumerate() {
        let face = text.name().to_uppercase();
        let at = (layout.tool(i, n), reach::key(text));
        let r = key(ui, at, (text, &face), true, &look);
        // The others write over steps.
        if text == Text::Copy {
            near(ui, &r);
        }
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
        let r = key(ui, (rect, id.with(text)), (text, face), to.is_some(), look);
        near(ui, &r);
        if let Some(every) = pressed(ui, &r)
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
        near(ui, &r);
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

/// A lock box: a dial of the held step's lock, which turns the picked
/// steps that play.
fn lock_box(
    ui: &Ui,
    at: (Rect, Id),
    session: &Session,
    (focus, held): (&Focus<'_>, usize),
    lock: Lock,
    look: &Look<'_>,
    asks: &mut Asks,
) {
    let (project, track) = (session.project(), focus.track);
    let step = focus.step(held);
    let (name, caption) = lock.text();
    let dial = Dial {
        name,
        caption,
        value: step.map(|s| lock.value(project, track, s)),
        range: lock.range(track),
        unit: drag_unit(lock),
        stride: lock.stride(),
        shown: &|v| lock.shown(track, v),
        dim: false,
    };
    let turn = |to: i32| {
        let picks = session.selection().picks();
        let at = (track, focus.pattern);
        locks::turn(project, at, (step?, picks.iter()), lock, to)
    };
    dial::show(ui, at, &dial, &turn, look, asks);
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
    at: (Rect, Id),
    label: (Text, &str),
    on: bool,
    look: &Look<'_>,
) -> Response {
    lamp_key(ui, at, label, on, None, look)
}

/// The LED on a key that is a switch: whether it is lit, and whether the
/// key is latched, all of it in the light.
pub(crate) struct Lamp {
    pub lit: bool,
    pub latched: bool,
}

/// [`key`] with a `lamp` left of its label.
pub(crate) fn lamp_key(
    ui: &Ui,
    (rect, id): (Rect, Id),
    (text, face): (Text, &str),
    on: bool,
    lamp: Option<Lamp>,
    look: &Look<'_>,
) -> Response {
    let sense = if on { Sense::click() } else { Sense::hover() };
    let r = asks::tip(ui.interact(rect, id, sense), text);
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, on, text.name()));
    cap(ui, &r, (rect, face), on, lamp, look);
    r
}

/// A dark key's cap for the press `r`, `face` on it, with a `lamp` left of
/// that: faded unless it is `on`.
pub(crate) fn cap(
    ui: &Ui,
    r: &Response,
    (rect, face): (Rect, &str),
    on: bool,
    lamp: Option<Lamp>,
    look: &Look<'_>,
) {
    let (c, s) = (&look.tokens.colours, &look.tokens.styles);
    let mut painter = ui.painter().clone();
    if !on {
        painter.multiply_opacity(IDLE);
    }
    let corners = CornerRadius::same(KEY_CORNER);
    let latched = lamp.as_ref().is_some_and(|l| l.latched);
    let fill = if latched || r.is_pointer_button_down_on() {
        mix(c.dark_key, look.led, PRESSED)
    } else {
        c.dark_key
    };
    if latched {
        paint::rounded_box(&painter, rect, corners, fill, &functions::latched(look.led));
    } else {
        paint::rounded_box(&painter, rect, corners, fill, &KEY_SHADOW);
    }
    let ink = colour(c.dark_key_ink);
    let family = FontFamily::Proportional;
    let label = if face.chars().count() == 1 {
        word(face, family, SIGN, 0.0, ink)
    } else {
        let set = |size| word(face, family.clone(), size, s.label_11.tracking, ink);
        // Words too wide for their key are set smaller, by half points: each
        // letter's width is rounded, so it is measured and not worked out.
        let room = rect.width() - 2.0 * BESIDE_LABEL;
        let mut size = s.label_11.size;
        while size > SMALLEST && painter.layout_job(set(size)).size().x > room {
            size -= 0.5;
        }
        set(size)
    };
    let mut at = rect;
    if let Some(l) = lamp {
        let led = functions::HALF_LED;
        let wide = painter.layout_job(label.clone()).size().x;
        let gap = ((rect.width() - led.x - wide) / 3.0).min(LAMP_GAP);
        let left = rect.center().x - (led.x + gap + wide) / 2.0;
        let lit = Rect::from_min_size(pos2(left, rect.center().y - led.y / 2.0), led);
        functions::lamp(&painter, lit, l.lit, look.led, look.tokens);
        at = Rect::from_x_y_ranges(lit.right() + gap..=lit.right() + gap + wide, rect.y_range());
    }
    centred(&painter, at, label, ink);
    ring(ui, r, corners, look);
}

/// The focus ring round `r` while the keys move it.
pub(crate) fn ring(ui: &Ui, r: &Response, corners: CornerRadius, look: &Look<'_>) {
    if r.has_focus() {
        let s = &look.tokens.sizes;
        let stroke = Stroke::new(s.stroke_bold, colour(look.tokens.colours.focus));
        ui.painter()
            .rect_stroke(r.rect, corners, stroke, StrokeKind::Outside);
    }
}

/// What a key that can be held does: some once a tap or Enter ends, or
/// once it is held long enough, and whether held.
pub(crate) fn pressed(ui: &Ui, r: &Response) -> Option<bool> {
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
    let r = asks::tip(r, Text::Steps);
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
        let by = asks::count(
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

    let text = shown.to_string();
    dial::face(ui.painter(), rect, (Text::Length, &text), look);
    ring(ui, &r, dial::corners(look), look);
}

/// A screen's corners: rounded like the device, most at the lower right.
pub(crate) fn screen_corners(edge: u8, step: u8) -> CornerRadius {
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
    let family = FontFamily::Name(fonts::DISPLAY.into());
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
    let strip = asks::tip(strip, Text::Bars);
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
        let (g, l) = (grid(), Layout::of(&grid(), 4, false));
        let keys = [
            l.fold,
            l.key,
            l.scale,
            l.less,
            l.shorter,
            l.screen,
            l.longer,
            l.more,
            l.dot(0),
            l.tool(0, 3),
        ];
        for key in keys {
            assert!(key.height() >= 48.0 && key.width() >= 48.0, "{key:?}");
            assert!(g.bar.contains_rect(key), "{key:?}");
        }
        assert!(l.more.right() < l.dots.left(), "the dots stand clear");
        assert_eq!(l.dots.right(), g.pads[COLUMNS - 1].right());
        for n in [2, 3] {
            assert_eq!(l.tool(0, n).left(), g.functions.left());
            assert!((l.tool(n - 1, n).right() - g.functions.right()).abs() < 0.01);
        }
        // The bar stands in line with the pads, its keys inside it as the
        // function keys are inside their tray.
        assert_eq!(g.bar.left(), g.pads[0].left());
        assert_eq!(l.fold.left(), g.bar.left() + GAP);
        assert_eq!(l.fold.top(), g.bar.top() + GAP);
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
