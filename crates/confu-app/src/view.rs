//! The views. They read the session each frame and return actions; they
//! never write the song. The device sits on the bench at the stage's
//! scale, its chassis drawn as the sheets draw it: the wordmark in the
//! head, the transport keys down the screen, the tempo under it, and in
//! the middle the pads, the mixer or the songs.

use confu_engine::status::{self, Status};
use confu_session::Session;
use confu_widgets::dots::{Grille, Led, Panel};
use confu_widgets::paint;
use confu_widgets::print::Dotted;
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{Rgba, Tokens};
use confu_widgets::vector::Icons;
use egui::accesskit::{self};
use egui::emath::TSTransform;
use egui::epaint::CornerRadius;
use egui::{Rect, Response, Sense, Stroke, Ui, Vec2, WidgetInfo, vec2};

use crate::action::Action;
use crate::action::{Area, Panels};
use crate::action::{Page, Sheet};
use crate::asks::{Asks, Press, band, press, pressed, tip};
use crate::bay;
use crate::card::Notes;
use crate::chassis::{Chassis, PAD};
use crate::fonts::WORDMARK;
use crate::look::{Look, Looks};
use crate::mode::{Cx, Mode as _};
use crate::product::{self, Product, Set};
use crate::pull;
use crate::reach;
use crate::saver::{self, Saver};
use crate::screen;
use crate::settings::Settings;
use crate::setup::{Console, Setup};
use crate::speaker::Slide;
use crate::stage::{Shows, Stage, larger};
use crate::strip::Strip;
use crate::transport::transport;
use crate::views::Views;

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

