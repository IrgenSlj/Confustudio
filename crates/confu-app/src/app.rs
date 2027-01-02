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
use confu_widgets::tokens::{STAGE, STUDIO, Tokens};
use confu_widgets::vector::Icons;
use std::time::Duration;

use egui::{
    ClippedPrimitive, Context, Event, Key, MouseWheelUnit, PlatformOutput, Pos2, RawInput, Rect,
    TexturesDelta, TouchPhase, Vec2, ViewportId, pos2, vec2,
};

use crate::action::Panels;
use crate::action::Press;
use crate::action::Share;
use crate::action::{Action, Ask, Export, Tunes};
use crate::action::{Area, StripKey};
use crate::action::{Delete, Target};
use crate::action::{Page, Roll, Sheet};
use crate::asks::Asks;
use crate::banks::{self};
use crate::bar;
use crate::caps::Caps;
use crate::card::{self, Notes};
use crate::chains;
use crate::chassis::Chassis;
use crate::control::{Control, Held, Sideways};
use crate::deck::Take;
use crate::fonts::{dress, fonts};
use crate::keys::{self, Keyboard};
use crate::kit::{self, Kit};
use crate::link::{Link, Message, Outbox};
use crate::look::Looks;
use crate::messages::{self, Messages};
use crate::mic::Mic;
use crate::midi::{Devices, Port};
use crate::mixer;
use crate::mode::{Cx, Finger, Mode, Outcome};
use crate::outputs::Outputs;
use crate::pads::{COLUMNS, PAGE};
use crate::play::{self, Function, Guide, Modes, Sound, Sounding};
use crate::pull::{self, Pulls};
use crate::recording::Recording;
use crate::saver::{self, Saver};
use crate::seq::{self, Focus, Kicks};
use crate::set::Change;
use crate::set::{Product, Set};
use crate::settings::Settings;
use crate::sheet::{self, dice};
use crate::stage::{self, Stage};
use crate::stats::{Stats, Timing};
use crate::strip::{self, Strip};
use crate::studies::{Known, Studies};
use crate::taps::Taps;
use crate::trips::Trips;
use crate::twice::Twice;
use crate::view::{self, Bench, Glass, Middle, Voice};
use crate::views::Views;
use crate::wheel;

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
            studies: &$app.studies,
            taps: $app.taps.as_ref(),
            settings: &$app.settings,
            held: None,
            scene: $app.locking.map(|(scene, _)| scene),
            slop: SLOP / $app.scale,
            trips: &$app.trips,
            export: $app.export,
            stems: $app.stems,
            share: $app.share,
            mic: $app.mic,
            engine: ($app.engine.as_ref())
                .filter(|&&(_, at)| $now_ms - at < STALE_MS)
                .map(|(status, _)| status),
        }
    };
}

mod apply;
mod arrivals;
mod aside;
mod blend;
pub(crate) mod drums;
mod export;
mod feed;
mod frame;
mod gesture;
pub(crate) mod glide;
mod groups;
mod hand;
mod host;
mod insert;
pub(crate) use insert::FIRST as PEDALS;
mod knobs;
pub(crate) use knobs::called;
mod locking;
mod moves;
mod perform;
mod saving;
mod scene;
mod scrolls;
mod sheets;
mod sound;
mod studio;
mod touch;
mod views;

pub(crate) use sound::tempo;

pub use saving::Saved;

/// One frame for the host to show.
pub struct Frame {
    /// Meshes in paint order, in physical pixels' logical points.
    pub primitives: Vec<ClippedPrimitive>,
    /// Textures to set or free before painting.
    pub textures: TexturesDelta,
    /// Pictures of faces for the page to fetch into textures.
    pub prints: Vec<(egui::TextureId, String)>,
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
    /// The set as it changed, its takes, cues and mixer, for the page to keep
    /// ([`App::studio`]).
    pub studio: Option<String>,
    /// A key ran a command: the page keeps it from its own shortcuts.
    pub keyed: bool,
    /// The window switches to full screen, or back from it.
    pub full: bool,
}

