//! The views. They read the session each frame and return actions; they
//! never write the song. The device sits on the bench at the stage's
//! scale, its chassis drawn as the sheets draw it: the wordmark in the
//! head, the transport keys down the screen, the tempo under it, and
//! plain strips, one a track, in the middle until their faces land.

use core::time::Duration;

use confu_engine::status::{self, Status};
use confu_sdk::{Curve, FADER_OFF_DB, Unit};
use confu_session::{Input, Session, State};
use confu_song::{BlockId, Command, Project, TEMPO_RANGE};
use confu_surface::Policy;
use confu_widgets::dots::{Led, Panel};
use confu_widgets::paint;
use confu_widgets::print::Dotted;
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{Rgba, Tokens};
use confu_widgets::vector::{Icon, Icons};
use egui::accesskit::{self, ActionData};
use egui::emath::TSTransform;
use egui::epaint::{CornerRadius, StrokeKind};
use egui::{
    Event, EventFilter, Key, PointerButton, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2,
    WidgetInfo, pos2, vec2,
};

use crate::app::Action;
use crate::bar;
use crate::card::Notes;
use crate::chassis::{Chassis, KEYS};
use crate::control::{Control, Param, Target};
use crate::mode::{Area, Cx, Views};
use crate::panel::Panels;
use crate::product::{self, Product, Set};
use crate::saver::{self, Saver};
use crate::screen;
use crate::settings::Settings;
use crate::sheet::Sheet;
use crate::speaker::Slide;
use crate::strip::Strip;
use crate::wheel;

/// The wordmark's faces, CONFU's and studio's: the brand face, cut down to
/// their letters.
pub const WORDMARK: [&str; 2] = ["wordmark-bold", "wordmark"];

/// The dot face the screens' figures light in.
pub const DISPLAY: &str = "display";

/// The wordmark's size, and its inset from the head's left.
const WORDMARK_SIZE: f32 = 38.0;
const WORDMARK_INSET: f32 = 8.0;

/// The speaker's housing and the grille set in it, rounded most at the
/// lower right as the device is.
const SPEAKER_CORNERS: CornerRadius = CornerRadius {
    nw: 6,
    ne: 6,
    sw: 6,
    se: 16,
};
const GRILLE_CORNERS: CornerRadius = CornerRadius {
    nw: 2,
    ne: 2,
    sw: 2,
    se: 10,
};

/// The device's round lower right corner, and the screen's corners.
const DEVICE_CORNER: u8 = 48;
const SCREEN_CORNER: u8 = 8;

/// The transport keys on the screen's glass, in both looks: a faint face
/// and edge, amber while held or on, and the rule beside them.
const KEY_FACE: Rgba = Rgba::hex(0xff_ff_ff_08);
const KEY_EDGE: Rgba = Rgba::hex(0xd6_d1_c6_33);
const KEY_LIT: Rgba = Rgba::hex(0xff_bc_63_24);
const KEY_RULE: Rgba = Rgba::hex(0xff_ff_ff_24);
/// The instrument key's red, and its lighter edge.
const KEY_RED: Rgba = Rgba::hex(0xb5_27_29_ff);
const KEY_RED_EDGE: Rgba = Rgba::hex(0xfe_8f_76_ff);
const KEY_RED_INK: Rgba = Rgba::hex(0xff_ff_ff_ff);
/// The keys' outer corners, at the column's ends, and the rest.
const KEY_END: u8 = 6;
const KEY_CORNER: u8 = 2;
/// A key's icon stands half its width tall, at most this.
const ICON_MOST: f32 = 56.0;

/// How far the Zoom in key, or a double tap on bare space, moves in.
pub(crate) const ZOOM_IN: f32 = 1.5;

/// The settings gear: a ring of small teeth and a hole, its centre on
/// the right edge this far down, turned a little; only its outer half
/// shows, the rest under the edge.
const GEAR: paint::Gear = paint::Gear {
    teeth: 24,
    tip: 41.0,
    root: 35.0,
    hole: 12.5,
};
const GEAR_DOWN: f32 = 62.0;
const GEAR_TURN: f32 = -6.0;
/// Its key: the half showing, and how far a press reaches past it,
/// outwards and along the edge.
const GEAR_HALF: f32 = 42.0;
const GEAR_REACH: Vec2 = vec2(8.0, 6.0);
/// Under a pointer it slides this far out; pressed, this far under; it
/// takes this long, in seconds.
const GEAR_OUT: f32 = 2.0;
const GEAR_IN: f32 = 3.0;
const GEAR_SLIDE: f32 = 0.16;