/// The modes, one of them in the middle, and what they read.
pub struct Middle<'a> {
    /// Every mode's state.
    pub views: &'a mut Views,
    /// What they read.
    pub cx: Cx<'a>,
    /// The document of the mixer's pedals, and the channel they are on.
    pub(crate) pedals: Option<(&'a Session, usize)>,
    /// What the player's screen shows.
    pub(crate) seen: crate::deck::Seen<'a>,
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

    /// The bands of the console at `device`. Alone, its side tabs reach
    /// almost to the window's edges; several stand too close for that.
    fn chassis(&self, device: Rect) -> Chassis {
        let wider = match self.setup {
            None => crate::stage::wider(self.scale / self.zoom),
            Some(_) => 0.0,
        };
        Chassis {
            wider,
            ..Chassis::of(device)
        }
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
                let chassis = bench.chassis(bench.device);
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
                        let at = (slot, number, larger(bench.scale));
                        let (seen, faces) = (&middle.seen, &mut middle.views.faces);
                        let look = (tokens, icons);
                        crate::deck::show(ui, &chassis, look, at, seen, faces, asks);
                    }
                } else {
                    body(ui, &chassis, tokens.colours.body, tokens);
                }
                band(ui, head, row, |ui| {
                    wordmark(ui, tokens, &mut asks.actions);
                });
                speaker(ui, &chassis, tokens, bench, &mut voice, &mut asks.actions);
                if let (Product::Mx1(_), Some(slot)) = (bench.product, slot) {
                    let views = &mut *middle.views;
                    let pedals = !views.panels.pedals;
                    if views.faces.opens(!pedals) {
                        let open = Panels {
                            pedals,
                            ..views.panels
                        };
                        asks.actions.push(Action::Panels(open));
                    }
                    if let Some((session, on)) = middle.pedals {
                        views.pedals.insert(on);
                        let cx = Cx {
                            session,
                            scene: None,
                            ..cx
                        };
                        let keys = (&icons.close, [crate::faces::pedals_key(slot); 2]);
                        crate::panel::show(ui, (views, &cx), bench, keys, asks);
                    }
                }
                if bench.product != Product::Gb1 {
                    return;
                }
                let open = middle.views.panels;
                let over = bay::Shows::of(open, middle.cx.settings);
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
                    let mixer = over.is_none() && middle.views.area == Area::Mixer;
                    let asked = middle.views.mixer.asked(session);
                    // PROJECT has the glass to itself.
                    let song = over.is_none() && middle.views.area == Area::Project;
                    // So has the way of the sound through the effects.
                    let chain = (over == Some(bay::Shows::Effects))
                        .then(|| middle.views.effects.chain(session))
                        .flatten();
                    let wide = song || chain.is_some();
                    let display = screen::display(chassis.glass(), wide);
                    let hit = |seq| now - saver.hit(seq);
                    let scene = crate::picture::Scene {
                        session,
                        engine: glass.engine.as_ref(),
                        sound: over == Some(bay::Shows::Instrument),
                        area: middle.views.area,
                        studies: middle.cx.studies,
                        taps: middle.cx.taps,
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
                        touched: match glass.touched {
                            Some(t) => {
                                let project = session.project();
                                let value = asks.curves.shown(&t.target, project).0;
                                Some(t.target.says(project, value))
                            }
                            None => reach::says(ui.ctx(), session, middle.cx.scene)
                                .or_else(|| middle.views.project.hint(session).filter(|_| song)),
                        },
                        hint: if song {
                            Some(Text::HintSong)
                        } else if chain.is_some() {
                            None
                        } else {
                            crate::picture::hint(&scene)
                        },
                        waits: asks.curves.wait(),
                        song,
                    };
                    // What is on show, where that is not the track.
                    let instead = match chain {
                        None => song.then(|| Text::SongTab.name().to_owned()),
                        Some(confu_song::Chain::Voice(_)) => None,
                        Some(chain) => crate::chains::title(session, chain),
                    };
                    if let Some(target) = asked {
                        screen::warn(ui, display, (target, session.project()), tokens);
                    } else {
                        let place = (glass.engine.as_ref(), glass.settings);
                        let actions = &mut asks.actions;
                        let at = (chassis.glass(), display, instead);
                        screen::show(ui, at, session, place, tokens, actions);
                        crate::card::lines(ui, display, &foot, tokens, actions);
                        let body = screen::body(chassis.glass(), display);
                        if song {
                            let from = (session, glass.engine.as_ref());
                            middle.views.project.screen(ui, body, from, tokens);
                        } else if let Some(chain) = chain {
                            bay::way::show(ui, body, (&middle.cx, chain), asks);
                        } else {
                            crate::picture::show(ui, body, &scene, asks);
                        }
                    }
                    let held = middle.views.seq.held.filter(|_| !mixer);
                    let scene = middle.cx.scene;
                    let modes = middle.cx.modes;
                    let state = (middle.views.wheel, modes, mixer, held, scene, glass.touched);
                    if !wide {
                        let wheel = screen::wheel(chassis.glass());
                        crate::sliders::show(ui, wheel, session, state, tokens, asks);
                    }
                    if asked.is_none() {
                        crate::card::show(ui, display, &foot, tokens, &mut asks.actions);
                    }
                    saver.ripple(ui, now, still);
                }
                (middle.views.perform).show(&cx, ui, chassis.under, asks);
                // The mixer's strips and the track keys move as one.
                let above =
                    (over.is_none() && middle.views.area == Area::Mixer).then_some(chassis.middle);
                crate::strip::lay(ui, (chassis.strip, bench.scale), session, keys, above);
                middle.views.mixer.scroll = keys.scroll();
                middle.views.mixer.open = keys.open;
                middle.views.mixer.picked = !keys.picked.is_empty();
                middle.views.mixer.folded.clone_from(&keys.folded);
                middle.views.effects.folded.clone_from(&keys.folded);
                middle.views.middle(&cx, ui, (chassis.middle, over), asks);
                let shown = open.effects.then(|| middle.views.effects.chain(session));
                keys.faults = cx.trips.chains(session.project(), shown.flatten());
                crate::strip::show(ui, (session, tokens, icons), keys, asks);
                crate::side::track_pads(ui, &chassis, keys.playing(), tokens, &mut asks.actions);
                let mut side = |ui: &mut Ui| {
                    let area = over.is_none().then_some(middle.views.area);
                    let state = (area, open, cx.trips.rack());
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
                let chassis = bench.chassis(device);
                let (set, pair) = (&bench.set, bench.setup.is_some());
                let actions = &mut asks.actions;
                crate::side::switch(ui, &chassis, (set, pair), tokens, actions);
            }
            middle.views.faces.end();
            if middle.views.faces.shares() {
                let share = middle.views.perform.tap_share(middle.cx.share);
                asks.actions.push(share);
            }
            let (faces, seen) = (&mut middle.views.faces, &middle.seen);
            let next = |&id: &usize| if faces.nexts(id) { seen.next(id) } else { None };
            (asks.actions).extend(seen.order.iter().flatten().filter_map(next));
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
    let (corner, tall) = Stage::keys(window);
    // Their words are as large as the tapes' names.
    let size = tall * product::NAME / crate::stage::TAPE;
    let word = |text: Text| {
        let word = text.name().to_uppercase();
        let job = crate::side::name(word, size * point, colour(c.milk_50));
        ui.painter().layout_job(job)
    };
    // From the right edge of a console in the middle; a finger takes each
    // from the console's padding, clear of its keys, down to the window's
    // edge, and halfway to its neighbours.
    let mut right = screen.left() + corner.x * point;
    let device = Stage::FIT.device(window);
    let from = device.bottom() - 0.9 * PAD[2] * Stage::FIT.scale(window);
    let gap = s.space_2;
    let placed: Vec<_> = (keys.into_iter().rev().filter(|k| k.0))
        .map(|(_, text, action)| {
            let word = word(text);
            let wide = (word.size().x + 1.2 * tall * point).max(s.touch_min * point);
            let top = screen.top() + corner.y * point;
            let face = Rect::from_min_size(egui::pos2(right - wide, top), vec2(wide, tall * point));
            right = face.left() - gap * point;
            let takes = Rect::from_x_y_ranges(
                face.x_range().expand(gap / 2.0 * point),
                screen.top() + from * point..=screen.bottom(),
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
                // Not cut to whole pixels: as tall as the tapes to a hair.
                let shape = egui::epaint::RectShape::filled(face, corner, colour(c.ink_900));
                ui.painter().add(shape.with_round_to_pixels(false));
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

mod bench;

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
