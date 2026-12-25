//! The function keys beside the pads (S1): a column of dark keys in the
//! ribbed tray, its rows level with the pads'. From the top: the bar
//! before and after, sideways like time, or in Chromatic an octave up and
//! down; Hold and
//! Chords; Chromatic across a whole row; the velocity key and Dice. A key that
//! stays on lights its LED and glows in the track's colour. Chords turns
//! too: a push and a drag picks the chord it names under its label. The
//! velocity key names its position there; Dice opens a sheet, and is lit
//! while the steps vary.

use confu_widgets::paint::{self, hang};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Colours, Layer, Rgba, Tokens};
use egui::epaint::{CornerRadius, PathShape, StrokeKind};
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Color32, EventFilter, FontFamily, FontId, Id, Modifiers, Painter, Rect, Response, Sense,
    Stroke, Ui, UiBuilder, Vec2, WidgetInfo, accesskit, pos2, vec2,
};

use crate::action::Action;
use crate::asks;
use crate::kit::Kit;
use crate::pads::{COLUMNS, Grid, KEY_SPACE as SPLIT};
use crate::play::{self, Function, Modes, REACH, VOICINGS, Velocity};
use crate::pull::{self, State};
use crate::seq::{CORNERS, Focus, PAD_SHADOW, mix};
use crate::{dial, locks, wheel};

/// A whole key's legend stacks its mark over its label this far apart; a
/// half key's sit side by side this far apart.
const STACK: f32 = 8.0;
const BESIDE: f32 = 4.0;
/// Label sizes, whole and half, set in capitals spaced by this much of
/// their size.
const LABEL: f32 = 16.0;
const HALF_LABEL: f32 = 13.0;
const TRACKING: f32 = 0.06;
/// The arrows on a half key.
const ARROW: Vec2 = vec2(14.0, 11.0);
/// A whole key's LED lies flat; a half key's stands.
const LED: Vec2 = vec2(28.0, 6.0);
pub(crate) const HALF_LED: Vec2 = vec2(5.0, 15.0);
/// Chords has two LEDs this far apart: more than one note.
const LED_PAIR: f32 = 8.0;
/// The choice under a label, and the points of drag that turn it one.
const CHOICE: f32 = 11.0;
const UNIT: f32 = 14.0;
const LED_GLOW: f32 = 10.0;
/// A key on or pressed takes this much of the LED, a ring of it inside
/// its edge and a glow inside that; a key that does nothing fades.
const LIT: f32 = 0.26;
const LIT_RING: f32 = 2.0;
const LIT_GLOW: f32 = 20.0;
const LIT_GLOW_OPACITY: f32 = 0.6;
const IDLE: f32 = 0.45;

/// What a key shows beside or over its label.
#[derive(Clone, Copy, PartialEq)]
enum Mark {
    None,
    Up,
    Down,
    Led,
    Pair,
}

/// One key of the column.
struct Key {
    function: Function,
    text: Text,
    face: &'static str,
    mark: Mark,
    /// Whether it stays on, if it is a switch.
    on: Option<bool>,
    enabled: bool,
    /// What it is turned to, under its label.
    choice: Option<&'static str>,
}

impl Key {
    /// Whether a push and a drag turns it, too.
    fn turns(&self) -> bool {
        self.enabled && self.function == Function::Chords
    }
}

/// The column's rows, level with the pads' but for the tray's rim above
/// the first and under the last: each a whole key or two halves, top
/// then bottom, apart as the tray's rim is wide.
pub fn rows(grid: &Grid) -> [Rect; 4] {
    core::array::from_fn(|row| {
        let pads = grid.pads[row * COLUMNS].y_range();
        let keys = grid.functions.y_range();
        // A key's side hangs in the rim, as a pad's in the space under it.
        let y = pads.min.max(keys.min)..=pads.max.min(keys.max + hang(&PAD_SHADOW));
        Rect::from_x_y_ranges(grid.functions.x_range(), y)
    })
}

