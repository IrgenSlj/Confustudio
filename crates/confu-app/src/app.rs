//! The app behind one pure frame function (D4): input in; meshes, platform
//! output and engine messages out. It owns the session; views only read it
//! and return actions, which the frame applies after drawing. Fingers go
//! through the gesture kernel (D2) to the controls the last frame drew.
//!
//! The device is laid out once, in points, and the stage scales it into
//! the window through pixels per point. The page speaks in its own pixels:
//! the kernel works in them, so a zoom under a finger never moves where
//! the finger is, and egui's events turn into points at the scale of the
//! frame they landed on.

use confu_engine::status::{PLAYING, Status};
use confu_sdk::PPQ;
use confu_session::{Actor, Clip, Clock, Effect, Input, Select, Session, SessionError, State};
use confu_song::{BlockId, Command, Cue, DEFAULT_TEMPO, Project, TrackKind};
use confu_surface::{Hold, Out, Phase, Point, Policy, SLOP, Surface, Touch, Zone};
use confu_widgets::dots::{Font, Grille, Panel};
use confu_widgets::strings::Text;
use confu_widgets::style;
use confu_widgets::tokens::{STAGE, STUDIO, Tokens};
use confu_widgets::vector::Icons;
use std::sync::Arc;
use std::time::Duration;

use egui::{
    ClippedPrimitive, Context, Event, FontData, FontDefinitions, FontFamily, Key, MouseWheelUnit,
    PlatformOutput, Pos2, RawInput, Rect, TextStyle, TexturesDelta, TouchPhase, Vec2, ViewportId,
    pos2, vec2,
};

use crate::actions::Press;
use crate::banks::{self, BankId};
use crate::bar;
use crate::card::{self, Notes};
use crate::chains;
use crate::chassis::Chassis;
use crate::clear::{Step, Target};
use crate::control::{Control, Held, Sideways};
use crate::keys::{self, Keyboard};
use crate::link::{Link, Message, Outbox};
use crate::look::Looks;
use crate::midi::{Devices, Port};
use crate::mixer;
use crate::mode::{Area, Cx, Finger, Mode, Outcome, Views};
use crate::pads::{COLUMNS, PAGE};
use crate::panel::Panels;
use crate::play::{self, Function, Guide, Modes, Sound, Sounding};
use crate::product::{Change, Product, Set};
use crate::pull::{self, Pulls};
use crate::recording::Recording;
use crate::saver::{self, Saver};
use crate::seq::{self, Focus, Kicks};
use crate::settings::Settings;
use crate::sheet::{self, Page, Sheet};
use crate::speaker::{self, Deck, Speaker};
use crate::stage::{self, Stage};
use crate::stats::{Stats, Timing};
use crate::strip::{self, Strip};
use crate::trips::Trips;
use crate::view::{self, Asks, Bench, Glass, Middle, Voice};
use crate::wheel;

/// Two bench taps closer than this fit the device.
pub(crate) const DOUBLE_TAP_MS: f64 = 300.0;
/// Points a sideways drag on a screen slider goes to turn the bank.
const SWIPE: f32 = 36.0;
/// How far a thumb goes on a phone to turn a knob through, in pixels, at
/// any scale and zoom.
const THUMB_TURN: f32 = 200.0;
/// How much a pixel of wheel with Ctrl or the command key zooms, as a
/// power of e.
const WHEEL_ZOOM: f32 = 0.01;
/// A host reports its engine many times a second: a status older than
/// this is from an engine that stopped, and shows nothing.
const STALE_MS: f64 = 1000.0;
/// How often a latched scene's gesture is renewed, well within its lease.
const RENEW_MS: f64 = 1000.0;

/// What the modes read, borrowed field by field from the App `$app`, so
/// a mode's own state may change beside it.
macro_rules! cx {
    ($app:ident, $now_ms:expr) => {
        Cx {
            session: &$app.session,
            tokens: &$app.looks.all.tokens,
            look: $app.looks.all.id,
            icons: &$app.icons,
            modes: &$app.modes,
            sounding: &$app.sounding,
            settings: &$app.settings,
            held: None,
            scene: $app.locking.map(|(scene, _)| scene),
            slop: SLOP / $app.scale,
            trips: &$app.trips,
            engine: ($app.engine.as_ref())
                .filter(|&&(_, at)| $now_ms - at < STALE_MS)
                .map(|(status, _)| status),
        }
    };
}