/// What the views ask for, and the controls they drew for the next
/// touches.
#[derive(Default)]
pub struct Asks {
    /// What they ask of the session.
    pub actions: Vec<Action>,
    /// The controls fingers can land on.
    pub controls: Vec<Control>,
    /// Keys drawn over the device, in points: fingers there are theirs,
    /// whatever lies under them.
    pub over: Vec<Rect>,
    /// The pads fingers can land on: each one's owner, where it lies in
    /// points, and its step, or its place when the pads are keys.
    pub pads: Vec<(u64, Rect, usize)>,
    /// Whether the pads are keys.
    pub keys: bool,
    /// The track keys fingers can land on: each one's owner, where it
    /// shows in points, its track and its place.
    pub strip: Vec<(u64, Rect, BlockId, usize)>,
    /// Other zones where every finger is its own: each one's owner, and
    /// where it lies in points.
    pub zones: Vec<(u64, Rect)>,
    /// The wheel no view took, in the page's pixels.
    pub wheel: Vec2,
}

/// The modes, one of them in the middle, and what they read.
pub struct Middle<'a> {
    /// Every mode's state.
    pub views: &'a mut Views,
    /// What they read.
    pub cx: Cx<'a>,
}

/// Where the device sits on the bench, and which bench keys show.
#[derive(Clone, Copy, Debug)]
pub struct Bench {
    /// The device, in points.
    pub device: Rect,
    /// Pixels a point: the bench keys keep their size in pixels.
    pub scale: f32,
    /// How far the device stands taller than its design, in points: from
    /// the stage, so a pan's rounding never reads as a new height.
    pub grown: f32,
    /// Fit shows: the device is zoomed in.
    pub fit: bool,
    /// Zoom in shows: a narrow window, short of the closest zoom.
    pub zoom_in: bool,
    /// The product on the bench.
    pub product: Product,
    /// The set it is one of.
    pub set: Set,
}

/// What the screen's glass shows: the engine's last fresh status, and
/// the settings that choose what of it shows.
pub struct Glass<'a> {
    /// The engine's status while fresh.
    pub engine: Option<Status>,
    /// The device's settings.
    pub settings: &'a Settings,
    /// What the page says about itself, for the status card.
    pub notes: &'a Notes,
    /// The screensaver, the host's clock in milliseconds, and whether
    /// motion is reduced.
    pub saver: (&'a mut Saver, f64, bool),
}

/// What the dot display says this frame, and its grille's textures.
pub struct Voice<'a> {
    /// The grille, drilled once a density.
    pub panel: &'a mut Panel,
    /// The dot columns going by, and the hole the first stands over.
    pub dots: Option<(&'a [u8], i64)>,
    /// The message a status reads out.
    pub status: Option<&'a str>,
    /// How far through its life a kick's ring of light is, from 0 to 1.
    pub ring: Option<f32>,
    /// The grille's size, a part of its rest size, while a kick swells it.
    pub swell: f32,
}

