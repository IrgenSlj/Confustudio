//! The views. They read the session each frame and return actions; they
//! never write the song. The device sits on the bench at the stage's
//! scale, its chassis drawn as the sheets draw it: the wordmark in the
//! head, the transport keys down the screen, the tempo under it, and in
//! the middle the pads, the mixer or the songs.

use confu_engine::status::{self, Status};
use confu_session::Session;
use confu_widgets::dots::{Font, Grille, Led, Panel};
use confu_widgets::paint;
use confu_widgets::print::Dotted;
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{Rgba, Tokens};
use confu_widgets::vector::Icons;
use egui::accesskit::{self};
use egui::emath::TSTransform;
use egui::epaint::CornerRadius;
use egui::{Rect, Response, Sense, Stroke, Ui, Vec2, WidgetInfo, pos2, vec2};

use crate::action::Action;
use crate::action::{Area, Panels};
use crate::action::{Page, Sheet};
use crate::asks::{Asks, Press, band, press, pressed, tip};
use crate::bay;
use crate::card::Notes;
use crate::chassis::Chassis;
use crate::fonts::WORDMARK;
use crate::look::{Look, Looks};
use crate::messages::{CONSOLES, Messages};
use crate::mode::{Cx, Mode as _};
use crate::product;
use crate::pull;
use crate::reach;
use crate::saver::{self, Saver};
use crate::screen;
use crate::set::{Product, Set};
use crate::settings::Settings;
use crate::setup::{Console, Setup};
use crate::speaker::Slide;
use crate::stage::larger;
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
/// in from the right edge, level with the speaker's; a third of it shows,
/// the rest under the edge.
const GEAR: paint::Gear = paint::Gear {
    teeth: 24,
    tip: 42.0,
    root: 35.0,
    hole: 12.0,
};
const GEAR_AT: f32 = 14.28;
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
    /// The bench keys show.
    pub(crate) keys: bool,
    /// Pixels a point: the bench keys keep their size in pixels.
    pub scale: f32,
    /// Explicit zoom, independent of the window's fit scale.
    pub(crate) zoom: f32,
    /// How far the device stands taller than its design, in points: from
    /// the stage, so a pan's rounding never reads as a new height.
    pub grown: f32,
    /// The device is zoomed in, and Fit shows with the other bench keys.
    pub fit: bool,
    /// It is short of the closest zoom.
    pub nears: bool,
    /// The joystick shows, leaning this many pixels, and held or not.
    pub(crate) stick: Option<(Vec2, bool)>,
    /// The product on the bench.
    pub product: Product,
    /// The set it is one of.
    pub set: Set,
    /// The tab of the console on the bench: its look is by it.
    pub(crate) tab: u8,
}

impl Bench {
    /// The consoles on the bench, by their tabs, and where each stands.
    pub(crate) fn consoles(&self) -> Vec<(u8, Rect)> {
        match self.setup {
            None => vec![(self.tab, self.device)],
            Some(setup) => (setup.consoles().iter())
                .map(|c| (c.tab, c.rect(self.room)))
                .collect(),
        }
    }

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
    /// The speaker's letters.
    pub font: &'a Font,
}

/// What the dot displays say this frame, and their grilles' textures.
pub struct Voice<'a> {
    /// Each console's grille, drilled once a density, by the console's id.
    pub panels: &'a mut [Panel; CONSOLES],
    pub(crate) messages: &'a Messages,
    pub now_ms: f64,
    /// The size of the grille in hand, a part of its rest size, while a kick
    /// swells it.
    pub swell: f32,
}

