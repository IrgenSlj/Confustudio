//! The bar over the pads (S1): the focused track's length and its bars,
//! and the copy, paste and clear keys over the function column.
//!
//! The step keys move the length by one, the preset keys to the next of
//! [`PRESETS`]; Shift with any of them, or a held preset key, sets every
//! track's. The steps screen between them reads the length and is a
//! slider: dragged up or down it shows a new length and sets it when let
//! go, one edit, and the arrow and page keys step it. The dots are the
//! track's bars: a finger on them, or the wheel over them, shows another
//! on the pads. Which bar shows is the selection's, not the song's.

use confu_session::Session;
use confu_song::{BAR_STEPS, Command, STEPS};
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
use crate::pads::{COLUMNS, Grid};
use crate::seq::{Focus, layer, mix};
use crate::view::{self, Asks};

/// Lengths the preset keys step through.
const PRESETS: [u32; 4] = [4, 16, 32, 64];
/// The longest a track plays, and the bars that make it: a dot each.
const LONGEST: u32 = STEPS as u32;
const BARS: usize = STEPS / BAR_STEPS;
/// A preset key held this long sets every track's length.
const HOLD_S: f64 = 0.5;
/// Points of drag a step on the steps screen, and of wheel a bar.
const DRAG_STEP: f32 = 8.0;
const WHEEL_BAR: f32 = 40.0;

/// Inside the bar, at the sides and above and below; between its parts.
const INSIDE: Vec2 = vec2(5.0, 4.0);
const GAP: f32 = 6.0;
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
    tools: [Rect; 3],
}

impl Layout {
    /// The parts in `grid`'s bar. Every key is as tall as the bar's
    /// inside, a finger's width at the least.
    pub fn of(grid: &Grid) -> Self {
        let row = grid.bar.shrink2(INSIDE);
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
        let dots = Rect::from_x_y_ranges(end - BARS as f32 * key..=end, row.y_range());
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
            tools,
        }
    }

    /// The `i`th bar's dot, where it takes a finger.
    fn dot(&self, i: usize) -> Rect {
        let side = self.dots.height();
        Rect::from_min_size(
            self.dots.min + vec2(i as f32 * side, 0.0),
            Vec2::splat(side),
        )
    }
}

/// The edit that sets the focused track's length, or every track's, in
/// the pattern in focus. None with no track.
pub fn lengths(session: &Session, length: u32, every: bool) -> Option<Command> {
    let selection = session.selection();
    let (focused, pattern) = (selection.track()?, selection.pattern());
    let tracks = (session.project().tracks().iter())
        .map(|t| t.seq)
        .filter(|&t| every || t == focused);
    Some(Command::Batch(
        tracks
            .map(|track| Command::SetLength {
                track,
                pattern,
                length,
            })
            .collect(),
    ))
}

/// The preset below `length`, and the one above.
fn presets(length: u32) -> (Option<u32>, Option<u32>) {
    let less = PRESETS.iter().rev().find(|&&p| p < length).copied();
    let more = PRESETS.iter().find(|&&p| p > length).copied();
    (less, more)
}

/// `length` moved `by` steps, within a track's reach.
fn moved(length: u32, by: i32) -> u32 {
    let to = i64::from(length) + i64::from(by);
    u32::try_from(to.clamp(1, i64::from(LONGEST))).unwrap_or(1)
}

/// What the bar draws with: its tokens and the track's LED.
struct Look<'a> {
    tokens: &'a Tokens,
    led: Rgba,
}