/// The open project, its interface and its engine link.
pub struct App {
    session: Session,
    /// What of the song goes to the page's store, once it has one.
    saving: Option<saving::Saving>,
    /// Why the song cannot be changed here, as the sheet that says so.
    locked: Option<Sheet>,
    ctx: Context,
    /// The design the views draw with.
    looks: Looks,
    icons: Icons,
    link: Link,
    out: Outbox,
    /// The tape stop running or held since Stop.
    tape: Option<confu_session::Tape>,
    /// The session revision and the cue the engine was last brought to.
    synced: Option<(u64, Cue, bool, Option<blend::Mix>, insert::At)>,
    takes: blend::Takes,
    /// The pedals on MX-1's SEND / RETURN.
    insert: insert::Insert,
    /// The recordings the page keeps, the newest first; none before it was
    /// asked for them.
    library: Option<Vec<Take>>,
    /// The presets of a file on their way in.
    arrivals: crate::presets::Arrivals,
    /// What is kept between visits.
    memory: studio::Memory,
    /// The player that asked for a take, until it is drawn there.
    asked: Option<usize>,
    /// What the page is asked for after this frame.
    ask: Option<Ask>,
    /// The sampler the page was last asked for a sound for, and whether to
    /// record it.
    loads: Option<(BlockId, bool)>,
    /// What the scale file the page was asked for will tune.
    scale_for: Option<Tunes>,
    /// The drums the page was last asked to record.
    drums: Option<drums::Drums>,
    /// What is known of the song's recordings, and the one to ask for.
    studies: Studies,
    /// The recording that plays to be cut where it is tapped.
    taps: Option<Taps>,
    study: Option<String>,
    /// How far the page is with the song as sound.
    export: Export,
    /// Whether the export is of the stems, not the whole.
    stems: bool,
    /// How far it is with the take SHARE asked for.
    share: Share,
    /// How far the microphone's recording is.
    mic: Mic,
    /// What the engine hears for the take.
    recording: Recording,
    /// The MIDI devices that are there.
    rig: Devices,
    /// The audio's way out, as the page told it last.
    outputs: Outputs,
    /// The caps there are for the knobs.
    caps: Caps,
    /// The controls a hand turns while a take is on.
    moves: moves::Moves,
    /// Those it took over from their curves.
    hands: hand::Hands,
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
    /// The owners of the dials, which turn up and down alone.
    dials: Vec<u64>,
    /// The fingers that scroll from a control they went sideways on.
    scrolls: scrolls::Scrolls,
    /// The scene held on the performance strip, and the gesture that every
    /// lock of the hold goes on.
    locking: Option<(usize, u64)>,
    /// The last gesture ID given out: presses and holds share one count,
    /// so they never meet in the session.
    gesture: u64,
    /// What the consoles' dot displays say, and each one's drilled grille,
    /// by the console's id.
    messages: Messages,
    panels: [Panel; messages::CONSOLES],
    /// The kicks' hits the engine last reported, which ring the grille.
    kicks: Kicks,
    /// The screensaver.
    saver: Saver,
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
    /// The taps on the controls: two quick ones put one back.
    twice: Twice,
    /// The fingers on the pads, which the bench's keys make way for.
    aside: aside::Aside,
    /// The joystick on the bench, which moves the view while zoomed in.
    glide: glide::Glide,
    /// How far off egui sees a finger beside its control.
    nudge: touch::Nudge,
    /// The small keys a finger may land beside, in the page's pixels.
    near: Vec<confu_surface::Rect>,
    scroll: wheel::Scroll,
    /// Pixels a point in the last frame drawn: what its events and
    /// fingers landed on.
    scale: f32,
    /// Every mode's state, and the one in the middle.
    views: Views,
    /// The wheel turning a control: its id, its gesture, and when it
    /// last stepped.
    turning: Option<(u64, u64, f64)>,
    /// The knobs of MIDI gear.
    knobs: knobs::Knobs,
    /// The track strip's fingers and scroll, and its keys as last drawn.
    strip: Strip,
    strip_zones: Vec<(u64, Rect, StripKey)>,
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
    /// The engine's break paused the transport.
    paused: bool,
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
        Self::on(session)
    }

    fn on(session: Session) -> Self {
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
            saving: None,
            locked: None,
            ctx,
            looks,
            icons: Icons::built_in().expect("the built-in icons read"),
            link: Link::default(),
            out: Outbox::default(),
            tape: None,
            synced: None,
            takes: Default::default(),
            insert: insert::Insert::default(),
            library: None,
            arrivals: Default::default(),
            memory: studio::Memory::default(),
            asked: None,
            ask: None,
            loads: None,
            scale_for: None,
            drums: None,
            studies: Studies::default(),
            taps: None,
            study: None,
            export: Export::Idle,
            stems: false,
            share: Share::Idle,
            mic: Mic::Off,
            recording: Recording::default(),
            rig: Devices::default(),
            outputs: Outputs::default(),
            caps: Caps::default(),
            moves: moves::Moves::default(),
            hands: hand::Hands::default(),
            pulls: Pulls::default(),
            strokes: Vec::new(),
            refusing: Vec::new(),
            surface: Surface::new(),
            controls: Vec::new(),
            zones: Vec::new(),
            grips: Vec::new(),
            dials: Vec::new(),
            scrolls: scrolls::Scrolls::default(),
            locking: None,
            gesture: 0,
            messages: Messages::new(&font, grille.cols),
            panels: core::array::from_fn(|_| Panel::new(grille)),
            kicks: Kicks::default(),
            saver: Saver::default(),
            switched: None,
            full: false,
            stage: Stage::FIT,
            set: Set::default(),
            window: Vec2::ZERO,
            coarse_pointer: false,
            pointer: Pos2::ZERO,
            tapped: None,
            twice: Twice::default(),
            aside: aside::Aside::default(),
            glide: glide::Glide::default(),
            nudge: touch::Nudge::default(),
            near: Vec::new(),
            scroll: wheel::Scroll::default(),
            scale: 1.0,
            views: Views::default(),
            turning: None,
            knobs: knobs::Knobs::default(),
            strip: Strip::default(),
            strip_zones: Vec::new(),
            modes: Modes::default(),
            sounding: Sounding::default(),
            moded: None,
            engine: None,
            notes: Notes::default(),
            settings: Settings::default(),
            kept: None,
            paused: false,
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

    /// Takes a font the page fetched once the device ran; false when it is
    /// none it waits for.
    pub(crate) fn font(&self, name: &str, file: &[u8]) -> bool {
        crate::fonts::give(&self.ctx, name, file)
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

    /// Whether a finger is on the device.
    fn held(&self) -> bool {
        !self.pulls.idle()
            || !self.grips.is_empty()
            || !self.strokes.is_empty()
            || self.locking.is_some()
            || !self.views.idle()
            || !self.strip.idle()
    }

    /// Starts the screensaver once the device has rested long enough,
    /// `rolling` or not, unless something is open, held or recording.
    /// Returns how long until it would start.
    fn rests(&mut self, now_ms: f64, rolling: bool) -> Option<f64> {
        if self.held() {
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

    /// The session the views read.
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The message on each console's dot display at `now_ms`, by its tab.
    pub fn says(&self, now_ms: f64) -> Vec<Option<&str>> {
        let tabs = 0..=self.set.decks().len() as u8;
        tabs.map(|tab| self.messages.status_on(self.set.id_at(tab), now_ms))
            .collect()
    }

    /// The rings of light the kicks have sent across the grille.
    pub fn pulses(&self) -> u64 {
        self.messages.pulses()
    }

    /// Opens these side panels and shuts the rest; whether that changed.
    /// A drawer layout and the pads' place show the last one opened.
    fn open(&mut self, mut open: Panels) -> bool {
        let was = self.views.panels;
        if open.instrument && open.effects && (self.drawer_layout() || self.on_pads()) {
            open.instrument = !was.instrument;
            open.effects = was.instrument;
        }
        if open.pedals {
            // There is a document to show.
            self.insert.session();
        }
        core::mem::replace(&mut self.views.panels, open) != open
    }

    /// Whether the pads play, a track's notes or a group's tracks, rather
    /// than show steps.
    fn plays(&self) -> bool {
        Kit::of(&self.session, &self.modes).is_some()
            || Focus::of(&self.session).is_some_and(|f| self.modes.keys(f.track))
    }

    /// The step under the step cursor: the pad with the focus, while the
    /// pads are steps.
    fn cursor(&self) -> Option<usize> {
        let focus = Focus::of(&self.session).filter(|_| !self.plays())?;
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
        assert_eq!(app.messages.status(3.0), Some(Text::HeldByClient.name()));
        assert!(!app.run(vec![stroke(&second)], 4.0), "said once");

        assert!(app.session.end(agent, 7));
        app.run(vec![Action::StrokeEnd(3)], 5.0);
        assert_eq!(app.apply(stroke(&second), 6.0), Outcome::Changed);
    }
}