impl Voice<'_> {
    /// A kick swells the grille at `insert` about its middle, if it is the
    /// one in `hand`, the housing still.
    fn swelled(&self, insert: Rect, hand: bool) -> TSTransform {
        let swell = if hand { self.swell } else { 1.0 };
        let about = insert.center().to_vec2();
        TSTransform::new(about * (1.0 - swell), swell)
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
    (voice, glass, middle, keys): (Voice<'_>, Glass<'_>, Middle<'_>, &mut Strip),
    asks: &mut Asks,
) {
    let tokens = &looks.all.tokens;
    let bench = product::carried(ui, bench);
    let mut consoles = Consoles {
        session,
        icons,
        voice,
        glass,
        middle,
        keys,
        asks,
    };
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(colour(tokens.colours.surface)))
        .show(ui, |ui| consoles.stand(ui, bench, looks));
    // After the device, so the keyboard reaches the set's bar last. A drawer
    // lies where it stands.
    if !(bench.drawer_layout && consoles.beside(bench).any()) {
        product::bar(ui, tokens, bench, consoles.asks);
    }
    crate::foot::show(ui, tokens, bench, consoles.asks);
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

/// How long CONFU is held, in seconds, to switch full screen on its
/// release.
pub const FULL_HOLD_S: f64 = 0.5;

/// The name, its two words two keys: CONFU brings the device home and,
/// held, switches full screen on its release (a page may only do it in
/// the gesture); studio switches the look. The [relief](crate::relief)
/// under them is what shows.
fn wordmark(ui: &mut Ui, actions: &mut Vec<Action>) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.spacing_mut().button_padding.x = 0.0;
        let words = [(Text::Confu, Action::Home), (Text::Studio, Action::Look)];
        for ((text, action), face) in words.into_iter().zip(WORDMARK) {
            let word = egui::RichText::new(text.name())
                .size(WORDMARK_SIZE)
                .family(egui::FontFamily::Name(face.into()))
                .color(egui::Color32::TRANSPARENT);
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
    let wide = voice.panels[0].grille();
    let cols = chassis.grille_cols(wide.pitch)?;
    Some(Grille { cols, ..wide })
}

/// What the display of the console `id` says, in the light of the grille at
/// `chassis`: its own, or where it is out of sight another's. The one in hand
/// shows the kicks' rings, and has a status that reads each message out.
fn say(ui: &mut Ui, chassis: &Chassis, id: u8, voice: &Voice<'_>) {
    let Some(grille) = grille(chassis, voice) else {
        return;
    };
    let (speaker, hand) = (voice.messages.on(id), id == voice.messages.front());
    // A groover's copy beside it has no grille of its own.
    let alike = (voice.panels.iter()).filter(|p| p.is_drilled() && p.grille() == grille);
    let own = Some(&voice.panels[usize::from(id)]).filter(|p| p.is_drilled());
    let panel = (own.filter(|p| p.grille() == grille).into_iter())
        .chain(alike)
        .next();
    let (_, insert) = chassis.speaker(grille.size());
    let (dots, start) = speaker.shows(voice.now_ms).unwrap_or((&[], 0));
    let ring = speaker.ring(voice.now_ms).filter(|_| hand);
    if let Some(panel) = panel.filter(|_| ring.is_some() || !dots.is_empty()) {
        paint::moved(ui, voice.swelled(insert, hand), |ui| {
            panel.light(ui.painter(), insert.min, |col, row| {
                if grille.spells(dots, start, col, row) {
                    return Led::On;
                }
                match ring.map(|age| grille.ring(col, row, age)) {
                    Some(light) if light > 0.0 => Led::Glow(light),
                    _ => Led::Off,
                }
            });
        });
    }
    if !hand {
        return;
    }
    // A live region there from the first frame, so each message is news.
    let status = ui.interact(insert, egui::Id::unique("dot status"), Sense::hover());
    ui.ctx().accesskit_node_builder(status.id, |node| {
        node.set_role(accesskit::Role::Status);
        node.set_live(accesskit::Live::Polite);
        node.set_value(voice.messages.status(voice.now_ms).unwrap_or_default());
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
    let id = bench.set.id_at(bench.tab);
    let swell = voice.swelled(insert, id == voice.messages.front());
    let panel = &mut voice.panels[usize::from(id)];
    let look = &tokens.speaker;
    let painter = ui.painter();
    // A flat plate, level with the body: a thin line round it, and a point
    // of light under its foot alone, as the plate may be clear.
    let foot = painter.with_clip_rect(painter.clip_rect().with_min_y(housing.bottom()));
    foot.rect_filled(
        housing.translate(vec2(0.0, 1.0)),
        SPEAKER_CORNERS,
        colour(look.foot),
    );
    let line = egui::Stroke::new(1.0, colour(look.line));
    let inside = egui::StrokeKind::Inside;
    painter.rect(housing, SPEAKER_CORNERS, colour(look.face), line, inside);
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
mod console;
mod glass;

use console::Consoles;

/// The settings gear, a third out from under the device's right edge: a
/// tap opens Settings, and a hold the stats. Under a pointer it slides
/// out, and pressed it slides under.
fn gear(ui: &Ui, device: Rect, tokens: &Tokens, actions: &mut Vec<Action>) {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let level = Chassis::of(device).head.center().y;
    let centre = pos2(device.right() - GEAR_AT, level);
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
