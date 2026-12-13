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
use confu_session::{Actor, Clip, Clock, Input, Select, Session, State};
use confu_song::{BlockId, Command, Cue, DEFAULT_TEMPO, Project, Step, TrackKind, compile};
use confu_surface::{Hold, Out, Phase, Point, Policy, Surface, Touch, Zone};
use confu_widgets::dots::{Font, Grille, Panel};
use confu_widgets::strings::Text;
use confu_widgets::style;
use confu_widgets::tokens::{STAGE, STUDIO, Tokens};
use confu_widgets::vector::Icons;
use std::sync::Arc;
use std::time::Duration;

use egui::{
    ClippedPrimitive, Context, Event, FontData, FontDefinitions, FontFamily, MouseWheelUnit,
    PlatformOutput, Pos2, RawInput, Rect, TextStyle, TexturesDelta, TouchPhase, Vec2, ViewportId,
    pos2, vec2,
};

use crate::bar;
use crate::control::Control;
use crate::keys::{self, Keymap};
use crate::link::{Link, Message, Outbox};
use crate::locks::{self, Axis, Lock};
use crate::pads::{Ask, COLUMNS, PAGE, Pads};
use crate::play::{self, Function, Modes, Sound, Sounding};
use crate::seq::{Faces, Focus, Kicks, Seq};
use crate::settings::Settings;
use crate::sheet::{self, Sheet};
use crate::speaker::{self, Deck, Speaker};
use crate::stage::{self, Stage};
use crate::stats::Stats;
use crate::strip::{self, Strip};
use crate::view::{self, Area, Asks, Bench, Glass, Middle, Voice};
use crate::wheel;

/// What a view asks of the session.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A song edit: one undo step.
    Edit(Command),
    /// A press on a control in this frame, with its new value if it moved
    /// one. Each press is a gesture (D2): one undo step, holding its target
    /// while it lasts; it ends on the first frame that no longer reports it.
    Gesture {
        /// The press, the same in every frame it lasts.
        id: u64,
        /// Its value this frame, if it changed.
        command: Option<Command>,
    },
    /// A step of the wheel on control `id`: the steps of one turn, none
    /// more than [`wheel::REST_MS`] apart, are one undo step.
    Turn {
        /// The control.
        id: u64,
        /// Its value this step.
        command: Command,
    },
    /// A transport key.
    Transport(Input),
    /// Undo the newest step.
    Undo,
    /// Redo the newest undone step.
    Redo,
    /// Bring the device home: views back to where they start, a greeting
    /// on show. Never the sound.
    Home,
    /// Switch between the studio and stage looks.
    Look,
    /// Zoom the device by this much about the window's centre.
    Zoom(f32),
    /// Show the whole device.
    Fit,
    /// Show this view in the middle.
    Area(Area),
    /// Change what the person works on.
    Select(Select),
    /// Set the focused track's length, or every track's.
    Length {
        /// Steps.
        length: u32,
        /// Every track's, not only the focused one's.
        every: bool,
        /// The wheel's turn on this control, if it is one.
        turn: Option<u64>,
    },
    /// Copy the picked steps, or else the shown bar of every track, into
    /// the device's own clipboard.
    Copy,
    /// Paste the device's last copy where the selection points.
    Paste,
    /// Empty the picked steps, or else the pattern of every track.
    Clear,
    /// A function key beside the pads.
    Function(Function),
    /// Play the `n`th key, from the top left, for a tap's length: a key
    /// pressed from the keyboard or an assistive tool.
    Tap(usize),
    /// Play the focused track for a tap's length, as a tap on the dot
    /// display does.
    Audition,
    /// Open a sheet over the device, or close the one open.
    Sheet(Option<Sheet>),
    /// Change the device's settings.
    Settings(Settings),
    /// Mute the tracks, by their sequencers, or let them play: at the next
    /// bar while the music plays, unless `now`.
    Mute {
        /// The tracks.
        tracks: Vec<BlockId>,
        /// At once.
        now: bool,
    },
    /// Solo the tracks, or take them out of the solo, as [`Action::Mute`].
    Solo {
        /// The tracks.
        tracks: Vec<BlockId>,
        /// At once.
        now: bool,
    },
}

/// Two bench taps closer than this fit the device.
const DOUBLE_TAP_MS: f64 = 300.0;
/// How much a pixel of wheel with Ctrl or the command key zooms, as a
/// power of e.
const WHEEL_ZOOM: f32 = 0.01;
/// A host reports its engine many times a second: a status older than
/// this is from an engine that stopped, and shows nothing.
const STALE_MS: f64 = 1000.0;
/// A bar on the transport: every song is in four.
const BAR_TICKS: f64 = 4.0 * PPQ;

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
}

/// The open project, its interface and its engine link.
pub struct App {
    session: Session,
    ctx: Context,
    /// The design the views draw with.
    tokens: Tokens,
    icons: Icons,
    /// Which key runs which command.
    keys: Keymap,
    link: Link,
    out: Outbox,
    /// The session revision and the cue the engine was last brought to.
    synced: Option<(u64, Cue)>,
    /// egui's presses under way as of the last frame, each with its
    /// gesture.
    pressing: Vec<(u64, u64)>,
    /// Who owns each finger.
    surface: Surface,
    /// The controls the last frame drew, and where the kernel finds them.
    controls: Vec<Control>,
    zones: Vec<Zone>,
    /// The kernel's holds on controls.
    grips: Vec<Grip>,
    /// The last gesture ID given out: presses and holds share one count,
    /// so they never meet in the session.
    gesture: u64,
    /// What the dot display says, its drilled grille, and the greetings
    /// it deals coming home, stopped and playing.
    speaker: Speaker,
    panel: Panel,
    greetings: [Deck; 2],
    /// The kicks' hits the engine last reported, which ring the grille.
    kicks: Kicks,
    /// Whether the music rolled as of the last frame.
    rolling: bool,
    /// A look switched to since the last frame.
    switched: Option<&'static str>,
    /// Where the device sits on the bench.
    stage: Stage,
    /// The window and the pointer in the page's pixels.
    window: Vec2,
    pointer: Pos2,
    /// The last finger to land alone on the bench: when, where, and which,
    /// while it still might be a tap.
    tapped: Option<(f64, Point, u64)>,
    /// Pixels a point in the last frame drawn: what its events and
    /// fingers landed on.
    scale: f32,
    /// The view in the middle.
    area: Area,
    /// The fingers on the pads, the pads the last frame drew (each one's
    /// owner, where it lies in points, and its step), and their faces.
    pads: Pads,
    pad_zones: Vec<(u64, Rect, usize)>,
    /// The wheel turning a control: its id, its gesture, and when it
    /// last stepped.
    turning: Option<(u64, u64, f64)>,
    /// The track strip's fingers and scroll, and its keys as last drawn.
    strip: Strip,
    strip_zones: Vec<(u64, Rect, BlockId, usize)>,
    faces: Faces,
    /// The slide painting the pads, if one is: every finger painting at
    /// once paints one gesture, so the slides are one undo step.
    paint: Option<Paint>,
    /// The held pads dragging their steps' locks, and the step the lock
    /// boxes show while steps are picked: the lit pad held or dragged
    /// last, or else the first lit pick, so a dark one never stills them.
    drags: Vec<Drag>,
    held: Option<usize>,
    /// The function keys' modes; the keys sounding; whether the pads the
    /// last frame drew were keys; and the track the modes last saw, as
    /// another turns Hold off.
    modes: Modes,
    sounding: Sounding,
    keyboard: bool,
    moded: Option<BlockId>,
    /// The engine's last status, and when it came.
    engine: Option<(Status, f64)>,
    /// The player picked the bar the pads show while the track plays it:
    /// the pads stop following the playhead until it leaves the pattern.
    pinned: bool,
    /// The device's settings; their text, changed since the last frame;
    /// and the sheet open over the device.
    settings: Settings,
    kept: Option<String>,
    sheet: Option<Sheet>,
    /// What the stats sheet shows.
    stats: Stats,
    /// The person asked their system for less motion.
    still: bool,
}