mod action;
mod apply;
mod blend;
mod fonts;
mod gesture;
mod groups;
mod locking;
mod moves;
mod perform;
mod scene;
mod sound;
pub(crate) use sound::tempo;
mod touch;

pub use action::{Action, Ask};
pub(crate) use fonts::{dress, fonts};

/// One frame for the host to show.
pub struct Frame {
    /// Meshes in paint order, in physical pixels' logical points.
    pub primitives: Vec<ClippedPrimitive>,
    /// Textures to set or free before painting.
    pub textures: TexturesDelta,
    /// Cursor, clipboard, accessibility tree and other platform requests.
    pub platform: PlatformOutput,
    /// Physical pixels per point.
    pub pixels_per_point: f32,
    /// How long until another frame is wanted, in milliseconds: zero for
    /// the next display frame, none while nothing moves or waits.
    pub again: Option<f64>,
    /// The look the device switched to in this frame, for the page to
    /// keep for the next visit. A user setting, never song data.
    pub theme: Option<&'static str>,
    /// The device's settings as they changed in this frame, for the page
    /// to keep (see [`crate::settings`]).
    pub settings: Option<String>,
    /// A key ran a command: the page keeps it from its own shortcuts.
    pub keyed: bool,
    /// The window switches to full screen, or back from it.
    pub full: bool,
}

/// The open project, its interface and its engine link.
pub struct App {
    session: Session,
    ctx: Context,
    /// The design the views draw with.
    looks: Looks,
    icons: Icons,
    link: Link,
    out: Outbox,
    /// The tape stop running or held since Stop.
    tape: Option<confu_session::Tape>,
    /// The session revision and the cue the engine was last brought to.
    synced: Option<(u64, Cue, bool)>,
    prepared: Option<confu_song::SampleRef>,
    /// What the page is asked for after this frame.
    ask: Option<Ask>,
    /// What the engine hears for the take.
    recording: Recording,
    /// The MIDI devices that are there.
    rig: Devices,
    /// The controls a hand turns while a take is on.
    moves: moves::Moves,
    /// The kernel's holds on what the views drag themselves.
    pulls: Pulls,
    /// The views' strokes under way, each with its gesture.
    strokes: Vec<(u64, u64)>,
    /// The strokes the session refused, until their views end them.
    refusing: Vec<u64>,
    /// Who owns each finger.
    surface: Surface,
    /// The controls the last frame drew, and where the kernel finds them.
    controls: Vec<Control>,
    zones: Vec<Zone>,
    /// The kernel's holds on controls.
    grips: Vec<Grip>,
    /// The scene held on the performance strip, and the gesture that every
    /// lock of the hold goes on.
    locking: Option<(usize, u64)>,
    /// The last gesture ID given out: presses and holds share one count,
    /// so they never meet in the session.
    gesture: u64,
    /// What the dot display says, its drilled grille, and the greetings
    /// it deals coming home, stopped and playing.
    speaker: Speaker,
    panel: Panel,
    neighbour_panel: Option<Panel>,
    greetings: [Deck; 2],
    /// The kicks' hits the engine last reported, which ring the grille.
    kicks: Kicks,
    /// The screensaver.
    saver: Saver,
    /// Whether the music rolled as of the last frame.
    rolling: bool,
    /// A look switched to since the last frame.
    switched: Option<&'static str>,
    /// Full screen was asked for since the last frame.
    full: bool,
    /// Where the device sits on the bench.
    stage: Stage,
    /// The devices on the bench, and the one shown.
    set: Set,
    /// The window and the pointer in the page's pixels.
    window: Vec2,
    coarse_pointer: bool,
    pointer: Pos2,
    /// The last finger to land alone on the bench: when, where, and which,
    /// while it still might be a tap.
    tapped: Option<(f64, Point, u64)>,
    /// How far off egui sees a finger beside its control.
    nudge: touch::Nudge,
    scroll: wheel::Scroll,
    /// Pixels a point in the last frame drawn: what its events and
    /// fingers landed on.
    scale: f32,
    /// Every mode's state, and the one in the middle.
    views: Views,
    /// The wheel turning a control: its id, its gesture, and when it
    /// last stepped.
    turning: Option<(u64, u64, f64)>,
    /// The track strip's fingers and scroll, and its keys as last drawn.
    strip: Strip,
    strip_zones: Vec<(u64, Rect, strip::Key)>,
    /// The function keys' modes; the keys sounding; and the track the
    /// modes last saw, as another turns Hold off.
    modes: Modes,
    sounding: Sounding,
    moded: Option<BlockId>,
    /// The engine's last status, and when it came.
    engine: Option<(Status, f64)>,
    /// What made broken sound of late.
    trips: Trips,
    /// What the page says about itself, for the status card.
    notes: Notes,
    /// The device's settings; their text, changed since the last frame;
    /// and the sheet open over the device.
    settings: Settings,
    kept: Option<String>,
    sheet: Option<Sheet>,
    /// What the stats sheet shows.
    stats: Stats,
    /// The person asked their system for less motion.
    less: bool,
    /// The device holds still: the system's wish or the settings'.
    still: bool,
}

