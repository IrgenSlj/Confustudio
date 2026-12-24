//! The views. They read the session each frame and return actions; they
//! never write the song. The device sits on the bench at the stage's
//! scale, its chassis drawn as the sheets draw it: the wordmark in the
//! head, the transport keys down the screen, the tempo under it, and in
//! the middle the pads, the mixer or the songs.

use core::time::Duration;

use confu_engine::status::{self, Status};
use confu_session::{Input, Session, State};
use confu_song::BlockId;
use confu_widgets::dots::{Grille, Led, Panel};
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
    Event, EventFilter, Key, PointerButton, Rect, Response, Sense, Stroke, Ui, Vec2, WidgetInfo,
    vec2,
};

use crate::app::Action;
use crate::bar;
use crate::card::Notes;
use crate::chassis::{Chassis, KEYS, PAD};
use crate::control::{Control, Dial, Sideways, Target};
use crate::curved::Curves;
use crate::look::{Look, Looks};
use crate::mode::{Area, Cx, Mode as _, Views};
use crate::panel::Panels;
use crate::product::{self, Product, Set};
use crate::pull;
use crate::saver::{self, Saver};
use crate::screen;
use crate::settings::Settings;
use crate::setup::{Console, Setup};
use crate::sheet::{Page, Sheet};
use crate::speaker::Slide;
use crate::stage::{Shows, Stage};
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
pub(crate) const SCREEN_CORNER: u8 = 8;

/// The rule beside the screen's keys.
const KEY_RULE: Rgba = Rgba::hex(0xff_ff_ff_24);
/// The keys' outer corners, at the column's ends, and the rest.
const KEY_END: u8 = 6;
const KEY_CORNER: u8 = 2;
/// A key's icon stands half its width tall, at most this.
const ICON_MOST: f32 = 56.0;

/// How far the Zoom in key, or a double tap on bare space, moves in.
pub(crate) const ZOOM_IN: f32 = 1.5;

/// The settings gear: a ring of small teeth and a hole, its centre this far
/// in from the right edge and down from the top; a third of it shows, the
/// rest under the edge.
const GEAR: paint::Gear = paint::Gear {
    teeth: 24,
    tip: 42.0,
    root: 35.0,
    hole: 12.0,
};
const GEAR_AT: Vec2 = vec2(14.28, 60.0);
/// Its key: how far a press reaches past what shows, outwards and along
/// the edge.
const GEAR_REACH: Vec2 = vec2(20.5, 6.0);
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
    /// How far a finger turns a knob through on a phone, in points; none
    /// elsewhere, where each knob has its own.
    pub turn: Option<f32>,
    /// The owners of the controls fingers hold.
    pub held: Vec<u64>,
    /// The controls curves have a say in now.
    pub curves: Curves,
    /// The controls fingers can land on.
    pub controls: Vec<Control>,
    /// What controls lie on over the device, a panel or its scrolled part,
    /// by layer and in points: it keeps fingers off what is under it. One
    /// that a finger slides comes with its ID, for [`pull::of`].
    pub over: Vec<(egui::LayerId, Rect, Option<egui::Id>)>,
    /// The pads fingers can land on: each one's owner, where it lies in
    /// points, and its step, or its place when the pads are keys.
    pub pads: Vec<(u64, Rect, usize)>,
    /// Whether the pads are keys.
    pub keys: bool,
    /// The track keys fingers can land on: each one's owner, where it
    /// shows in points, its track and its place.
    pub strip: Vec<(u64, Rect, crate::strip::Key)>,
    /// Other zones where every finger is its own: each one's owner, and
    /// where it lies in points.
    pub zones: Vec<(u64, Rect)>,
    /// The wheel no view took, in the page's pixels.
    pub wheel: Vec2,
    /// The block whose spectrum shows: the engine measures only that one.
    pub watch: Option<BlockId>,
    /// The module the screen's picture is of, and whether it shows its
    /// spectrum or its waveform.
    pub look: Option<(BlockId, bool)>,
    /// The recording that shows and nothing is known of, by its digest.
    pub study: Option<String>,
    /// The loudness shows, so the engine is to measure it.
    pub loudness: bool,
}