/// A slide across the pads: its gesture, and the kernel's holds painting.
#[derive(Debug)]
struct Paint {
    gesture: u64,
    holds: Vec<u64>,
}

/// A held pad's drag: its gesture, its step and where the step stood as
/// the drag began, and the lock it set last.
#[derive(Debug)]
struct Drag {
    hold: u64,
    gesture: u64,
    step: usize,
    start: Step,
    last: Option<(Lock, i32)>,
}

/// A kernel hold on a control: the gesture it drives, and where the
/// driving finger took over.
#[derive(Debug)]
struct Grip {
    hold: Hold,
    gesture: u64,
    control: Control,
    /// The control's travel when the driving finger took over…
    from: f64,
    /// …and where that finger was.
    start: Point,
}

impl App {
    /// Opens `project` and queues the engine's first load.
    pub fn new(project: Project) -> Self {
        let ctx = Context::default();
        ctx.enable_accesskit();
        // The stage zooms the device whole; egui's own zoom would reflow
        // it.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        ctx.set_fonts(fonts());
        // The built-in sheets read in every theme: pattern_d5 proves it.
        let tokens = Tokens::built_in(STUDIO).expect("the built-in tokens read");
        dress(&ctx, &tokens, false);
        let grille = Grille {
            pitch: tokens.sizes.speaker_pitch,
            ..Grille::WIDE
        };
        let font = Font::built_in().expect("the built-in dot font reads");
        let mut app = Self {
            session: Session::new(project),
            ctx,
            tokens,
            icons: Icons::built_in().expect("the built-in icons read"),
            keys: Keymap::defaults(),
            link: Link::default(),
            out: Outbox::default(),
            synced: None,
            pressing: Vec::new(),
            surface: Surface::new(),
            controls: Vec::new(),
            zones: Vec::new(),
            grips: Vec::new(),
            gesture: 0,
            speaker: Speaker::new(font, grille.cols),
            panel: Panel::new(grille),
            greetings: [Deck::new(&speaker::STOPPED), Deck::new(&speaker::PLAYING)],
            kicks: Kicks::default(),
            rolling: false,
            switched: None,
            stage: Stage::FIT,
            window: Vec2::ZERO,
            pointer: Pos2::ZERO,
            tapped: None,
            scale: 1.0,
            area: Area::default(),
            pads: Pads::default(),
            pad_zones: Vec::new(),
            turning: None,
            strip: Strip::default(),
            strip_zones: Vec::new(),
            faces: Faces::default(),
            paint: None,
            drags: Vec::new(),
            held: None,
            modes: Modes::default(),
            sounding: Sounding::default(),
            keyboard: false,
            moded: None,
            engine: None,
            pinned: false,
            settings: Settings::default(),
            kept: None,
            sheet: None,
            stats: Stats::default(),
            still: false,
        };
        app.sync();
        app
    }

    /// Wears the built-in `theme`; false, and the look stays, when there is
    /// no such theme.
    pub fn theme(&mut self, theme: &str) -> bool {
        let Ok(tokens) = Tokens::built_in(theme) else {
            return false;
        };
        dress(&self.ctx, &tokens, self.still);
        self.tokens = tokens;
        self.ctx.request_repaint();
        true
    }

    /// Takes the device's settings from the text the page kept of them.
    pub fn settings(&mut self, text: &str) {
        self.settings = Settings::read(text);
        self.ctx.request_repaint();
    }

    /// The theme the interface wears.
    pub fn tokens(&self) -> &Tokens {
        &self.tokens
    }