/// Draws the bench, the device on it and every view inside, and collects
/// what they ask for.
pub fn show(
    ui: &mut Ui,
    session: &Session,
    tokens: &Tokens,
    icons: &Icons,
    bench: Bench,
    (voice, glass, middle, keys): (Voice<'_>, Glass<'_>, Middle<'_>, &mut Strip),
    asks: &mut Asks,
) {
    let c = &tokens.colours;
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(colour(c.surface)))
        .show(ui, |ui| {
            let chassis = Chassis::of(bench.device);
            // The room's printed grid, placed from the device's corner.
            let room = Dotted {
                pitch: tokens.sizes.room_dot_pitch,
                size: tokens.sizes.room_dot_size,
            };
            let all = (ui.max_rect(), CornerRadius::ZERO);
            room.paint(ui.painter(), all, c.room_dot, chassis.device.min);
            let row = egui::Layout::left_to_right(egui::Align::Center);
            let head = chassis.head;
            let head = Rect::from_min_max(head.min + vec2(WORDMARK_INSET, 0.0), head.max);
            if bench.product != Product::Gb1 {
                shell(ui.painter(), &chassis, tokens);
                // Painted once a zoom from the origin, and moved here.
                let corner = bench.device.min.to_vec2();
                let faces = &mut middle.views.faces;
                paint::moved(ui, TSTransform::from_translation(corner), |ui| {
                    let at = (bench.scale, bench.grown);
                    let live = product::face(ui, tokens, at, bench.product);
                    crate::faces::show(ui, tokens, (bench.set.slot(), corner), live, faces, asks);
                });
            } else {
                body(ui, &chassis, tokens);
            }
            band(ui, head, row, |ui| {
                wordmark(ui, tokens, &mut asks.actions);
            });
            if chassis.grille_cols(voice.panel.grille().pitch).is_some() {
                speaker(ui, &chassis, tokens, bench, voice, &mut asks.actions);
            }
            if bench.product != Product::Gb1 {
                gear(ui, chassis.device, tokens, &mut asks.actions);
                return;
            }
            let open = middle.views.panels;
            // The tiles stay in reach under the screensaver: ready to play.
            let tiles = (session, open);
            let instrument = transport(ui, &chassis, tiles, tokens, icons, &mut asks.actions);
            let (saver, now, still) = glass.saver;
            if saver.shows() {
                let playing = (glass.engine).is_some_and(|s| s.flags & status::PLAYING != 0);
                let at = (saver, now, still);
                let band = (session, tokens);
                saver::show(ui, chassis.glass(), band, at, playing, &mut asks.actions);
            } else {
                let place = (glass.engine, glass.settings);
                screen::show(
                    ui,
                    chassis.glass(),
                    session,
                    place,
                    tokens,
                    &mut asks.actions,
                );
                let mixer = middle.views.area == Area::Mixer;
                let held = middle.views.seq.held.filter(|_| !mixer);
                let state = (middle.views.wheel, mixer, held);
                let wheel = screen::wheel(chassis.glass());
                crate::sliders::show(ui, wheel, session, state, tokens, asks);
                let card = (glass.engine.as_ref(), glass.notes, glass.settings.status);
                let display = screen::display(chassis.glass());
                crate::card::show(ui, display, card, tokens, &mut asks.actions);
                saver.ripple(ui, now, still);
            }
            band(ui, chassis.under, row, |ui| {
                tempo(ui, session, &mut asks.actions);
            });
            (middle.views.shown()).show(&middle.cx, ui, chassis.middle, asks);
            let look = (session, tokens, icons);
            crate::strip::show(ui, (chassis.strip, bench.scale), look, keys, asks);
            let mut side = |ui: &mut Ui| {
                let state = (middle.views.area, open);
                crate::side::show(ui, &chassis, state, tokens, &mut asks.actions)
            };
            // Above a drawer's veil, so the tabs stay in reach.
            let fx = if crate::panel::drawn(ui.ctx(), open, bench.scale) {
                egui::Area::new(egui::Id::unique("side keys"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(chassis.device.right_top())
                    .constrain(false)
                    .show(ui.ctx(), side)
                    .inner
            } else {
                side(ui)
            };
            gear(ui, chassis.device, tokens, &mut asks.actions);
            let keys = (&icons.close, [instrument, fx]);
            let at = (chassis.device, bench.scale);
            crate::panel::show(ui, (middle.views, &middle.cx), at, keys, asks);
        });
    // After the device, so the keyboard reaches the set's bar last.
    let at = (bench.device, bench.scale);
    asks.actions
        .extend(product::bar(ui, tokens, at, &bench.set));
    bench_keys(ui, tokens, bench, asks);
}

/// The chassis: the shell, the screen, the rule beside the transport.
fn body(ui: &Ui, chassis: &Chassis, tokens: &Tokens) {
    let c = &tokens.colours;
    let painter = ui.painter();
    shell(painter, chassis, tokens);
    let screen = CornerRadius::same(SCREEN_CORNER);
    paint::rounded_box(
        painter,
        chassis.screen,
        screen,
        c.screen,
        &tokens.shadows.screen,
    );
    let column = chassis.transport();
    painter.vline(
        column.right() - 0.5,
        column.y_range(),
        Stroke::new(1.0, colour(KEY_RULE)),
    );
}

/// The body every product shares, with its shadow and its screws.
fn shell(painter: &egui::Painter, chassis: &Chassis, tokens: &Tokens) {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let edge = round(s.radius_edge);
    let corners = CornerRadius {
        nw: edge,
        ne: edge,
        sw: edge,
        se: DEVICE_CORNER,
    };
    paint::rounded_box(
        painter,
        chassis.device,
        corners,
        c.body,
        &tokens.shadows.device,
    );
    for (at, turn) in chassis.screws() {
        paint::screw(painter, at, turn, tokens);
    }
}

/// A band of the chassis laid out by `layout`, its paint kept inside.
pub(crate) fn band(ui: &mut Ui, rect: Rect, layout: egui::Layout, add: impl FnOnce(&mut Ui)) {
    let inside = egui::UiBuilder::new().max_rect(rect).layout(layout);
    ui.scope_builder(inside, |ui| {
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        add(ui);
    });
}

/// Fit and Zoom in, at the bench's corner below the device, at their own
/// size in pixels whatever the zoom.
fn bench_keys(ui: &Ui, tokens: &Tokens, bench: Bench, asks: &mut Asks) {
    let keys = [
        (bench.zoom_in, Text::ZoomIn, Action::Zoom(ZOOM_IN)),
        (bench.fit, Text::Fit, Action::Fit),
    ];
    if !keys.iter().any(|k| k.0) {
        return;
    }
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let point = 1.0 / bench.scale;
    let label = &tokens.styles.label_11;
    egui::Area::new(egui::Id::unique("bench keys"))
        .order(egui::Order::Foreground)
        .anchor(
            egui::Align2::RIGHT_BOTTOM,
            vec2(-s.space_4, -s.space_3) * point,
        )
        .show(ui.ctx(), |ui| {
            ui.spacing_mut().item_spacing = vec2(s.space_2, 0.0) * point;
            ui.spacing_mut().button_padding = vec2(s.space_4, 0.0) * point;
            ui.horizontal(|ui| {
                for (_, text, action) in keys.into_iter().filter(|k| k.0) {
                    let word = egui::RichText::new(text.name().to_uppercase())
                        .size(label.size * point)
                        .extra_letter_spacing(label.tracking * label.size * point)
                        .color(colour(c.milk_50));
                    let key = egui::Button::new(word)
                        .fill(colour(c.ink_900))
                        .stroke(Stroke::NONE)
                        .corner_radius(round(s.radius_round))
                        .min_size(Vec2::splat(s.touch_min * point));
                    let r = tip(ui.add(key), text);
                    // Painted in capitals, read as written.
                    ui.ctx()
                        .accesskit_node_builder(r.id, |node| node.set_label(text.name()));
                    asks.over.push(r.rect);
                    if pressed(ui, &r) {
                        asks.actions.push(action);
                    }
                }
            });
        });
}

/// How long CONFU is held, in seconds, to switch full screen on its
/// release.
pub const FULL_HOLD_S: f64 = 0.5;

/// The name, its two words two keys: CONFU brings the device home and,
/// held, switches full screen on its release (a page may only do it in
/// the gesture); studio switches the look.
fn wordmark(ui: &mut Ui, tokens: &Tokens, actions: &mut Vec<Action>) {
    let ink = colour(tokens.colours.ink);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.spacing_mut().button_padding.x = 0.0;
        let words = [(Text::Confu, Action::Home), (Text::Studio, Action::Look)];
        for ((text, action), face) in words.into_iter().zip(WORDMARK) {
            let word = egui::RichText::new(text.name())
                .size(WORDMARK_SIZE)
                .family(egui::FontFamily::Name(face.into()))
                .color(ink);
            let r = tip(ui.add(egui::Button::new(word).frame(false)), text);
            if text == Text::Confu && held(ui, &r, FULL_HOLD_S) {
                actions.push(Action::Full);
            }
            if pressed(ui, &r) {
                actions.push(action);
            }
        }
    });
}