/// A split row's two halves, their faces one split apart.
fn halves(row: Rect) -> [Rect; 2] {
    let side = hang(&PAD_SHADOW);
    let tall = (row.height() - side - SPLIT) / 2.0 + side;
    [
        row.with_max_y(row.top() + tall),
        row.with_min_y(row.bottom() - tall),
    ]
}

/// Draws the function keys for `focus`, showing `bar`, or for the `kit` on
/// the pads, in the LED colour `led`, and asks for what they do. A kit
/// in hand is `ready` to go on the pads.
pub fn show(
    ui: &mut Ui,
    grid: &Grid,
    (focus, bar): (&Focus<'_>, usize),
    (kit, ready): (Option<&Kit<'_>>, bool),
    modes: &Modes,
    (tokens, led): (&Tokens, Rgba),
    asks: &mut asks::Asks,
) {
    let keys = kit.is_some() || modes.keys(focus.track);
    let melodic = matches!(focus.track.kind, confu_song::TrackKind::Melodic { .. });
    let bars = focus.pages.count(focus.length());
    let (up, down) = if let Some(kit) = kit {
        (kit.turn + 1 < kit.turns, kit.turn > 0)
    } else if keys {
        (modes.base < REACH, modes.base > -REACH)
    } else {
        (bar > 0, bar + 1 < bars)
    };
    let [
        (up_text, up_face, up_mark),
        (down_text, down_face, down_mark),
    ] = if kit.is_some() {
        [
            (Text::KitUp, "PADS", Mark::Up),
            (Text::KitDown, "PADS", Mark::Down),
        ]
    } else if keys {
        [
            (Text::OctaveUp, "OCT", Mark::Up),
            (Text::OctaveDown, "OCT", Mark::Down),
        ]
    } else {
        [
            (Text::PreviousBar, "\u{2039} BAR", Mark::None),
            (Text::NextBar, "BAR \u{203a}", Mark::None),
        ]
    };
    let position = match modes.velocity {
        None => ("OFF", Text::Off.name()),
        Some(Velocity::Accent) => ("ACCENT", Text::Accent.name()),
        Some(Velocity::Fixed) => ("90", "90%"),
    };
    let key = |function, text, face, mark, on, enabled| Key {
        function,
        text,
        face,
        mark,
        on,
        enabled,
        choice: None,
    };
    let dice = focus.dice();
    let [first, second, third, fourth] = rows(grid);
    let [up_at, down_at] = halves(first);
    let [hold_at, chords_at] = halves(second);
    let [velocity_at, dice_at] = halves(fourth);
    let column = [
        (
            up_at,
            key(Function::Up, up_text, up_face, up_mark, None, up),
        ),
        (
            down_at,
            key(Function::Down, down_text, down_face, down_mark, None, down),
        ),
        (
            hold_at,
            key(
                Function::Hold,
                Text::HoldNotes,
                "HOLD",
                Mark::Led,
                Some(modes.hold),
                true,
            ),
        ),
        (
            chords_at,
            Key {
                choice: Some(play::voicing(modes.voicing).0),
                ..key(
                    Function::Chords,
                    Text::Chords,
                    "CHORDS",
                    Mark::Pair,
                    Some(modes.chords),
                    melodic && kit.is_none(),
                )
            },
        ),
        (
            third,
            key(
                Function::Chromatic,
                Text::ChromaticPads,
                "CHROMATIC",
                Mark::Led,
                Some(keys),
                melodic || ready,
            ),
        ),
        (
            velocity_at,
            Key {
                choice: Some(position.0),
                ..key(
                    Function::Velocity,
                    Text::VelocityKey,
                    "VEL",
                    Mark::Led,
                    Some(modes.velocity.is_some()),
                    true,
                )
            },
        ),
        (
            dice_at,
            key(
                Function::Dice,
                Text::Dice,
                "DICE",
                Mark::Led,
                Some(dice.vary.is_some()),
                kit.is_none(),
            ),
        ),
    ];
    let group = ui.new_child(
        UiBuilder::new()
            .max_rect(grid.functions)
            .id_salt("functions")
            .accessibility_role(egui::accesskit::Role::Group)
            .accessibility_label(Text::PadFunctions.name()),
    );
    for (rect, key) in column {
        let half = rect.height() < third.height();
        let r = draw(&group, rect, &key, half, (tokens, led));
        if key.function == Function::Velocity {
            ui.ctx()
                .accesskit_node_builder(r.id, |node| node.set_value(position.1));
        }
        let tapped = if key.turns() {
            turn(&group, &r, modes, asks)
        } else {
            r.clicked()
        };
        if tapped {
            asks.actions.push(Action::Function(key.function));
        }
    }
}

/// Turns the chord on the Chords key: a push and a drag, the wheel, the
/// arrows and assistive tools. Returns whether it was tapped instead.
fn turn(ui: &Ui, r: &Response, modes: &Modes, asks: &mut asks::Asks) -> bool {
    let (now, last) = (modes.voicing as i32, VOICINGS as i32 - 1);
    let mut to = |at: i32, on: bool| {
        let at = at.clamp(0, last);
        if (at, on) != (now, modes.chords) {
            let at = at as usize;
            (asks.actions).push(Action::Function(Function::Voicing { at, on }));
        }
    };
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_value(play::voicing(modes.voicing).1);
        node.add_action(accesskit::Action::Increment);
        node.add_action(accesskit::Action::Decrement);
    });
    if let Some(pull) = pull::of(ui, r) {
        if pull.began {
            ui.data_mut(|d| d.insert_temp(r.id, (now, modes.chords)));
        }
        let (from, on) = ui.data(|d| d.get_temp(r.id)).unwrap_or((now, modes.chords));
        match pull.state {
            State::Cancelled => to(from, on),
            _ if pull.slides => {
                let by = locks::quickened(-pull.gone.y) / UNIT;
                to(from + by.round() as i32, true);
            }
            State::Held => {}
            State::Dropped => return true,
        }
        return false;
    }
    let mut by = wheel::steps(ui, r);
    if r.has_focus() {
        let filter = EventFilter {
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        by += ui.input_mut(|i| dial::arrows(i, Modifiers::NONE));
    }
    by += ui.input(|i| {
        let asked = |action| i.num_accesskit_action_requests(r.id, action);
        asks::count(
            asked(accesskit::Action::Increment),
            asked(accesskit::Action::Decrement),
        )
    });
    if by != 0 {
        to(now + by, true);
    }
    r.clicked()
}

/// One key: a press when enabled, a switch's state for assistive tools,
/// and its face.
fn draw(ui: &Ui, rect: Rect, key: &Key, half: bool, (tokens, led): (&Tokens, Rgba)) -> Response {
    let sense = if key.turns() {
        Sense::click_and_drag()
    } else if key.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let id = Id::unique("functions").with(key.text);
    let r = asks::tip(ui.interact(rect, id, sense), key.text);
    let name = key.text.name();
    r.widget_info(|| match key.on {
        Some(on) => WidgetInfo::selected(egui::Role::Button, key.enabled, on, name),
        None => WidgetInfo::labeled(egui::Role::Button, key.enabled, name),
    });
    let c = &tokens.colours;
    let painter = ui.painter();
    let on = key.on == Some(true);
    let lit = on || (key.enabled && r.is_pointer_button_down_on());
    // The slot holds the key and its edge; a lit key is pressed in.
    let stands: &[Layer] = if lit { &[] } else { &PAD_SHADOW };
    let rect = paint::face_in(rect, stands, &PAD_SHADOW);
    if lit {
        let shadow = latched(led);
        body(
            painter,
            rect,
            key.enabled,
            (lit_cap(c, led), &shadow),
            c.fn_column,
        );
    } else {
        body(
            painter,
            rect,
            key.enabled,
            (c.dark_key, &PAD_SHADOW),
            c.fn_column,
        );
    }
    // A switch that is off reads dim; an action or a switch on, light.
    let ink = if lit {
        Color32::WHITE
    } else if key.on == Some(false) {
        colour(c.fn_ink_off)
    } else {
        colour(c.dark_key_ink)
    };
    // Faded shape by shape: a mark and its label never overlap.
    let mut faded = painter.clone();
    if !key.enabled {
        faded.multiply_opacity(IDLE);
    }
    legend(&faded, rect, key, half, (on, led), ink, tokens);
    if r.has_focus() {
        let stroke = Stroke::new(tokens.sizes.stroke_bold, colour(c.focus));
        painter.rect_stroke(rect, CORNERS, stroke, StrokeKind::Outside);
    }
    r
}

/// What a key that is on wears: a ring of its LED inside its edge, and a
/// glow inside that.
pub(crate) fn latched(led: Rgba) -> [Layer; 2] {
    let glow = Rgba {
        a: (f32::from(led.a) * LIT_GLOW_OPACITY) as u8,
        ..led
    };
    let inside = |blur, spread, colour| Layer {
        inset: true,
        offset: [0.0, 0.0],
        blur,
        spread,
        colour,
    };
    [inside(0.0, LIT_RING, led), inside(LIT_GLOW, 0.0, glow)]
}

/// The cap of a key that is on, lit by `led`.
fn lit_cap(c: &Colours, led: Rgba) -> Rgba {
    mix(c.dark_key, led, LIT)
}

/// The cap of a disabled key, `fill` faded into the tray's `column`.
fn idle_cap(column: Rgba, fill: Rgba) -> Rgba {
    mix(column, fill, IDLE)
}

/// The keys' caps that are no token's colour but a mix of two, always in
/// the same order.
pub(crate) fn caps(c: &Colours) -> [Rgba; 6] {
    let lit = |led| lit_cap(c, led);
    [
        idle_cap(c.fn_column, c.dark_key),
        lit(c.on_led),
        lit(c.focus_led),
        lit(c.accent_led),
        lit(c.led),
        lit(c.track_ice_led),
    ]
}

/// A key's cap and its shadow. A disabled key fades as one, into the
/// tray: faded shape by shape, its shadow would show through its cap.
fn body(
    painter: &Painter,
    rect: Rect,
    enabled: bool,
    (fill, shadow): (Rgba, &[Layer]),
    column: Rgba,
) {
    if enabled {
        paint::rounded_box(painter, rect, CORNERS, fill, shadow);
        return;
    }
    let fill = idle_cap(column, fill);
    let shadow: Vec<Layer> = (shadow.iter())
        .map(|l| Layer {
            colour: Rgba {
                a: (f32::from(l.colour.a) * IDLE) as u8,
                ..l.colour
            },
            ..*l
        })
        .collect();
    paint::rounded_box(painter, rect, CORNERS, fill, &shadow);
}

/// The key's mark and label: stacked on a whole key, side by side on a
/// half, centred together.
fn legend(
    painter: &Painter,
    rect: Rect,
    key: &Key,
    half: bool,
    (on, led): (bool, Rgba),
    ink: Color32,
    tokens: &Tokens,
) {
    let size = if half { HALF_LABEL } else { LABEL };
    let format = |size: f32| TextFormat {
        font_id: FontId::new(size, FontFamily::Proportional),
        extra_letter_spacing: TRACKING * size,
        color: ink,
        ..TextFormat::default()
    };
    let mut job = LayoutJob::single_section(key.face.to_owned(), format(size));
    if let Some(choice) = key.choice {
        job.append(&format!("\n{choice}"), 0.0, format(CHOICE));
    }
    let galley = painter.layout_job(job);
    // The spacing after the last letter does not count.
    let label = galley.size() - vec2(TRACKING * size, 0.0);
    let beside = if key.mark == Mark::None { 0.0 } else { BESIDE };
    let mark = match (key.mark, half) {
        (Mark::None, _) => Vec2::ZERO,
        (Mark::Up | Mark::Down, _) => ARROW,
        (Mark::Led, true) => HALF_LED,
        (Mark::Led, false) => LED,
        (Mark::Pair, _) => HALF_LED + vec2(LED_PAIR, 0.0),
    };
    let (mark_at, label_at) = if half {
        let width = mark.x + beside + label.x;
        let left = rect.center().x - width / 2.0;
        (
            Rect::from_center_size(pos2(left + mark.x / 2.0, rect.center().y), mark),
            pos2(left + mark.x + beside, rect.center().y - label.y / 2.0),
        )
    } else {
        let height = mark.y + STACK + label.y;
        let top = rect.center().y - height / 2.0;
        (
            Rect::from_center_size(pos2(rect.center().x, top + mark.y / 2.0), mark),
            pos2(rect.center().x - label.x / 2.0, top + mark.y + STACK),
        )
    };
    match key.mark {
        Mark::None => {}
        Mark::Up | Mark::Down => {
            let (tip, base) = if key.mark == Mark::Up {
                (mark_at.center_top(), mark_at.bottom())
            } else {
                (mark_at.center_bottom(), mark_at.top())
            };
            let points = vec![tip, pos2(mark_at.right(), base), pos2(mark_at.left(), base)];
            painter.add(PathShape::convex_polygon(points, ink, Stroke::NONE));
        }
        Mark::Led | Mark::Pair => {
            let one = if key.mark == Mark::Pair {
                Rect::from_min_size(mark_at.min, HALF_LED)
            } else {
                mark_at
            };
            let lights = if key.mark == Mark::Pair { 2 } else { 1 };
            for i in 0..lights {
                lamp(
                    painter,
                    one.translate(vec2(i as f32 * LED_PAIR, 0.0)),
                    on,
                    led,
                    tokens,
                );
            }
        }
    }
    painter.galley(label_at, galley, ink);
}

/// An LED: grey while its key is off, lit and glowing while on.
pub(crate) fn lamp(painter: &Painter, rect: Rect, on: bool, led: Rgba, tokens: &Tokens) {
    let round = CornerRadius::same((rect.width().min(rect.height()) / 2.0) as u8);
    if on {
        let glow = Layer {
            inset: false,
            offset: [0.0, 0.0],
            blur: LED_GLOW,
            spread: 0.0,
            colour: led,
        };
        paint::rounded_box(painter, rect, round, led, &[glow]);
    } else {
        paint::rounded_box(painter, rect, round, tokens.colours.fn_marker_off, &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_sit_level_with_the_pads_and_split_in_two() {
        // The middle as the device lays it out.
        let grid = Grid::of(Rect::from_min_size(pos2(26.0, 612.0), vec2(928.0, 602.0)));
        let rows = rows(&grid);
        for (row, rect) in rows.iter().enumerate() {
            let pads = grid.pads[row * COLUMNS].y_range();
            let rim = |end: usize| if row == end { SPLIT } else { 0.0 };
            assert_eq!(rect.top(), pads.min + rim(0));
            assert_eq!(rect.bottom(), pads.max - rim(3));
            assert_eq!(rect.x_range(), grid.functions.x_range());
        }
        assert_eq!(rows[0].min, grid.tray.min + vec2(SPLIT, SPLIT), "the rim");
        let [top, bottom] = halves(rows[0]);
        let face = |key| paint::face_in(key, &PAD_SHADOW, &PAD_SHADOW);
        assert_eq!(bottom.top() - face(top).bottom(), SPLIT);
        assert_eq!(top.height(), bottom.height());
        assert!(top.height() >= 44.0, "a half key is still a finger tall");
    }
}