    /// Runs one frame: lays out and draws the views from the session as it
    /// stands, then applies what they asked for and brings the engine to the
    /// result. `input.time` is the host's display clock in seconds; sizes
    /// and positions are the page's pixels.
    pub fn frame(&mut self, mut input: RawInput) -> Frame {
        let now_ms = input.time.unwrap_or(0.0) * 1000.0;
        if let Some(screen) = input.screen_rect {
            self.window = screen.size();
        }
        self.land(&mut input.events);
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
        // The device in points, scaled into the window.
        let scale = self.stage.scale(self.window);
        input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, self.window / scale));
        let root = input.viewports.entry(ViewportId::ROOT).or_default();
        root.native_pixels_per_point = Some(root.native_pixels_per_point.unwrap_or(1.0) * scale);
        let bench = Bench {
            device: self.stage.device(self.window) / scale,
            scale,
            fit: self.stage.zoom() > 1.0,
            zoom_in: stage::narrow(self.window) && self.stage.zoom() < stage::MAX_ZOOM,
        };
        // A resting finger still holds its control, and its pad.
        for grip in &self.grips {
            self.session.hold(Actor::User, grip.gesture, now_ms);
        }
        if let Some(paint) = &self.paint {
            self.session.hold(Actor::User, paint.gesture, now_ms);
        }
        for drag in &self.drags {
            self.session.hold(Actor::User, drag.gesture, now_ms);
        }
        let mut held = Vec::new();
        self.pads.tick(now_ms, &mut held);
        let picked = self.ask(held, now_ms) | self.strip.tick(now_ms);
        let sounded = self.sound(now_ms);
        // Losing the focus takes the fingers away: each hold cancels.
        if (input.events.iter()).any(|e| matches!(e, Event::WindowFocused(false))) {
            let mut out = Vec::new();
            self.surface.cancel_all(&mut out);
            self.grip(out, now_ms);
        }
        let mut asks = Asks::default();
        // Keys go by what had the keyboard as the frame began: a field
        // being typed in takes every key, a focused control its own.
        let typing = self.ctx.text_edit_focused();
        let focused = self.ctx.memory(|m| m.focused().is_some());
        let mut keyed = false;
        for command in self.keys.commands(&mut input.events, typing, focused) {
            keyed = true;
            asks.actions.extend(self.keyed(command));
        }
        // A discarded pass runs on input already taken, so it adds no
        // presses: every pass's actions are kept, and the last pass's
        // controls.
        self.listen(now_ms);
        let (dots, status) = (self.speaker.shows(now_ms), self.speaker.status(now_ms));
        let fresh = self.engine.filter(|&(_, at)| now_ms - at < STALE_MS);
        let engine = fresh.filter(|_| self.settings.cpu);
        if self.sheet == Some(Sheet::Stats) {
            self.stats.frame(now_ms);
        }
        let wake = (self.speaker.wake(now_ms).into_iter())
            .chain(engine.map(|(_, at)| at + STALE_MS - now_ms))
            .min_by(f64::total_cmp);
        let playing = Focus::of(&self.session)
            .zip(fresh)
            .and_then(|(focus, (status, _))| focus.playing(self.session.project(), &status));
        // The pads follow the playhead from bar to bar, but never turn
        // under a finger.
        match playing {
            Some(step) if !self.pinned && self.pads.idle() => {
                self.session.select(Select::Bar(step / PAGE));
            }
            None => self.pinned = false,
            Some(_) => {}
        }
        let picks = self.session.selection().picks();
        let focus = Focus::of(&self.session);
        let lit = |step: usize| focus.as_ref().is_some_and(|f| f.step(step).is_some());
        self.held = (self.held.filter(|&step| picks.contains(step) && lit(step)))
            .or_else(|| picks.iter().find(|&step| lit(step)))
            .or_else(|| picks.iter().next());
        let output = self.ctx.run_ui(input, |ui| {
            asks.controls.clear();
            asks.over.clear();
            asks.pads.clear();
            asks.strip.clear();
            asks.keys = false;
            // egui forgets a wait asked for between passes.
            if let Some(ms) = wake {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(ms / 1000.0));
            }
            let voice = Voice {
                panel: &mut self.panel,
                dots,
                status,
                ring: self.speaker.ring(now_ms),
            };
            let middle = Middle {
                area: self.area,
                seq: Seq {
                    pads: &self.pads,
                    faces: &mut self.faces,
                    modes: &self.modes,
                    sounding: &self.sounding,
                    held: self.held,
                    playing,
                },
            };
            view::show(
                ui,
                &self.session,
                &self.tokens,
                &self.icons,
                bench,
                (
                    voice,
                    Glass {
                        engine: fresh.map(|(status, _)| status),
                        settings: &self.settings,
                    },
                    middle,
                    &mut self.strip,
                ),
                &mut asks,
            );
            if let Some(open) = self.sheet {
                let pixel = (&self.tokens, 1.0 / scale);
                let device = sheet::Device {
                    settings: &self.settings,
                    stats: &self.stats,
                    engine: fresh.map(|(status, _)| status),
                };
                sheet::show(ui, open, &device, pixel, &mut asks.actions);
            }
            asks.wheel += ui.input(wheel::left);
        });
        // Under a sheet the device waits: every finger goes to the sheet.
        if self.sheet.is_some() {
            asks.controls.clear();
            asks.pads.clear();
            asks.strip.clear();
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
        self.scale = scale;
        // Every widget a finger can press keeps it off the bench, so a
        // press on a key never pans; the controls lie over them, and the
        // keys over the device over everything.
        let plain = |rect: Rect| Zone {
            owner: 0,
            rect: confu_surface::Rect {
                min: Point::new(rect.min.x * scale, rect.min.y * scale),
                max: Point::new(rect.max.x * scale, rect.max.y * scale),
            },
            policy: Policy::First,
        };
        self.zones.clear();
        self.zones.extend(
            self.ctx
                .interactive_rects_last_pass()
                .into_iter()
                .map(plain),
        );
        self.controls.clear();
        self.controls
            .extend(asks.controls.into_iter().map(|c| c.scaled(scale)));
        self.zones.extend(self.controls.iter().map(Control::zone));
        // Every finger on the pads is its own.
        self.zones
            .extend(asks.pads.iter().map(|&(owner, rect, _)| Zone {
                owner,
                policy: Policy::EachFinger,
                ..plain(rect)
            }));
        self.pad_zones = asks.pads;
        // And every finger on a track key.
        self.zones
            .extend(asks.strip.iter().map(|&(owner, rect, ..)| Zone {
                owner,
                policy: Policy::EachFinger,
                ..plain(rect)
            }));
        self.strip_zones = asks.strip;
        self.keyboard = asks.keys;
        self.zones.extend(asks.over.into_iter().map(plain));
        let acted = self.act(asks.actions, now_ms) || picked || sounded || panned;
        if acted {
            self.ctx.request_repaint();
        }
        self.sync();
        // A resting finger still holds its gesture: frames keep coming
        // while one is down, so its lease never runs out under it.
        let wait = (output.viewport_output.values())
            .map(|v| v.repaint_delay)
            .min()
            .unwrap_or(Duration::MAX);
        let resting = !self.pressing.is_empty()
            || !self.grips.is_empty()
            || !self.pads.idle()
            || !self.strip.idle();
        // A key played from the keyboard lets go on time.
        let due = (self.sounding.due()).map(|t| (t - now_ms).max(0.0));
        let waits = (wait < Duration::MAX).then_some(wait.as_secs_f64() * 1000.0);
        // A turn ends on time, freeing its control.
        let turned = (self.turning).map(|(_, _, at)| (at + wheel::REST_MS - now_ms).max(0.0));
        let again = if acted || resting {
            Some(0.0)
        } else {
            [waits, due, turned].into_iter().flatten().reduce(f64::min)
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
        }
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
        self.link.effects(&effects, None, &mut self.out);
    }

    /// The engine's status as its host reported it at the host's clock
    /// `now_ms`: its load shows on the screen until it goes stale, and a
    /// kick played since the last rings the grille.
    pub fn status(&mut self, status: Status, now_ms: f64) {
        if self.kicks.heard(self.session.project(), &status) {
            self.speaker.pulse(now_ms);
        }
        self.engine = Some((status, now_ms));
        self.stats.load(status.load);
    }

    /// How long the page spent running and painting the last frame, for
    /// the stats.
    pub fn work(&mut self, ms: f32) {
        self.stats.work(ms);
    }

    /// Whether the person asked their system for less motion, from the
    /// host's clock `now_ms`: the dot display holds its lines still and
    /// no ring of light sets out, and what would slide or fade jumps.
    pub fn motion(&mut self, reduced: bool, now_ms: f64) {
        if reduced == self.still {
            return;
        }
        self.still = reduced;
        self.speaker.hold_still(reduced, now_ms);
        dress(&self.ctx, &self.tokens, reduced);
        self.ctx.request_repaint();
    }

    /// A finger, a pen or the mouse with its button down, in the page's
    /// pixels, at the host's clock `now_ms`. It lands on what the last
    /// frame drew; the song moves at once and the engine follows at the
    /// next frame. A finger tapped alone on the bench twice within a
    /// double tap fits the device; one that moves as far as a click may
    /// not is no tap.
    pub fn touch(&mut self, touch: Touch, now_ms: f64) {
        if touch.phase == Phase::Down {
            // A finger ends the wheel's turn, as a press does.
            self.rest();
        }
        let bench = !self.zones.iter().any(|z| z.rect.contains(touch.at));
        match touch.phase {
            Phase::Down if bench && self.surface.contacts() == 0 => {
                if self
                    .tapped
                    .is_some_and(|(t, ..)| now_ms - t < DOUBLE_TAP_MS)
                {
                    self.tapped = None;
                    if self.view(Stage::FIT) {
                        self.ctx.request_repaint();
                    }
                } else {
                    self.tapped = Some((now_ms, touch.at, touch.contact));
                }
            }
            Phase::Move => {
                let slop = self.ctx.options(|o| o.input_options.max_click_dist);
                if let Some((_, at, contact)) = self.tapped
                    && contact == touch.contact
                    && at.distance(touch.at) > slop
                {
                    self.tapped = None;
                }
            }
            _ => {}
        }
        let mut out = Vec::new();
        self.surface.touch(touch, &self.zones, &mut out);
        if self.grip(out, now_ms) {
            self.ctx.request_repaint();
        }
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
        self.link.resync(&mut self.out);
    }

    /// The song as the engine was last sent it, as patch JSON for a fresh
    /// load: what a new engine starts from. The next frame tells it the
    /// selected track.
    pub fn patch(&mut self) -> Option<String> {
        self.ctx.request_repaint();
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

    /// What a key command asks of the session. Commands whose view is
    /// not built yet ask nothing.
    fn keyed(&self, command: keys::Command) -> Option<Action> {
        use keys::Command as K;
        Some(match command {
            K::PlayPause => Action::Transport(Input::PlayPause),
            K::Restart => Action::Transport(Input::Restart),
            K::Arm => Action::Transport(Input::Arm(!self.session.transport().armed())),
            K::Metronome => Action::Settings(Settings {
                click: !self.settings.click,
                ..self.settings
            }),
            K::Undo => Action::Undo,
            K::Redo => Action::Redo,
            K::ZoomIn => Action::Zoom(stage::STEP),
            K::ZoomOut => Action::Zoom(1.0 / stage::STEP),
            K::Fit => Action::Fit,
            K::Show(keys::View::Sequencer) => Action::Area(Area::Sequencer),
            K::Show(keys::View::Mixer) => Action::Area(Area::Mixer),
            K::Show(keys::View::Settings) => match self.sheet {
                Some(Sheet::Settings) => Action::Sheet(None),
                _ => Action::Sheet(Some(Sheet::Settings)),
            },
            K::Track(n) => {
                let at = usize::from(n).checked_sub(1)?;
                Action::Select(Select::Track(self.session.project().tracks().get(at)?.seq))
            }
            // From the keyboard at once, as the strip with Shift.
            K::Mute | K::Solo => {
                let tracks = vec![self.session.selection().track()?];
                match command {
                    K::Mute => Action::Mute { tracks, now: true },
                    _ => Action::Solo { tracks, now: true },
                }
            }
            K::PreviousPattern | K::NextPattern => {
                let patterns = self.session.project().patterns();
                let focused = self.session.selection().pattern();
                let at = patterns.iter().position(|p| p.id == focused)?;
                let to = match command {
                    K::NextPattern => at + 1,
                    _ => at.checked_sub(1)?,
                };
                Action::Select(Select::Pattern(patterns.get(to)?.id))
            }
            K::PreviousTrack | K::NextTrack => {
                let tracks = self.session.project().tracks();
                let focused = self.session.selection().track();
                let at = tracks.iter().position(|t| Some(t.seq) == focused)?;
                let to = match command {
                    K::NextTrack => at + 1,
                    _ => at.checked_sub(1)?,
                };
                Action::Select(Select::Track(tracks.get(to)?.seq))
            }
            K::MoveTrackLeft | K::MoveTrackRight => {
                let tracks = self.session.project().tracks();
                let focused = self.ctx.memory(|m| m.focused());
                let track = (tracks.iter().map(|t| t.seq))
                    .find(|&seq| focused == Some(strip::id(seq)))
                    .or(self.session.selection().track())?;
                let at = tracks.iter().position(|t| t.seq == track)?;
                let to = match command {
                    K::MoveTrackRight => at + 1,
                    _ => at.checked_sub(1)?,
                };
                tracks.get(to)?;
                strip::move_to(track, to)
            }
            _ => return None,
        })
    }

    /// Applies the views' actions, then ends the presses the frame no
    /// longer reports. Returns whether anything changed.
    fn act(&mut self, actions: Vec<Action>, now_ms: f64) -> bool {
        let mut changed = false;
        let mut pressing = Vec::new();
        for action in actions {
            // A refused edit changes nothing: the view drew a state the song
            // does not allow, and the next frame redraws it.
            changed |= match action {
                Action::Edit(command) => self
                    .session
                    .apply(Actor::User, None, command, now_ms)
                    .unwrap_or(false),
                Action::Gesture { id, command } => {
                    let open = self.pressing.iter().find(|p| p.0 == id).map(|p| p.1);
                    let gesture = match open {
                        Some(gesture) => gesture,
                        None => self.next_gesture(),
                    };
                    pressing.push((id, gesture));
                    match command {
                        Some(command) => self
                            .session
                            .update(Actor::User, gesture, command, now_ms)
                            .unwrap_or(false),
                        None => {
                            self.session.hold(Actor::User, gesture, now_ms);
                            false
                        }
                    }
                }
                Action::Turn { id, command } => self.turn(id, command, now_ms),
                Action::Transport(input) => {
                    let effects = self.session.transport_step(input);
                    let playhead = self.playhead(now_ms);
                    self.link.effects(&effects, playhead, &mut self.out);
                    !effects.is_empty()
                }
                Action::Undo => {
                    self.rest();
                    self.session.undo(Actor::User).unwrap_or(false)
                }
                Action::Redo => {
                    self.rest();
                    self.session.redo(Actor::User).unwrap_or(false)
                }
                Action::Home => self.home(now_ms),
                Action::Look => {
                    let next = if self.tokens.theme == STAGE {
                        STUDIO
                    } else {
                        STAGE
                    };
                    self.switched = Some(next);
                    self.theme(next)
                }
                Action::Zoom(by) => {
                    let mut stage = self.stage;
                    let centre = (self.window / 2.0).to_pos2();
                    stage.zoom_at(stage.zoom() * by, centre, self.window);
                    self.view(stage)
                }
                Action::Fit => self.view(Stage::FIT),
                Action::Area(area) => core::mem::replace(&mut self.area, area) != area,
                Action::Select(change) => {
                    self.pinned |= matches!(change, Select::Bar(_));
                    // On the device the song or pattern chosen is the one
                    // that plays; the engine starts a pattern at loop end.
                    let cue = self.session.cue();
                    let cued = match change {
                        Select::Song(song) => self.session.cue_to(Cue { song, ..cue }),
                        Select::Pattern(pattern) => self.session.cue_to(Cue { pattern, ..cue }),
                        _ => false,
                    };
                    self.session.select(change) | cued
                }
                Action::Length {
                    length,
                    every,
                    turn,
                } => self.length(length, every, turn, now_ms),
                Action::Copy => self.copy(now_ms),
                Action::Paste => (self.session.paste(Actor::User, None, now_ms)).unwrap_or(false),
                Action::Clear => self.session.clear(Actor::User, now_ms).unwrap_or(false),
                Action::Function(function) => self.function(function, now_ms),
                Action::Tap(key) => self.keyboard && self.strike(None, key, now_ms),
                Action::Audition => self.audition(now_ms),
                Action::Sheet(open) => {
                    let changed = core::mem::replace(&mut self.sheet, open) != open;
                    if changed && open == Some(Sheet::Stats) {
                        self.stats.restart();
                    }
                    changed
                }
                Action::Settings(settings) => {
                    let changed = core::mem::replace(&mut self.settings, settings) != settings;
                    if changed {
                        self.kept = Some(settings.write());
                    }
                    changed
                }
                Action::Mute { tracks, now } => self.mute(&tracks, false, now, now_ms),
                Action::Solo { tracks, now } => self.mute(&tracks, true, now, now_ms),
            };
        }
        for (id, gesture) in core::mem::replace(&mut self.pressing, pressing) {
            if !self.pressing.iter().any(|p| p.0 == id) {
                self.session.end(Actor::User, gesture);
            }
        }
        self.session.expire(now_ms);
        changed
    }

    /// What a function key does; a change of mode is said on the dot
    /// display. Returns whether anything changed.
    fn function(&mut self, function: Function, now_ms: f64) -> bool {
        let Some(focus) = Focus::of(&self.session) else {
            return false;
        };
        let track = focus.track;
        let melodic = matches!(track.kind, TrackKind::Melodic { .. });
        let mut live = Vec::new();
        let said = match function {
            Function::Up | Function::Down if self.modes.keys(track) => {
                if !self.modes.octave(function == Function::Up) {
                    return false;
                }
                // Named by its lowest key.
                let low = self.modes.semitone(PAGE - COLUMNS);
                play::name(track, low).map(|name| Text::OctaveSaid.with(name))
            }
            Function::Up | Function::Down => {
                let bar = self.session.selection().bar();
                let bars = focus.length().div_ceil(PAGE).max(1);
                let to = match function {
                    Function::Up => bar.checked_sub(1),
                    _ => Some(bar + 1).filter(|&to| to < bars),
                };
                self.pinned = true;
                return to.is_some_and(|to| self.session.select(Select::Bar(to)));
            }
            Function::Hold => {
                self.modes.hold = !self.modes.hold;
                if !self.modes.hold {
                    self.sounding.unlatch(&mut live);
                }
                None
            }
            Function::Chromatic | Function::Chords if !melodic => return false,
            Function::Chromatic => {
                self.modes.chromatic = !self.modes.chromatic;
                let said = if self.modes.chromatic {
                    Text::KeysSaid
                } else {
                    Text::StepsSaid
                };
                Some(said.name().to_owned())
            }
            // Chords plays on the keys: it turns them on.
            Function::Chords => {
                self.modes.chords = !self.modes.chords;
                self.modes.chromatic |= self.modes.chords;
                let said = if self.modes.chords {
                    Text::ChordsOn
                } else {
                    Text::ChordsOff
                };
                Some(said.name().to_owned())
            }
            Function::Velocity(velocity) => {
                self.modes.pick(velocity);
                None
            }
        };
        // The keys play; the pick of steps they hid is let go.
        if self.modes.chromatic && melodic {
            self.session.select(Select::Unpick);
        }
        self.out.notes(&live);
        if let Some(said) = said {
            self.speaker.say(&said, now_ms);
        }
        true
    }

    /// What the `key`th key plays on the focused track: its note, or its
    /// chord, on the instrument the engine plays the track's MIDI on, and
    /// what the dot display says of it.
    fn played(&self, key: usize) -> Option<(Sound, String)> {
        let track = Focus::of(&self.session)?.track;
        let semis = self.modes.semitone(key);
        let notes = if self.modes.chords {
            play::chord(track, semis)
        } else {
            vec![semis]
        };
        let route = (self.link.patch()?.midi.iter()).find(|r| r.track == track.seq)?;
        let sound = Sound {
            slot: u16::try_from(route.slot).ok()?,
            pitches: play::pitches(track, &notes)?,
        };
        let said = if self.modes.chords {
            Text::ChordSaid
        } else {
            Text::NoteSaid
        };
        Some((sound, said.with(play::name(track, semis)?)))
    }

    /// Plays the `key`th key: held by `finger`, or for a tap's length.
    /// Returns whether it played.
    fn strike(&mut self, finger: Option<u64>, key: usize, now_ms: f64) -> bool {
        let Some((sound, said)) = self.played(key) else {
            return false;
        };
        let velocity = self.modes.played() as f32;
        let mut live = Vec::new();
        match finger {
            Some(finger) => (self.sounding).press(finger, key, sound, velocity, &mut live),
            None => (self.sounding).tap(key, sound, velocity, now_ms, &mut live),
        }
        self.out.notes(&live);
        self.speaker.say(&said, now_ms);
        true
    }

    /// What an audition plays: the focused track's instrument, a drum
    /// track's voice, else the note of its first picked step or its root.
    fn auditioned(&self) -> Option<Sound> {
        let focus = Focus::of(&self.session)?;
        let track = focus.track;
        let route = (self.link.patch()?.midi.iter()).find(|r| r.track == track.seq)?;
        let pitches = match track.voice() {
            Some(voice) => vec![voice as f32],
            None => {
                let picked = self.session.selection().picks().iter().next();
                let note = picked.and_then(|step| focus.step(step)?.note);
                play::pitches(track, &[note.unwrap_or(0)])?
            }
        };
        Some(Sound {
            slot: u16::try_from(route.slot).ok()?,
            pitches,
        })
    }

    /// Plays the focused track for a tap's length. Returns whether it
    /// played.
    fn audition(&mut self, now_ms: f64) -> bool {
        let Some(sound) = self.auditioned() else {
            return false;
        };
        let mut live = Vec::new();
        self.sounding.audition(sound, now_ms, &mut live);
        self.out.notes(&live);
        true
    }

    /// Brings the keys to `now_ms`: taps end on time, and another track
    /// turns Hold off. Returns whether a key let go.
    fn sound(&mut self, now_ms: f64) -> bool {
        let mut live = Vec::new();
        let track = self.session.selection().track();
        if core::mem::replace(&mut self.moded, track) != track && self.modes.hold {
            self.modes.hold = false;
            self.sounding.unlatch(&mut live);
        }
        let due = self.sounding.due().is_some_and(|t| t <= now_ms);
        self.sounding.tick(now_ms, self.modes.hold, &mut live);
        self.out.notes(&live);
        due || !live.is_empty()
    }

    /// Sets the focused track's length, or every track's, and says so.
    fn length(&mut self, length: u32, every: bool, turn: Option<u64>, now_ms: f64) -> bool {
        let edit = bar::lengths(&self.session, length, every);
        let changed = edit.is_some_and(|edit| match turn {
            Some(id) => self.turn(id, edit, now_ms),
            None => (self.session.apply(Actor::User, None, edit, now_ms)).unwrap_or(false),
        });
        if changed {
            let said = if every {
                Text::AllLengths
            } else {
                Text::LengthSaid
            };
            self.speaker.say(&said.with(length), now_ms);
        }
        changed
    }

    /// Mutes `tracks`, or solos them, or lets them play (see
    /// [`confu_session::Mutes`]): at the next bar while the music plays,
    /// unless `now`. Says it for one track.
    fn mute(&mut self, tracks: &[BlockId], solo: bool, now: bool, now_ms: f64) -> bool {
        if tracks.is_empty() {
            return false;
        }
        if solo {
            self.session.solo(tracks);
        } else {
            self.session.mute(tracks);
        }
        let tick = if now { None } else { self.next_bar(now_ms) };
        self.silence(tick);
        let project = self.session.project();
        if let [seq] = *tracks
            && let Some(track) = project.tracks().iter().find(|t| t.seq == seq)
        {
            let mutes = self.session.mutes();
            let said = match (solo, mutes.soloed(seq), mutes.muted(seq)) {
                (true, true, _) => Text::SoloSaid,
                (false, _, true) => Text::MuteSaid,
                _ => Text::OnSaid,
            };
            self.speaker.say(&said.with(&track.name), now_ms);
        }
        true
    }

    /// Tells the engine which sequencers are silent, from `tick` when
    /// given, else at once.
    fn silence(&mut self, tick: Option<f64>) {
        let mutes = self.session.mutes();
        let silent = (self.session.project().tracks().iter())
            .map(|t| t.seq)
            .filter(|&seq| mutes.silenced(seq))
            .collect();
        self.link.silence(&silent, tick, &mut self.out);
    }

    /// Where the engine's playhead is at `now_ms` while it plays: its last
    /// status brought forward at the song's tempo.
    fn playhead(&self, now_ms: f64) -> Option<f64> {
        let (status, at) = self
            .engine
            .filter(|&(s, at)| s.flags & PLAYING != 0 && now_ms - at < STALE_MS)?;
        Some(status.ticks + (now_ms - at).max(0.0) / 60_000.0 * self.tempo() * PPQ)
    }

    /// Where the next bar starts on the engine's transport while it plays.
    fn next_bar(&self, now_ms: f64) -> Option<f64> {
        let ticks = self.playhead(now_ms)?;
        Some(((ticks / BAR_TICKS).floor() + 1.0) * BAR_TICKS)
    }

    /// The song's tempo, as the engine plays it.
    fn tempo(&self) -> f64 {
        let project = self.session.project();
        (project.song(self.session.cue().song)).map_or(DEFAULT_TEMPO, |s| s.tempo)
    }

    /// Copies into the device's clipboard, not the system's: the key on
    /// the device leaves what the person copied elsewhere alone. Says
    /// what it copied.
    fn copy(&mut self, now_ms: f64) -> bool {
        if self.session.copy().is_none() {
            return false;
        }
        let said = match self.session.clip() {
            Some(Clip::Steps(steps)) if steps.len() == 1 => Text::StepCopied.name().to_owned(),
            Some(Clip::Steps(steps)) => Text::StepsCopied.with(steps.len()),
            _ => Text::BarCopied.with(self.session.selection().bar() + 1),
        };
        self.speaker.say(&said, now_ms);
        true
    }

    /// Brings the device home at `now_ms`: fitted, the focus let go and a
    /// greeting said, dealt from the stopped or the playing deck. The song
    /// and the sound stay as they are.
    fn home(&mut self, now_ms: f64) -> bool {
        self.view(Stage::FIT);
        self.area = Area::default();
        let text = self.greetings[usize::from(self.rolls())].deal(now_ms);
        self.speaker.say(text.name(), now_ms);
        self.ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        true
    }

    /// Whether the music rolls: counting in or playing.
    fn rolls(&self) -> bool {
        matches!(
            self.session.transport().state(),
            State::CountingIn | State::Playing
        )
    }

    /// Brings the dot display to `now_ms`: it says the tempo when the
    /// music starts or stops, wherever that came from, and the idle lines
    /// while it rests.
    fn listen(&mut self, now_ms: f64) {
        let rolling = self.rolls();
        if rolling != self.rolling {
            self.rolling = rolling;
            let say = if rolling { Text::PlayAt } else { Text::StopAt };
            self.speaker.say(&say.with(self.tempo().round()), now_ms);
        }
        self.speaker.tick(now_ms, !rolling);
    }

    /// Moves the controls and the view as the kernel says. Returns whether
    /// anything changed.
    fn grip(&mut self, out: Vec<Out>, now_ms: f64) -> bool {
        let mut changed = false;
        for record in out {
            match record {
                Out::Begin { hold, owner, at } => {
                    if let Some(&(.., step)) = self.pad_zones.iter().find(|p| p.0 == owner) {
                        if self.keyboard {
                            changed |= self.strike(Some(hold.0), step, now_ms);
                            continue;
                        }
                        let lit = Focus::of(&self.session).is_some_and(|f| f.step(step).is_some());
                        let at = pos2(at.x, at.y) / self.scale;
                        let ask = self.pads.down(hold.0, step, lit, at, now_ms);
                        changed |= self.ask(ask, now_ms);
                        continue;
                    }
                    if let Some(&(.., track, from)) = self.strip_zones.iter().find(|k| k.0 == owner)
                    {
                        let at = pos2(at.x, at.y) / self.scale;
                        self.strip.down(hold.0, track, from, at, now_ms);
                        continue;
                    }
                    let Some(control) = self.controls.iter().find(|c| c.owner == owner) else {
                        continue;
                    };
                    let control = control.clone();
                    let from = control.param.travel(self.session.project());
                    let Some(target) = control.param.to(from).target() else {
                        continue;
                    };
                    // The finger holds its control from the moment it
                    // lands; one someone else holds stays theirs.
                    let gesture = self.next_gesture();
                    if self
                        .session
                        .grab(Actor::User, gesture, target, now_ms)
                        .is_ok()
                    {
                        self.grips.push(Grip {
                            hold,
                            gesture,
                            control,
                            from,
                            start: at,
                        });
                    }
                }
                Out::Drive { hold, at } => {
                    if let Some(g) = self.grips.iter_mut().find(|g| g.hold == hold) {
                        g.from = g.control.param.travel(self.session.project());
                        g.start = at;
                    }
                }
                Out::Move { hold, at } if self.pads.has(hold.0) => {
                    let at = pos2(at.x, at.y) / self.scale;
                    let focus = Focus::of(&self.session);
                    let over =
                        (self.pad_zones.iter().find(|p| p.1.contains(at))).map(|&(.., step)| {
                            (step, focus.as_ref().is_some_and(|f| f.step(step).is_some()))
                        });
                    let mut asks = Vec::new();
                    self.pads.moved(hold.0, over, at, now_ms, &mut asks);
                    changed |= self.ask(asks, now_ms);
                }
                Out::Move { hold, at } if self.strip.has(hold.0) => {
                    changed |= self.strip.moved(hold.0, pos2(at.x, at.y) / self.scale);
                }
                Out::Move { hold, at } => {
                    if let Some(g) = self.grips.iter().find(|g| g.hold == hold) {
                        let to = g.control.travel(g.from, g.start, at);
                        changed |= self
                            .session
                            .update(Actor::User, g.gesture, g.control.param.to(to), now_ms)
                            .unwrap_or(false);
                    }
                }
                // A key lets go: latched under Hold; called off, never.
                Out::End { hold } | Out::Cancel { hold } if self.sounding.has(hold.0) => {
                    let latch = matches!(record, Out::End { .. }) && self.modes.hold;
                    let mut live = Vec::new();
                    self.sounding.lift(hold.0, latch, &mut live);
                    self.out.notes(&live);
                    changed = true;
                }
                Out::End { hold } if self.pads.has(hold.0) => {
                    let picking = !self.session.selection().picks().is_empty();
                    let ask = self.pads.up(hold.0, now_ms, picking);
                    changed |= self.ask(ask, now_ms);
                }
                Out::End { hold } if self.strip.has(hold.0) => {
                    let shift = self.ctx.input(|i| i.modifiers.shift);
                    let ask = self.strip.up(hold.0, now_ms, shift);
                    changed |= self.strip_ask(ask, now_ms);
                }
                Out::Cancel { hold } if self.strip.has(hold.0) => {
                    changed |= self.strip.cancel(hold.0);
                }
                Out::Cancel { hold } if self.pads.has(hold.0) => {
                    let ask = self.pads.cancel(hold.0);
                    changed |= self.ask(ask, now_ms);
                }
                Out::End { hold } => {
                    if let Some(g) = self.release(hold) {
                        self.session.end(Actor::User, g.gesture);
                    }
                }
                Out::Cancel { hold } => {
                    if let Some(g) = self.release(hold) {
                        changed |= self.session.cancel(Actor::User, g.gesture).unwrap_or(false);
                    }
                }
                Out::View { pan, zoom, about } => {
                    // Scaled about where the fingers were, then moved with
                    // them: the same view as pan-then-scale, but a pan
                    // that starts a pinch at fit, where nothing pans, is
                    // not lost.
                    let mut stage = self.stage;
                    let pan = vec2(pan.x, pan.y);
                    let was = pos2(about.x, about.y) - pan;
                    stage.zoom_at(stage.zoom() * zoom, was, self.window);
                    stage.pan_by(pan, self.window);
                    changed |= self.view(stage);
                }
            }
        }
        changed
    }

    /// Does what a finger on the track strip asks: select, mute at the
    /// next bar or at once, or move a track in one undo step. Returns
    /// whether anything changed.
    fn strip_ask(&mut self, ask: Option<strip::Ask>, now_ms: f64) -> bool {
        match ask {
            None => false,
            Some(strip::Ask::Select(track)) => self.session.select(Select::Track(track)),
            Some(strip::Ask::Mute { track, now }) => self.mute(&[track], false, now, now_ms),
            Some(strip::Ask::Move { track, to }) => {
                let Action::Edit(command) = strip::move_to(track, to) else {
                    return false;
                };
                (self.session)
                    .apply(Actor::User, None, command, now_ms)
                    .unwrap_or(false)
            }
        }
    }

    /// Brings the page's `events` to points at the scale of the frame they
    /// landed on, and takes the wheel turns that move the device: with
    /// Ctrl or the command key they zoom it about the pointer, and
    /// zoomed in, plain ones pan it.
    fn land(&mut self, events: &mut Vec<Event>) {
        let (s, window) = (self.scale, self.window);
        let mut stage = self.stage;
        events.retain_mut(|event| {
            match event {
                Event::PointerMoved(at) => {
                    self.pointer = *at;
                    *at = *at / s;
                }
                Event::PointerButton { pos, .. } | Event::Touch { pos, .. } => *pos = *pos / s,
                Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                    ..
                } => {
                    // A line is a step's worth, so a notch steps a control.
                    let px = *delta
                        * match unit {
                            MouseWheelUnit::Point => 1.0,
                            MouseWheelUnit::Line => wheel::STEP,
                            MouseWheelUnit::Page => window.y,
                        };
                    if modifiers.ctrl || modifiers.command || modifiers.mac_cmd {
                        let zoom = stage.zoom() * (px.y * WHEEL_ZOOM).exp();
                        stage.zoom_at(zoom, self.pointer, window);
                        return false;
                    }
                    // The views take it in the page's pixels, whatever the
                    // device's scale; what they leave pans the device (see
                    // `frame`).
                    *unit = MouseWheelUnit::Point;
                    *delta = px;
                }
                _ => {}
            }
            true
        });
        self.view(stage);
    }

    /// Moves the device to `stage`; whether it moved.
    fn view(&mut self, stage: Stage) -> bool {
        let moved = stage != self.stage;
        self.stage = stage;
        moved
    }

    /// Does what the pads ask: an edit to the focused track's steps, a
    /// change to the pick, or a slide's paint. Returns whether anything
    /// changed.
    fn ask(&mut self, asks: impl IntoIterator<Item = Ask>, now_ms: f64) -> bool {
        let mut changed = false;
        for ask in asks {
            let edit = |f: Focus<'_>| match ask {
                Ask::Toggle(step) => Some(f.toggle(step, &self.modes)),
                Ask::Reset(step) => Some(f.reset(step)),
                Ask::Paint {
                    step,
                    erase,
                    velocity,
                    ..
                } => Some(f.paint(step, erase, velocity, &self.modes)),
                _ => None,
            };
            let command = Focus::of(&self.session).and_then(edit);
            changed |= match (ask, command) {
                (Ask::Paint { hold, .. }, Some(command)) => {
                    let gesture = match &mut self.paint {
                        Some(paint) => {
                            if !paint.holds.contains(&hold) {
                                paint.holds.push(hold);
                            }
                            paint.gesture
                        }
                        None => {
                            let gesture = self.next_gesture();
                            let holds = vec![hold];
                            self.paint = Some(Paint { gesture, holds });
                            gesture
                        }
                    };
                    (self.session)
                        .update(Actor::User, gesture, command, now_ms)
                        .unwrap_or(false)
                }
                (_, Some(command)) => (self.session)
                    .apply(Actor::User, None, command, now_ms)
                    .unwrap_or(false),
                (Ask::Hold(step), _) => {
                    self.hold(step);
                    self.session.select(Select::Pick(step, true))
                }
                (Ask::Pick(step), _) => self.session.select(Select::Pick(step, true)),
                (Ask::Flip(step), _) => {
                    let on = !self.session.selection().picks().contains(step);
                    self.session.select(Select::Pick(step, on))
                }
                (Ask::Unpick, _) => self.session.select(Select::Unpick),
                (
                    Ask::Drag {
                        hold,
                        step,
                        axis,
                        by,
                    },
                    _,
                ) => self.drag(hold, step, (axis, by), now_ms),
                (Ask::Done(hold), _) => {
                    if let Some(at) = self.drags.iter().position(|d| d.hold == hold) {
                        self.session.end(Actor::User, self.drags.remove(at).gesture);
                    }
                    if let Some(paint) = &mut self.paint {
                        paint.holds.retain(|&h| h != hold);
                        if paint.holds.is_empty() {
                            self.session.end(Actor::User, paint.gesture);
                            self.paint = None;
                        }
                    }
                    false
                }
                // Calling one slide off calls off what the slides painted.
                (Ask::Undone(hold), _) => {
                    let mut changed = false;
                    if let Some(at) = self.drags.iter().position(|d| d.hold == hold) {
                        let gesture = self.drags.remove(at).gesture;
                        changed |= (self.session.cancel(Actor::User, gesture)).unwrap_or(false);
                    }
                    match self.paint.take() {
                        Some(paint) if paint.holds.contains(&hold) => {
                            changed |=
                                (self.session.cancel(Actor::User, paint.gesture)).unwrap_or(false);
                        }
                        other => self.paint = other,
                    }
                    changed
                }
                (Ask::Toggle(_) | Ask::Reset(_) | Ask::Paint { .. }, None) => false,
            };
        }
        changed
    }

    /// Shows `step`'s locks in the boxes, if it plays.
    fn hold(&mut self, step: usize) {
        let focus = Focus::of(&self.session);
        if focus.is_some_and(|f| f.step(step).is_some()) {
            self.held = Some(step);
        }
    }

    /// A held pad's drag of `by` points along `axis`: its step takes the
    /// lock the drag sets from where it stood as the drag began, one
    /// gesture, and the dot display says it. Returns whether the song
    /// changed.
    fn drag(&mut self, hold: u64, step: usize, (axis, by): (Axis, f32), now_ms: f64) -> bool {
        if !self.drags.iter().any(|d| d.hold == hold) {
            let start = Focus::of(&self.session).and_then(|f| f.step(step).cloned());
            let Some(start) = start else {
                return false;
            };
            let gesture = self.next_gesture();
            self.drags.push(Drag {
                hold,
                gesture,
                step,
                start,
                last: None,
            });
            self.held = Some(step);
        }
        let Some(focus) = Focus::of(&self.session) else {
            return false;
        };
        let Some(drag) = self.drags.iter_mut().find(|d| d.hold == hold) else {
            return false;
        };
        let set = locks::dragged(self.session.project(), focus.track, &drag.start, axis, by);
        if drag.last.replace(set) == Some(set) {
            return false;
        }
        let (lock, value) = set;
        let edit = lock.edit(value);
        let command = locks::edit(focus.track.seq, focus.pattern, drag.step, edit);
        let said = lock.said(focus.track, value);
        let gesture = drag.gesture;
        self.speaker.say(&said, now_ms);
        (self.session)
            .update(Actor::User, gesture, command, now_ms)
            .unwrap_or(false)
    }

    fn release(&mut self, hold: Hold) -> Option<Grip> {
        let at = self.grips.iter().position(|g| g.hold == hold)?;
        Some(self.grips.remove(at))
    }

    /// A step of the wheel's turn on control `id`: it goes on the turn's
    /// gesture while the wheel stays on the control and keeps turning, or
    /// else begins a new one. Returns whether the song changed.
    fn turn(&mut self, id: u64, command: Command, now_ms: f64) -> bool {
        let gesture = match self.turning {
            Some((on, gesture, at)) if on == id && now_ms - at < wheel::REST_MS => gesture,
            _ => {
                self.rest();
                self.next_gesture()
            }
        };
        self.turning = Some((id, gesture, now_ms));
        (self.session.update(Actor::User, gesture, command, now_ms)).unwrap_or(false)
    }

    /// Ends the wheel's turn, if one is under way: its steps are one undo
    /// step, and its control is free for fingers and keys.
    fn rest(&mut self) {
        if let Some((_, gesture, _)) = self.turning.take() {
            self.session.end(Actor::User, gesture);
        }
    }

    fn next_gesture(&mut self) -> u64 {
        self.gesture += 1;
        self.gesture
    }

    /// Brings the engine to the session's song when it has moved on.
    fn sync(&mut self) {
        let track = self.session.selection().track();
        self.link.select(track, &mut self.out);
        self.link.click(self.settings.click, &mut self.out);
        let now = (self.session.rev(), self.session.cue());
        if self.synced == Some(now) {
            return;
        }
        // A track the edit took away takes its mute and solo with it, at
        // once.
        self.silence(None);
        let project = self.session.project();
        self.link.sync(compile(project, now.1), &mut self.out);
        self.synced = Some(now);
    }
}