/// Whether a press on `r` that lasted `hold` seconds or more ended in
/// this frame. While it lasts, a frame is due when it would count.
fn held(ui: &Ui, r: &Response, hold: f64) -> bool {
    let id = r.id.with("held");
    let now = ui.input(|i| i.time);
    let since = ui.data(|d| d.get_temp::<f64>(id));
    // egui lets a press go from its control once it is too long for a
    // click: the button's own state carries it from there.
    let down = ui.input(|i| i.pointer.primary_down());
    if (since.is_some() || r.is_pointer_button_down_on()) && down {
        let since = since.unwrap_or(now);
        ui.data_mut(|d| d.insert_temp(id, since));
        let left = hold - (now - since);
        if left > 0.0 {
            ui.ctx().request_repaint_after_secs(left as f32);
        }
        return false;
    }
    ui.data_mut(|d| d.remove_temp::<f64>(id));
    since.is_some_and(|since| now - since >= hold)
}

/// The dot display at the head's right: its housing, the grille lit with
/// what it says, a status that reads each message out, a tap that plays
/// the focused track, and a press that slides along it stepping the edit
/// history.
fn speaker(
    ui: &mut Ui,
    chassis: &Chassis,
    tokens: &Tokens,
    bench: Bench,
    voice: Voice<'_>,
    actions: &mut Vec<Action>,
) {
    let grille = voice.panel.grille();
    let (housing, insert) = chassis.speaker(grille.size());
    let look = &tokens.speaker;
    let painter = ui.painter();
    paint::rounded_box(
        painter,
        housing,
        SPEAKER_CORNERS,
        look.face,
        &tokens.shadows.well,
    );
    let (dots, start) = voice.dots.unwrap_or((&[], 0));
    // A kick swells the grille about its middle, the housing still.
    let about = insert.center().to_vec2();
    let swell = TSTransform::new(about * (1.0 - voice.swell), voice.swell);
    paint::moved(ui, swell, |ui| {
        voice.panel.paint(
            ui.painter(),
            insert.min,
            GRILLE_CORNERS,
            look,
            |col, row| {
                if grille.spells(dots, start, col, row) {
                    return Led::On;
                }
                match voice.ring.map(|age| grille.ring(col, row, age)) {
                    Some(light) if light > 0.0 => Led::Glow(light),
                    _ => Led::Off,
                }
            },
        );
    });
    // A live region there from the first frame, so each message is news.
    let id = ui.make_persistent_id("dot display");
    let status = ui.interact(insert, id.with("status"), Sense::hover());
    ui.ctx().accesskit_node_builder(status.id, |node| {
        node.set_role(accesskit::Role::Status);
        node.set_live(accesskit::Live::Polite);
        node.set_value(voice.status.unwrap_or_default());
    });
    // A press that moves is a slide, never also a tap.
    let r = ui.interact(housing, id, Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, Text::DotDisplay.name()));
    let r = tip(r, Text::DotDisplay);
    if r.clicked() {
        actions.push(Action::Audition);
    }
    if r.drag_started() {
        let from = ui.input(|i| i.pointer.press_origin());
        ui.data_mut(|d| d.insert_temp(id, (from, Slide::default())));
    }
    if !(r.dragged() || r.drag_stopped()) {
        return;
    }
    let Some((Some(from), mut slide)) = ui.data(|d| d.get_temp::<(Option<Pos2>, Slide)>(id)) else {
        return;
    };
    let Some(at) = r.interact_pointer_pos() else {
        return;
    };
    // The step is the window's, whatever the zoom.
    let moved = (at - from) * bench.scale;
    let by = slide.to(moved.x, moved.y);
    ui.data_mut(|d| d.insert_temp(id, (Some(from), slide)));
    let step = if by < 0 { Action::Undo } else { Action::Redo };
    actions.extend(std::iter::repeat_n(step, by.unsigned_abs() as usize));
}