impl Asks {
    /// Whether the knob `r` reads its value in the place of its name: under
    /// a pointer, in a finger's hold or in the keyboard's focus.
    pub(crate) fn reads(&self, r: &Response) -> bool {
        r.hovered()
            || r.has_focus()
            || r.is_pointer_button_down_on()
            || self.held.contains(&r.id.value())
    }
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
    pub(crate) room: Rect,
    pub(crate) setup: Option<Setup>,
    pub(crate) drawer_layout: bool,
    pub(crate) switch: bool,
    /// Pixels a point: the bench keys keep their size in pixels.
    pub scale: f32,
    /// Explicit zoom, independent of the window's fit scale.
    pub(crate) zoom: f32,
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
    /// The tab of the console on the bench: its look is by it.
    pub(crate) tab: u8,
}

impl Bench {
    /// The consoles that front the bench in the window `screen`: the one
    /// that speaks, in hand or else in the middle, and the one in the
    /// middle, which has the gear.
    fn fronts(&self, screen: Rect) -> [Rect; 2] {
        let Some(setup) = self.setup else {
            return [self.device; 2];
        };
        // Of two as near, the one in hand.
        let off = |c: &Console| {
            let off = (c.rect(self.room).center().x - screen.center().x).abs();
            off - f32::from(u8::from(c.tab == self.set.on()))
        };
        let near = (setup.consoles().iter()).min_by(|a, b| off(a).total_cmp(&off(b)));
        let near = near.map_or(self.device, |c| c.rect(self.room));
        let in_hand = screen.intersects(self.device);
        [if in_hand { self.device } else { near }, near]
    }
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
    /// What the last finger down on a control moves.
    pub touched: Option<&'a crate::control::Control>,
    /// What is known of the song's recordings.
    pub studies: &'a crate::studies::Studies,
}

/// What the dot display says this frame, and its grille's textures.
pub struct Voice<'a> {
    /// The grille, drilled once a density.
    pub panel: &'a mut Panel,
    pub(crate) neighbour: &'a mut Option<Panel>,
    /// The dot columns going by, and the hole the first stands over.
    pub dots: Option<(&'a [u8], i64)>,
    /// The message a status reads out.
    pub status: Option<&'a str>,
    /// How far through its life a kick's ring of light is, from 0 to 1.
    pub ring: Option<f32>,
    /// The grille's size, a part of its rest size, while a kick swells it.
    pub swell: f32,
}

impl Voice<'_> {
    /// A kick swells the grille at `insert` about its middle, the housing
    /// still.
    fn swelled(&self, insert: Rect) -> TSTransform {
        let about = insert.center().to_vec2();
        TSTransform::new(about * (1.0 - self.swell), self.swell)
    }
}