/// Draws the bar, its keys for `focus` if a track is focused, and asks for
/// what they do.
pub fn show(
    ui: &Ui,
    grid: &Grid,
    session: &Session,
    focus: Option<(&Focus<'_>, Rgba)>,
    tokens: &Tokens,
    asks: &mut Asks,
) {
    let layout = Layout::of(grid);
    let c = &tokens.colours;
    let corners = CornerRadius::same(BAR_CORNER);
    paint::rounded_box(ui.painter(), layout.bar, corners, c.key_bar, &[]);
    let Some((focus, led)) = focus else {
        return;
    };
    let look = Look { tokens, led };
    let label = &tokens.styles.label_11;
    let caption = Text::Length.name().to_uppercase();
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

    let length = focus.length() as u32;
    let shift = ui.input(|i| i.modifiers.shift);
    let id = Id::unique("length");
    let (less, more) = presets(length);
    let presets = [
        (layout.less, Text::LengthShorter, "‹ BAR", less),
        (layout.more, Text::LengthLonger, "BAR ›", more),
    ];
    for (rect, text, face, to) in presets {
        if let Some(every) = preset(ui, (rect, id.with(text)), (text, face), to.is_some(), &look)
            && let Some(to) = to
        {
            asks.actions.push(Action::Length {
                length: to,
                every: every || shift,
            });
        }
    }
    let steps = [
        (layout.shorter, Text::StepShorter, "−", -1),
        (layout.longer, Text::StepLonger, "+", 1),
    ];
    for (rect, text, face, by) in steps {
        let to = moved(length, by);
        let r = key(ui, (rect, id.with(text)), (text, face), to != length, &look);
        if r.clicked() {
            asks.actions.push(Action::Length {
                length: to,
                every: shift,
            });
        }
    }
    screen(ui, layout.screen, id.with(Text::Steps), length, &look, asks);
    dots(ui, &layout, session, focus, &look, asks);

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

/// `text` set in `family` at `size`, spaced by `tracking` of it.
fn word(text: &str, family: FontFamily, size: f32, tracking: f32, ink: Color32) -> LayoutJob {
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
fn centred(painter: &Painter, rect: Rect, job: LayoutJob, ink: Color32) {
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
fn key(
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
fn screen(ui: &Ui, rect: Rect, id: Id, length: u32, look: &Look<'_>, asks: &mut Asks) {
    let r = ui.interact(rect, id, Sense::drag());
    let r = view::tip(r, Text::Steps);
    let shift = ui.input(|i| i.modifiers.shift);
    // A drag shows where it would set the length; letting go sets it.
    let showing: Option<u32> = ui.data(|d| d.get_temp(id));
    if let Some(dragged) = r.total_drag_delta().filter(|_| r.dragged()) {
        let by = (-dragged.y / DRAG_STEP).round() as i32;
        ui.data_mut(|d| d.insert_temp(id, moved(length, by)));
    }
    if r.drag_stopped() {
        ui.data_mut(|d| d.remove::<u32>(id));
        if let Some(to) = showing.filter(|&to| to != length) {
            asks.actions.push(Action::Length {
                length: to,
                every: shift,
            });
        }
    }
    let shown = ui.data(|d| d.get_temp(id)).unwrap_or(length);

    let mut to = Vec::new();
    if r.has_focus() {
        let filter = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        // Shift first: a plain key takes Shift with it.
        let (every, one) =
            ui.input_mut(|i| (keyed(i, Modifiers::SHIFT), keyed(i, Modifiers::NONE)));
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
        asks.actions.push(Action::Length { length, every });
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
    let (edge, step) = (s.radius_edge as u8, s.radius_step as u8);
    let corners = CornerRadius {
        nw: edge,
        ne: edge,
        sw: edge,
        se: step,
    };
    let painter = ui.painter();
    paint::rounded_box(
        painter,
        rect,
        corners,
        c.screen,
        &look.tokens.shadows.screen,
    );
    let display = &look.tokens.styles.display_28;
    let family = FontFamily::Name(view::DISPLAY.into());
    let figures = shown.to_string();
    let glow = colour(look.led).gamma_multiply(GLOW_OPACITY);
    for d in [
        vec2(-GLOW, 0.0),
        vec2(GLOW, 0.0),
        vec2(0.0, -GLOW),
        vec2(0.0, GLOW),
    ] {
        let job = word(
            &figures,
            family.clone(),
            display.size,
            display.tracking,
            glow,
        );
        centred(painter, rect.translate(d), job, glow);
    }
    let ink = colour(c.screen_ink);
    centred(
        painter,
        rect,
        word(&figures, family, display.size, display.tracking, ink),
        ink,
    );
    ring(ui, &r, corners, look);
}

/// Steps the focused screen's keys move the length with `modifiers`: the
/// arrows one, the page keys a bar.
fn keyed(i: &mut InputState, modifiers: Modifiers) -> i32 {
    let mut n = |key| i32::try_from(i.count_and_consume_key(modifiers, key)).unwrap_or(0);
    let up = n(Key::ArrowUp) + n(Key::ArrowRight);
    let down = n(Key::ArrowDown) + n(Key::ArrowLeft);
    let pages = n(Key::PageUp) - n(Key::PageDown);
    up - down + pages * BAR_STEPS as i32
}

/// The bars' dots. A press on them, and each place it slides to, shows
/// the bar under it; the wheel over them steps through the bars. Each dot
/// is a key for the keyboard and assistive tools.
fn dots(
    ui: &Ui,
    layout: &Layout,
    session: &Session,
    focus: &Focus<'_>,
    look: &Look<'_>,
    asks: &mut Asks,
) {
    let bars = focus.length().div_ceil(BAR_STEPS).max(1);
    let shown = session.selection().bar();
    let id = Id::unique("bars");
    let strip = ui.interact(layout.dots, id, Sense::CLICK | Sense::DRAG);
    strip.widget_info(|| WidgetInfo::labeled(egui::Role::Group, true, Text::Bars.name()));
    let strip = view::tip(strip, Text::Bars);
    let mut to = None;
    if strip.is_pointer_button_down_on()
        && let Some(at) = strip.interact_pointer_pos()
    {
        let i = ((at.x - layout.dots.left()) / layout.dots.height()).floor();
        to = Some((i.max(0.0) as usize).min(bars - 1));
    }
    let over = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|at| layout.dots.contains(at));
    if over {
        let wheel = ui.input(|i| i.smooth_scroll_delta());
        let turned = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0) - wheel.x - wheel.y;
        let by = (turned / WHEEL_BAR).trunc();
        ui.data_mut(|d| d.insert_temp(id, turned - by * WHEEL_BAR));
        if by != 0.0 {
            to = Some(shown.saturating_add_signed(by as isize).min(bars - 1));
        }
    }
    let (c, s) = (&look.tokens.colours, &look.tokens.sizes);
    for i in 0..BARS {
        let rect = layout.dot(i);
        let within = i < bars;
        let sense = if within {
            Sense::focusable_noninteractive()
        } else {
            Sense::hover()
        };
        let r = ui.interact(rect, id.with(i), sense);
        let label = Text::Bar.with(i + 1);
        r.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, within, i == shown, &label));
        let mut asked = 0;
        if within {
            ui.ctx()
                .accesskit_node_builder(r.id, |node| node.add_action(accesskit::Action::Click));
            asked += ui.input(|i| i.num_accesskit_action_requests(r.id, accesskit::Action::Click));
            if r.has_focus() {
                asked += ui.input_mut(|i| {
                    i.count_and_consume_key(Modifiers::NONE, Key::Enter)
                        + i.count_and_consume_key(Modifiers::NONE, Key::Space)
                });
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
                let lit = mix(DOT_GROUND, look.led, DOT_LIT);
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
        let (g, l) = (grid(), Layout::of(&grid()));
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
        assert_eq!(l.caption.left(), g.pads[0].left(), "in line with the pads");
    }

    #[test]
    fn the_presets_and_steps_stay_within_a_tracks_reach() {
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