/// The device's faces: labels in Saira at weight 600 and width 125,
/// values in Martian Mono 500, the screens' figures in Doto 700 with its
/// rounded dots. Each is its latin subset with the extended latin behind
/// it, but Doto: its printable ASCII, Martian Mono behind. The Saira and
/// Doto files are static instances of the variable subsets beside them
/// (assets/fonts/licenses).
fn fonts() -> FontDefinitions {
    let faces: [(&str, FontFamily, &'static [u8]); 7] = [
        (
            "Saira Label",
            FontFamily::Proportional,
            include_bytes!("../../../assets/fonts/Saira-Label-latin.ttf"),
        ),
        (
            "Saira Label Ext",
            FontFamily::Proportional,
            include_bytes!("../../../assets/fonts/Saira-Label-latin-ext.ttf"),
        ),
        (
            "Martian Mono",
            FontFamily::Monospace,
            include_bytes!("../../../assets/fonts/MartianMono-500-latin.ttf"),
        ),
        (
            "Martian Mono Ext",
            FontFamily::Monospace,
            include_bytes!("../../../assets/fonts/MartianMono-500-latin-ext.ttf"),
        ),
        (
            "Doto",
            FontFamily::Name(view::DISPLAY.into()),
            include_bytes!("../../../assets/fonts/Doto-700-ascii.ttf"),
        ),
        // The wordmark's own letters only.
        (
            "Confu Wordmark Bold Italic",
            FontFamily::Name(view::WORDMARK[0].into()),
            include_bytes!("../../../assets/fonts/Confu-Wordmark-BoldItalic.otf"),
        ),
        (
            "Confu Wordmark Italic",
            FontFamily::Name(view::WORDMARK[1].into()),
            include_bytes!("../../../assets/fonts/Confu-Wordmark-Italic.otf"),
        ),
    ];
    let mut fonts = FontDefinitions::empty();
    for (name, family, bytes) in faces {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
        fonts
            .families
            .entry(family)
            .or_default()
            .push(name.to_owned());
    }
    (fonts
        .families
        .entry(FontFamily::Name(view::DISPLAY.into()))
        .or_default())
    .push("Martian Mono".to_owned());
    fonts
}

/// Styles egui's own widgets from `tokens`; `still`, nothing of theirs
/// moves.
fn dress(ctx: &Context, tokens: &Tokens, still: bool) {
    let moving = egui::Style::default();
    ctx.all_styles_mut(|s| {
        style::apply(s, tokens);
        // Figures that change under a finger keep their width.
        s.drag_value_text_style = TextStyle::Monospace;
        (s.animation_time, s.scroll_animation) = if still {
            (0.0, egui::style::ScrollAnimation::none())
        } else {
            (moving.animation_time, moving.scroll_animation)
        };
    });
}