/// A kernel hold on a control: the gesture it drives, and where the
/// driving finger took over.
#[derive(Debug)]
struct Grip {
    hold: Hold,
    gesture: u64,
    control: Control,
    /// The control's travels when the driving finger took over…
    from: [f64; 2],
    /// …and where that finger was.
    start: Point,
    /// When the first finger landed.
    since: f64,
    /// The locks the held scene had on the control, if one is held: they
    /// come back when the finger is called off.
    locks: Option<[Option<f64>; 2]>,
    /// Which way the finger goes on a control that tells the two apart, once it has
    /// shown it: across moves what the swipe does.
    across: Option<bool>,
}

impl App {
    /// Opens `project` and queues the engine's first load.
    pub fn new(project: Project) -> Self {
        Self::with_song_mode(project, false)
    }

    /// Opens a project, optionally cuing the first song's arrangement.
    pub(crate) fn with_song_mode(project: Project, song_mode: bool) -> Self {
        let mut session = Session::new(project);
        if song_mode {
            session.cue_to(Cue::arrangement(session.project()));
        }
        let ctx = Context::default();
        ctx.enable_accesskit();
        // The stage zooms the device whole; egui's own zoom would reflow
        // it.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        ctx.set_fonts(fonts());
        // The built-in sheets read in every theme: pattern_d5 proves it.
        let looks = Looks::new(STUDIO, &[]);
        let looks = looks.expect("the built-in tokens read");
        let tokens = &looks.all.tokens;
        dress(&ctx, tokens, false);
        let grille = Grille {
            pitch: tokens.sizes.speaker_pitch,
            ..Grille::WIDE
        };
        let font = Font::built_in().expect("the built-in dot font reads");
        let mut app = Self {
            session,
            ctx,
            looks,
            icons: Icons::built_in().expect("the built-in icons read"),
            link: Link::default(),
            out: Outbox::default(),
            tape: None,
            synced: None,
            prepared: None,
            ask: None,
            recording: Recording::default(),
            rig: Devices::default(),
            moves: moves::Moves::default(),
            pulls: Pulls::default(),
            strokes: Vec::new(),
            refusing: Vec::new(),
            surface: Surface::new(),
            controls: Vec::new(),
            zones: Vec::new(),
            grips: Vec::new(),
            locking: None,
            gesture: 0,
            speaker: Speaker::new(font, grille.cols),
            panel: Panel::new(grille),
            neighbour_panel: None,
            greetings: [Deck::new(&speaker::STOPPED), Deck::new(&speaker::PLAYING)],
            kicks: Kicks::default(),
            saver: Saver::default(),
            rolling: false,
            switched: None,
            full: false,
            stage: Stage::FIT,
            set: Set::default(),
            window: Vec2::ZERO,
            coarse_pointer: false,
            pointer: Pos2::ZERO,
            tapped: None,
            nudge: touch::Nudge::default(),
            scroll: wheel::Scroll::default(),
            scale: 1.0,
            views: Views::default(),
            turning: None,
            strip: Strip::default(),
            strip_zones: Vec::new(),
            modes: Modes::default(),
            sounding: Sounding::default(),
            moded: None,
            engine: None,
            notes: Notes::default(),
            settings: Settings::default(),
            kept: None,
            sheet: None,
            stats: Stats::default(),
            trips: Trips::default(),
            less: false,
            still: false,
        };
        app.sync();
        app
    }

    /// Wears the built-in `theme`; false, and the look stays, when there is
    /// no such theme.
    pub fn theme(&mut self, theme: &str) -> bool {
        let Ok(looks) = Looks::new(theme, &self.settings.colours) else {
            return false;
        };
        dress(&self.ctx, &looks.all.tokens, self.still);
        self.looks = looks;
        self.ctx.request_repaint();
        true
    }