/// One transport key: its icon and name, lit amber when `on`.
struct Button<'a> {
    icon: &'a Icon,
    text: Text,
    on: bool,
    tone: Tone,
}

/// A transport key's colours.
#[derive(Clone, Copy, PartialEq)]
enum Tone {
    /// On the glass.
    Glass,
    /// On the glass, its edge and icon red: recording armed.
    Armed,
    /// Red with a white icon, lit or not: the instrument key.
    Red,
}

/// The transport keys down the screen's left: Play or Pause, lit while
/// playing, Stop, Record, red while armed, and the instrument key.
/// The transport keys. Returns the instrument key's id.
fn transport(
    ui: &mut Ui,
    chassis: &Chassis,
    (session, open): (&Session, Panels),
    tokens: &Tokens,
    icons: &Icons,
    actions: &mut Vec<Action>,
) -> egui::Id {
    let transport = session.transport();
    let playing = !matches!(transport.state(), State::Stopped);
    let armed = transport.armed();
    let (icon, text) = if playing {
        (&icons.pause, Text::Pause)
    } else {
        (&icons.play, Text::Play)
    };
    let key = |icon, text, on, tone| Button {
        icon,
        text,
        on,
        tone,
    };
    let record = if armed { Tone::Armed } else { Tone::Glass };
    let keys: [_; KEYS] = [
        (
            key(icon, text, playing, Tone::Glass),
            Some(Input::PlayPause),
        ),
        (
            key(&icons.stop, Text::Stop, false, Tone::Glass),
            Some(Input::Stop),
        ),
        (
            key(&icons.record, Text::Record, false, record),
            Some(Input::Arm(!armed)),
        ),
        (
            key(&icons.keys, Text::InstrumentKey, open.instrument, Tone::Red),
            None,
        ),
    ];
    let rects = chassis.keys();
    let mut instrument = egui::Id::NULL;
    for (index, (key, input)) in keys.into_iter().enumerate() {
        let r = transport_key(ui, rects[index], index, &key, tokens);
        match input {
            Some(input) if pressed(ui, &r) => actions.push(Action::Transport(input)),
            Some(_) => {}
            None => {
                // A switch for assistive tools: pressed while its panel is open.
                r.widget_info(|| {
                    WidgetInfo::selected(egui::Role::Button, true, open.instrument, key.text.name())
                });
                if pressed(ui, &r) {
                    actions.push(Action::Panels(Panels {
                        instrument: !open.instrument,
                        ..open
                    }));
                }
                instrument = r.id;
            }
        }
    }
    instrument
}

