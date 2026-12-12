//! The app behind one pure frame function (D4): input in; meshes, platform
//! output and engine messages out. It owns the session; views only read it
//! and return actions, which the frame applies after drawing. Fingers go
//! through the gesture kernel (D2) to the controls the last frame drew.

use confu_session::{Actor, Clock, Input, Session, State};
use confu_song::{Command, Cue, DEFAULT_TEMPO, Patch, Project, compile};
use confu_surface::{Hold, Out, Point, Surface, Touch, Zone};
use confu_widgets::strings::Text;
use confu_widgets::style;
use confu_widgets::tokens::{STAGE, STUDIO, Tokens};
use std::sync::Arc;

use egui::{
    ClippedPrimitive, Context, Event, FontData, FontDefinitions, FontFamily, PlatformOutput,
    RawInput, TextStyle, TexturesDelta,
};

use crate::control::Control;
use crate::keys::{self, Keymap};
use crate::link::{Link, Message, Outbox};
use crate::view::{self, Asks};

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
    /// Bring the device home: views back to where they start, a greeting
    /// on show. Never the sound.
    Home,
    /// Switch between the studio and stage looks.
    Look,
}

/// What comes home with the device: each stopped and each playing
/// greeting in turn.
const STOPPED: [Text; 2] = [Text::HelloFriend, Text::LetsCook];
const PLAYING: [Text; 2] = [Text::IFeelYou, Text::Harder];
/// How long a greeting shows, and how it flashes first: lit and dark
/// for [`BLINK_MS`] each, [`BLINKS`] times, under three flashes a second.
pub const FLASH_MS: f64 = 1600.0;
const BLINK_MS: f64 = 170.0;
const BLINKS: f64 = 3.0;
const _: () = assert!(
    1000.0 / (2.0 * BLINK_MS) < 3.0,
    "three flashes a second at most"
);

/// A greeting on show since `at` on the host's clock.
#[derive(Clone, Copy, Debug)]
struct Flash {
    text: Text,
    at: f64,
}

impl Flash {
    /// Whether the greeting is lit at `now`: it blinks, then holds.
    fn lit(self, now: f64) -> bool {
        let blink = ((now - self.at).max(0.0) / BLINK_MS) as u32;
        f64::from(blink) >= 2.0 * BLINKS || blink.is_multiple_of(2)
    }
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
    /// The look the device switched to in this frame, for the page to
    /// keep for the next visit. A user setting, never song data.
    pub theme: Option<&'static str>,
}

/// The open project, its interface and its engine link.
pub struct App {
    session: Session,
    ctx: Context,
    /// The design the views draw with.
    tokens: Tokens,
    /// Which key runs which command.
    keys: Keymap,
    link: Link,
    out: Outbox,
    /// The session revision the engine was last brought to.
    synced: Option<u64>,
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
    /// The greeting on show, and how many of each list have been said,
    /// stopped and playing.
    flash: Option<Flash>,
    greeted: [usize; 2],
    /// A look switched to since the last frame.
    switched: Option<&'static str>,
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
        ctx.set_fonts(fonts());
        // The built-in sheets read in every theme: pattern_d5 proves it.
        let tokens = Tokens::built_in(STUDIO).expect("the built-in tokens read");
        dress(&ctx, &tokens);
        let mut app = Self {
            session: Session::new(project),
            ctx,
            tokens,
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
            flash: None,
            greeted: [0; 2],
            switched: None,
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
        dress(&self.ctx, &tokens);
        self.tokens = tokens;
        self.ctx.request_repaint();
        true
    }

    /// The theme the interface wears.
    pub fn tokens(&self) -> &Tokens {
        &self.tokens
    }

