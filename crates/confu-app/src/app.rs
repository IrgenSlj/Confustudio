//! The app behind one pure frame function (D4): input in; meshes, platform
//! output and engine messages out. It owns the session; views only read it
//! and return actions, which the frame applies after drawing.

use confu_session::{Actor, Clock, Input, Session};
use confu_song::{Command, Cue, DEFAULT_TEMPO, Patch, Project, compile};
use std::sync::Arc;

use egui::{
    ClippedPrimitive, Context, FontData, FontDefinitions, FontFamily, PlatformOutput, RawInput,
    TextStyle, TexturesDelta,
};

use crate::link::{Link, Message, Outbox};
use crate::view;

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
    /// A transport key.
    Transport(Input),
    /// Undo the newest step.
    Undo,
    /// Redo the newest undone step.
    Redo,
}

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
    /// Draw another frame soon: something is still moving.
    pub again: bool,
}

/// The open project, its interface and its engine link.
pub struct App {
    session: Session,
    ctx: Context,
    link: Link,
    out: Outbox,
    /// The session revision the engine was last brought to.
    synced: Option<u64>,
    /// The presses under way, as of the last frame.
    pressing: Vec<u64>,
}

impl App {
    /// Opens `project` and queues the engine's first load.
    pub fn new(project: Project) -> Self {
        let ctx = Context::default();
        ctx.enable_accesskit();
        ctx.set_fonts(fonts());
        // Figures that change under a finger keep their width.
        ctx.all_styles_mut(|style| style.drag_value_text_style = TextStyle::Monospace);
        let mut app = Self {
            session: Session::new(project),
            ctx,
            link: Link::default(),
            out: Outbox::default(),
            synced: None,
            pressing: Vec::new(),
        };
        app.sync();
        app
    }

    /// Runs one frame: lays out and draws the views from the session as it
    /// stands, then applies what they asked for and brings the engine to the
    /// result. `input.time` is the host's display clock in seconds.
    pub fn frame(&mut self, input: RawInput) -> Frame {
        let now_ms = input.time.unwrap_or(0.0) * 1000.0;
        let mut actions = Vec::new();
        // A discarded pass runs on input already taken, so it adds no
        // presses: every pass's actions are kept.
        let output = self
            .ctx
            .run_ui(input, |ui| view::show(ui, &self.session, &mut actions));
        if self.act(actions, now_ms) {
            self.ctx.request_repaint();
        }
        self.sync();
        // A resting finger still holds its gesture: frames keep coming
        // while one is down, so its lease never runs out under it.
        let again = output
            .viewport_output
            .values()
            .any(|v| v.repaint_delay.is_zero())
            || self.ctx.has_requested_repaint()
            || !self.pressing.is_empty();
        Frame {
            primitives: self.ctx.tessellate(output.shapes, output.pixels_per_point),
            textures: output.textures_delta,
            platform: output.platform_output,
            pixels_per_point: output.pixels_per_point,
            again,
        }
    }

    /// The engine's transport at `frame` of `rate` a second: give it each
    /// status, stopped or not, so a count-in or a tape stop ends on time.
    pub fn clock(&mut self, frame: u64, rate: f64, playing: bool) {
        let project = self.session.project();
        // The engine plays the tempo this app sent it.
        let tempo = project
            .song(Cue::first(project).song)
            .map_or(DEFAULT_TEMPO, |s| s.tempo);
        let clock = Clock {
            frame,
            rate,
            tempo,
            playing,
        };
        let effects = self.session.transport_step(Input::Clock(clock));
        self.out.effects(&effects);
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
    /// load: what a new engine starts from.
    pub fn patch(&self) -> Option<String> {
        self.link.patch().map(Patch::to_json)
    }

    /// Takes the messages queued for the engine, in order.
    pub fn messages(&mut self) -> Vec<Message> {
        self.out.take()
    }

    /// The session the views read.
    pub fn session(&self) -> &Session {
        &self.session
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
                    pressing.push(id);
                    match command {
                        Some(command) => self
                            .session
                            .update(Actor::User, id, command, now_ms)
                            .unwrap_or(false),
                        None => {
                            self.session.hold(Actor::User, id, now_ms);
                            false
                        }
                    }
                }
                Action::Transport(input) => {
                    let effects = self.session.transport_step(input);
                    self.out.effects(&effects);
                    !effects.is_empty()
                }
                Action::Undo => self.session.undo(Actor::User).unwrap_or(false),
                Action::Redo => self.session.redo(Actor::User).unwrap_or(false),
            };
        }
        for id in core::mem::replace(&mut self.pressing, pressing) {
            if !self.pressing.contains(&id) {
                self.session.end(Actor::User, id);
            }
        }
        self.session.expire(now_ms);
        changed
    }

    /// Brings the engine to the session's song when it has moved on.
    fn sync(&mut self) {
        let rev = self.session.rev();
        if self.synced == Some(rev) {
            return;
        }
        let project = self.session.project();
        self.link
            .sync(compile(project, Cue::first(project)), &mut self.out);
        self.synced = Some(rev);
    }
}

/// The device's faces: labels in Saira at weight 600 and width 125,
/// values in Martian Mono 500. Each is its latin subset with the extended
/// latin behind it; the Saira files are static instances of the variable
/// subsets beside them (assets/fonts/licenses).
fn fonts() -> FontDefinitions {
    let faces: [(&str, FontFamily, &'static [u8]); 4] = [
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
    fonts
}