/// A transport key: an icon on the glass, amber while held or on, or in
/// its [`Tone`].
fn transport_key(
    ui: &mut Ui,
    rect: Rect,
    index: usize,
    key: &Button<'_>,
    tokens: &Tokens,
) -> Response {
    let Button {
        icon,
        text,
        on,
        tone,
    } = *key;
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let r = ui.interact(
        rect,
        ui.make_persistent_id(("transport key", index)),
        Sense::click(),
    );
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, text.name()));
    let r = tip(r, text);
    if !ui.is_rect_visible(rect) {
        return r;
    }
    let (end, rest) = (KEY_END, KEY_CORNER);
    let corners = match index {
        0 => CornerRadius {
            nw: end,
            ne: end,
            sw: rest,
            se: rest,
        },
        i if i == KEYS - 1 => CornerRadius {
            nw: rest,
            ne: rest,
            sw: end,
            se: end,
        },
        _ => CornerRadius::same(rest),
    };
    let lit = on || r.is_pointer_button_down_on();
    let (face, edge) = match (tone, lit) {
        (Tone::Red, _) => (KEY_RED, KEY_RED_EDGE),
        (_, true) => (KEY_LIT, c.led),
        (Tone::Armed, false) => (KEY_FACE, c.led_red),
        (Tone::Glass, false) => (KEY_FACE, KEY_EDGE),
    };
    let ink = match tone {
        Tone::Glass => c.grey_200,
        Tone::Armed => c.led_red,
        Tone::Red => KEY_RED_INK,
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        corners,
        colour(face),
        Stroke::new(1.0, colour(edge)),
        StrokeKind::Inside,
    );
    let tall = ICON_MOST.min(0.49 * (rect.width() - 2.0));
    let view = icon.view;
    let size = vec2(tall * view.width() / view.height(), tall);
    icon.paint(
        painter,
        Rect::from_center_size(rect.center(), size),
        colour(ink),
    );
    if r.has_focus() {
        let ring = Stroke::new(s.stroke_bold, colour(c.focus_led));
        painter.rect_stroke(rect.expand(3.0), corners, ring, StrokeKind::Outside);
    }
    r
}

/// The tempo, and undo and redo until the speaker takes them.
fn tempo(ui: &mut Ui, session: &Session, actions: &mut Vec<Action>) {
    {
        let project = session.project();
        let song = session.cue().song;
        if let Some(mut tempo) = project.song(song).map(|s| s.tempo) {
            let label = ui.label(Text::Tempo.name());
            let r = ui
                .add(
                    egui::DragValue::new(&mut tempo)
                        .range(TEMPO_RANGE.0..=TEMPO_RANGE.1)
                        .speed(0.5)
                        .fixed_decimals(1)
                        .suffix(" BPM"),
                )
                .labelled_by(label.id);
            let r = tip(r, Text::Tempo);
            actions.extend(edit(&r, || Command::SetTempo { song, tempo }));
            // The wheel steps it a whole beat a minute a notch.
            let steps = wheel::steps(ui, &r);
            if steps != 0 {
                let to = (tempo.round() + f64::from(steps)).clamp(TEMPO_RANGE.0, TEMPO_RANGE.1);
                let command = Command::SetTempo { song, tempo: to };
                actions.push(Action::Turn {
                    id: r.id.value(),
                    command,
                });
            }
        }
        if tip(ui.button(Text::Undo.name()), Text::Undo).clicked() {
            actions.push(Action::Undo);
        }
        if tip(ui.button(Text::Redo.name()), Text::Redo).clicked() {
            actions.push(Action::Redo);
        }
    }
}