    /// Runs one frame: lays out and draws the views from the session as it
    /// stands, then applies what they asked for and brings the engine to the
    /// result. `input.time` is the host's display clock in seconds.
    pub fn frame(&mut self, input: RawInput) -> Frame {
        let now_ms = input.time.unwrap_or(0.0) * 1000.0;
        // A resting finger still holds its control.
        for grip in &self.grips {
            self.session.hold(Actor::User, grip.gesture, now_ms);
        }
        // Losing the focus takes the fingers away: each hold cancels.
        if (input.events.iter()).any(|e| matches!(e, Event::WindowFocused(false))) {
            let mut out = Vec::new();
            self.surface.cancel_all(&mut out);
            self.grip(out, now_ms);
        }
        let mut asks = Asks::default();
        // Keys go by what had the keyboard as the frame began.
        let typing = self.ctx.egui_wants_keyboard_input();
        let focused = self.ctx.memory(|m| m.focused().is_some());
        for command in self.keys.commands(&input.events, typing, focused) {
            asks.actions.extend(self.keyed(command));
        }
        // A discarded pass runs on input already taken, so it adds no
        // presses: every pass's actions are kept, and the last pass's
        // controls.
        self.flash = self.flash.filter(|f| now_ms - f.at < FLASH_MS);
        let greeting = self.flash.map(|f| (f.text, f.lit(now_ms)));
        let output = self.ctx.run_ui(input, |ui| {
            asks.controls.clear();
            view::show(ui, &self.session, &self.tokens, greeting, &mut asks);
        });
        self.zones.clear();
        self.zones.extend(asks.controls.iter().map(Control::zone));
        self.controls = asks.controls;
        if self.act(asks.actions, now_ms) {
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
            || !self.pressing.is_empty()
            || !self.grips.is_empty()
            || self.flash.is_some();
        Frame {
            primitives: self.ctx.tessellate(output.shapes, output.pixels_per_point),
            textures: output.textures_delta,
            platform: output.platform_output,
            pixels_per_point: output.pixels_per_point,
            again,
            theme: self.switched.take(),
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

    /// A finger, a pen or the mouse with its button down, in points, at the
    /// host's clock `now_ms`. It lands on what the last frame drew; the
    /// song moves at once and the engine follows at the next frame.
    pub fn touch(&mut self, touch: Touch, now_ms: f64) {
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

    /// What a key command asks of the session. Commands whose view is
    /// not built yet ask nothing.
    fn keyed(&self, command: keys::Command) -> Option<Action> {
        use keys::Command as K;
        Some(match command {
            K::PlayPause => Action::Transport(Input::PlayPause),
            K::Restart => Action::Transport(Input::Restart),
            K::Arm => Action::Transport(Input::Arm(!self.session.transport().armed())),
            K::Undo => Action::Undo,
            K::Redo => Action::Redo,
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
                Action::Transport(input) => {
                    let effects = self.session.transport_step(input);
                    self.out.effects(&effects);
                    !effects.is_empty()
                }
                Action::Undo => self.session.undo(Actor::User).unwrap_or(false),
                Action::Redo => self.session.redo(Actor::User).unwrap_or(false),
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

    /// Brings the device home at `now_ms`: the focus let go and a
    /// greeting on show, the next of its list. The song and the sound
    /// stay as they are.
    fn home(&mut self, now_ms: f64) -> bool {
        let playing = !matches!(self.session.transport().state(), State::Stopped);
        let (list, said) = if playing {
            (&PLAYING, &mut self.greeted[1])
        } else {
            (&STOPPED, &mut self.greeted[0])
        };
        let text = list[*said % list.len()];
        *said += 1;
        self.flash = Some(Flash { text, at: now_ms });
        self.ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        true
    }

    /// Moves the controls as the kernel says. Returns whether the song
    /// changed.
    fn grip(&mut self, out: Vec<Out>, now_ms: f64) -> bool {
        let mut changed = false;
        for record in out {
            match record {
                Out::Begin { hold, owner, at } => {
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
                Out::Move { hold, at } => {
                    if let Some(g) = self.grips.iter().find(|g| g.hold == hold) {
                        let to = g.control.travel(g.from, g.start, at);
                        changed |= self
                            .session
                            .update(Actor::User, g.gesture, g.control.param.to(to), now_ms)
                            .unwrap_or(false);
                    }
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
                // Panning and zooming wait for the device scene.
                Out::View { .. } => {}
            }
        }
        changed
    }

    fn release(&mut self, hold: Hold) -> Option<Grip> {
        let at = self.grips.iter().position(|g| g.hold == hold)?;
        Some(self.grips.remove(at))
    }

    fn next_gesture(&mut self) -> u64 {
        self.gesture += 1;
        self.gesture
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
    let faces: [(&str, FontFamily, &'static [u8]); 6] = [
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
    fonts
}

/// Styles egui's own widgets from `tokens`.
fn dress(ctx: &Context, tokens: &Tokens) {
    ctx.all_styles_mut(|s| {
        style::apply(s, tokens);
        // Figures that change under a finger keep their width.
        s.drag_value_text_style = TextStyle::Monospace;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lit and dark in turn, then lit.
    #[test]
    fn a_greeting_blinks_then_holds() {
        let flash = Flash {
            text: Text::HelloFriend,
            at: 1000.0,
        };
        let lit: Vec<bool> = (0..12)
            .map(|k| flash.lit(1000.0 + 85.0 + 170.0 * f64::from(k)))
            .collect();
        assert_eq!(
            lit,
            [
                true, false, true, false, true, false, true, true, true, true, true, true
            ]
        );
        assert!(flash.lit(900.0), "a clock behind the press shows it lit");
    }
}