/// Draws the bench, the device on it and every view inside, and collects
/// what they ask for.
pub fn show(
    ui: &mut Ui,
    session: &Session,
    looks: &Looks,
    icons: &Icons,
    bench: Bench,
    (mut voice, glass, middle, keys): (Voice<'_>, Glass<'_>, Middle<'_>, &mut Strip),
    asks: &mut Asks,
) {
    let tokens = &looks.all.tokens;
    let c = &tokens.colours;
    let bench = product::carried(ui, bench);
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(colour(c.surface)))
        .show(ui, |ui| {
            // The room's printed grid, placed from the device's corner.
            let room = Dotted {
                pitch: tokens.sizes.room_dot_pitch,
                size: tokens.sizes.room_dot_size,
            };
            let all = (ui.max_rect(), CornerRadius::ZERO);
            room.paint(ui.painter(), all, c.room_dot, bench.room.min);
            middle.views.faces.begin();
            let selected = bench.set.slot();
            let mut draw = |ui: &mut Ui, bench: Bench, slot, look: &Look| {
                let tokens = &look.tokens;
                let cx = Cx {
                    tokens,
                    look: look.id,
                    ..middle.cx
                };
                let chassis = Chassis::of(bench.device);
                let row = egui::Layout::left_to_right(egui::Align::Center);
                let head = chassis.head;
                let head = Rect::from_min_max(head.min + vec2(WORDMARK_INSET, 0.0), head.max);
                if bench.product != Product::Gb1 {
                    shell(ui.painter(), &chassis, tokens.colours.body, tokens);
                    // Reuse the board at its layout and zoom, and move it here.
                    let corner = bench.device.min.to_vec2();
                    let faces = &mut middle.views.faces;
                    paint::moved(ui, TSTransform::from_translation(corner), |ui| {
                        let at = (bench.zoom, bench.grown);
                        let live = product::face(
                            ui,
                            look,
                            at,
                            (bench.product, bench.set.skin_at(bench.tab)),
                        );
                        crate::faces::show(ui, tokens, (slot, corner), live, faces, asks);
                    });
                    if let (Product::Pl1, Some(slot)) = (bench.product, slot) {
                        rule(ui.painter(), &chassis);
                        let number = bench.set.number_of(slot);
                        crate::deck::show(ui, &chassis, (tokens, icons), (slot, number));
                    }
                } else {
                    body(ui, &chassis, tokens.colours.body, tokens);
                }
                band(ui, head, row, |ui| {
                    wordmark(ui, tokens, &mut asks.actions);
                });
                speaker(ui, &chassis, tokens, bench, &mut voice, &mut asks.actions);
                if bench.product != Product::Gb1 {
                    return;
                }
                let open = middle.views.panels;
                // The keys stay under the screensaver for assistive tools.
                let tiles = (session, open);
                let instrument = transport(ui, &chassis, tiles, tokens, icons, &mut asks.actions);
                let (saver, now, still) = (&mut *glass.saver.0, glass.saver.1, glass.saver.2);
                if saver.shows() {
                    let playing = (glass.engine).is_some_and(|s| s.flags & status::PLAYING != 0);
                    let at = (saver, now, still);
                    let band = (session, tokens);
                    let stage = (chassis.screen, keys.first());
                    saver::show(ui, stage, band, at, playing, &mut asks.actions);
                } else {
                    let mixer = middle.views.area == Area::Mixer;
                    let asked = middle.views.mixer.asked(session);
                    let display = screen::display(chassis.glass());
                    let hit = |seq| now - saver.hit(seq);
                    let scene = crate::picture::Scene {
                        session,
                        engine: glass.engine.as_ref(),
                        area: middle.views.area,
                        studies: glass.studies,
                        modes: middle.cx.modes,
                        held: middle.views.seq.held.filter(|_| !mixer),
                        locking: middle.cx.scene,
                        bank: middle.views.wheel.bank,
                        touched: glass.touched,
                        hit: &hit,
                        meters: &middle.views.mixer.meters,
                        calm: still,
                        tokens,
                    };
                    let foot = crate::card::Foot {
                        session,
                        engine: glass.engine.as_ref(),
                        notes: glass.notes,
                        on: glass.settings.status,
                        touched: (glass.touched).map(|t| {
                            let project = session.project();
                            let value = asks.curves.shown(&t.target, project).0;
                            t.target.says(project, value)
                        }),
                        hint: crate::picture::hint(&scene),
                        waits: asks.curves.wait(),
                    };
                    if let Some(target) = asked {
                        screen::warn(ui, display, (target, session.project()), tokens);
                    } else {
                        let place = (glass.engine.as_ref(), glass.settings);
                        let actions = &mut asks.actions;
                        screen::show(ui, chassis.glass(), session, place, tokens, actions);
                        crate::card::lines(ui, display, &foot, tokens, actions);
                        let body = screen::body(chassis.glass());
                        crate::picture::show(ui, body, &scene, asks);
                    }
                    let held = middle.views.seq.held.filter(|_| !mixer);
                    let scene = middle.cx.scene;
                    let modes = middle.cx.modes;
                    let state = (middle.views.wheel, modes, mixer, held, scene, glass.touched);
                    let wheel = screen::wheel(chassis.glass());
                    crate::sliders::show(ui, wheel, session, state, tokens, asks);
                    if asked.is_none() {
                        crate::card::show(ui, display, &foot, tokens, &mut asks.actions);
                    }
                    saver.ripple(ui, now, still);
                }
                (middle.views.perform).show(&cx, ui, chassis.under, asks);
                // The mixer's strips and the track keys move as one.
                let above = (middle.views.area == Area::Mixer).then_some(chassis.middle);
                crate::strip::lay(ui, (chassis.strip, bench.scale), session, keys, above);
                middle.views.mixer.scroll = keys.scroll();
                middle.views.mixer.open = keys.open;
                middle.views.mixer.picked = !keys.picked.is_empty();
                middle.views.mixer.folded.clone_from(&keys.folded);
                middle.views.effects.folded.clone_from(&keys.folded);
                (middle.views.shown()).show(&cx, ui, chassis.middle, asks);
                let shown = open.effects.then(|| middle.views.effects.chain(session));
                keys.faults = cx.trips.chains(session.project(), shown.flatten());
                crate::strip::show(ui, (session, tokens, icons), keys, asks);
                crate::side::track_pads(ui, &chassis, keys.playing(), tokens, &mut asks.actions);
                let mut side = |ui: &mut Ui| {
                    let state = (middle.views.area, open, cx.trips.rack());
                    crate::side::show(ui, &chassis, state, tokens, &mut asks.actions)
                };
                // Above a drawer's veil, so the tabs stay in reach.
                let fx = if bench.drawer_layout && open.any() {
                    egui::Area::new(egui::Id::unique("side keys"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(chassis.device.right_top())
                        .constrain(false)
                        .show(ui.ctx(), side)
                        .inner
                } else {
                    side(ui)
                };
                let keys = (&icons.close, [instrument, fx]);
                crate::panel::show(ui, (&mut *middle.views, &cx), bench, keys, asks);
            };
            if let Some(setup) = bench.setup {
                let picked = bench::draw_setup(ui, bench, setup, looks, draw);
                asks.actions.extend(picked);
            } else {
                draw(ui, bench, selected, &looks.of(&bench.set, bench.tab));
            }
            // One voice and one gear, however many consoles show.
            let [speaks, turns] = bench.fronts(ui.clip_rect());
            say(ui, &Chassis::of(speaks), &voice);
            gear(ui, turns, tokens, &mut asks.actions);
            // A whole setup shows them all already.
            let place = match bench.setup {
                None => Some(bench.device),
                Some(setup) if setup.is_pair() => Some(setup.consoles()[0].rect(bench.room)),
                Some(_) => None,
            };
            if let Some(device) = place {
                let chassis = Chassis::of(device);
                let (set, pair) = (&bench.set, bench.setup.is_some());
                let actions = &mut asks.actions;
                crate::side::switch(ui, &chassis, (set, pair), tokens, actions);
            }
            middle.views.faces.end();
        });
    // After the device, so the keyboard reaches the set's bar last. A drawer
    // lies where it stands.
    if !(bench.drawer_layout && middle.views.panels.any()) {
        product::bar(ui, tokens, bench, asks);
    }
    bench_keys(ui, tokens, bench, asks);
}

/// The chassis: the shell, the screen, the rule beside the transport.
fn body(ui: &Ui, chassis: &Chassis, fill: Rgba, tokens: &Tokens) {
    let c = &tokens.colours;
    let painter = ui.painter();
    shell(painter, chassis, fill, tokens);
    let screen = CornerRadius::same(SCREEN_CORNER);
    paint::rounded_box(
        painter,
        chassis.screen,
        screen,
        c.screen,
        &tokens.shadows.screen,
    );
    rule(painter, chassis);
}

/// The rule beside the screen's keys.
fn rule(painter: &egui::Painter, chassis: &Chassis) {
    let column = chassis.transport();
    painter.vline(
        column.right() - 0.5,
        column.y_range(),
        Stroke::new(1.0, colour(KEY_RULE)),
    );
}

/// The body every product shares, with its shadow and its screws.
fn shell(painter: &egui::Painter, chassis: &Chassis, fill: Rgba, tokens: &Tokens) {
    let edge = round(tokens.sizes.radius_edge);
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
        fill,
        &tokens.shadows.device,
    );
    for (at, turn) in chassis.screws() {
        paint::screw(painter, at, turn, fill, tokens);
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

/// Fit and Zoom in, on the bench under the consoles, at their own size in
/// pixels whatever the zoom; they scale whole with the stripe of bench there.
fn bench_keys(ui: &Ui, tokens: &Tokens, bench: Bench, asks: &mut Asks) {
    let whole = bench.setup.is_some_and(|s| !s.is_pair());
    // It names where it goes.
    let view = if whole {
        Text::ConsoleView
    } else {
        Text::DecksView
    };
    let keys = [
        (
            whole && bench.set.blend_slots().is_some(),
            Text::LoadTake,
            Action::Page(crate::app::Ask::Take),
        ),
        (bench.switch, view, Action::SwitchBench(Shows::All)),
        (bench.zoom_in, Text::ZoomIn, Action::Zoom(ZOOM_IN)),
        (bench.fit, Text::Fit, Action::Fit),
    ];
    if !keys.iter().any(|k| k.0) {
        return;
    }
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let point = 1.0 / bench.scale;
    let screen = ui.ctx().content_rect();
    let window = screen.size() * bench.scale;
    let (corner, tall) = Stage::keys(window, (s.touch_min, s.space_3));
    let top = corner.y;
    let share = tall / s.touch_min;
    let label = &tokens.styles.label_11;
    let size = label.size * share;
    let word = |text: Text| {
        let word = egui::RichText::new(text.name().to_uppercase())
            .size(size * point)
            .extra_letter_spacing(label.tracking * size * point)
            .color(colour(c.milk_50));
        egui::WidgetText::from(word).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::FontSelection::Default,
        )
    };
    // From the right edge of a console in the middle; a finger takes each
    // from the console's padding down to the window's edge, and halfway to
    // its neighbours.
    let mut right = screen.left() + corner.x * point;
    let foot = Stage::FIT.device(window).bottom() - PAD[2] * Stage::FIT.scale(window);
    let up = ((s.touch_min - tall) / 2.0).min(top - foot).max(0.0);
    let (gap, reach) = (s.space_2 * share, egui::Rangef::new(top - up, window.y));
    let placed: Vec<_> = (keys.into_iter().rev().filter(|k| k.0))
        .map(|(_, text, action)| {
            let word = word(text);
            let wide = (word.size().x + 2.0 * s.space_4 * share * point).max(tall * point);
            let at = screen.min + vec2(0.0, top * point);
            let face =
                Rect::from_min_size(egui::pos2(right - wide, at.y), vec2(wide, tall * point));
            right = face.left() - gap * point;
            let takes = Rect::from_x_y_ranges(
                face.x_range().expand(gap / 2.0 * point),
                (reach.min * point + screen.top())..=(reach.max * point + screen.top()),
            );
            (face, takes, word, text, action)
        })
        .collect();
    let taken = placed.iter().fold(Rect::NOTHING, |all, k| all.union(k.1));
    egui::Area::new(egui::Id::unique("bench keys"))
        .order(egui::Order::Foreground)
        .fixed_pos(taken.min)
        .default_size(taken.size())
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.expand_to_include_rect(taken);
            // Read from the left.
            for (face, takes, word, text, action) in placed.into_iter().rev() {
                let r = ui.interact(
                    takes,
                    egui::Id::unique(("bench key", text.name())),
                    Sense::click(),
                );
                r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, text.name()));
                let r = tip(r, text);
                let corner = CornerRadius::same(round(s.radius_round));
                ui.painter().rect_filled(face, corner, colour(c.ink_900));
                let at = face.center() - word.size() / 2.0;
                ui.painter().galley(at, word, colour(c.milk_50));
                crate::side::ring(ui, &r, (face, corner), tokens);
                if pressed(ui, &r) {
                    asks.actions.push(action);
                }
            }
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

/// The grille of the console at `chassis`, as wide as its head holds.
fn grille(chassis: &Chassis, voice: &Voice<'_>) -> Option<Grille> {
    let wide = voice.panel.grille();
    let cols = chassis.grille_cols(wide.pitch)?;
    Some(Grille { cols, ..wide })
}

/// What the dot display says, in the light of the grille of the console at
/// `chassis`, and a status that reads each message out.
fn say(ui: &mut Ui, chassis: &Chassis, voice: &Voice<'_>) {
    let Some(grille) = grille(chassis, voice) else {
        return;
    };
    let panel = [Some(&*voice.panel), voice.neighbour.as_ref()]
        .into_iter()
        .flatten()
        .find(|panel| panel.grille() == grille);
    let (_, insert) = chassis.speaker(grille.size());
    let (dots, start) = voice.dots.unwrap_or((&[], 0));
    if let Some(panel) = panel {
        paint::moved(ui, voice.swelled(insert), |ui| {
            panel.light(ui.painter(), insert.min, |col, row| {
                if grille.spells(dots, start, col, row) {
                    return Led::On;
                }
                match voice.ring.map(|age| grille.ring(col, row, age)) {
                    Some(light) if light > 0.0 => Led::Glow(light),
                    _ => Led::Off,
                }
            });
        });
    }
    // A live region there from the first frame, so each message is news.
    let status = ui.interact(insert, egui::Id::unique("dot status"), Sense::hover());
    ui.ctx().accesskit_node_builder(status.id, |node| {
        node.set_role(accesskit::Role::Status);
        node.set_live(accesskit::Live::Polite);
        node.set_value(voice.status.unwrap_or_default());
    });
}

/// The dot display at the head's right: its housing and the grille, lit by
/// [`say`], a tap that plays the focused track, and a press that slides
/// along it stepping the edit history.
fn speaker(
    ui: &mut Ui,
    chassis: &Chassis,
    tokens: &Tokens,
    bench: Bench,
    voice: &mut Voice<'_>,
    actions: &mut Vec<Action>,
) {
    let Some(grille) = grille(chassis, voice) else {
        return;
    };
    let (housing, insert) = chassis.speaker(grille.size());
    let swell = voice.swelled(insert);
    let panel = if grille == voice.panel.grille() {
        &mut *voice.panel
    } else {
        let panel = voice.neighbour.get_or_insert_with(|| Panel::new(grille));
        if panel.grille() != grille {
            *panel = Panel::new(grille);
        }
        panel
    };
    let look = &tokens.speaker;
    let painter = ui.painter();
    paint::rounded_box(
        painter,
        housing,
        SPEAKER_CORNERS,
        look.face,
        &tokens.shadows.well,
    );
    paint::moved(ui, swell, |ui| {
        panel.paint(ui.painter(), insert.min, GRILLE_CORNERS, look);
    });
    let id = ui.make_persistent_id("dot display");
    // Its slide's two ways, for assistive tools.
    for (text, action) in [(Text::Undo, Action::Undo), (Text::Redo, Action::Redo)] {
        let r = ui.interact(insert, id.with(text.name()), Sense::hover());
        r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, text.name()));
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.add_action(egui::accesskit::Action::Click);
        });
        let asked =
            ui.input(|i| i.has_accesskit_action_request(r.id, egui::accesskit::Action::Click));
        if asked {
            actions.push(action);
        }
    }
    // A press that moves is a slide, never also a tap.
    let r = ui.interact(housing, id, Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, Text::DotDisplay.name()));
    let r = tip(r, Text::DotDisplay);
    if r.clicked() {
        actions.push(Action::Audition);
    }
    let Some(pull) = pull::of(ui, &r) else {
        return;
    };
    let mut slide: Slide = (ui.data(|d| d.get_temp(id)))
        .filter(|_| !pull.began)
        .unwrap_or_default();
    let by = match pull.state {
        pull::State::Cancelled => slide.back(),
        // The step is the window's, whatever the zoom.
        _ => slide.to(pull.gone.x * bench.scale, pull.gone.y * bench.scale),
    };
    ui.data_mut(|d| d.insert_temp(id, slide));
    let step = if by < 0 { Action::Undo } else { Action::Redo };
    actions.extend(std::iter::repeat_n(step, by.unsigned_abs() as usize));
}