/// A horizontal fader for `param` that fingers move through the gesture
/// kernel, each from where the fader stands, never jumping to the touch;
/// egui only gives it focus. Arrow keys, the wheel and assistive actions
/// step it.
pub(crate) fn fader(
    ui: &mut Ui,
    project: &Project,
    param: Param,
    label: String,
    tokens: &Tokens,
    asks: &mut Asks,
) {
    let size = vec2(ui.spacing().slider_width, ui.spacing().interact_size.y);
    let (rect, r) = ui.allocate_exact_size(size, Sense::focusable_noninteractive());
    let value = param.value(project);
    let travel = param.travel(project);

    r.widget_info(|| WidgetInfo::slider(true, value, &label));
    steer(ui, &r, Target::Param(param), travel, Sideways::Across, asks);

    // The thumb's centre runs between the ends, inset by its radius.
    let radius = rect.height() / 2.0;
    let length = rect.width() - 2.0 * radius;
    if ui.is_rect_visible(rect) {
        // A slot in the well, lit up to the thumb; the thumb is a key cap,
        // ringed in the focus colour while the keys move it.
        let (c, s) = (&tokens.colours, &tokens.sizes);
        let rail = Rect::from_min_max(
            pos2(rect.left() + radius, rect.center().y - s.stroke),
            pos2(rect.right() - radius, rect.center().y + s.stroke),
        );
        let x = rail.left() + travel as f32 * length;
        let painter = ui.painter();
        painter.rect_filled(rail, s.stroke, colour(c.well));
        let fill = Rect::from_min_max(rail.min, pos2(x, rail.max.y));
        painter.rect_filled(fill, s.stroke, colour(c.on));
        let ring = if r.has_focus() {
            Stroke::new(s.stroke_bold, colour(c.focus))
        } else {
            Stroke::new(s.stroke, colour(c.edge))
        };
        let thumb = Pos2::new(x, rect.center().y);
        painter.circle(thumb, radius * 0.75, colour(c.raised), ring);
    }
    ui.monospace(readout(param, value));
    let target = Target::Param(param);
    asks.controls.push(Control {
        owner: r.id.value(),
        rect,
        policy: Policy::Newest,
        per_point: [1.0 / f64::from(length), 0.0],
        target,
        swipes: false,
    });
}

/// Steps a page key moves a slider.
const PAGE: i32 = 10;

/// Which arrow keys move a slider, and so which the focus keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sideways {
    /// Right raises, left lowers.
    Across,
    /// Up raises, down lowers.
    Upright,
}

/// Moves `param` as the keys, the wheel and assistive actions ask of the
/// slider `r`, from `travel`, and says its range and actions to a
/// screen reader.
pub(crate) fn steer(
    ui: &Ui,
    r: &Response,
    param: Target,
    travel: f64,
    way: Sideways,
    asks: &mut Asks,
) {
    let (min, max) = param.range();
    let mut steps = 0;
    if r.has_focus() {
        // The slider's own arrows step it rather than move the focus.
        let filter = EventFilter {
            horizontal_arrows: way == Sideways::Across,
            vertical_arrows: way == Sideways::Upright,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        let (up, down) = match way {
            Sideways::Across => (Key::ArrowRight, Key::ArrowLeft),
            Sideways::Upright => (Key::ArrowUp, Key::ArrowDown),
        };
        steps += ui.input(|i| count(i.num_presses(up), i.num_presses(down)));
        // The page keys take ten steps.
        let pages = ui.input(|i| count(i.num_presses(Key::PageUp), i.num_presses(Key::PageDown)));
        steps += pages.saturating_mul(PAGE);
        // Home and End go to its ends; Delete takes its value away: a held
        // step's lock, or else back to the default.
        let (home, end, gone) = ui.input(|i| {
            let n = |key| i.num_presses(key) > 0;
            (
                n(Key::Home),
                n(Key::End),
                n(Key::Delete) || n(Key::Backspace),
            )
        });
        if gone {
            asks.actions.push(Action::Edit(param.unset()));
        } else if home || end {
            asks.actions
                .push(Action::Edit(param.to(if end { 1.0 } else { 0.0 })));
        }
    }
    let set_to = ui.input(|i| {
        let asked = |action| i.num_accesskit_action_requests(r.id, action);
        steps += count(
            asked(accesskit::Action::Increment),
            asked(accesskit::Action::Decrement),
        );
        i.accesskit_action_requests(r.id, accesskit::Action::SetValue)
            .filter_map(|request| match request.data {
                Some(ActionData::NumericValue(v)) => Some(v),
                _ => None,
            })
            .last()
    });
    let step = param.key_step();
    let at = |steps: i32| (travel + f64::from(steps) * step).clamp(0.0, 1.0);
    if steps != 0 {
        asks.actions.push(Action::Edit(param.to(at(steps))));
    }
    let turned = wheel::steps(ui, r);
    if turned != 0 {
        asks.actions.push(Action::Turn {
            id: r.id.value(),
            command: param.to(at(turned)),
        });
    }
    if let Some(v) = set_to {
        asks.actions.push(Action::Edit(param.set(v)));
    }

    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_min_numeric_value(min);
        node.set_max_numeric_value(max);
        node.add_action(accesskit::Action::SetValue);
        if travel < 1.0 {
            node.add_action(accesskit::Action::Increment);
        }
        if travel > 0.0 {
            node.add_action(accesskit::Action::Decrement);
        }
    });
}