    /// Takes the device's settings from the text the page kept of them.
    pub fn settings(&mut self, text: &str) {
        let mut settings = Settings::read(text);
        self.rig.welcome(&mut settings.midi);
        let recoloured = settings.colours != self.settings.colours;
        self.settings = settings;
        if recoloured {
            self.theme(&self.tokens().theme.clone());
        }
        self.ctx.request_repaint();
    }

    /// What a settings file holds, as JSON: the look and the settings.
    pub fn settings_file(&self) -> String {
        format!(
            r#"{{"confustudio":"settings","look":"{}","settings":{}}}"#,
            self.tokens().theme,
            self.settings.write()
        )
    }

    /// What the last frame asked of the page.
    pub fn asks(&mut self) -> Option<Ask> {
        self.ask.take()
    }

    /// What the bench and everything the consoles share wear.
    pub fn tokens(&self) -> &Tokens {
        &self.looks.all.tokens
    }

    /// Runs one frame: lays out and draws the views from the session as it
    /// stands, then applies what they asked for and brings the engine to the
    /// result. `input.time` is the host's display clock in seconds; sizes
    /// and positions are the page's pixels.
    pub fn frame(&mut self, mut input: RawInput) -> Frame {
        let now_ms = input.time.unwrap_or(0.0) * 1000.0;
        self.hold(now_ms);
        if let Some(screen) = input.screen_rect {
            self.window = screen.size();
        }
        // The layout can change while both bench panels are open.
        if self.views.panels.instrument && self.drawer_layout() {
            self.views.panels.effects = false;
        }
        self.land(&mut input.events, input.time.unwrap_or_default());
        // A press, a key or a rest ends the wheel's turn: what comes next
        // is its own undo step, on a control the turn no longer holds.
        let pressed = (input.events.iter()).any(|e| {
            matches!(
                e,
                Event::PointerButton { pressed: true, .. }
                    | Event::Touch {
                        phase: TouchPhase::Start,
                        ..
                    }
                    | Event::Key { pressed: true, .. }
                    | Event::Text(_)
                    | Event::WindowFocused(false)
            )
        });
        if pressed || (self.turning).is_some_and(|(_, _, at)| now_ms - at >= wheel::REST_MS) {
            self.rest();
        }
        self.stir(&input.events, now_ms);
        let bench = self.bench();
        let scale = bench.scale;
        input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, self.window / scale));
        let root = input.viewports.entry(ViewportId::ROOT).or_default();
        root.native_pixels_per_point = Some(root.native_pixels_per_point.unwrap_or(1.0) * scale);
        // Every product's speaker fills the head beside the wordmark, if
        // it has one.
        let grille = self.panel.grille();
        if let Some(cols) = Chassis::of(bench.device).grille_cols(grille.pitch)
            && cols != grille.cols
        {
            let grille = Grille { cols, ..grille };
            let panel = self
                .neighbour_panel
                .take()
                .filter(|panel| panel.grille() == grille)
                .unwrap_or_else(|| Panel::new(grille));
            self.neighbour_panel = Some(std::mem::replace(&mut self.panel, panel));
            self.speaker.fit(cols, now_ms);
        }
        // A resting finger still holds its control, and its pad.
        for grip in &self.grips {
            self.session.hold(Actor::User, grip.gesture, now_ms);
        }
        let strokes = self.strokes.iter().map(|s| s.1);
        for gesture in strokes.chain(self.locking.map(|l| l.1)) {
            self.session.hold(Actor::User, gesture, now_ms);
        }
        let mut held = Vec::new();
        (self.views).tick(&cx!(self, now_ms), now_ms, &mut held);
        let picked = self.run(held, now_ms) | self.strip.tick(now_ms) | self.party(now_ms);
        let sounded = self.sound(now_ms);
        // Losing the focus takes the fingers away: each hold cancels.
        if (input.events.iter()).any(|e| matches!(e, Event::WindowFocused(false))) {
            let mut out = Vec::new();
            self.surface.cancel_all(&mut out);
            self.views.perform.release();
            self.session.cut_take();
            self.grip(out, now_ms);
        }
        let mut asks = Asks {
            turn: stage::phone(self.window).then(|| THUMB_TURN / scale),
            held: self.grips.iter().map(|g| g.control.owner).collect(),
            ..Asks::default()
        };
        // Keys go by what had the keyboard as the frame began: a field
        // being typed in takes every key, a focused control its own, and
        // one the kernel moves Delete too.
        let typing = self.ctx.text_edit_focused();
        let focused = self.ctx.memory(|m| m.focused());
        let focus = match focused {
            _ if typing => Keyboard::Typing,
            None => Keyboard::Free,
            Some(id) if self.controls.iter().any(|c| c.owner == id.value()) => Keyboard::Value,
            Some(_) => Keyboard::Control,
        };
        // A key awaited on the key list is that command's.
        if let Some(Sheet::Settings(Page::Keyboard {
            listening: Some(command),
        })) = self.sheet
            && let Some(combo) = keys::listen(&mut input.events)
        {
            asks.actions.push(
                if combo == keys::Combo::of(Key::Escape, egui::Modifiers::NONE) {
                    Action::Sheet(Some(Sheet::Settings(Page::KEYBOARD)))
                } else {
                    Action::Bind(command, combo)
                },
            );
        }
        let takes = !typing && self.sheet.is_none() && self.set.product() == Product::Gb1;
        (self.views.perform).keys(
            &cx!(self, now_ms),
            &mut input.events,
            (focused, takes),
            &mut asks.actions,
        );
        let on = takes && self.views.area == Area::Roll;
        let cx = cx!(self, now_ms);
        (self.views.roll).typed(&cx, &mut input.events, on, &mut asks.actions);
        let mut keyed = false;
        for command in self.settings.keys.commands(&mut input.events, focus) {
            keyed = true;
            asks.actions.extend(self.keyed(command));
        }
        // Escape shuts the side panels, when no sheet is over them.
        let escape = |e: &Event| {
            matches!(
                e,
                Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    ..
                }
            )
        };
        let picking = self.views.instrument.hold_escape() || self.views.effects.hold_escape();
        let mut escaped = input.events.iter().any(escape);
        escaped &= self.sheet.is_none() && !typing && !picking;
        let asked = self.views.mixer.asked(&self.session).is_some();
        if escaped && asked {
            asks.actions.push(Action::Delete(Step::Cancel));
        } else if escaped && !self.strip.picked.is_empty() {
            asks.actions.push(Action::Unpick);
        } else if escaped && self.views.panels.any() {
            asks.actions.push(Action::Panels(Panels::default()));
            // The focus goes back to the key of the panel it was in.
            self.views.refocus = (self.views.keys).map(|[instrument, fx]| {
                if self.views.panels.instrument {
                    instrument
                } else {
                    fx
                }
            });
        } else if escaped && !self.session.selection().picks().is_empty() {
            // Then it lets go of the held step and the picks.
            asks.actions.push(Action::Select(Select::Unpick));
        }
        // A discarded pass runs on input already taken, so it adds no
        // presses: every pass's actions are kept, and the last pass's
        // controls.
        self.listen(now_ms);
        let rolling = (self.engine).is_some_and(|(s, at)| {
            now_ms - at < STALE_MS && s.flags & confu_engine::status::PLAYING != 0
        });
        let rest = self.rests(now_ms, rolling);
        (self.trips).follow(self.session.project(), now_ms, self.still);
        let (dots, status) = (self.speaker.shows(now_ms), self.speaker.status(now_ms));
        let fresh = self.engine.filter(|&(_, at)| now_ms - at < STALE_MS);
        let engine = fresh.filter(|_| self.settings.status || self.views.mixer.meters.sounds());
        if self.sheet == Some(Sheet::Stats) {
            self.stats.frame(now_ms);
        }
        let wake = (self.speaker.wake(now_ms).into_iter())
            .chain(engine.map(|(_, at)| at + STALE_MS - now_ms))
            .chain(rest)
            .chain(self.trips.wake())
            .min_by(f64::total_cmp);
        let playing = cx!(self, now_ms).playing();
        let pages = self.session.selection().pages(self.session.project());
        // The pads follow the playhead from bar to bar, but never turn
        // under a finger.
        match playing {
            Some(step)
                if !self.views.seq.pinned && self.views.seq.idle() && self.views.roll.idle() =>
            {
                self.session.select(Select::Bar(pages.page(step)));
            }
            None => self.views.seq.pinned = false,
            Some(_) => {}
        }
        let picks = self.session.selection().picks();
        let focus = Focus::of(&self.session);
        let lit = |step: usize| focus.as_ref().is_some_and(|f| f.step(step).is_some());
        self.views.seq.held = (self.views.seq.held)
            .filter(|&step| picks.contains(step) && lit(step))
            .or_else(|| picks.iter().find(|&step| lit(step)))
            .or_else(|| picks.iter().next());
        self.pulls.show(&self.ctx, scale);
        let output = self.ctx.run_ui(input, |ui| {
            asks.controls.clear();
            asks.over.clear();
            asks.pads.clear();
            asks.strip.clear();
            asks.zones.clear();
            asks.keys = false;
            asks.watch = None;
            asks.look = None;
            asks.loudness = false;
            // egui forgets a wait asked for between passes.
            if let Some(ms) = wake {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(ms / 1000.0));
            }
            let voice = Voice {
                panel: &mut self.panel,
                neighbour: &mut self.neighbour_panel,
                dots,
                status,
                ring: self.speaker.ring(now_ms),
                swell: self.speaker.swell(now_ms, &self.looks.all.tokens.motion),
            };
            let middle = Middle {
                views: &mut self.views,
                cx: cx!(self, now_ms),
            };
            view::show(
                ui,
                &self.session,
                &self.looks,
                &self.icons,
                bench,
                (
                    voice,
                    Glass {
                        engine: fresh.map(|(status, _)| status),
                        settings: &self.settings,
                        notes: &self.notes,
                        saver: (&mut self.saver, now_ms, self.still),
                        touched: self.grips.last().map(|grip| &grip.control),
                    },
                    middle,
                    &mut self.strip,
                ),
                &mut asks,
            );
            if let Some(open) = self.sheet {
                let pixel = (&self.looks.all.tokens, 1.0 / scale);
                let device = sheet::Device {
                    settings: &self.settings,
                    midi: (&self.rig, self.notes.midi()),
                    stats: &self.stats,
                    engine: fresh.map(|(status, _)| status),
                    project: self.session.project(),
                    set: &self.set,
                    looks: &self.looks,
                    console: Stage::FIT.device(self.window).size() / scale,
                };
                sheet::show(ui, open, &device, pixel, &mut asks.actions);
            }
            asks.wheel += ui.input(wheel::left);
        });
        self.pulls.settle();
        // The wheel drew, taking the keyboard if it was asked to.
        if !self.saver.shows() {
            self.views.wheel.focus = false;
        }
        // Under a sheet the device waits: every finger goes to the sheet.
        if self.sheet.is_some() {
            asks.controls.clear();
            asks.pads.clear();
            asks.strip.clear();
            asks.zones.clear();
            asks.over.clear();
            asks.wheel = Vec2::ZERO;
        }
        // The wheel no control took pans the device while it is zoomed in.
        let mut panned = false;
        if self.stage.zoom() > 1.0 && asks.wheel != Vec2::ZERO {
            let mut stage = self.stage;
            stage.pan_by(asks.wheel, self.window);
            panned = self.view(stage);
        }
        self.map(&mut asks, scale);
        let acted = self.act(asks.actions, now_ms) || picked || sounded || panned;
        let acted = self.trace(now_ms) || acted;
        if acted {
            self.ctx.request_repaint();
        }
        self.sync();
        self.settle();
        (self.recording).follow(&mut self.session, &self.link, &mut self.out);
        self.link.watch(asks.watch, &mut self.out);
        self.link.look(asks.look, &mut self.out);
        self.link.measure(asks.loudness, &mut self.out);
        // A resting finger still holds its gesture: frames keep coming
        // while one is down, so its lease never runs out under it.
        let wait = (output.viewport_output.values())
            .map(|v| v.repaint_delay)
            .min()
            .unwrap_or(Duration::MAX);
        let resting = !self.pulls.idle()
            || !self.grips.is_empty()
            || !self.views.idle()
            || !self.strip.idle();
        // A key played from the keyboard lets go on time.
        let due = (self.sounding.due()).map(|t| (t - now_ms).max(0.0));
        let waits = (wait < Duration::MAX).then_some(wait.as_secs_f64() * 1000.0);
        // A turn ends on time, freeing its control.
        let turned = (self.turning).map(|(_, _, at)| (at + wheel::REST_MS - now_ms).max(0.0));
        let again = if acted || resting {
            Some(0.0)
        } else {
            // A latched scene keeps its gesture.
            let latched = self.locking.map(|_| RENEW_MS);
            [waits, due, turned, latched]
                .into_iter()
                .flatten()
                .reduce(f64::min)
        };
        Frame {
            primitives: self.ctx.tessellate(output.shapes, output.pixels_per_point),
            textures: output.textures_delta,
            platform: output.platform_output,
            pixels_per_point: output.pixels_per_point,
            again,
            theme: self.switched.take(),
            settings: self.kept.take(),
            keyed,
            full: core::mem::take(&mut self.full),
        }
    }

    /// Input wakes the screen and starts the screensaver's wait over. A
    /// press on the Band wakes it as a tap, on its release; a key while it
    /// has the keyboard wakes it and hands the keyboard to the wheel, but
    /// Enter and Space press it.
    fn stir(&mut self, events: &[Event], now_ms: f64) {
        let focused = self.ctx.memory(|m| m.focused()) == Some(saver::id());
        for event in events {
            let on_band = match event {
                Event::PointerButton {
                    pressed: true, pos, ..
                }
                | Event::Touch {
                    phase: TouchPhase::Start,
                    pos,
                    ..
                } => self.saver.covers(*pos),
                Event::Key {
                    key: Key::Enter | Key::Space,
                    pressed: true,
                    ..
                }
                | Event::Text(_) => focused,
                Event::Key { pressed: true, .. }
                | Event::MouseWheel { .. }
                | Event::WindowFocused(_) => false,
                _ => continue,
            };
            self.saver.stir(now_ms);
            if !on_band && self.saver.stirred(now_ms) {
                self.views.wheel.focus = focused;
                self.ctx.request_repaint();
            }
        }
    }

    /// Starts the screensaver once the device has rested long enough,
    /// `rolling` or not, unless something is open, held or recording.
    /// Returns how long until it would start.
    fn rests(&mut self, now_ms: f64, rolling: bool) -> Option<f64> {
        let held = !self.pulls.idle()
            || !self.grips.is_empty()
            || !self.strokes.is_empty()
            || self.locking.is_some()
            || !self.views.idle()
            || !self.strip.idle();
        if held {
            self.saver.stir(now_ms);
        }
        let transport = self.session.transport();
        let open = self.sheet.is_some() || self.views.panels.any();
        let busy = open || transport.armed() || transport.recording();
        if busy || self.session.project().tracks().is_empty() {
            return None;
        }
        let due = self.saver.due(now_ms, rolling)?;
        if due > 0.0 {
            return Some(due);
        }
        self.saver.show(now_ms, false);
        None
    }

    /// The engine's transport at `frame` of `rate` a second: give it each
    /// status, stopped or not, so a count-in or a tape stop ends on time.
    pub fn clock(&mut self, frame: u64, rate: f64, playing: bool) {
        // The engine plays the tempo this app sent it.
        let clock = Clock {
            frame,
            rate,
            tempo: self.tempo(),
            playing,
        };
        let effects = self.session.transport_step(Input::Clock(clock));
        self.run_tape(&effects);
        self.link.effects(&effects, None, &mut self.out);
    }

    /// The engine's status as its host reported it at the host's clock
    /// `now_ms`: its load shows on the screen until it goes stale, and a
    /// kick played since the last rings the grille.
    pub fn status(&mut self, status: Status, now_ms: f64) {
        if self.kicks.heard(self.session.project(), &status) {
            self.speaker.pulse(now_ms);
        }
        self.saver.heard(&self.session, &status, now_ms);
        (self.views.mixer.meters).hear(self.session.project(), &status, now_ms);
        self.engine = Some((status, now_ms));
        self.stats.load(status.load);
        let changed = match (self.recording).heard(&mut self.session, &status, now_ms) {
            Ok(changed) => changed,
            Err(e) => self.refused(&e, now_ms),
        };
        let mend = (self.trips).heard(self.session.project(), &status.trip, now_ms);
        let mended = mend.is_some_and(|edit| {
            let done = self.session.apply(Actor::User, None, edit, now_ms);
            done.unwrap_or_else(|e| self.refused(&e, now_ms))
        });
        if changed || mended {
            self.ctx.request_repaint();
        }
    }

    /// How long the page spent running and painting the last frame, for
    /// the stats.
    pub fn work(&mut self, ms: f32) {
        self.stats.work(ms);
    }

    /// A press and its sound, as the page timed them: the stats and the
    /// status card read them.
    pub fn press(&mut self, timing: &Timing) {
        self.stats.press(timing);
        if let Some(pressed) = self.stats.pressed() {
            self.note(u32::from(crate::wire::note::PRESS), card::pressed(&pressed));
        }
        if self.sheet == Some(Sheet::Stats) {
            self.ctx.request_repaint();
        }
    }

    /// The page says `text` in the status card's `slot` (one of
    /// [`crate::wire::note`]).
    pub fn note(&mut self, slot: u32, text: String) {
        let shown = self.settings.status || slot == u32::from(crate::wire::note::TOLD);
        if self.notes.set(slot, text) && shown {
            self.ctx.request_repaint();
        }
    }

    /// The page's hidden "Screen reader" button switched a screen
    /// reader's touch through the mirror on or off: kept in the settings.
    pub fn reader(&mut self, on: bool) {
        let settings = Settings {
            reader: on,
            ..self.settings.clone()
        };
        if self.set(settings) {
            self.ctx.request_repaint();
        }
    }

    /// Whether the person asked their system for less motion, from the
    /// host's clock `now_ms`: the dot display holds its lines still and
    /// no ring of light sets out, and what would slide or fade jumps.
    pub fn motion(&mut self, reduced: bool, now_ms: f64) {
        self.less = reduced;
        self.hold(now_ms);
    }

    /// Holds the device still, or lets it move, as the settings and the
    /// system ask at `now_ms`.
    fn hold(&mut self, now_ms: f64) {
        let still = self.settings.motion.still(self.less);
        if still == self.still {
            return;
        }
        self.still = still;
        self.speaker.hold_still(still, now_ms);
        dress(&self.ctx, &self.looks.all.tokens, still);
        self.ctx.request_repaint();
    }

    /// A transport key from outside the views, such as a media key.
    pub fn transport(&mut self, input: Input) {
        if self.act(vec![Action::Transport(input)], 0.0) {
            self.ctx.request_repaint();
        }
    }

    /// The engine lost its state (a rebuilt processor, a missed message):
    /// queues the whole song as a live load.
    pub fn resync(&mut self) {
        self.views.perform.release();
        self.recording = Recording::default();
        self.link.resync(&mut self.out);
    }

    /// The song as the engine was last sent it, as patch JSON for a fresh
    /// load: what a new engine starts from. The next frame tells it the
    /// selected track.
    pub fn patch(&mut self) -> Option<String> {
        self.ctx.request_repaint();
        self.recording = Recording::default();
        self.link.fresh()
    }

    /// Takes the messages queued for the engine, in order.
    pub fn messages(&mut self) -> Vec<Message> {
        self.out.take()
    }

    /// The session the views read.
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The rings of light the kicks have sent across the grille.
    pub fn pulses(&self) -> u64 {
        self.speaker.pulses()
    }

    /// Opens these side panels and shuts the rest; whether that changed.
    /// A drawer layout shows the most recently opened panel.
    fn open(&mut self, mut open: Panels) -> bool {
        let was = self.views.panels;
        if open.instrument && open.effects && self.drawer_layout() {
            open.instrument = !was.instrument;
            open.effects = was.instrument;
        }
        core::mem::replace(&mut self.views.panels, open) != open
    }

    /// The step under the step cursor: the pad with the focus, while the
    /// pads are steps.
    fn cursor(&self) -> Option<usize> {
        let focus = Focus::of(&self.session).filter(|f| !self.modes.keys(f.track))?;
        let focused = self.ctx.memory(|m| m.focused())?;
        let index = (0..PAGE).find(|&n| seq::id(n) == focused)?;
        let shown = focus.pages.steps(self.session.selection().bar());
        shown.clone().nth(index).filter(|&s| s < focus.length())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// pattern.D4: an agent's gesture holds the focused track's steps, so
    /// the pads' paint is refused and the status says why, once; the rest
    /// of that stroke stays quiet, and the next stroke paints once the
    /// agent lets go.
    #[test]
    fn a_held_track_refuses_a_paint_and_says_why() {
        let mut app = App::new(Project::legacy_factory());
        let focus = Focus::of(&app.session).expect("a focused track");
        let paint = |step| focus.paint(&mut focus.steps(), step, false, 0.8, &app.modes);
        let (first, second) = (paint(0), paint(1));
        let agent = Actor::Client(1);
        assert_eq!(app.session.update(agent, 7, first.clone(), 0.0), Ok(true));

        let stroke = |command: &Command| Action::Stroke {
            key: 3,
            command: command.clone(),
        };
        let held = Outcome::Refused(SessionError::Held { holder: agent });
        assert_eq!(app.apply(stroke(&second), 1.0), held);
        assert_eq!(app.apply(stroke(&second), 2.0), Outcome::Same);
        assert!(app.run(vec![Action::StrokeEnd(3), stroke(&second)], 3.0));
        assert_eq!(app.speaker.status(3.0), Some(Text::HeldByClient.name()));
        assert!(!app.run(vec![stroke(&second)], 4.0), "said once");

        assert!(app.session.end(agent, 7));
        app.run(vec![Action::StrokeEnd(3)], 5.0);
        assert_eq!(app.apply(stroke(&second), 6.0), Outcome::Changed);
    }
}