mod transport;
use transport::transport;
pub(crate) use transport::{Button, Tone, tile, transport_key};
mod bench;

/// Steps a page key moves a slider.
const PAGE: i32 = 10;

/// Moves `param` as the keys, the wheel and assistive actions ask of the
/// upright slider `r`, from `travel`, and says its range and actions to a
/// screen reader. Where a swipe moves the rail, a sideways wheel is left
/// for it.
pub(crate) fn steer(
    ui: &Ui,
    r: &Response,
    param: Target,
    travel: f64,
    sideways: Sideways,
    asks: &mut Asks,
) {
    let (min, max) = param.range();
    let mut steps = 0;
    if r.has_focus() {
        // Its arrows step it, up and right one way, rather than move the
        // focus.
        let filter = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        let arrows = |i: &egui::InputState| {
            let n = |key| i.num_presses(key);
            count(
                n(Key::ArrowUp) + n(Key::ArrowRight),
                n(Key::ArrowDown) + n(Key::ArrowLeft),
            )
        };
        steps += ui.input(arrows);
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
    let mut turn = |steps| {
        asks.actions.push(Action::Turn {
            id: r.id.value(),
            command: param.to(at(steps)),
        });
    };
    if steps != 0 {
        turn(steps);
    }
    let turned = match sideways {
        // A tempo is set by the beat, so the wheel takes a line for each.
        _ if matches!(param, Target::Song(Dial::Tempo(_))) => wheel::steps(ui, r),
        Sideways::Rests => wheel::upright(ui, r),
        _ => wheel::turns(ui, r),
    };
    if turned != 0 {
        turn(turned);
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
    asks.curves.say(ui, r, &param);
}

/// Presses up less presses down.
pub(crate) fn count(up: usize, down: usize) -> i32 {
    i32::try_from(up).unwrap_or(i32::MAX) - i32::try_from(down).unwrap_or(i32::MAX)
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

/// The settings gear, a third out from under the device's right edge: a
/// tap opens Settings, and a hold the stats. Under a pointer it slides
/// out, and pressed it slides under.
fn gear(ui: &Ui, device: Rect, tokens: &Tokens, actions: &mut Vec<Action>) {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let centre = device.right_top() + vec2(-GEAR_AT.x, GEAR_AT.y);
    let whole = Rect::from_center_size(centre, Vec2::splat(2.0 * GEAR.tip));
    let shows = whole.with_min_x(device.right());
    let reach = Rect::from_min_max(shows.min - vec2(0.0, GEAR_REACH.y), shows.max + GEAR_REACH);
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
    paint::gear(&painter, &GEAR, centre + vec2(by, 0.0), tokens);
    if r.has_focus() {
        let ring = Stroke::new(s.stroke_bold, colour(c.focus));
        painter.circle_stroke(centre, GEAR.tip + 2.0 + s.stroke_bold / 2.0, ring);
    }
    let sheet = match press(ui, &r) {
        Some(Press::Tap) => Sheet::Settings(Page::General),
        Some(Press::Hold) => Sheet::Stats,
        None => return,
    };
    actions.push(Action::Sheet(Some(sheet)));
}

/// How a control that also takes a hold was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Press {
    Tap,
    Hold,
}

/// What `r` was pressed for this frame. A hold counts while it is still
/// down, and its release adds nothing.
pub(crate) fn press(ui: &Ui, r: &Response) -> Option<Press> {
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
            return Some(Press::Hold);
        }
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(bar::HOLD_S - since));
    }
    (r.clicked() && !held).then_some(Press::Tap)
}

/// `r` with the table's tip for `text` on hover.
pub(crate) fn tip(r: Response, text: Text) -> Response {
    match text.tip_parts() {
        Some((tip, _)) => r.on_hover_text(tip),
        None => r,
    }
}