/// Presses up less presses down.
pub(crate) fn count(up: usize, down: usize) -> i32 {
    i32::try_from(up).unwrap_or(i32::MAX) - i32::try_from(down).unwrap_or(i32::MAX)
}

/// A value as a fixed-width figure, so the row never shifts under a finger.
fn readout(param: Param, value: f64) -> String {
    let d = param.descriptor;
    match d.unit {
        Unit::Db if d.curve == Curve::Fader && value <= f64::from(FADER_OFF_DB) => {
            format!("{:>8}", "off")
        }
        Unit::Db => format!("{value:>+5.1} dB"),
        Unit::Percent => format!("{:>5.0} %", value * 100.0),
        _ => format!("{value:>8.2}"),
    }
}

/// What a control's response asks: while pressed, its gesture, one undo
/// step however long the drag; otherwise an edit when its value changed
/// (a key, an assistive action).
fn edit(r: &Response, command: impl FnOnce() -> Command) -> Option<Action> {
    let command = r.changed().then(command);
    if r.is_pointer_button_down_on() {
        Some(Action::Gesture {
            id: r.id.value(),
            command,
        })
    } else {
        command.map(Action::Edit)
    }
}

/// Acts on the press, not the release, so a transport key sounds when the
/// finger lands; a tap pressed and let go within one frame, as a host
/// that gathers a frame's input may send it, acts then. Keyboard and
/// assistive clicks still count.
pub(crate) fn pressed(ui: &Ui, r: &Response) -> bool {
    let landed = ui.input(|i| {
        i.events.iter().any(|e| {
            matches!(e, Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. }
                if r.interact_rect.contains(*pos))
        })
    });
    (landed && (r.is_pointer_button_down_on() || r.clicked()))
        || (r.clicked() && !r.clicked_by(PointerButton::Primary))
}

/// The settings gear, half out from under the device's right edge: a
/// tap opens Settings, and a hold the stats. Under a pointer it slides
/// out, and pressed it slides under.
fn gear(ui: &Ui, device: Rect, tokens: &Tokens, actions: &mut Vec<Action>) {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let centre = pos2(device.right(), device.top() + GEAR_DOWN);
    let half = Rect::from_min_max(
        pos2(centre.x, centre.y - GEAR_HALF),
        pos2(centre.x + GEAR_HALF, centre.y + GEAR_HALF),
    );
    let reach = Rect::from_min_max(half.min - vec2(0.0, GEAR_REACH.y), half.max + GEAR_REACH);
    let r = ui.interact(reach, ui.make_persistent_id("gear"), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, Text::ShowSettings.name()));
    let to = if r.is_pointer_button_down_on() {
        -GEAR_IN
    } else if r.hovered() {
        GEAR_OUT
    } else {
        0.0
    };
    // With motion reduced, egui animates nothing, nor does the gear.
    let slide = if ui.style().animation_time > 0.0 {
        GEAR_SLIDE
    } else {
        0.0
    };
    let by = ui.ctx().animate_value_with_time(r.id, to, slide);
    let mut outside = Rect::EVERYTHING;
    outside.min.x = device.right();
    let painter = ui.painter().with_clip_rect(outside);
    paint::gear(&painter, &GEAR, centre + vec2(by, 0.0), GEAR_TURN, tokens);
    if r.has_focus() {
        let ring = Stroke::new(s.stroke_bold, colour(c.focus));
        let end = round(GEAR_HALF + 2.0);
        let corners = CornerRadius {
            nw: 0,
            sw: 0,
            ne: end,
            se: end,
        };
        ui.painter()
            .rect_stroke(half.expand(2.0), corners, ring, StrokeKind::Outside);
    }
    let held: bool = ui.data(|d| d.get_temp(r.id)).unwrap_or(false);
    let down = r.is_pointer_button_down_on();
    if held && !down {
        ui.data_mut(|d| d.remove::<bool>(r.id));
    }
    if down && !held {
        let since = ui.input(|i| i.pointer.press_start_time().map(|t| i.time - t));
        let since = since.unwrap_or(0.0);
        if since >= bar::HOLD_S {
            ui.data_mut(|d| d.insert_temp(r.id, true));
            actions.push(Action::Sheet(Some(Sheet::Stats)));
        } else {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(bar::HOLD_S - since));
        }
    }
    // The release that ends a hold was the hold's.
    if r.clicked() && !held {
        actions.push(Action::Sheet(Some(Sheet::Settings)));
    }
}

/// `r` with the table's tip for `text` on hover.
pub(crate) fn tip(r: Response, text: Text) -> Response {
    match text.tip_parts() {
        Some((tip, _)) => r.on_hover_text(tip),
        None => r,
    }
}
